//! TLS and policy together over actual local sockets; certificates exist only in tempdirs.
use egress_proxy_core::{BoxFuture, Decision, Limits, Policy, Proxy, RequestContext, Resolver};
use rcgen::{
    BasicConstraints, Certificate, CertificateParams, CertificateRevocationListParams, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyIdMethod, KeyPair, KeyUsagePurpose,
    RevokedCertParams, SerialNumber, date_time_ymd,
};
use rustls::{
    ClientConfig, RootCertStore,
    pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
};
use smokescreen_rs::{Config, EgressPolicy, tls::TlsConfig};
use std::{
    error::Error,
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};
use tokio_rustls::TlsConnector;

type ErrorBox = Box<dyn Error + Send + Sync>;
fn ring_provider() -> rustls::crypto::CryptoProvider {
    // Match the application's selected provider; PQ exchange is outside this milestone.
    #[allow(deprecated)]
    rustls::crypto::ring::default_provider()
}
struct Ca {
    cert: Certificate,
    issuer: Issuer<'static, KeyPair>,
}
impl Ca {
    fn new(name: &str) -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.distinguished_name.push(DnType::CommonName, name);
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let key = KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap();
        Self {
            cert,
            issuer: Issuer::new(params, key),
        }
    }
    fn issue(
        &self,
        name: &str,
        serial: u64,
        usage: ExtendedKeyUsagePurpose,
    ) -> (Certificate, KeyPair) {
        let mut params = CertificateParams::new(vec!["localhost".into()]).unwrap();
        params.distinguished_name.push(DnType::CommonName, name);
        params.serial_number = Some(SerialNumber::from(serial));
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![usage];
        let key = KeyPair::generate().unwrap();
        (params.signed_by(&key, &self.issuer).unwrap(), key)
    }
    fn client(&self, server_ca: &Certificate, name: &str, serial: u64) -> Arc<ClientConfig> {
        let (cert, key) = self.issue(name, serial, ExtendedKeyUsagePurpose::ClientAuth);
        let mut roots = RootCertStore::empty();
        roots.add(server_ca.der().clone()).unwrap();
        Arc::new(
            ClientConfig::builder_with_provider(Arc::new(ring_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_client_auth_cert(
                    vec![cert.der().clone()],
                    PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
                )
                .unwrap(),
        )
    }
}
struct FixedResolver {
    calls: Arc<AtomicUsize>,
}
impl Resolver for FixedResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        Box::pin(async move {
            assert_eq!(host, "origin.test");
            self.calls.fetch_add(1, Ordering::Relaxed);
            Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
        })
    }
}
// Production IP filtering stays unchanged. This wrapper permits only local
// test origins while exercising the real certificate-to-service ACL path.
struct TestPolicy(EgressPolicy);
impl Policy for TestPolicy {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.0.allows_destination(host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == IpAddr::from([127, 0, 0, 1])
    }
    fn authorize(&self, context: &RequestContext, host: &str, port: u16) -> Decision {
        self.0.authorize(context, host, port)
    }
}
struct Server {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<io::Result<()>>,
    calls: Arc<AtomicUsize>,
    _dir: TempDir,
}
impl Server {
    async fn start(ca: &Ca, allowed_ports: &[u16], revoke: Option<u64>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (cert, key) = ca.issue("localhost", 1, ExtendedKeyUsagePurpose::ServerAuth);
        let config = TlsConfig {
            certificate: dir.path().join("server.pem"),
            key: dir.path().join("server.key"),
            client_ca: dir.path().join("ca.pem"),
            client_crl: revoke.map(|_| dir.path().join("clients.crl")),
        };
        std::fs::write(&config.certificate, cert.pem()).unwrap();
        std::fs::write(&config.key, key.serialize_pem()).unwrap();
        std::fs::write(&config.client_ca, ca.cert.pem()).unwrap();
        if let Some(serial) = revoke {
            let crl = CertificateRevocationListParams {
                this_update: date_time_ymd(2020, 1, 1),
                next_update: date_time_ymd(2040, 1, 1),
                crl_number: SerialNumber::from(1u64),
                issuing_distribution_point: None,
                revoked_certs: vec![RevokedCertParams {
                    serial_number: SerialNumber::from(serial),
                    revocation_time: date_time_ymd(2020, 1, 1),
                    reason_code: None,
                    invalidity_date: None,
                }],
                key_identifier_method: KeyIdMethod::Sha256,
            }
            .signed_by(&ca.issuer)
            .unwrap();
            std::fs::write(config.client_crl.as_ref().unwrap(), crl.pem().unwrap()).unwrap();
        }
        let policy: Config = toml::from_str(&format!("listen = \"127.0.0.1:0\"\nallowed_ports = {allowed_ports:?}\n[services.payments]\naction = \"enforce\"\nproject = \"billing\"\nallowed_domains = [\"origin.test\"]\n[services.other]\naction = \"enforce\"\n")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let proxy = Proxy::new(
            TestPolicy(policy.build_policy().unwrap()),
            Limits {
                shutdown_grace: Duration::ZERO,
                ..Limits::default()
            },
        )
        .with_resolver(FixedResolver {
            calls: calls.clone(),
        })
        .with_tls(config.build().unwrap());
        let (stop, shutdown) = oneshot::channel();
        let task = tokio::spawn(async move {
            proxy
                .serve(listener, async {
                    let _ = shutdown.await;
                })
                .await
        });
        Self {
            address,
            stop: Some(stop),
            task,
            calls,
            _dir: dir,
        }
    }
    async fn stop(mut self) {
        self.stop.take().unwrap().send(()).unwrap();
        timeout(Duration::from_secs(3), &mut self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
async fn tls_stream(
    address: SocketAddr,
    config: Arc<ClientConfig>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, ErrorBox> {
    Ok(TlsConnector::from(config)
        .connect(
            ServerName::try_from("localhost").unwrap(),
            TcpStream::connect(address).await?,
        )
        .await?)
}
async fn request(
    address: SocketAddr,
    config: Arc<ClientConfig>,
    text: &str,
) -> Result<String, ErrorBox> {
    timeout(Duration::from_secs(3), async {
        let mut stream = tls_stream(address, config).await?;
        stream.write_all(text.as_bytes()).await?;
        let mut response = Vec::new();
        match stream.read_to_end(&mut response).await {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof && !response.is_empty() => {}
            Err(error) => return Err(error.into()),
        }
        Ok::<_, ErrorBox>(String::from_utf8(response)?)
    })
    .await?
}
async fn read_headers(stream: &mut (impl AsyncRead + Unpin)) -> Vec<u8> {
    timeout(Duration::from_secs(3), async {
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(stream.read_u8().await.unwrap());
            assert!(bytes.len() < 8192);
        }
        bytes
    })
    .await
    .unwrap()
}
async fn origin() -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let request = read_headers(&mut stream).await;
                assert!(request.starts_with(b"GET /secret HTTP/1.1\r\n"));
                stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret",
                    )
                    .await
                    .unwrap();
            });
        }
    });
    (address, task)
}
fn get(port: u16, extra: &str) -> String {
    format!(
        "GET http://origin.test:{port}/secret HTTP/1.1\r\nHost: origin.test:{port}\r\nConnection: close\r\n{extra}\r\n"
    )
}

