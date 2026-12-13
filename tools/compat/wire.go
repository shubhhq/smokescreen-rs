package main

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"sync/atomic"
	"syscall"
	"time"

	smoke "github.com/stripe/smokescreen/v2/pkg/smokescreen"
	acl "github.com/stripe/smokescreen/v2/pkg/smokescreen/acl/v1"
	aclv2 "github.com/stripe/smokescreen/v2/pkg/smokescreen/acl/v2"
	"github.com/stripe/smokescreen/v2/pkg/smokescreen/conntrack"
	"github.com/stripe/smokescreen/v2/pkg/smokescreen/metrics"
)

type localResolver struct{}

func (localResolver) LookupIP(_ context.Context, _, host string) ([]net.IP, error) {
	if strings.TrimSuffix(host, ".") != "origin.test" {
		return nil, fmt.Errorf("unexpected DNS: %s", host)
	}
	return []net.IP{net.ParseIP("127.0.0.1")}, nil
}
func (localResolver) LookupPort(_ context.Context, network, port string) (int, error) {
	return net.LookupPort(network, port)
}

func runWire(path string) error {
	input, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	var corpus struct {
		Cases []struct {
			ID      string `json:"id"`
			Request string `json:"request"`
			Tunnel  bool   `json:"tunnel"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(input, &corpus); err != nil {
		return err
	}
	var accepted atomic.Int64
	origin := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		accepted.Add(1)
		body, err := io.ReadAll(io.LimitReader(r.Body, 8192))
		if err != nil {
			http.Error(w, err.Error(), http.StatusBadRequest)
			return
		}
		w.Header().Set("Connection", "close")
		fmt.Fprintf(w, "%s:%s:%s", r.Method, r.RequestURI, body)
	}))
	defer origin.Close()
	echo, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		return err
	}
	defer echo.Close()
	go func() {
		for {
			conn, err := echo.Accept()
			if err != nil {
				return
			}
			accepted.Add(1)
			go func() {
				defer conn.Close()
				if _, err := io.Copy(conn, conn); err == nil {
					_, _ = io.WriteString(conn, "tail")
				}
			}()
		}
	}()
	_, httpPort, err := net.SplitHostPort(origin.Listener.Addr().String())
	if err != nil {
		return err
	}
	_, echoPort, err := net.SplitHostPort(echo.Addr().String())
	if err != nil {
		return err
	}
	config := smoke.NewConfig()
	config.Log = slog.New(slog.NewTextHandler(io.Discard, nil))
	config.Resolver = localResolver{}
	config.ConnectTimeout = time.Second
	config.IdleTimeout = 5 * time.Second
	config.RoleFromRequest = func(*http.Request) (string, error) { return "fixture", nil }
	legacy := &acl.ACL{Rules: map[string]acl.Rule{"fixture": {Policy: acl.Enforce, DomainGlobs: []string{"origin.test"}}}}
	engine, err := legacy.Engine(aclv2.Options{})
	if err != nil {
		return err
	}
	config.EgressACL = engine
	config.ConnTracker = conntrack.NewTracker(config.IdleTimeout, metrics.NewNoOpMetricsClient(), atomic.Value{}, nil)
	if err := config.SetAllowAddresses([]string{"127.0.0.1:" + httpPort, "127.0.0.1:" + echoPort}); err != nil {
		return err
	}
	proxy := httptest.NewServer(smoke.BuildProxy(config))
	defer proxy.Close()

	ports := strings.NewReplacer("{http_port}", httpPort, "{echo_port}", echoPort)
	for _, c := range corpus.Cases {
		before := accepted.Load()
		status, body, err := exchange(proxy.Listener.Addr().String(), ports.Replace(c.Request), c.Tunnel)
		if err != nil {
			return fmt.Errorf("%s: %w", c.ID, err)
		}
		if _, err := fmt.Printf("%s\t%d\t%x\t%t\n", c.ID, status, body, accepted.Load() > before); err != nil {
			return err
		}
	}
	return nil
}

func exchange(address, request string, tunnel bool) (int, []byte, error) {
	client, err := net.DialTimeout("tcp", address, time.Second)
	if err != nil {
		return 0, nil, err
	}
	defer client.Close()
	if err := client.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
		return 0, nil, err
	}
	// Fragment the input to exercise parsing across short writes.
	for len(request) > 0 {
		size := min(7, len(request))
		if _, err := io.WriteString(client, request[:size]); err != nil {
			return 0, nil, err
		}
		request = request[size:]
	}
	reader := bufio.NewReader(client)
	resp, err := http.ReadResponse(reader, nil)
	if err != nil {
		return 0, nil, err
	}
	defer resp.Body.Close()
	if tunnel && resp.StatusCode == http.StatusOK {
		if _, err := io.WriteString(client, "ping"); err != nil {
			return 0, nil, err
		}
		var ping [4]byte
		if _, err := io.ReadFull(reader, ping[:]); err != nil {
			return 0, nil, err
		}
		if string(ping[:]) != "ping" {
			return 0, nil, errors.New("invalid echo")
		}
		if err := client.(*net.TCPConn).CloseWrite(); err != nil {
			return 0, nil, err
		}
		tail, err := io.ReadAll(reader)
		return resp.StatusCode, append(ping[:], tail...), err
	}
	if resp.StatusCode != http.StatusOK {
		// Linux may reset a rejected malformed request with unread input.
		// Successful bodies remain strict. Errors only contribute their status.
		_, err = io.Copy(io.Discard, resp.Body)
		if resp.StatusCode >= 400 && errors.Is(err, syscall.ECONNRESET) {
			err = nil
		}
		return resp.StatusCode, nil, err
	}
	body, err := io.ReadAll(resp.Body)
	return resp.StatusCode, body, err
}
