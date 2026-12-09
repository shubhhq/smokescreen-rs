use egress_proxy_core::{
    Body, BoxFuture, Limits, Middleware, Policy, Proxy, RequestAction, RequestContext, Resolver,
    response,
};
use hyper::{Request, Response, StatusCode};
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
    task::JoinHandle,
    time::timeout,
};

struct LocalPolicy;
impl Policy for LocalPolicy {
    fn allows_destination(&self, host: &str, _: u16) -> bool {
        host == "allowed.test"
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip.is_loopback()
    }
}
struct FakeResolver {
    addresses: Vec<SocketAddr>,
    calls: Arc<AtomicUsize>,
}
impl Resolver for FakeResolver {
    fn resolve<'a>(&'a self, _: &'a str, _: u16) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Ok(self.addresses.clone()) })
    }
}
async fn start<P: Policy>(
    proxy: Proxy<P>,
) -> (SocketAddr, oneshot::Sender<()>, JoinHandle<io::Result<()>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(async move {
        proxy
            .serve(listener, async {
                let _ = stopped.await;
            })
            .await
    });
    (addr, stop, task)
}
async fn request(addr: SocketAddr, request: &str) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    timeout(Duration::from_secs(2), stream.read_to_string(&mut response))
        .await
        .unwrap()
        .unwrap();
    response
}
async fn stop(stop: oneshot::Sender<()>, task: JoinHandle<io::Result<()>>) {
    stop.send(()).unwrap();
    timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}
