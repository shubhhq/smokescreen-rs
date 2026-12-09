// Local-only adapter over pinned Smokescreen and goproxy; no proxy logic copied.
package main

import (
	"context"
	"crypto/tls"
	"encoding/json"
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
	if len(os.Args) == 3 && os.Args[1] == "resolve" {
		ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		addresses, err := net.DefaultResolver.LookupIP(ctx, "ip", os.Args[2])
		if err != nil {
			panic(err)
		}
		values := make([]string, 0, len(addresses))
		for _, address := range addresses {
			values = append(values, address.String())
		}
		if err := json.NewEncoder(os.Stdout).Encode(values); err != nil {
			panic(err)
		}
		return
	}
	if len(os.Args) == 7 && os.Args[1] == "probe" {
		size, err := strconv.Atoi(os.Args[5])
		if err != nil {
			panic(err)
		}
		outcomes, err := probeMTLS(os.Args[2], os.Args[3], os.Args[4], size, os.Args[6])
		if err != nil {
			panic(err)
		}
		if err := json.NewEncoder(os.Stdout).Encode(outcomes); err != nil {
			panic(err)
		}
		return
	}
	if len(os.Args) == 3 && os.Args[1] == "certs" {
		if err := generateCertificates(os.Args[2]); err != nil {
			panic(err)
		}
		return
	}
	if len(os.Args) != 6 {
		panic("usage: proxy <bind> <origin-port> <matched|native> <off|info> <domains.json>")
	}
	config := smoke.NewConfig()
	level := slog.LevelError
	if os.Args[4] == "info" {
		level = slog.LevelInfo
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
		panic("unknown benchmark DNS mode")
	}
	config.AllowMissingRole = true
	config.IdleTimeout = 60 * time.Second
	config.ConnectTimeout = 10 * time.Second
	config.ConnTracker = conntrack.NewTracker(config.IdleTimeout, metrics.NewNoOpMetricsClient(), atomic.Value{}, nil)
	domainsJSON, err := os.ReadFile(os.Args[5])
	if err != nil {
		panic(err)
	}
	var domains []string
	if err := json.Unmarshal(domainsJSON, &domains); err != nil {
		panic(err)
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
			panic(err)
		}
		if path := os.Getenv("PERF_MTLS_CRL"); path != "" {
			if err := config.SetupCrls([]string{path}); err != nil {
				panic(err)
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
		panic(err)
	}
	config.EgressACL = engine
	if err := config.SetAllowAddresses([]string{"127.0.0.1:" + os.Args[2]}); err != nil {
		panic(err)
	}
	proxy := smoke.BuildProxy(config)
	// Rust currently opens a fresh upstream per HTTP request. The matched
	// profile disables Go's upstream pool; native exposes that capability gap.
	if os.Args[3] == "matched" {
		proxy.Tr.DisableKeepAlives = true
	} else if os.Args[3] != "native" {
		panic("unknown pooling profile")
	}
	listener, err := net.Listen("tcp", os.Args[1])
	if err != nil {
		panic(err)
	}
	if config.TlsConfig != nil {
		listener = tls.NewListener(listener, config.TlsConfig)
	}
	fmt.Printf("READY %s\n", listener.Addr())
	server := &http.Server{Handler: proxy, ReadHeaderTimeout: 10 * time.Second}
	done := make(chan os.Signal, 1)
	signal.Notify(done, syscall.SIGTERM, syscall.SIGINT)
	go func() { <-done; server.Close(); proxy.Tr.CloseIdleConnections() }()
	if err := server.Serve(listener); err != nil && err != http.ErrServerClosed {
		panic(err)
	}
}
