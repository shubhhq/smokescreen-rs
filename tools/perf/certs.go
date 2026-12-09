// Short-lived benchmark PKI only. Never use these keys outside the local run.
package main

import (
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"fmt"
	"math/big"
	"os"
	"path/filepath"
	"time"
)

func generateCertificates(directory string) error {
	if err := os.MkdirAll(directory, 0700); err != nil {
		return err
	}
	write := func(name string, data []byte) error { return os.WriteFile(filepath.Join(directory, name), data, 0600) }
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		return err
	}
	now := time.Now()
	ca := &x509.Certificate{SerialNumber: big.NewInt(1), Subject: pkix.Name{CommonName: "benchmark CA"}, NotBefore: now.Add(-time.Hour), NotAfter: now.Add(24 * time.Hour), IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign | x509.KeyUsageCRLSign}
	caDER, err := x509.CreateCertificate(rand.Reader, ca, ca, &key.PublicKey, key)
	if err != nil {
		return err
	}
	if err := write("ca.der", caDER); err != nil {
		return err
	}
	if err := write("ca.pem", pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: caDER})); err != nil {
		return err
	}
	ca, err = x509.ParseCertificate(caDER)
	if err != nil {
		return err
	}
	for index, name := range []string{"server", "payments", "other", "untrusted", "revoked"} {
		leafKey, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
		if err != nil {
			return err
		}
		usage := x509.ExtKeyUsageClientAuth
		if name == "server" {
			usage = x509.ExtKeyUsageServerAuth
		}
		commonName := name
		if name == "revoked" {
			commonName = "payments"
		}
		leaf := &x509.Certificate{SerialNumber: big.NewInt(int64(index + 2)), Subject: pkix.Name{CommonName: commonName}, DNSNames: []string{"localhost"}, NotBefore: now.Add(-time.Hour), NotAfter: now.Add(24 * time.Hour), KeyUsage: x509.KeyUsageDigitalSignature, ExtKeyUsage: []x509.ExtKeyUsage{usage}}
		parent, signer := ca, key
		if name == "untrusted" {
			signer, err = ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
			if err != nil {
				return err
			}
			parent = &x509.Certificate{SerialNumber: big.NewInt(99), Subject: pkix.Name{CommonName: "untrusted CA"}, NotBefore: ca.NotBefore, NotAfter: ca.NotAfter, IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign}
		}
		der, err := x509.CreateCertificate(rand.Reader, leaf, parent, &leafKey.PublicKey, signer)
		if err != nil {
			return err
		}
		pkcs8, err := x509.MarshalPKCS8PrivateKey(leafKey)
		if err != nil {
			return err
		}
		for filename, data := range map[string][]byte{name + ".der": der, name + ".pem": pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: der}), name + ".key.der": pkcs8, name + ".key": pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: pkcs8})} {
			if err := write(filename, data); err != nil {
				return err
			}
		}
	}
	for _, count := range []int{1, 1000, 10000} {
		entries := make([]x509.RevocationListEntry, count)
		entries[0] = x509.RevocationListEntry{SerialNumber: big.NewInt(6), RevocationTime: now.Add(-time.Hour)}
		for index := 1; index < count; index++ {
			entries[index] = x509.RevocationListEntry{SerialNumber: big.NewInt(int64(100 + index)), RevocationTime: now.Add(-time.Hour)}
		}
		list := &x509.RevocationList{Number: big.NewInt(int64(count)), ThisUpdate: now.Add(-5 * time.Minute), NextUpdate: now.Add(12 * time.Hour), RevokedCertificateEntries: entries}
		der, err := x509.CreateRevocationList(rand.Reader, list, ca, key)
		if err != nil {
			return err
		}
		name := fmt.Sprintf("clients-%d.crl", count)
		if err := write(name+".der", der); err != nil {
			return err
		}
		if err := write(name, pem.EncodeToMemory(&pem.Block{Type: "X509 CRL", Bytes: der})); err != nil {
			return err
		}
	}

	return nil
}
