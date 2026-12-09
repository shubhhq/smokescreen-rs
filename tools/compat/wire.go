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
	"strconv"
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

func runWire(path string) {
	input, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	var corpus struct {
		Cases []struct {
			ID      string `json:"id"`
			Request string `json:"request"`
			Tunnel  bool   `json:"tunnel"`
		} `json:"cases"`
	}
	if err := json.Unmarshal(input, &corpus); err != nil {
		panic(err)
	}
	var accepted atomic.Int64
	origin := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		accepted.Add(1)
		body, err := io.ReadAll(io.LimitReader(r.Body, 8192))
		if err != nil {
			panic(err)
		}
		w.Header().Set("Connection", "close")
		fmt.Fprintf(w, "%s:%s:%s", r.Method, r.RequestURI, body)
	}))
	defer origin.Close()
	echo, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	defer echo.Close()
	go func() {
		for {
			conn, err := echo.Accept()
			if err != nil {
				return
			}
			accepted.Add(1)
			go func() { defer conn.Close(); io.Copy(conn, conn); conn.Write([]byte("tail")) }()
		}
	}()
	_, httpPort, _ := net.SplitHostPort(strings.TrimPrefix(origin.URL, "http://"))
	_, echoPort, _ := net.SplitHostPort(echo.Addr().String())
	config := smoke.NewConfig()
	config.Log = slog.New(slog.NewTextHandler(io.Discard, nil))
	config.Resolver = localResolver{}
	config.ConnectTimeout = time.Second
	config.IdleTimeout = 5 * time.Second
	config.RoleFromRequest = func(*http.Request) (string, error) { return "fixture", nil }
	legacy := &acl.ACL{Rules: map[string]acl.Rule{"fixture": {Policy: acl.Enforce, DomainGlobs: []string{"origin.test"}}}}
	engine, err := legacy.Engine(aclv2.Options{})
	if err != nil {
		panic(err)
	}
	config.EgressACL = engine
	config.ConnTracker = conntrack.NewTracker(config.IdleTimeout, metrics.NewNoOpMetricsClient(), atomic.Value{}, nil)
	if err := config.SetAllowAddresses([]string{"127.0.0.1:" + httpPort, "127.0.0.1:" + echoPort}); err != nil {
		panic(err)
	}
	proxy := httptest.NewServer(smoke.BuildProxy(config))
	defer proxy.Close()
	for _, c := range corpus.Cases {
		before := accepted.Load()
		request := strings.NewReplacer("{http_port}", httpPort, "{echo_port}", echoPort).Replace(c.Request)
		client, err := net.DialTimeout("tcp", strings.TrimPrefix(proxy.URL, "http://"), time.Second)
		if err != nil {
			panic(err)
		}
		client.SetDeadline(time.Now().Add(3 * time.Second))
		for len(request) > 0 {
			size := 7
			if len(request) < size {
				size = len(request)
			}
			if _, err := io.WriteString(client, request[:size]); err != nil {
				panic(err)
			}
			request = request[size:]
		}
		reader := bufio.NewReader(client)
		var status int
		var body []byte
		if c.Tunnel {
			line, err := reader.ReadString('\n')
			if err != nil {
				panic(err)
			}
			fields := strings.Fields(line)
			status, err = strconv.Atoi(fields[1])
			if err != nil {
				panic(err)
			}
			for {
				line, err = reader.ReadString('\n')
				if err != nil {
					panic(err)
				}
				if line == "\r\n" {
					break
				}
			}
			if status == 200 {
				client.Write([]byte("ping"))
				ping := make([]byte, 4)
				if _, err := io.ReadFull(reader, ping); err != nil {
					panic(err)
				}
				if string(ping) != "ping" {
					panic("invalid echo")
				}
				body = append(body, ping...)
				if err := client.(*net.TCPConn).CloseWrite(); err != nil {
					panic(err)
				}
				tail, err := io.ReadAll(reader)
				if err != nil {
					panic(err)
				}
				body = append(body, tail...)
			}
		} else {
			resp, err := http.ReadResponse(reader, nil)
			if err != nil {
				panic(err)
			}
			status = resp.StatusCode
			data, err := io.ReadAll(resp.Body)
			// Linux may reset a rejected malformed request with unread input.
			// Error payloads are outside this corpus; successful bodies remain strict.
			if err != nil && !(status >= 400 && errors.Is(err, syscall.ECONNRESET)) {
				panic(err)
			}
			resp.Body.Close()
			if status == 200 {
				body = data
			}
		}
		client.Close()
		fmt.Printf("%s\t%d\t%x\t%t\n", c.ID, status, body, accepted.Load() > before)
	}
}
