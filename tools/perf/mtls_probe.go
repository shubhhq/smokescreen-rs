package main

import (
	"bufio"
	"bytes"
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"time"
)

func probeMTLS(target, originPort, mode string, responseBytes int, directory string) (map[string]any, error) {
	ca, err := os.ReadFile(filepath.Join(directory, "ca.pem"))
	if err != nil {
		return nil, err
	}
	roots := x509.NewCertPool()
	if !roots.AppendCertsFromPEM(ca) {
		return nil, fmt.Errorf("invalid benchmark CA")
	}
	outcomes := map[string]any{}
	identities := []string{"payments", "other", "none", "untrusted"}
	crlMode := os.Getenv("PERF_PROBE_CRL")
	if crlMode != "" {
		identities = append(identities, "revoked")
	}
	for _, identity := range identities {
		config := &tls.Config{RootCAs: roots, ServerName: "localhost", MinVersion: tls.VersionTLS13, MaxVersion: tls.VersionTLS13, CurvePreferences: []tls.CurveID{tls.X25519}, NextProtos: []string{"http/1.1"}, SessionTicketsDisabled: true}
		if identity != "none" {
			certificate, err := tls.LoadX509KeyPair(filepath.Join(directory, identity+".pem"), filepath.Join(directory, identity+".key"))
			if err != nil {
				return nil, err
			}
			config.GetClientCertificate = func(*tls.CertificateRequestInfo) (*tls.Certificate, error) { return &certificate, nil }
		}
		outcome, err := probeIdentity(target, originPort, mode, responseBytes, identity, crlMode, config)
		if err != nil {
			return nil, fmt.Errorf("%s probe: %w", identity, err)
		}
		outcomes[identity] = outcome
	}
	return outcomes, nil
}

func probeIdentity(target, originPort, mode string, responseBytes int, identity, crlMode string, config *tls.Config) (any, error) {
	tcp, err := net.DialTimeout("tcp", target, 3*time.Second)
	if err != nil {
		return nil, err
	}
	if err := tcp.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
		tcp.Close()
		return nil, err
	}
	stream := tls.Client(tcp, config)
	reader := bufio.NewReader(stream)
	err = stream.Handshake()
	var response *http.Response
	// Close the connection before the body so CONNECT cleanup never waits for EOF.
	defer func() {
		stream.Close()
		if response != nil {
			response.Body.Close()
		}
	}()
	if err == nil {
		host := os.Getenv("PERF_DESTINATION_HOST")
		if host == "" {
			host = "origin.test"
		}
		authority := host + ":" + originPort
		request := "GET http://" + authority + "/"
		if mode == "echo" {
			request = "CONNECT " + authority
		}
		_, err = fmt.Fprintf(stream, "%s HTTP/1.1\r\nHost: %s\r\nX-Smokescreen-Role: payments\r\nConnection: close\r\n\r\n", request, authority)
		if err == nil {
			response, err = http.ReadResponse(reader, nil)
		}
	}
	reject := identity == "none" || identity == "untrusted" || (identity == "revoked" && crlMode == "enabled")
	if reject {
		if err == nil {
			return nil, fmt.Errorf("obtained HTTP status %d", response.StatusCode)
		}
		var netErr net.Error
		if errors.As(err, &netErr) && netErr.Timeout() {
			return nil, fmt.Errorf("timed out: %w", err)
		}
		return "rejected before HTTP: " + err.Error(), nil
	}
	if err != nil {
		return nil, err
	}
	expected := http.StatusOK
	// Go and Rust intentionally retain their native policy-denial statuses.
	if identity == "other" {
		expected = http.StatusForbidden
		if os.Getenv("PERF_PROBE_IMPLEMENTATION") == "go" {
			expected = http.StatusProxyAuthRequired
		}
	}
	if response.StatusCode != expected {
		return nil, fmt.Errorf("expected %d, got %d", expected, response.StatusCode)
	}
	if identity == "payments" || identity == "revoked" {
		if mode == "echo" {
			_, err = stream.Write([]byte("mtls-probe"))
			payload := make([]byte, 10)
			if err == nil {
				_, err = io.ReadFull(reader, payload)
			}
			if err == nil && !bytes.Equal(payload, []byte("mtls-probe")) {
				err = fmt.Errorf("CONNECT echo mismatch")
			}
		} else {
			var payload []byte
			payload, err = io.ReadAll(io.LimitReader(response.Body, int64(responseBytes)+1))
			if err == nil && !bytes.Equal(payload, bytes.Repeat([]byte("x"), responseBytes)) {
				err = fmt.Errorf("HTTP body mismatch")
			}
		}
	}
	if err != nil {
		return nil, err
	}
	return response.StatusCode, nil
}
