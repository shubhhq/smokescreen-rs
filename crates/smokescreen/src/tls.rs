//! Inbound mutual TLS. Role identity comes only from a verified leaf certificate.
use egress_proxy_core::{CertificateIdentity, TlsSettings};
use rustls::{
    RootCertStore, ServerConfig, crypto::ring, pki_types::CertificateDer,
    server::WebPkiClientVerifier,
};
use serde::Deserialize;
use std::{
    error::Error,
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::Arc,
};
use x509_parser::prelude::{FromDer, X509Certificate};

type BoxError = Box<dyn Error + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsConfig {
    pub certificate: PathBuf,
    pub key: PathBuf,
    pub client_ca: PathBuf,
    #[serde(default)]
    pub client_crl: Option<PathBuf>,
}

impl TlsConfig {
    pub fn resolve_paths(&mut self, base: &Path) {
        for path in [&mut self.certificate, &mut self.key, &mut self.client_ca] {
            if path.is_relative() {
                *path = base.join(&*path);
            }
        }
        if let Some(path) = &mut self.client_crl
            && path.is_relative()
        {
            *path = base.join(&*path);
        }
    }

    /// Load trust material once at startup, outside the request path.
    pub fn build(&self) -> Result<TlsSettings, BoxError> {
        let certificates = read_certificates(&self.certificate)?;
        let key = rustls_pemfile::private_key(&mut BufReader::new(File::open(&self.key)?))?
            .ok_or_else(|| invalid("TLS key file contains no private key"))?;
        let mut roots = RootCertStore::empty();
        for certificate in read_certificates(&self.client_ca)? {
            roots.add(certificate)?;
        }
        // Ring is the selected provider; PQ key exchange is outside this milestone.
        #[allow(deprecated)]
        let provider = Arc::new(ring::default_provider());
        let mut verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone());
        if let Some(path) = &self.client_crl {
            let crls = rustls_pemfile::crls(&mut BufReader::new(File::open(path)?))
                .collect::<io::Result<Vec<_>>>()?;
            if crls.is_empty() {
                return Err(invalid("client CRL file contains no CRLs").into());
            }
            // Unknown revocation status is rejected by the verifier's default.
            verifier = verifier.with_crls(crls).enforce_revocation_expiration();
        }
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .with_client_cert_verifier(verifier.build()?)
            .with_single_cert(certificates, key)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        // Require a fresh certificate exchange rather than carrying an old role
        // through resumed TLS sessions after trust material is replaced.
        config.send_tls13_tickets = 0;
        config.session_storage = Arc::new(rustls::server::NoServerSessionStorage {});
        Ok(TlsSettings {
            config: Arc::new(config),
            identity: Arc::new(CommonNameIdentity),
        })
    }
}

fn read_certificates(path: &Path) -> io::Result<Vec<CertificateDer<'static>>> {
    let certificates = rustls_pemfile::certs(&mut BufReader::new(File::open(path)?))
        .collect::<io::Result<Vec<_>>>()?;
    if certificates.is_empty() {
        return Err(invalid("certificate file contains no certificates"));
    }
    Ok(certificates)
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Matches Smokescreen's default role source; headers cannot supply this value.
pub struct CommonNameIdentity;
impl CertificateIdentity for CommonNameIdentity {
    fn identity(&self, leaf: &[u8]) -> io::Result<Arc<str>> {
        let (remaining, certificate) =
            X509Certificate::from_der(leaf).map_err(|_| invalid("invalid client certificate"))?;
        if !remaining.is_empty() {
            return Err(invalid("trailing client certificate data"));
        }
        let mut names = certificate.subject().iter_common_name();
        let name = names
            .next()
            .ok_or_else(|| invalid("client certificate has no common name"))?
            .as_str()
            .map_err(|_| invalid("client common name is not UTF-8"))?;
        if names.next().is_some()
            || name.is_empty()
            || name.len() > 253
            || name
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err(invalid(
                "client certificate has an invalid or ambiguous common name",
            ));
        }
        Ok(Arc::from(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair};
    fn certificate(common_name: Option<&str>) -> Vec<u8> {
        let mut params = CertificateParams::new(vec!["localhost".into()]).unwrap();
        params.distinguished_name = DistinguishedName::new();
        if let Some(name) = common_name {
            params.distinguished_name.push(DnType::CommonName, name);
        }
        params
            .self_signed(&KeyPair::generate().unwrap())
            .unwrap()
            .der()
            .to_vec()
    }
    #[test]
    fn roles_require_a_single_valid_common_name() {
        assert_eq!(
            CommonNameIdentity
                .identity(&certificate(Some("webhooks")))
                .unwrap()
                .as_ref(),
            "webhooks"
        );
        for name in [None, Some(""), Some("bad role"), Some("bad\nrole")] {
            assert!(CommonNameIdentity.identity(&certificate(name)).is_err());
        }
        assert!(CommonNameIdentity.identity(b"not a certificate").is_err());
        let mut trailing = certificate(Some("webhooks"));
        trailing.push(0);
        assert!(CommonNameIdentity.identity(&trailing).is_err());
    }
    #[test]
    fn invalid_or_empty_pem_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.pem");
        std::fs::write(&path, "not a PEM certificate").unwrap();
        let config = TlsConfig {
            certificate: path.clone(),
            key: path.clone(),
            client_ca: path,
            client_crl: None,
        };
        assert!(config.build().is_err());
    }
    #[test]
    fn key_ca_and_crl_material_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new(vec!["localhost".into()])
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let cert_path = dir.path().join("server.pem");
        let key_path = dir.path().join("server.key");
        let crl_path = dir.path().join("client.crl");
        std::fs::write(&cert_path, certificate.pem()).unwrap();
        std::fs::write(&key_path, key.serialize_pem()).unwrap();
        let mut config = TlsConfig {
            certificate: cert_path.clone(),
            key: key_path.clone(),
            client_ca: cert_path,
            client_crl: None,
        };
        assert!(config.build().is_ok());
        std::fs::write(&key_path, "not a private key").unwrap();
        assert!(config.build().is_err());
        std::fs::write(&key_path, key.serialize_pem()).unwrap();
        std::fs::write(&crl_path, "not a CRL").unwrap();
        config.client_crl = Some(crl_path.clone());
        assert!(config.build().is_err());
        std::fs::write(
            &crl_path,
            "-----BEGIN X509 CRL-----\nAAAA\n-----END X509 CRL-----\n",
        )
        .unwrap();
        assert!(config.build().is_err());
        config.client_crl = None;
        config.client_ca = dir.path().join("missing-ca.pem");
        assert!(config.build().is_err());
    }
    #[test]
    fn paths_are_relative_to_configuration_directory() {
        let mut config = TlsConfig {
            certificate: "server.pem".into(),
            key: "server.key".into(),
            client_ca: "/ca.pem".into(),
            client_crl: Some("client.crl".into()),
        };
        config.resolve_paths(Path::new("/config"));
        assert_eq!(config.certificate, Path::new("/config/server.pem"));
        assert_eq!(config.key, Path::new("/config/server.key"));
        assert_eq!(config.client_ca, Path::new("/ca.pem"));
        assert_eq!(config.client_crl.unwrap(), Path::new("/config/client.crl"));
    }
}
