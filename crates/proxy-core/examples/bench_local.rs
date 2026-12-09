//! Local-only comparison of fresh HTTP connections, without logging or external DNS.
//! Usage: cargo run --release -p egress-proxy-core --example bench_local -- 10000 32 65536
use egress_proxy_core::{Limits, Policy, Proxy};
use std::{
    error::Error,
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinSet,
    time::timeout,
};

type ErrorBox = Box<dyn Error + Send + Sync>;
struct LocalOnly(SocketAddr);
impl Policy for LocalOnly {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        host == "127.0.0.1" && port == self.0.port()
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == self.0.ip()
    }
}

async fn run_case(
    name: &str,
    address: SocketAddr,
    request: Arc<[u8]>,
    requests: usize,
    concurrency: usize,
    body_bytes: usize,
) -> Result<(), ErrorBox> {
    let mut workers = JoinSet::new();
    let started = Instant::now();
    for worker in 0..concurrency {
        let request = request.clone();
        let count = requests / concurrency + usize::from(worker < requests % concurrency);
        workers.spawn(async move {
            let mut latency = Vec::with_capacity(count);
            // Reuse the response allocation across iterations; every response is verified.
            let mut response = Vec::with_capacity(body_bytes + 256);
            for _ in 0..count {
                let start = Instant::now();
                timeout(Duration::from_secs(10), async {
                    let mut stream = TcpStream::connect(address).await?;
                    stream.set_nodelay(true)?;
                    stream.write_all(&request).await?;
                    response.clear();
                    stream.read_to_end(&mut response).await?;
                    let split = response
                        .windows(4)
                        .position(|bytes| bytes == b"\r\n\r\n")
                        .ok_or("missing response headers")?;
                    if !response.starts_with(b"HTTP/1.1 200")
                        || response.len() - split - 4 != body_bytes
                    {
                        return Err::<(), ErrorBox>("invalid status or response length".into());
                    }
                    Ok::<(), ErrorBox>(())
                })
                .await??;
                latency.push(start.elapsed().as_micros() as u64);
            }
            Ok::<_, ErrorBox>(latency)
        });
    }
    let mut latency = Vec::with_capacity(requests);
    while let Some(result) = workers.join_next().await {
        latency.extend(result??);
    }
    let elapsed = started.elapsed().as_secs_f64();
    latency.sort_unstable();
    let percentile = |percent: usize| latency[((latency.len() - 1) * percent) / 100];
    println!(
        "{{\"case\":\"{name}\",\"fresh_connections\":true,\"requests\":{requests},\"concurrency\":{concurrency},\"payload_bytes\":{body_bytes},\"elapsed_seconds\":{elapsed:.6},\"requests_per_second\":{:.2},\"body_mib_per_second\":{:.2},\"p50_us\":{},\"p95_us\":{}}}",
        requests as f64 / elapsed,
        (requests * body_bytes) as f64 / (1024.0 * 1024.0 * elapsed),
        percentile(50),
        percentile(95)
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), ErrorBox> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() > 3 {
        return Err("expected: [requests] [concurrency] [body_bytes]".into());
    }
    let requests = args
        .first()
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or(1000usize);
    let concurrency = args
        .get(1)
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or(32usize);
    let body_bytes = args
        .get(2)
        .map(|value| value.parse())
        .transpose()?
        .unwrap_or(65536usize);
    if requests == 0
        || requests > 1_000_000
        || concurrency == 0
        || concurrency > 1024
        || body_bytes > 16 * 1024 * 1024
    {
        return Err(
            "requests: 1..=1000000; concurrency: 1..=1024; body_bytes: 0..=16777216".into(),
        );
    }
    let origin = TcpListener::bind("127.0.0.1:0").await?;
    let origin_address = origin.local_addr()?;
    let header: Arc<[u8]> =
        format!("HTTP/1.1 200 OK\r\nContent-Length: {body_bytes}\r\nConnection: close\r\n\r\n")
            .into_bytes()
            .into();
    let payload: Arc<[u8]> = vec![b'x'; body_bytes].into();
    let origin_task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = origin.accept().await {
            let header = header.clone();
            let payload = payload.clone();
            tokio::spawn(async move {
                if stream.set_nodelay(true).is_err() {
                    return;
                }
                let mut buffer = [0; 2048];
                let mut length = 0;
                while !buffer[..length]
                    .windows(4)
                    .any(|bytes| bytes == b"\r\n\r\n")
                {
                    if length == buffer.len() {
                        return;
                    }
                    match stream.read(&mut buffer[length..]).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => length += read,
                    }
                }
                if stream.write_all(&header).await.is_ok() {
                    let _ = stream.write_all(&payload).await;
                }
            });
        }
    });
    let proxy_listener = TcpListener::bind("127.0.0.1:0").await?;
    let proxy_address = proxy_listener.local_addr()?;
    let (shutdown, stopped) = oneshot::channel();
    let proxy_task = tokio::spawn(async move {
        Proxy::new(
            LocalOnly(origin_address),
            Limits {
                max_connections: concurrency + 16,
                shutdown_grace: Duration::ZERO,
                ..Limits::default()
            },
        )
        .serve(proxy_listener, async {
            let _ = stopped.await;
        })
        .await
    });
    let direct: Arc<[u8]> =
        format!("GET / HTTP/1.1\r\nHost: {origin_address}\r\nConnection: close\r\n\r\n")
            .into_bytes()
            .into();
    let proxied: Arc<[u8]> = format!("GET http://{origin_address}/ HTTP/1.1\r\nHost: {origin_address}\r\nConnection: close\r\n\r\n").into_bytes().into();
    // Both cases include TCP setup/teardown; connection pooling is not measured.
    run_case(
        "direct",
        origin_address,
        direct,
        requests,
        concurrency,
        body_bytes,
    )
    .await?;
    run_case(
        "proxy",
        proxy_address,
        proxied,
        requests,
        concurrency,
        body_bytes,
    )
    .await?;
    let _ = shutdown.send(());
    proxy_task.await??;
    origin_task.abort();
    Ok(())
}
