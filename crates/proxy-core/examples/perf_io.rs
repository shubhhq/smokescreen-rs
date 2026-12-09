//! Separate-process local origin and correctness-checking closed-loop driver.
use std::{
    error::Error,
    net::SocketAddr,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::Barrier,
    task::JoinSet,
    time::timeout,
};
type ErrorBox = Box<dyn Error + Send + Sync>;

async fn head(stream: &mut BufReader<TcpStream>) -> Result<(u16, usize, bool), ErrorBox> {
    let mut line = String::new();
    if stream.read_line(&mut line).await? == 0 {
        return Err("unexpected header EOF".into());
    }
    let status = line
        .split_whitespace()
        .nth(1)
        .ok_or("missing status")?
        .parse()?;
    let mut length = 0;
    let mut close = false;
    let mut total = line.len();
    loop {
        line.clear();
        if stream.read_line(&mut line).await? == 0 {
            return Err("truncated headers".into());
        }
        total += line.len();
        if total > 16384 {
            return Err("oversized headers".into());
        }
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse()?
            }
            if name.eq_ignore_ascii_case("connection") && value.trim().eq_ignore_ascii_case("close")
            {
                close = true
            }
        }
    }
    Ok((status, length, close))
}
async fn checked_body(stream: &mut BufReader<TcpStream>, length: usize) -> Result<(), ErrorBox> {
    let mut buffer = [0u8; 32768];
    let mut left = length;
    while left > 0 {
        let n = left.min(buffer.len());
        stream.read_exact(&mut buffer[..n]).await?;
        if buffer[..n].iter().any(|&b| b != b'x') {
            return Err("corrupt response payload".into());
        }
        left -= n;
    }
    Ok(())
}
async fn origin(protocol: &str, bytes: usize, force_close: bool) -> Result<(), ErrorBox> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    println!("READY {}", listener.local_addr()?);
    let payload: Arc<[u8]> = vec![b'x'; bytes].into();
    loop {
        let (mut socket, _) = listener.accept().await?;
        socket.set_nodelay(true)?;
        let payload = payload.clone();
        let echo = protocol == "echo";
        tokio::spawn(async move {
            if echo {
                let (mut r, mut w) = socket.split();
                let _ = tokio::io::copy(&mut r, &mut w).await;
                return;
            }
            let mut stream = BufReader::new(socket);
            let mut line = String::new();
            loop {
                line.clear();
                match stream.read_line(&mut line).await {
                    Ok(0) | Err(_) => return,
                    _ => {}
                }
                let mut length = 0usize;
                let mut close = force_close;
                let mut total = line.len();
                loop {
                    line.clear();
                    match stream.read_line(&mut line).await {
                        Ok(0) | Err(_) => return,
                        _ => {}
                    }
                    total += line.len();
                    if total > 16384 {
                        return;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = match value.trim().parse() {
                                Ok(n) => n,
                                Err(_) => return,
                            }
                        }
                        if name.eq_ignore_ascii_case("connection")
                            && value.trim().eq_ignore_ascii_case("close")
                        {
                            close = true
                        }
                    }
                }
                if checked_body(&mut stream, length).await.is_err() {
                    return;
                }
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n",
                    payload.len(),
                    if close { "close" } else { "keep-alive" }
                );
                if stream.get_mut().write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                if stream.get_mut().write_all(&payload).await.is_err() {
                    return;
                }
                if close {
                    return;
                }
            }
        });
    }
}
#[derive(Clone)]
struct Case {
    target: SocketAddr,
    origin_port: u16,
    protocol: String,
    proxied: bool,
    reuse: bool,
    response: usize,
    upload: Arc<[u8]>,
    status: u16,
}
async fn operation(
    case: &Case,
    connection: &mut Option<BufReader<TcpStream>>,
    request: &[u8],
    phase: &mut &'static str,
) -> Result<(), ErrorBox> {
    if connection.is_none() {
        *phase = "connect";
        let socket = TcpStream::connect(case.target).await?;
        socket.set_nodelay(true)?;
        let mut stream = BufReader::new(socket);
        if case.protocol == "echo" && case.proxied {
            *phase = "CONNECT handshake";
            stream
                .get_mut()
                .write_all(
                    format!(
                        "CONNECT origin.test:{} HTTP/1.1\r\nHost: origin.test:{}\r\n\r\n",
                        case.origin_port, case.origin_port
                    )
                    .as_bytes(),
                )
                .await?;
            if head(&mut stream).await?.0 != 200 {
                return Err("CONNECT did not succeed".into());
            }
        }
        *connection = Some(stream);
    }
    let stream = connection.as_mut().unwrap();
    *phase = "request write";
    if case.protocol == "echo" {
        stream.get_mut().write_all(&case.upload).await?;
        *phase = "echo read";
        checked_body(stream, case.upload.len()).await?;
    } else {
        stream.get_mut().write_all(request).await?;
        if !case.upload.is_empty() {
            stream.get_mut().write_all(&case.upload).await?;
        }
        *phase = "HTTP headers";
        let (status, length, close) = head(stream).await?;
        if status != case.status {
            return Err(
                format!("unexpected HTTP status {status}, expected {}", case.status).into(),
            );
        }
        if status == 200 {
            if length != case.response {
                return Err("wrong response length".into());
            }
            *phase = "HTTP payload";
            checked_body(stream, length).await?;
        } else {
            let mut discard = Vec::new();
            stream.take(65536).read_to_end(&mut discard).await?;
        }
        if !case.reuse {
            // Observe the server FIN before dropping a fresh HTTP socket. This
            // avoids turning the load generator into the active closer and
            // exhausting its ephemeral ports during repeated localhost trials.
            *phase = "HTTP server EOF";
            let mut extra = [0; 1];
            if stream.read(&mut extra).await? != 0 {
                return Err("unexpected bytes after complete response".into());
            }
        }
        if close {
            *connection = None;
        }
    }
    if !case.reuse {
        *connection = None;
    }
    Ok(())
}
async fn drive(args: &[String]) -> Result<(), ErrorBox> {
    if args.len() != 11 {
        return Err("drive <target> <origin-port> <http|echo|deny> <direct|proxy> <fresh|reuse> <response> <upload> <concurrency> <requests> <warmup> <status>".into());
    }
    let target = args[0].parse()?;
    let origin_port = args[1].parse()?;
    let protocol = args[2].clone();
    if !["http", "echo", "deny"].contains(&protocol.as_str()) {
        return Err("invalid protocol".into());
    }
    let proxied = match args[3].as_str() {
        "proxy" => true,
        "direct" => false,
        _ => return Err("invalid route".into()),
    };
    let reuse = match args[4].as_str() {
        "reuse" => true,
        "fresh" => false,
        _ => return Err("invalid reuse".into()),
    };
    let response = args[5].parse()?;
    let upload_len: usize = args[6].parse()?;
    let concurrency: usize = args[7].parse()?;
    let requests: usize = args[8].parse()?;
    let warmup: usize = args[9].parse()?;
    let status = args[10].parse()?;
    if concurrency == 0
        || concurrency > 1024
        || requests < concurrency
        || requests > 1_000_000
        || response > 16 * 1024 * 1024
        || upload_len > 16 * 1024 * 1024
    {
        return Err("benchmark bounds exceeded".into());
    }
    let host = if protocol == "deny" {
        "blocked.test"
    } else {
        "origin.test"
    };
    let path = if proxied {
        format!("http://{host}:{origin_port}/")
    } else {
        "/".into()
    };
    let request:Arc<[u8]>=format!("{} {path} HTTP/1.1\r\nHost: {host}:{origin_port}\r\nContent-Length: {upload_len}\r\nConnection: {}\r\n\r\n",if upload_len==0{"GET"}else{"POST"},if reuse{"keep-alive"}else{"close"}).into_bytes().into();
    let case = Case {
        target,
        origin_port,
        protocol,
        proxied,
        reuse,
        response,
        upload: vec![b'x'; upload_len].into(),
        status,
    };
    let barrier = Arc::new(Barrier::new(concurrency));
    let start = Arc::new(OnceLock::new());
    let mut workers = JoinSet::new();
    let failed = Arc::new(AtomicBool::new(false));
    for worker in 0..concurrency {
        let case = case.clone();
        let request = request.clone();
        let barrier = barrier.clone();
        let start = start.clone();
        let failed = failed.clone();
        workers.spawn(async move {
            let mut connection = None;
            let mut phase = "start";
            for _ in 0..warmup / concurrency + usize::from(worker < warmup % concurrency) {
                let result = timeout(
                    Duration::from_secs(10),
                    operation(&case, &mut connection, &request, &mut phase),
                )
                .await;
                if !matches!(result, Ok(Ok(()))) {
                    return Err(format!("warmup failed during {phase}: {result:?}").into());
                }
            }
            if barrier.wait().await.is_leader() {
                let _ = start.set(Instant::now());
            }
            barrier.wait().await;
            let mut latencies = Vec::with_capacity(requests / concurrency + 1);
            let mut errors = 0u64;
            for _ in 0..requests / concurrency + usize::from(worker < requests % concurrency) {
                if failed.load(Ordering::Relaxed) {
                    break;
                }
                let before = Instant::now();
                match timeout(
                    Duration::from_secs(10),
                    operation(&case, &mut connection, &request, &mut phase),
                )
                .await
                {
                    Ok(Ok(())) => latencies.push(before.elapsed().as_nanos() as u64),
                    result => {
                        if errors == 0 {
                            eprintln!("benchmark error during {phase}: {result:?}");
                        }
                        errors += 1;
                        failed.store(true, Ordering::Relaxed);
                        break;
                    }
                }
            }
            Ok::<_, ErrorBox>((latencies, errors))
        });
    }
    let mut latency = Vec::with_capacity(requests);
    let mut errors = 0;
    while let Some(result) = workers.join_next().await {
        let (sample, count) = result??;
        latency.extend(sample);
        errors += count;
    }
    let elapsed = start
        .get()
        .ok_or("measurement never started")?
        .elapsed()
        .as_secs_f64();
    latency.sort_unstable();
    let percentile = |n: usize| {
        if latency.is_empty() {
            0.0
        } else {
            latency[((latency.len() * n).div_ceil(100)).saturating_sub(1)] as f64 / 1000.0
        }
    };
    let success = latency.len();
    let payload = if case.protocol == "echo" {
        case.upload.len() * 2
    } else {
        case.response + case.upload.len()
    };
    let unmeasured = requests - success - errors as usize;
    println!(
        "{{\"unmeasured_operations\":{unmeasured},\"requests\":{requests},\"warmup_requests\":{warmup},\"successes\":{success},\"errors\":{errors},\"elapsed_seconds\":{elapsed},\"operations_per_second\":{},\"payload_mib_per_second\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{}}}",
        success as f64 / elapsed,
        success as f64 * payload as f64 / 1048576.0 / elapsed,
        percentile(50),
        percentile(95),
        percentile(99),
        latency.last().copied().unwrap_or(0) as f64 / 1000.0
    );
    if errors > 0 {
        return Err("benchmark correctness errors".into());
    }
    Ok(())
}
#[tokio::main]
async fn main() -> Result<(), ErrorBox> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("origin") if args.len() == 4 => {
            origin(&args[1], args[2].parse()?, args[3] == "close").await
        }
        Some("drive") => drive(&args[1..]).await,
        _ => Err("expected origin <http|echo> <response-bytes> <close|keep> or drive ...".into()),
    }
}