async fn headers<T: tokio::io::AsyncRead + Unpin>(stream: &mut T) -> String {
    let mut data = Vec::new();
    timeout(Duration::from_secs(2), async {
        while !data.ends_with(b"\r\n\r\n") {
            data.push(stream.read_u8().await.unwrap());
            assert!(data.len() < 16384);
        }
    })
    .await
    .unwrap();
    String::from_utf8(data).unwrap()
}
#[tokio::test]
async fn all_dns_answers_are_checked_before_any_connection() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin_addr = origin.local_addr().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(LocalPolicy, Limits::default()).with_resolver(FakeResolver {
        addresses: vec![origin_addr, "10.0.0.1:443".parse().unwrap()],
        calls: calls.clone(),
    });
    let (addr, shutdown, task) = start(proxy).await;
    let result = request(addr, &format!("GET http://allowed.test:{}/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n", origin_addr.port())).await;
    assert!(result.starts_with("HTTP/1.1 403"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(
        timeout(Duration::from_millis(30), origin.accept())
            .await
            .is_err()
    );
    stop(shutdown, task).await;
}
#[tokio::test]
async fn destination_denial_does_not_resolve_and_empty_answers_fail() {
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(LocalPolicy, Limits::default()).with_resolver(FakeResolver {
        addresses: vec![],
        calls: calls.clone(),
    });
    let (addr, shutdown, task) = start(proxy).await;
    assert!(
        request(
            addr,
            "GET http://denied.test/ HTTP/1.1\r\nHost: denied.test\r\nConnection: close\r\n\r\n"
        )
        .await
        .starts_with("HTTP/1.1 403")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(
        request(
            addr,
            "GET http://allowed.test/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n"
        )
        .await
        .starts_with("HTTP/1.1 502")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    stop(shutdown, task).await;
}
#[tokio::test]
async fn pinning_uses_one_resolution_and_falls_back_without_changing_port() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin_addr = origin.local_addr().unwrap();
    let origin_task = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        assert!(headers(&mut stream).await.starts_with("GET / HTTP/1.1"));
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .unwrap();
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(LocalPolicy, Limits::default()).with_resolver(FakeResolver {
        addresses: vec!["[::1]:1".parse().unwrap(), "127.0.0.1:1".parse().unwrap()],
        calls: calls.clone(),
    });
    let (addr, shutdown, task) = start(proxy).await;
    let result = request(addr, &format!("GET http://allowed.test:{}/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n", origin_addr.port())).await;
    assert!(result.starts_with("HTTP/1.1 200"));
    assert!(result.ends_with("ok"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    origin_task.await.unwrap();
    stop(shutdown, task).await;
}
#[derive(Clone)]
struct HookState(u8);
struct Hook {
    number: u8,
    redirect: bool,
}
impl Middleware for Hook {
    fn on_request<'a>(
        &'a self,
        context: &'a mut RequestContext,
        mut req: Request<Body>,
    ) -> BoxFuture<'a, RequestAction> {
        Box::pin(async move {
            if self.number == 1 {
                context.extensions.insert(HookState(1));
            } else {
                assert_eq!(context.extensions.get::<HookState>().unwrap().0, 1);
            }
            if self.redirect {
                *req.uri_mut() = "http://denied.test/".parse().unwrap();
            } else if req.uri().path() == "/local" {
                return RequestAction::Respond(response(StatusCode::IM_A_TEAPOT, "local"));
            }
            RequestAction::Forward(req)
        })
    }
    fn on_response<'a>(
        &'a self,
        context: &'a mut RequestContext,
        mut res: Response<Body>,
    ) -> BoxFuture<'a, Response<Body>> {
        Box::pin(async move {
            assert_eq!(context.extensions.get::<HookState>().unwrap().0, 1);
            res.headers_mut()
                .append("x-hook", self.number.to_string().parse().unwrap());
            res.headers_mut()
                .insert("proxy-authorization", "secret".parse().unwrap());
            res
        })
    }
}
#[tokio::test]
async fn middleware_has_context_order_and_short_circuit_responses() {
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(LocalPolicy, Limits::default())
        .with_resolver(FakeResolver {
            addresses: vec![],
            calls: calls.clone(),
        })
        .with_middleware(Hook {
            number: 1,
            redirect: false,
        })
        .with_middleware(Hook {
            number: 2,
            redirect: false,
        });
    let (addr, shutdown, task) = start(proxy).await;
    let result = request(
        addr,
        "GET http://allowed.test/local HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(result.starts_with("HTTP/1.1 418"));
    assert!(result.ends_with("local"));
    assert!(result.contains("x-hook: 1\r\nx-hook: 2"));
    assert!(!result.contains("secret"));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    stop(shutdown, task).await;
}
#[tokio::test]
async fn rewritten_destinations_are_authorized_before_resolution() {
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(LocalPolicy, Limits::default())
        .with_resolver(FakeResolver {
            addresses: vec![],
            calls: calls.clone(),
        })
        .with_middleware(Hook {
            number: 1,
            redirect: true,
        });
    let (addr, shutdown, task) = start(proxy).await;
    assert!(
        request(
            addr,
            "GET http://allowed.test/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n"
        )
        .await
        .starts_with("HTTP/1.1 403")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    stop(shutdown, task).await;
}
#[tokio::test]
async fn tunnel_idle_timeout_closes_stream_and_releases_capacity() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = origin.local_addr().unwrap().port();
    let origin_task = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
    });
    let proxy = Proxy::new(
        LocalPolicy,
        Limits {
            idle_timeout: Duration::from_millis(50),
            max_connections: 1,
            shutdown_grace: Duration::ZERO,
            ..Limits::default()
        },
    )
    .with_resolver(FakeResolver {
        addresses: vec!["127.0.0.1:1".parse().unwrap()],
        calls: Arc::new(AtomicUsize::new(0)),
    });
    let metrics = proxy.metrics();
    let (addr, shutdown, task) = start(proxy).await;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            format!("CONNECT allowed.test:{port} HTTP/1.1\r\nHost: allowed.test\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    assert!(headers(&mut stream).await.starts_with("HTTP/1.1 200"));
    let mut bytes = Vec::new();
    timeout(Duration::from_secs(2), stream.read_to_end(&mut bytes))
        .await
        .unwrap()
        .unwrap();
    timeout(Duration::from_secs(2), origin_task)
        .await
        .unwrap()
        .unwrap();
    // EOF arrives just before the task drops its lease; wait for that observed state.
    timeout(Duration::from_secs(2), async {
        while metrics.snapshot().connections != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(metrics.snapshot().tunnels, 0);
    stop(shutdown, task).await;
}
struct SlowResolver;
impl Resolver for SlowResolver {
    fn resolve<'a>(&'a self, _: &'a str, _: u16) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        Box::pin(std::future::pending())
    }
}
#[tokio::test]
async fn resolution_is_bounded_by_dial_timeout() {
    let proxy = Proxy::new(
        LocalPolicy,
        Limits {
            connect_timeout: Duration::from_millis(30),
            ..Limits::default()
        },
    )
    .with_resolver(SlowResolver);
    let (addr, shutdown, task) = start(proxy).await;
    assert!(
        request(
            addr,
            "GET http://allowed.test/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n"
        )
        .await
        .starts_with("HTTP/1.1 504")
    );
    stop(shutdown, task).await;
}
#[tokio::test]
async fn graceful_shutdown_allows_inflight_response_to_finish() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = origin.local_addr().unwrap().port();
    let (ready, pending) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let origin_task = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        headers(&mut stream).await;
        ready.send(()).unwrap();
        released.await.unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndone")
            .await
            .unwrap();
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let proxy = Proxy::new(
        LocalPolicy,
        Limits {
            shutdown_grace: Duration::from_secs(1),
            ..Limits::default()
        },
    )
    .with_resolver(FakeResolver {
        addresses: vec!["127.0.0.1:1".parse().unwrap()],
        calls: calls.clone(),
    });
    let (addr, shutdown, task) = start(proxy).await;
    let requester = tokio::spawn(async move {
        request(addr, &format!("GET http://allowed.test:{port}/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n")).await
    });
    pending.await.unwrap();
    shutdown.send(()).unwrap();
    // A closed listener can still complete queued TCP handshakes on macOS.
    // Check that a new HTTP request cannot reach resolution/admission rather
    // than requiring an immediate kernel-level connection refusal.
    let probe = timeout(Duration::from_millis(100), async {
        let mut stream = TcpStream::connect(addr).await?;
        stream.write_all(format!("GET http://allowed.test:{port}/ HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut byte = [0];
        stream.read(&mut byte).await
    }).await;
    assert!(
        !matches!(probe, Ok(Ok(bytes)) if bytes > 0),
        "new request must not receive a response during drain"
    );
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "new request must not reach DNS during drain"
    );
    assert!(
        !task.is_finished(),
        "active request should still be draining"
    );
    release.send(()).unwrap();
    assert!(requester.await.unwrap().ends_with("done"));
    timeout(Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    origin_task.await.unwrap();
}

struct ChangedConnect;
impl Middleware for ChangedConnect {
    fn on_response<'a>(
        &'a self,
        _: &'a mut RequestContext,
        mut res: Response<Body>,
    ) -> BoxFuture<'a, Response<Body>> {
        Box::pin(async move {
            *res.status_mut() = StatusCode::CREATED;
            res
        })
    }
}
#[tokio::test]
async fn connect_hook_cannot_advertise_success_without_a_live_tunnel() {
    let origin = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = origin.local_addr().unwrap().port();
    let upstream = tokio::spawn(async move {
        let (mut stream, _) = origin.accept().await.unwrap();
        let mut bytes = Vec::new();
        timeout(Duration::from_secs(2), stream.read_to_end(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        assert!(bytes.is_empty());
    });
    let proxy = Proxy::new(LocalPolicy, Limits::default())
        .with_resolver(FakeResolver {
            addresses: vec!["127.0.0.1:1".parse().unwrap()],
            calls: Arc::new(AtomicUsize::new(0)),
        })
        .with_middleware(ChangedConnect);
    let metrics = proxy.metrics();
    let (addr, shutdown, task) = start(proxy).await;
    let result = request(addr, &format!("CONNECT allowed.test:{port} HTTP/1.1\r\nHost: allowed.test\r\nConnection: close\r\n\r\n")).await;
    assert!(result.starts_with("HTTP/1.1 502"));
    upstream.await.unwrap();
    assert_eq!(metrics.snapshot().tunnels, 0);
    stop(shutdown, task).await;
}
