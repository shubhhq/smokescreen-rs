//! Separate-process local origin and correctness-checking closed-loop driver.
use std::{
    error::Error,
    net::SocketAddr,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpSocket, TcpStream},
    sync::{Barrier, Semaphore, mpsc},
    task::JoinSet,
    time::timeout,
};
type ErrorBox = Box<dyn Error + Send + Sync>;
trait BenchIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> BenchIo for T {}
type Wire = Box<dyn BenchIo>;

fn tls_client() -> Result<Option<Arc<rustls::ClientConfig>>, ErrorBox> {
    let Some(directory) = std::env::var_os("PERF_MTLS_DIR") else {
        return Ok(None);
    };
    let directory = std::path::PathBuf::from(directory);
    let mut roots = rustls::RootCertStore::empty();
    roots.add(rustls::pki_types::CertificateDer::from(std::fs::read(
        directory.join("ca.der"),
    )?))?;
    #[allow(deprecated)]
    let mut provider = rustls::crypto::ring::default_provider();
    provider.cipher_suites = vec![rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256];
    provider.kx_groups = vec![rustls::crypto::ring::kx_group::X25519];
    let builder = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots);
    let identity = std::env::var("PERF_MTLS_IDENTITY").unwrap_or_else(|_| "payments".into());
    if !["payments", "other", "untrusted", "none"].contains(&identity.as_str()) {
        return Err("unknown benchmark identity".into());
    }
    let mut config = if identity == "none" {
        builder.with_no_client_auth()
    } else {
        builder.with_client_auth_cert(
            vec![rustls::pki_types::CertificateDer::from(std::fs::read(
                directory.join(format!("{identity}.der")),
            )?)],
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                std::fs::read(directory.join(format!("{identity}.key.der")))?,
            )),
        )?
    };
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    config.resumption = rustls::client::Resumption::disabled();
    Ok(Some(Arc::new(config)))
}

