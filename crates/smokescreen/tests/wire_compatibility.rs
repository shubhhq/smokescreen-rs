//! Raw-wire fixtures run against both this proxy and pinned Go Smokescreen.
use bytes::Bytes;
use egress_proxy_core::{BoxFuture, Decision, Limits, Policy, Proxy, RequestContext, Resolver};
use http_body_util::{BodyExt, Full};
use hyper::{Response, service::service_fn};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use smokescreen_rs::{Config, EgressPolicy};
use std::{
    convert::Infallible,
    io,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinSet,
    time::timeout,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Corpus {
    cases: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    request: String,
    tunnel: bool,
    expected_go: Expected,
    expected_rust: Expected,
    difference: Option<String>,
    native_status: Option<u16>,
}
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Expected {
    status: u16,
    body: String,
    origin: bool,
}
struct LocalPolicy(EgressPolicy);
impl Policy for LocalPolicy {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.0.allows_destination(host, port)
    }
    fn authorize(&self, ctx: &RequestContext, host: &str, port: u16) -> Decision {
        self.0.authorize(ctx, host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == IpAddr::from([127, 0, 0, 1])
    }
}
struct LocalResolver;
impl Resolver for LocalResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        Box::pin(async move {
            assert_eq!(host, "origin.test");
            Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
        })
    }
}
async fn headers(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    while !data.ends_with(b"\r\n\r\n") {
        data.push(stream.read_u8().await.unwrap());
        assert!(data.len() < 8192);
    }
    String::from_utf8(data).unwrap()
}

#[tokio::test]
async fn shared_upstream_wire_corpus() {
    run_corpus(true).await;
}

#[tokio::test]
async fn native_wire_corpus() {
    run_corpus(false).await;
}

async fn run_corpus(go_mode: bool) {
    timeout(Duration::from_secs(15), async {
        let corpus: Corpus = serde_yaml_ng::from_str(include_str!("fixtures/wire.json")).unwrap();
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let http_port = origin.local_addr().unwrap().port();
        let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_port = echo.local_addr().unwrap().port();
        let accepted = Arc::new(AtomicUsize::new(0));
        let origin_accepted = accepted.clone();
        let origins = tokio::spawn(async move {
            let mut tasks = JoinSet::new();
            loop {
                tokio::select! {
                    connection = origin.accept() => {
                        let (stream, _) = connection.unwrap();
                        origin_accepted.fetch_add(1, Ordering::SeqCst);
                        tasks.spawn(async move {
                            let service = service_fn(|req: hyper::Request<hyper::body::Incoming>| async move {
                                let (parts, body) = req.into_parts();
                                let body = body.collect().await.unwrap().to_bytes();
                                let payload = format!("{}:{}:{}", parts.method, parts.uri, String::from_utf8_lossy(&body));
                                Ok::<_, Infallible>(Response::builder().header("Connection", "close").body(Full::new(Bytes::from(payload))).unwrap())
                            });
                            hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), service).await.unwrap();
                        });
                    }
                    connection = echo.accept() => {
                        let (mut stream, _) = connection.unwrap();
                        origin_accepted.fetch_add(1, Ordering::SeqCst);
                        tasks.spawn(async move {
                            let (mut read, mut write) = stream.split();
                            tokio::io::copy(&mut read, &mut write).await.unwrap();
                            write.write_all(b"tail").await.unwrap();
                            write.shutdown().await.unwrap();
                        });
                    }
                    Some(result) = tasks.join_next(), if !tasks.is_empty() => { result.unwrap(); }
                }
            }
        });
        let config: Config = toml::from_str(&format!("listen = \"127.0.0.1:0\"\nallowed_ports = [{http_port}, {echo_port}]\n[default]\naction = \"enforce\"\nallowed_domains = [\"origin.test\"]\n")).unwrap();
        let proxy = Proxy::new(LocalPolicy(config.build_policy().unwrap()), Limits { shutdown_grace: Duration::ZERO, ..Limits::default() }).with_resolver(LocalResolver);
        let proxy = if go_mode { proxy.with_smokescreen_denials() } else { proxy };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(async move { proxy.serve(listener, async { let _ = stopped.await; }).await.unwrap(); });
        let mut lines = Vec::new();
        for case in corpus.cases {
            assert_eq!(case.expected_go != case.expected_rust, case.difference.as_ref().is_some_and(|s| !s.is_empty()), "{} exception classification", case.id);
            let before = accepted.load(Ordering::SeqCst);
            let request = case.request.replace("{http_port}", &http_port.to_string()).replace("{echo_port}", &echo_port.to_string());
            let mut client = TcpStream::connect(address).await.unwrap();
            // Split writes exercise partial request delivery without sleeps.
            for part in request.as_bytes().chunks(7) { client.write_all(part).await.unwrap(); }
            let header = headers(&mut client).await;
            let status = header.split_whitespace().nth(1).unwrap().parse().unwrap();
            let mut body = Vec::new();
            if case.tunnel && status == 200 {
                client.write_all(b"ping").await.unwrap();
                let mut ping = [0;4];
                client.read_exact(&mut ping).await.unwrap();
                assert_eq!(&ping, b"ping");
                body.extend_from_slice(&ping);
                client.shutdown().await.unwrap();
            }
            if let Err(error) = client.read_to_end(&mut body).await {
                assert!(status >= 400 && error.kind() == io::ErrorKind::ConnectionReset, "{}: {error}", case.id);
            }
            // Error response text and headers are explicitly outside this corpus.
            let body = if status == 200 { String::from_utf8(body).unwrap() } else { String::new() };
            let actual = Expected { status, body, origin: accepted.load(Ordering::SeqCst) > before };
            let mut expected = case.expected_rust;
            if !go_mode {
                expected.status = case.native_status.unwrap_or(expected.status);
            }
            assert_eq!(actual, expected, "{}", case.id);
            let hex: String = actual.body.bytes().map(|b| format!("{b:02x}")).collect();
            lines.push(format!("{}\t{}\t{}\t{}", case.id, actual.status, hex, actual.origin));
        }
        if go_mode && let Some(output) = std::env::var_os("SMOKESCREEN_RUST_WIRE_RESULTS") { std::fs::write(output, lines.join("\n")+"\n").unwrap(); }
        stop.send(()).unwrap();
        server.await.unwrap();
        origins.abort();
        let _ = origins.await;
    }).await.expect("wire corpus stalled");
}
