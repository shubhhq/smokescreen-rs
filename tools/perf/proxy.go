// Local-only adapter over pinned Smokescreen and goproxy; no proxy logic copied.
package main

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"net"
	"net/http"
	"os"
	"os/signal"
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
		return nil, fmt.Errorf("unexpected benchmark DNS: %s", host)
	}
	return []net.IP{net.ParseIP("127.0.0.1")}, nil
}
func (localResolver) LookupPort(_ context.Context, network, port string) (int, error) {
	return net.LookupPort(network, port)
}
func main() {
	if len(os.Args) != 6 {
		panic("usage: proxy <bind> <origin-port> <matched|native> <off|info> <domains.json>")
	}
	config := smoke.NewConfig()
	level := slog.LevelError
	if os.Args[4] == "info" {
		level = slog.LevelInfo
	}
	config.Log = slog.New(slog.NewJSONHandler(os.Stdout, &slog.HandlerOptions{Level: level}))
	config.Resolver = localResolver{}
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
	fmt.Printf("READY %s\n", listener.Addr())
	server := &http.Server{Handler: proxy, ReadHeaderTimeout: 10 * time.Second}
	done := make(chan os.Signal, 1)
	signal.Notify(done, syscall.SIGTERM, syscall.SIGINT)
	go func() { <-done; server.Close(); proxy.Tr.CloseIdleConnections() }()
	if err := server.Serve(listener); err != nil && err != http.ErrServerClosed {
		panic(err)
	}
}