async fn head<S: AsyncRead + Unpin>(
    stream: &mut BufReader<S>,
) -> Result<(u16, usize, bool), ErrorBox> {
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
fn destination_host(protocol: &str) -> Result<String, ErrorBox> {
    if protocol == "deny" {
        return Ok("blocked.test".into());
    }
    let host = std::env::var("PERF_DESTINATION_HOST").unwrap_or_else(|_| "origin.test".into());
    if !["origin.test", "127.0.0.1.sslip.io"].contains(&host.as_str()) {
        return Err("unknown benchmark destination fixture".into());
    }
    Ok(host)
}

fn pacing_delay(name: &str) -> Result<Duration, ErrorBox> {
    let millis: u64 = std::env::var(name).unwrap_or_else(|_| "0".into()).parse()?;
    if millis > 20 {
        return Err("body read pacing must be <=20 ms".into());
    }
    Ok(Duration::from_millis(millis))
}

async fn checked_body<S: AsyncRead + Unpin>(
    stream: &mut BufReader<S>,
    length: usize,
    delay: Duration,
) -> Result<(), ErrorBox> {
    let mut buffer = [0u8; 32768];
    let mut left = length;
    while left > 0 {
        let n = left.min(buffer.len());
        stream.read_exact(&mut buffer[..n]).await?;
        if buffer[..n].iter().any(|&b| b != b'x') {
            return Err("corrupt response payload".into());
        }
        left -= n;
        if left > 0 && !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
    }
    Ok(())
}
async fn origin(
    protocol: &str,
    bytes: usize,
    force_close: bool,
    delay: Duration,
) -> Result<(), ErrorBox> {
    let read_delay = pacing_delay("PERF_ORIGIN_READ_DELAY_MS")?;
    let listener = if read_delay.is_zero() {
        TcpListener::bind("127.0.0.1:0").await?
    } else {
        let socket = TcpSocket::new_v4()?;
        socket.set_recv_buffer_size(131072)?;
        socket.bind("127.0.0.1:0".parse()?)?;
        socket.listen(1024)?
    };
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
                if checked_body(&mut stream, length, read_delay).await.is_err() {
                    return;
                }
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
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
    origin_host: Arc<str>,
    target: SocketAddr,
    origin_port: u16,
    protocol: String,
    proxied: bool,
    reuse: bool,
    response: usize,
    upload: Arc<[u8]>,
    status: u16,
    tls: Option<Arc<rustls::ClientConfig>>,
    handshakes: Arc<AtomicU64>,
    wait_eof: bool,
    read_delay: Duration,
}
async fn operation(
    case: &Case,
    connection: &mut Option<BufReader<Wire>>,
    request: &[u8],
    phase: &mut &'static str,
) -> Result<(), ErrorBox> {
    if connection.is_none() {
        *phase = "connect";
        let socket = if case.read_delay.is_zero() {
            TcpStream::connect(case.target).await?
        } else {
            let socket = if case.target.is_ipv4() {
                TcpSocket::new_v4()?
            } else {
                TcpSocket::new_v6()?
            };
            socket.set_recv_buffer_size(131072)?;
            socket.connect(case.target).await?
        };
        socket.set_nodelay(true)?;
        let wire: Wire = if let Some(config) = &case.tls {
            *phase = "inbound mTLS handshake";
            let stream = tokio_rustls::TlsConnector::from(config.clone())
                .connect(
                    rustls::pki_types::ServerName::try_from("localhost")?,
                    socket,
                )
                .await?;
            let negotiated = stream.get_ref().1;
            if negotiated.protocol_version() != Some(rustls::ProtocolVersion::TLSv1_3)
                || negotiated
                    .negotiated_cipher_suite()
                    .map(|suite| suite.suite())
                    != Some(rustls::CipherSuite::TLS13_AES_128_GCM_SHA256)
                || negotiated.alpn_protocol() != Some(b"http/1.1".as_slice())
            {
                return Err("unexpected benchmark TLS parameters".into());
            }
            case.handshakes.fetch_add(1, Ordering::Relaxed);
            Box::new(stream)
        } else {
            Box::new(socket)
        };
        let mut stream = BufReader::new(wire);
        if case.protocol == "echo" && case.proxied {
            *phase = "CONNECT handshake";
            stream
                .get_mut()
                .write_all(
                    format!(
                        "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\n\r\n",
                        case.origin_host, case.origin_port, case.origin_host, case.origin_port
                    )
                    .as_bytes(),
                )
                .await?;
            *phase = "CONNECT request flush";
            stream.get_mut().flush().await?;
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
        *phase = "echo flush";
        stream.get_mut().flush().await?;
        *phase = "echo read";
        checked_body(stream, case.upload.len(), case.read_delay).await?;
    } else {
        stream.get_mut().write_all(request).await?;
        if !case.upload.is_empty() {
            stream.get_mut().write_all(&case.upload).await?;
        }
        // Async TLS writes may retain final bytes even after write_all returns.
        // Deliver the entire request before waiting for the peer's response.
        *phase = "HTTP request flush";
        stream.get_mut().flush().await?;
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
            checked_body(stream, length, case.read_delay).await?;
        } else {
            let mut discard = Vec::new();
            stream.take(65536).read_to_end(&mut discard).await?;
        }
        if !case.reuse && case.wait_eof {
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
    let host = destination_host(&protocol)?;
    let path = if proxied {
        format!("http://{host}:{origin_port}/")
    } else {
        "/".into()
    };
    let request:Arc<[u8]>=format!("{} {path} HTTP/1.1\r\nHost: {host}:{origin_port}\r\nContent-Length: {upload_len}\r\nConnection: {}\r\n\r\n",if upload_len==0{"GET"}else{"POST"},if reuse{"keep-alive"}else{"close"}).into_bytes().into();
    let case = Case {
        origin_host: host.into(),
        target,
        origin_port,
        protocol,
        proxied,
        reuse,
        response,
        upload: vec![b'x'; upload_len].into(),
        status,
        tls: tls_client()?,
        handshakes: Arc::new(AtomicU64::new(0)),
        wait_eof: std::env::var_os("PERF_FINISH_AT_BODY").is_none(),
        read_delay: pacing_delay("PERF_DRIVER_READ_DELAY_MS")?,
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
    let tls_handshakes = case.handshakes.load(Ordering::Relaxed);
    println!(
        "{{\"tls_handshakes\":{tls_handshakes},\"unmeasured_operations\":{unmeasured},\"requests\":{requests},\"warmup_requests\":{warmup},\"successes\":{success},\"errors\":{errors},\"elapsed_seconds\":{elapsed},\"operations_per_second\":{},\"payload_mib_per_second\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"max_us\":{}}}",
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

#[derive(Default)]
struct ArrivalCounts {
    admitted: usize,
    overload_dropped: usize,
    scheduler_missed: usize,
    unissued: usize,
    max_lag_ns: u64,
}
struct Completion {
    latency_ns: u64,
    service_ns: u64,
    lag_ns: u64,
    error: Option<String>,
}
struct OpenLoopSample {
    counts: ArrivalCounts,
    latency: Vec<u64>,
    service: Vec<u64>,
    errors: usize,
    elapsed: f64,
    max_admitted_lag_ns: u64,
}

async fn open_loop_phase(
    case: Case,
    request: Arc<[u8]>,
    concurrency: usize,
    rate: u64,
    seconds: u64,
) -> Result<OpenLoopSample, ErrorBox> {
    let planned = (rate * seconds) as usize;
    let start = Instant::now() + Duration::from_millis(20);
    let failed = Arc::new(AtomicBool::new(false));
    let clock_failed = failed.clone();
    let capacity = Arc::new(Semaphore::new(concurrency));
    let (send, mut receive) = mpsc::channel(concurrency);
    // One scheduling thread, not one OS thread per request. Arrival timing is
    // independent of completions; OS wake-up lateness is recorded explicitly.
    let clock = std::thread::spawn(move || {
        let mut counts = ArrivalCounts::default();
        let period = Duration::from_secs_f64(1.0 / rate as f64);
        for index in 0..planned {
            if clock_failed.load(Ordering::Relaxed) {
                break;
            }
            let due = start + Duration::from_secs_f64(index as f64 / rate as f64);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            if clock_failed.load(Ordering::Relaxed) {
                break;
            }
            let lag = Instant::now().saturating_duration_since(due);
            counts.max_lag_ns = counts.max_lag_ns.max(lag.as_nanos() as u64);
            // Do not turn overdue arrivals into a catch-up burst, or silently
            // throttle them to the speed of completed requests.
            if lag >= period {
                counts.scheduler_missed += 1;
                continue;
            }
            match capacity.clone().try_acquire_owned() {
                Ok(permit) => {
                    if send.try_send((due, permit)).is_err() {
                        break;
                    }
                    counts.admitted += 1;
                }
                Err(_) => counts.overload_dropped += 1,
            }
        }
        counts.unissued =
            planned - counts.admitted - counts.overload_dropped - counts.scheduler_missed;
        if !clock_failed.load(Ordering::Relaxed) {
            std::thread::sleep(
                (start + Duration::from_secs(seconds)).saturating_duration_since(Instant::now()),
            );
        }
        counts
    });
    let mut tasks = JoinSet::new();
    let mut receiving = true;
    let mut latency = Vec::with_capacity(planned);
    let mut service = Vec::with_capacity(planned);
    let mut errors = 0;
    let mut max_admitted_lag_ns = 0;
    while receiving || !tasks.is_empty() {
        tokio::select! {
            arrival = receive.recv(), if receiving => {
                if let Some((due, permit)) = arrival {
                    let case = case.clone(); let request = request.clone();
                    tasks.spawn(async move {
                        let _permit = permit;
                        let actual = Instant::now();
                        let mut connection = None;
                        let mut phase = "start";
                        let result = timeout(Duration::from_secs(10), operation(&case, &mut connection, &request, &mut phase)).await;
                        let error = match result { Ok(Ok(())) => None, other => Some(format!("during {phase}: {other:?}")) };
                        Completion { latency_ns: due.elapsed().as_nanos() as u64, service_ns: actual.elapsed().as_nanos() as u64, lag_ns: actual.saturating_duration_since(due).as_nanos() as u64, error }
                    });
                } else { receiving = false; }
            }
            Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                let completion = result?;
                max_admitted_lag_ns = max_admitted_lag_ns.max(completion.lag_ns);
                if let Some(error) = completion.error {
                    if errors == 0 { eprintln!("open-loop request failed {error}"); }
                    errors += 1;
                    failed.store(true, Ordering::Relaxed);
                } else {
                    latency.push(completion.latency_ns); service.push(completion.service_ns);
                }
            }
        }
    }
    let counts = clock.join().map_err(|_| "arrival scheduler panicked")?;
    latency.sort_unstable();
    service.sort_unstable();
    Ok(OpenLoopSample {
        counts,
        latency,
        service,
        errors,
        elapsed: start.elapsed().as_secs_f64(),
        max_admitted_lag_ns,
    })
}
// JSON literal: absent completed observations are unknown, never zero latency.
fn sample_percentile(values: &[u64], percent: usize) -> String {
    if values.is_empty() {
        "null".into()
    } else {
        (values[((values.len() * percent).div_ceil(100)).saturating_sub(1)] as f64 / 1000.0)
            .to_string()
    }
}
async fn drive_open_loop(args: &[String]) -> Result<(), ErrorBox> {
    if args.len() != 11 {
        return Err("open-loop <target> <origin-port> <http|echo|deny> <direct|proxy> <response> <upload> <concurrency> <seconds> <rate> <warmup-seconds> <status>".into());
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
    let response: usize = args[4].parse()?;
    let upload: usize = args[5].parse()?;
    let concurrency: usize = args[6].parse()?;
    let seconds: u64 = args[7].parse()?;
    let rate: u64 = args[8].parse()?;
    let warmup: u64 = args[9].parse()?;
    let status = args[10].parse()?;
    if concurrency == 0
        || concurrency > 1024
        || seconds == 0
        || seconds > 120
        || warmup > 30
        || rate == 0
        || rate > 100_000
        || rate * seconds > 1_000_000
        || rate * warmup > 1_000_000
        || response > 16 * 1024 * 1024
        || upload > 16 * 1024 * 1024
    {
        return Err("open-loop bounds exceeded".into());
    }
    let host = destination_host(&protocol)?;
    let path = if proxied {
        format!("http://{host}:{origin_port}/")
    } else {
        "/".into()
    };
    let request: Arc<[u8]> = format!("{} {path} HTTP/1.1\r\nHost: {host}:{origin_port}\r\nContent-Length: {upload}\r\nConnection: close\r\n\r\n", if upload == 0 { "GET" } else { "POST" }).into_bytes().into();
    let case = Case {
        origin_host: host.into(),
        target,
        origin_port,
        protocol,
        proxied,
        reuse: false,
        response,
        upload: vec![b'x'; upload].into(),
        status,
        tls: tls_client()?,
        handshakes: Arc::new(AtomicU64::new(0)),
        wait_eof: std::env::var_os("PERF_FINISH_AT_BODY").is_none(),
        read_delay: pacing_delay("PERF_DRIVER_READ_DELAY_MS")?,
    };
    let mut warmup_successes = 0;
    let mut warmup_dropped = 0;
    let mut warmup_missed = 0;
    if warmup > 0 {
        let sample =
            open_loop_phase(case.clone(), request.clone(), concurrency, rate, warmup).await?;
        if sample.errors != 0 || sample.counts.unissued != 0 || sample.latency.is_empty() {
            return Err("open-loop warmup failed; measurement was not started".into());
        }
        warmup_successes = sample.latency.len();
        warmup_dropped = sample.counts.overload_dropped;
        warmup_missed = sample.counts.scheduler_missed;
    }
    let sample = open_loop_phase(case.clone(), request, concurrency, rate, seconds).await?;
    let planned = rate * seconds;
    let successes = sample.latency.len();
    let counts = &sample.counts;
    let tls_handshakes = case.handshakes.load(Ordering::Relaxed);
    let payload = if case.protocol == "echo" {
        upload * 2
    } else {
        response + upload
    };
    println!(
        "{{\"tls_handshakes\":{tls_handshakes},\"load_model\":\"open-loop\",\"warmup_successes\":{warmup_successes},\"warmup_overload_dropped\":{warmup_dropped},\"warmup_scheduler_missed\":{warmup_missed},\"requests\":{planned},\"warmup_requests\":{},\"offered_rate\":{rate},\"window_seconds\":{seconds},\"admitted\":{},\"overload_dropped\":{},\"scheduler_missed\":{},\"unmeasured_operations\":{},\"successes\":{successes},\"errors\":{},\"elapsed_seconds\":{},\"operations_per_second\":{},\"payload_mib_per_second\":{},\"p50_us\":{},\"p95_us\":{},\"p99_us\":{},\"service_p99_us\":{},\"max_us\":{},\"max_scheduler_lag_us\":{},\"max_admitted_lag_us\":{}}}",
        rate * warmup,
        counts.admitted,
        counts.overload_dropped,
        counts.scheduler_missed,
        counts.unissued,
        sample.errors,
        sample.elapsed,
        successes as f64 / sample.elapsed,
        successes as f64 * payload as f64 / 1048576.0 / sample.elapsed,
        sample_percentile(&sample.latency, 50),
        sample_percentile(&sample.latency, 95),
        sample_percentile(&sample.latency, 99),
        sample_percentile(&sample.service, 99),
        sample_percentile(&sample.latency, 100),
        counts.max_lag_ns as f64 / 1000.0,
        if counts.admitted > 0 {
            (sample.max_admitted_lag_ns as f64 / 1000.0).to_string()
        } else {
            "null".into()
        }
    );
    if sample.errors > 0 || counts.unissued > 0 {
        return Err("open-loop trial did not finish all planned arrivals".into());
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), ErrorBox> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("origin") if args.len() == 4 || args.len() == 5 => {
            let delay_ms: u64 = args.get(4).map(|value| value.parse()).transpose()?.unwrap_or(0);
            if delay_ms > 1000 || (args[1] == "echo" && delay_ms != 0) {
                return Err("origin delay must be <=1000 ms and HTTP-only".into());
            }
            origin(&args[1], args[2].parse()?, args[3] == "close", Duration::from_millis(delay_ms)).await
        }
        Some("resolve") if args.len() == 2 => {
            use egress_proxy_core::Resolver;
            let addresses = timeout(Duration::from_secs(3), egress_proxy_core::SystemResolver.resolve(&args[1], 0)).await??;
            let values = addresses.iter().map(|address| format!("\"{}\"", address.ip())).collect::<Vec<_>>().join(",");
            println!("[{values}]");
            Ok(())
        }
        Some("drive") => drive(&args[1..]).await,
        Some("open-loop") => drive_open_loop(&args[1..]).await,
        _ => Err("expected origin <http|echo> <response-bytes> <close|keep> [header-delay-ms] or drive ...".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // TLS may accept plaintext without sending the final encrypted bytes. A
    // bounded buffered transport makes the same write/read deadlock deterministic.
    #[tokio::test]
    async fn buffered_transport_flushes_requests_before_waiting_for_responses()
    -> Result<(), ErrorBox> {
        for echo in [false, true] {
            let (client, server) = tokio::io::duplex(64);
            let peer = tokio::spawn(async move {
                let mut stream = BufReader::new(server);
                if !echo {
                    let mut line = String::new();
                    loop {
                        line.clear();
                        if stream.read_line(&mut line).await? == 0 {
                            return Err("request ended before headers".into());
                        }
                        if line == "\r\n" {
                            break;
                        }
                    }
                }
                checked_body(&mut stream, 64, Duration::ZERO).await?;
                let response = if echo {
                    vec![b'x'; 64]
                } else {
                    b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx".to_vec()
                };
                stream.get_mut().write_all(&response).await?;
                stream.get_mut().shutdown().await?;
                Ok::<_, ErrorBox>(())
            });
            let case = Case {
                origin_host: Arc::from("origin.test"),
                target: "127.0.0.1:1".parse()?,
                origin_port: 1,
                protocol: if echo { "echo" } else { "http" }.into(),
                proxied: false,
                reuse: false,
                response: 1,
                upload: vec![b'x'; 64].into(),
                status: 200,
                tls: None,
                handshakes: Arc::new(AtomicU64::new(0)),
                wait_eof: false,
                read_delay: Duration::ZERO,
            };
            let wire: Wire = Box::new(tokio::io::BufWriter::with_capacity(512, client));
            let mut connection = Some(BufReader::new(wire));
            let mut phase = "start";
            let request = b"POST / HTTP/1.1\r\nHost: origin.test\r\nContent-Length: 64\r\nConnection: close\r\n\r\n";
            let result = timeout(
                Duration::from_secs(1),
                operation(&case, &mut connection, request, &mut phase),
            )
            .await;
            assert!(
                matches!(result, Ok(Ok(()))),
                "buffered echo={echo} stalled during {phase}: {result:?}"
            );
            peer.await??;
        }
        Ok(())
    }
}
