package main

import (
	"bufio"
	"bytes"
	"crypto/tls"
	"crypto/x509"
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
		tcp, err := net.DialTimeout("tcp", target, 3*time.Second)
		if err != nil {
			return nil, err
		}
		if err := tcp.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
			tcp.Close()
			return nil, err
		}
		stream := tls.Client(tcp, config)
		err = stream.Handshake()
		var response *http.Response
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
				response, err = http.ReadResponse(bufio.NewReader(stream), nil)
			}
		}
		reject := identity == "none" || identity == "untrusted" || (identity == "revoked" && crlMode == "enabled")
		if reject {
			stream.Close()
			if err == nil {
				return nil, fmt.Errorf("%s obtained HTTP status %d", identity, response.StatusCode)
			}
			if timeout, ok := err.(net.Error); ok && timeout.Timeout() {
				return nil, fmt.Errorf("%s probe timed out: %w", identity, err)
			}
			outcomes[identity] = "rejected before HTTP: " + err.Error()
			continue
		}
		if err != nil {
			stream.Close()
			return nil, fmt.Errorf("%s probe: %w", identity, err)
		}
		expected := 200
		// Go and Rust intentionally retain their native policy-denial statuses.
		if identity == "other" {
			expected = 403
			if os.Getenv("PERF_PROBE_IMPLEMENTATION") == "go" {
				expected = 407
			}
		}
		if response.StatusCode != expected {
			stream.Close()
			return nil, fmt.Errorf("%s expected %d, got %d", identity, expected, response.StatusCode)
		}
		if identity == "payments" || identity == "revoked" {
			if mode == "echo" {
				_, err = stream.Write([]byte("mtls-probe"))
				payload := make([]byte, 10)
				if err == nil {
					_, err = io.ReadFull(stream, payload)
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
		stream.Close()
		if err != nil {
			return nil, err
		}
		outcomes[identity] = response.StatusCode
	}
	return outcomes, nil
}
