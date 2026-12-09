//! Local transport test using the real reloadable ACL with loopback-only test IPs.
use egress_proxy_core::{BoxFuture, Decision, Limits, Policy, Proxy, RequestContext, Resolver};
use smokescreen_rs::{Config, ReloadablePolicy};
use std::{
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
    time::timeout,
};

struct LocalPolicy(Arc<dyn Policy>);
impl Policy for LocalPolicy {
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        self.0
            .snapshot()
            .map(|policy| Arc::new(Self(policy)) as Arc<dyn Policy>)
    }
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.0.allows_destination(host, port)
    }
    fn authorize(&self, context: &RequestContext, host: &str, port: u16) -> Decision {
        self.0.authorize(context, host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == IpAddr::from([127, 0, 0, 1])
    }
}
struct LocalResolver(Arc<AtomicUsize>);
impl Resolver for LocalResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        Box::pin(async move {
            assert_eq!(host, "origin.test");
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
        })
    }
}
fn config(port: u16, allow: bool) -> Config {
    toml::from_str(&format!(
        "listen = \"127.0.0.1:0\"\nallowed_ports = [{port}]\n[default]\naction = \"enforce\"\nallowed_domains = {:?}\n",
        if allow { vec!["origin.test"] } else { vec![] }
    )).unwrap()
}
async fn connect(proxy: SocketAddr, port: u16) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(proxy).await.unwrap();
    stream
        .write_all(
            format!("CONNECT origin.test:{port} HTTP/1.1\r\nHost: origin.test:{port}\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        headers.push(stream.read_u8().await.unwrap());
        assert!(headers.len() < 8192);
    }
    (stream, String::from_utf8(headers).unwrap())
}
async fn round_trip(stream: &mut TcpStream, payload: &[u8; 4]) {
    stream.write_all(payload).await.unwrap();
    let mut response = [0; 4];
    stream.read_exact(&mut response).await.unwrap();
    assert_eq!(&response, payload);
}

#[tokio::test]
async fn admitted_connect_survives_policy_reload_while_fresh_connect_is_denied() {
    timeout(Duration::from_secs(5), async {
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = origin.local_addr().unwrap().port();
        let echo = tokio::spawn(async move {
            let (mut stream, _) = origin.accept().await.unwrap();
            let (mut read, mut write) = stream.split();
            tokio::io::copy(&mut read, &mut write).await.unwrap();
        });
        let initial = config(port, true);
        let policy = Arc::new(ReloadablePolicy::new(initial.build_policy().unwrap()));
        let calls = Arc::new(AtomicUsize::new(0));
        let proxy = Proxy::new(
            LocalPolicy(policy.clone()),
            Limits {
                shutdown_grace: Duration::ZERO,
                ..Limits::default()
            },
        )
        .with_resolver(LocalResolver(calls.clone()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let server = tokio::spawn(async move {
            proxy
                .serve(listener, async {
                    let _ = stopped.await;
                })
                .await
                .unwrap();
        });
        let (mut tunnel, response) = connect(address, port).await;
        assert!(response.starts_with("HTTP/1.1 200"));
        round_trip(&mut tunnel, b"live").await;
        let replacement = config(port, false);
        initial.validate_reload(&replacement).unwrap();
        policy.replace(replacement.build_policy().unwrap());
        let (fresh, response) = connect(address, port).await;
        assert!(response.starts_with("HTTP/1.1 403"));
        assert_eq!(
            calls.load(Ordering::Relaxed),
            1,
            "fresh denial must precede DNS"
        );
        round_trip(&mut tunnel, b"kept").await;
        drop(fresh);
        tunnel.shutdown().await.unwrap();
        let mut tail = Vec::new();
        tunnel.read_to_end(&mut tail).await.unwrap();
        assert!(tail.is_empty());
        echo.await.unwrap();
        stop.send(()).unwrap();
        server.await.unwrap();
    })
    .await
    .expect("CONNECT reload test stalled");
}