#[tokio::test]
async fn authenticated_identity_controls_http_and_connect_and_headers_cannot_impersonate() {
    let ca = Ca::new("trusted test CA");
    let client = ca.client(&ca.cert, "payments", 10);
    let other = ca.client(&ca.cert, "other", 11);
    let (origin_address, origin_task) = origin().await;
    let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let echo_address = echo.local_addr().unwrap();
    let echo_task = tokio::spawn(async move {
        let (mut stream, _) = echo.accept().await.unwrap();
        let mut data = [0; 4];
        stream.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"ping");
        stream.write_all(b"pong").await.unwrap();
    });
    let server = Server::start(&ca, &[origin_address.port(), echo_address.port()], None).await;
    let response = request(
        server.address,
        client.clone(),
        &get(origin_address.port(), ""),
    )
    .await
    .unwrap();
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.ends_with("secret"));
    let response = request(
        server.address,
        other,
        &get(
            origin_address.port(),
            "X-Smokescreen-Role: payments\r\nX-Forwarded-Client-Cert: CN=payments\r\n",
        ),
    )
    .await
    .unwrap();
    assert!(response.starts_with("HTTP/1.1 403"));
    // A denied authenticated role cannot even trigger resolution.
    assert_eq!(server.calls.load(Ordering::Relaxed), 1);
    let mut stream = tls_stream(server.address, client).await.unwrap();
    stream
        .write_all(
            format!(
                "CONNECT origin.test:{} HTTP/1.1\r\nHost: origin.test:{}\r\n\r\n",
                echo_address.port(),
                echo_address.port()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    assert!(read_headers(&mut stream).await.starts_with(b"HTTP/1.1 200"));
    stream.write_all(b"ping").await.unwrap();
    let mut data = [0; 4];
    timeout(Duration::from_secs(3), stream.read_exact(&mut data))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&data, b"pong");
    assert_eq!(server.calls.load(Ordering::Relaxed), 2);
    drop(stream);
    server.stop().await;
    echo_task.await.unwrap();
    origin_task.abort();
}

#[tokio::test]
async fn missing_or_untrusted_certificates_and_unknown_service_do_not_reach_origin() {
    let ca = Ca::new("trusted test CA");
    let untrusted = Ca::new("untrusted test CA");
    let server = Server::start(&ca, &[443], None).await;
    let mut roots = RootCertStore::empty();
    roots.add(ca.cert.der().clone()).unwrap();
    let anonymous = Arc::new(
        ClientConfig::builder_with_provider(Arc::new(ring_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    );
    for client in [anonymous, untrusted.client(&ca.cert, "payments", 20)] {
        let result = request(server.address, client, &get(443, "")).await;
        assert!(
            result.is_err(),
            "TLS must reject missing/untrusted client credentials"
        );
    }
    let response = request(
        server.address,
        ca.client(&ca.cert, "unknown", 21),
        &get(443, ""),
    )
    .await
    .unwrap();
    assert!(response.starts_with("HTTP/1.1 403"));
    assert_eq!(server.calls.load(Ordering::Relaxed), 0);
    server.stop().await;
}

#[tokio::test]
async fn configured_crl_rejects_revoked_client_but_accepts_unrevoked_client() {
    let ca = Ca::new("revocation test CA");
    let (address, origin_task) = origin().await;
    let server = Server::start(&ca, &[address.port()], Some(42)).await;
    let revoked = request(
        server.address,
        ca.client(&ca.cert, "payments", 42),
        &get(address.port(), ""),
    )
    .await;
    assert!(
        revoked.is_err(),
        "a revoked client must fail TLS authentication"
    );
    let valid = request(
        server.address,
        ca.client(&ca.cert, "payments", 43),
        &get(address.port(), ""),
    )
    .await
    .unwrap();
    assert!(valid.starts_with("HTTP/1.1 200"));
    assert_eq!(server.calls.load(Ordering::Relaxed), 1);
    server.stop().await;
    origin_task.abort();
}
