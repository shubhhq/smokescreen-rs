// Local-only adapter over pinned Smokescreen and goproxy; no proxy logic copied.
package main

import (
	"context"
	"crypto/tls"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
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

type localResolver struct{ host string }

func (resolver localResolver) LookupIP(_ context.Context, _, host string) ([]net.IP, error) {
	if strings.TrimSuffix(host, ".") != resolver.host {
		return nil, fmt.Errorf("unexpected benchmark DNS: %s", host)
	}
	return []net.IP{net.ParseIP("127.0.0.1")}, nil
}
func (localResolver) LookupPort(_ context.Context, network, port string) (int, error) {
	return net.LookupPort(network, port)
}

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "proxy:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) == 2 && args[0] == "resolve" {
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		addresses, err := net.DefaultResolver.LookupIP(ctx, "ip", args[1])
		if err != nil {
			return err
		}
		values := make([]string, 0, len(addresses))
		for _, address := range addresses {
			values = append(values, address.String())
		}
		return json.NewEncoder(os.Stdout).Encode(values)
	}
	if len(args) == 6 && args[0] == "probe" {
		size, err := strconv.Atoi(args[4])
		if err != nil {
			return err
		}
		if size < 0 || size > 16<<20 {
			return fmt.Errorf("invalid probe response size %d", size)
		}
		outcomes, err := probeMTLS(args[1], args[2], args[3], size, args[5])
		if err != nil {
			return err
		}
		return json.NewEncoder(os.Stdout).Encode(outcomes)
	}
	if len(args) == 2 && args[0] == "certs" {
		return generateCertificates(args[1])
	}
	if len(args) != 5 {
		return errors.New("usage: proxy <bind> <origin-port> <matched|native> <off|info> <domains.json>")
	}
	return serve(args[0], args[1], args[2], args[3], args[4])
}

func serve(bind, originPort, pool, logging, domainsPath string) error {
	config := smoke.NewConfig()
	level := slog.LevelError
	if logging == "info" {
		level = slog.LevelInfo
	} else if logging != "off" {
		return fmt.Errorf("unknown logging profile %q", logging)
	}
	config.Log = slog.New(slog.NewJSONHandler(os.Stdout, &slog.HandlerOptions{Level: level}))
	destinationHost := os.Getenv("PERF_DESTINATION_HOST")
	if destinationHost == "" {
		destinationHost = "origin.test"
	}
	config.Resolver = localResolver{host: destinationHost}
	switch os.Getenv("PERF_DNS_MODE") {
	case "", "fixed":
	case "system":
		config.Resolver = net.DefaultResolver
	default:
		return errors.New("unknown benchmark DNS mode")
	}
	config.AllowMissingRole = true
	config.IdleTimeout = 60 * time.Second
	config.ConnectTimeout = 10 * time.Second
	config.ConnTracker = conntrack.NewTracker(config.IdleTimeout, metrics.NewNoOpMetricsClient(), atomic.Value{}, nil)
	domainsJSON, err := os.ReadFile(domainsPath)
	if err != nil {
		return err
	}
	var domains []string
	if err := json.Unmarshal(domainsJSON, &domains); err != nil {
		return err
	}
	legacy := &acl.ACL{DefaultRule: &acl.Rule{Policy: acl.Enforce, DomainGlobs: domains}}
	tlsDirectory := os.Getenv("PERF_MTLS_DIR")
	if tlsDirectory != "" {
		legacy = &acl.ACL{Rules: map[string]acl.Rule{"payments": {Policy: acl.Enforce, DomainGlobs: domains}}, DefaultRule: &acl.Rule{Policy: acl.Enforce}}
		config.AllowMissingRole = false
		config.RoleFromRequest = func(req *http.Request) (string, error) {
			if req.TLS == nil || len(req.TLS.VerifiedChains) == 0 || len(req.TLS.PeerCertificates) == 0 {
				return "", smoke.MissingRoleError("verified client certificate required")
			}
			return req.TLS.PeerCertificates[0].Subject.CommonName, nil
		}
		if err := config.SetupTls(filepath.Join(tlsDirectory, "server.pem"), filepath.Join(tlsDirectory, "server.key"), []string{filepath.Join(tlsDirectory, "ca.pem")}); err != nil {
			return err
		}
		if path := os.Getenv("PERF_MTLS_CRL"); path != "" {
			if err := config.SetupCrls([]string{path}); err != nil {
				return err
			}
		}
		config.TlsConfig.ClientAuth = tls.RequireAndVerifyClientCert
		config.TlsConfig.MinVersion = tls.VersionTLS13
		config.TlsConfig.MaxVersion = tls.VersionTLS13
		config.TlsConfig.CurvePreferences = []tls.CurveID{tls.X25519}
		config.TlsConfig.SessionTicketsDisabled = true
		config.TlsConfig.NextProtos = []string{"http/1.1"}
	}
	engine, err := legacy.Engine(aclv2.Options{})
	if err != nil {
		return err
	}
	config.EgressACL = engine
	if err := config.SetAllowAddresses([]string{"127.0.0.1:" + originPort}); err != nil {
		return err
	}
	proxy := smoke.BuildProxy(config)
	defer proxy.Tr.CloseIdleConnections()
	// Rust currently opens a fresh upstream per HTTP request. The matched
	// profile disables Go's upstream pool; native exposes that capability gap.
	if pool == "matched" {
		proxy.Tr.DisableKeepAlives = true
	} else if pool != "native" {
		return errors.New("unknown pooling profile")
	}
	listener, err := net.Listen("tcp", bind)
	if err != nil {
		return err
	}
	if config.TlsConfig != nil {
		listener = tls.NewListener(listener, config.TlsConfig)
	}
	server := &http.Server{Handler: proxy, ReadHeaderTimeout: 10 * time.Second}
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGTERM, syscall.SIGINT)
	defer stop()
	go func() { <-ctx.Done(); server.Close() }()
	fmt.Printf("READY %s\n", listener.Addr())
	if err := server.Serve(listener); !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	return nil
}
