use egress_proxy_core::{Limits, Policy, Proxy};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
    time::timeout,
};

struct LocalPolicy {
    allow_destination: bool,
    allow_ip: bool,
}
impl Policy for LocalPolicy {
    fn allows_destination(&self, host: &str, _: u16) -> bool {
        self.allow_destination && host == "127.0.0.1"
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        self.allow_ip && ip.is_loopback()
    }
}
struct Server {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<std::io::Result<()>>,
}
impl Server {
    async fn start(policy: LocalPolicy, max_connections: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (stop, shutdown) = oneshot::channel();
        let task = tokio::spawn(async move {
            Proxy::new(
                policy,
                Limits {
                    max_connections,
                    shutdown_grace: Duration::ZERO,
                    request_timeout: Duration::from_secs(5),
                    ..Limits::default()
                },
            )
            .serve(listener, async {
                let _ = shutdown.await;
            })
            .await
        });
        Self {
            address,
            stop: Some(stop),
            task,
        }
    }
    async fn stop(mut self) {
        self.stop.take().unwrap().send(()).unwrap();
        timeout(Duration::from_secs(2), &mut self.task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    async fn request(&self, request: &str) -> String {
        let mut stream = TcpStream::connect(self.address).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = Vec::new();
        timeout(Duration::from_secs(2), stream.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(response).unwrap()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
async fn headers(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    timeout(Duration::from_secs(2), async {
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(stream.read_u8().await.unwrap());
            assert!(bytes.len() < 32 * 1024);
        }
    })
    .await
    .unwrap();
    String::from_utf8(bytes).unwrap()
}
#[tokio::test]
async fn forwards_http_with_canonical_host_and_strips_credentials() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = origin.local_addr().unwrap();
    let upstream = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        let request = headers(&mut stream).await.to_lowercase();
        assert!(request.starts_with("get /test?x=1 http/1.1\r\n"));
        assert!(request.contains(&format!("host: {address}\r\n")));
        assert!(!request.contains("secret"));
        assert!(!request.contains("wrong.example"));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close, x-secret\r\nx-secret: hidden\r\n\r\nhello").await.unwrap();
    });
    let server = Server::start(
        LocalPolicy {
            allow_destination: true,
            allow_ip: true,
        },
        10,
    )
    .await;
    let response = server.request(&format!("GET http://{address}/test?x=1 HTTP/1.1\r\nHost: wrong.example\r\nProxy-Authorization: Basic secret\r\nConnection: close, x-secret\r\nx-secret: secret\r\n\r\n")).await;
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.ends_with("hello"));
    assert!(!response.contains("hidden"));
    upstream.await.unwrap();
    server.stop().await;
}
#[tokio::test]
async fn connect_relays_bytes_and_shutdown_cancels_tunnels() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = origin.local_addr().unwrap();
    let upstream = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        let mut data = [0; 4];
        stream.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"ping");
        stream.write_all(b"pong").await.unwrap();
        let mut remaining = Vec::new();
        stream.read_to_end(&mut remaining).await.unwrap();
    });
    let server = Server::start(
        LocalPolicy {
            allow_destination: true,
            allow_ip: true,
        },
        1,
    )
    .await;
    let mut stream = TcpStream::connect(server.address).await.unwrap();
    stream
        .write_all(format!("CONNECT {address} HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
        .await
        .unwrap();
    assert!(headers(&mut stream).await.starts_with("HTTP/1.1 200"));
    stream.write_all(b"ping").await.unwrap();
    let mut data = [0; 4];
    timeout(Duration::from_secs(2), stream.read_exact(&mut data))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&data, b"pong");
    // An upgraded connection continues to occupy the configured capacity slot.
    let mut excess = TcpStream::connect(server.address).await.unwrap();
    let result = timeout(Duration::from_secs(2), excess.read_u8())
        .await
        .unwrap();
    assert!(result.is_err());
    server.stop().await;
    timeout(Duration::from_secs(2), upstream)
        .await
        .unwrap()
        .unwrap();
}
#[tokio::test]
async fn destination_and_resolved_ip_denials_precede_connection() {
    for policy in [
        LocalPolicy {
            allow_destination: false,
            allow_ip: true,
        },
        LocalPolicy {
            allow_destination: true,
            allow_ip: false,
        },
    ] {
        let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = origin.local_addr().unwrap();
        let server = Server::start(policy, 10).await;
        for request in [
            format!(
                "GET http://{address}/ HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
            ),
            format!("CONNECT {address} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"),
        ] {
            assert!(server.request(&request).await.starts_with("HTTP/1.1 403"));
        }
        assert!(
            timeout(Duration::from_millis(30), origin.accept())
                .await
                .is_err()
        );
        server.stop().await;
    }
}
#[tokio::test]
async fn malformed_targets_are_rejected() {
    let server = Server::start(
        LocalPolicy {
            allow_destination: true,
            allow_ip: true,
        },
        10,
    )
    .await;
    for request in [
        "GET / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
        "GET https://example.com/ HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
        "CONNECT example.com HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
        "GET http://user@example.com/ HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n",
    ] {
        assert!(
            server.request(request).await.starts_with("HTTP/1.1 400"),
            "{request}"
        );
    }
    server.stop().await;
}
