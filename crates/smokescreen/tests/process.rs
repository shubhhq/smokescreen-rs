//! Real CLI tests: local sockets only, including Unix signal-driven policy reload.
use std::{
    io::{BufRead, BufReader},
    net::{SocketAddr, TcpListener as StdListener},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{sleep, timeout},
};

struct Process {
    child: Child,
    logs: mpsc::Receiver<String>,
    _dir: TempDir,
    config: PathBuf,
    proxy: SocketAddr,
    admin: SocketAddr,
}
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn available_address() -> SocketAddr {
    StdListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn config(proxy: SocketAddr, admin: SocketAddr, action: &str) -> String {
    format!(
        "listen = \"{proxy}\"\nadmin_listen = \"{admin}\"\nallowed_ports = [1]\nshutdown_grace_seconds = 0\n[default]\naction = \"{action}\"\n"
    )
}
async fn request(address: SocketAddr, target: &str) -> String {
    timeout(Duration::from_secs(3), async {
        let mut stream = TcpStream::connect(address).await.unwrap();
        stream
            .write_all(
                format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.unwrap();
        String::from_utf8(response).unwrap()
    })
    .await
    .unwrap()
}
impl Process {
    async fn start() -> Self {
        Self::start_with(None).await
    }
    async fn start_with(origin: Option<(u16, u64)>) -> Self {
        // Port selection and child binding must not overlap other test starts.
        // CLI listeners use explicit addresses; there is no inherited-socket API.
        static START: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _starting = START.lock().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let proxy = available_address();
        let admin = loop {
            let candidate = available_address();
            if candidate != proxy {
                break candidate;
            }
        };
        let mut command = if let Some((port, grace)) = origin {
            std::fs::write(&path, local_config(proxy, admin, port, grace, true)).unwrap();
            let mut command = Command::new(std::env::current_exe().unwrap());
            command
                .args([
                    "--ignored",
                    "--exact",
                    "local_transport_fixture",
                    "--nocapture",
                ])
                .env("SMOKESCREEN_TEST_CONFIG", &path);
            command
        } else {
            std::fs::write(&path, config(proxy, admin, "enforce")).unwrap();
            let mut command = Command::new(env!("CARGO_BIN_EXE_smokescreen-rs"));
            command.args(["--config", path.to_str().unwrap()]);
            command
        };
        let mut child = command
            .env("RUST_LOG", "info")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let (sender, logs) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = sender.send(line);
            }
        });
        let mut process = Self {
            child,
            logs,
            _dir: dir,
            config: path,
            proxy,
            admin,
        };
        timeout(Duration::from_secs(10), async {
            loop {
                if TcpStream::connect(admin).await.is_ok() {
                    break;
                }
                assert!(
                    process.child.try_wait().unwrap().is_none(),
                    "proxy exited during startup"
                );
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("admin listener did not become ready");
        assert!(request(admin, "/healthz").await.starts_with("HTTP/1.1 200"));
        process
    }
    async fn wait_log(&mut self, text: &str) {
        timeout(Duration::from_secs(5), async {
            loop {
                while let Ok(line) = self.logs.try_recv() {
                    if line.contains(text) {
                        return;
                    }
                }
                assert!(
                    self.child.try_wait().unwrap().is_none(),
                    "proxy exited waiting for {text}"
                );
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("missing log: {text}"));
    }
    #[cfg(unix)]
    fn signal(&self, name: &str) {
        assert!(
            Command::new("kill")
                .args([name, &self.child.id().to_string()])
                .status()
                .unwrap()
                .success()
        );
    }
}
fn metric(response: &str, name: &str) -> u64 {
    response
        .lines()
        .find_map(|line| {
            line.strip_prefix(name)
                .and_then(|rest| rest.strip_prefix(' '))
                .map(|value| value.parse().unwrap())
        })
        .unwrap_or_else(|| panic!("missing metric {name}: {response}"))
}

#[tokio::test]
async fn cli_enforces_policy_and_isolates_admin_routes() {
    let process = Process::start().await;
    assert!(
        request(process.proxy, "http://localhost:1/")
            .await
            .starts_with("HTTP/1.1 403")
    );
    assert!(
        request(process.proxy, "/healthz")
            .await
            .starts_with("HTTP/1.1 400")
    );
    assert!(
        request(process.admin, "/not-found")
            .await
            .starts_with("HTTP/1.1 404")
    );
    let metrics = request(process.admin, "/metrics").await;
    assert!(metrics.starts_with("HTTP/1.1 200"));
    assert_eq!(metric(&metrics, "smokescreen_requests_total"), 2);
    assert!(metric(&metrics, "smokescreen_denied_total") >= 1);
}

#[cfg(unix)]
#[tokio::test]
async fn sighup_reloads_policy_atomically_and_sigterm_exits_cleanly() {
    let mut process = Process::start().await;
    assert!(
        request(process.proxy, "http://localhost:1/")
            .await
            .starts_with("HTTP/1.1 403")
    );
    assert_eq!(
        metric(
            &request(process.admin, "/metrics").await,
            "smokescreen_reported_total"
        ),
        0
    );

    std::fs::write(
        &process.config,
        config(process.proxy, process.admin, "report"),
    )
    .unwrap();
    process.signal("-HUP");
    process.wait_log("policy reloaded").await;
    // Report allows the hostname policy miss, while production IP policy still
    // denies localhost. The report counter proves the new ACL was evaluated.
    assert!(
        request(process.proxy, "http://localhost:1/")
            .await
            .starts_with("HTTP/1.1 403")
    );
    assert_eq!(
        metric(
            &request(process.admin, "/metrics").await,
            "smokescreen_reported_total"
        ),
        1
    );

    std::fs::write(&process.config, "invalid = [").unwrap();
    process.signal("-HUP");
    process.wait_log("reload rejected").await;
    assert!(
        request(process.proxy, "http://localhost:1/")
            .await
            .starts_with("HTTP/1.1 403")
    );
    assert_eq!(
        metric(
            &request(process.admin, "/metrics").await,
            "smokescreen_reported_total"
        ),
        2
    );

    // A syntactically valid transport change must reject the entire reload,
    // including the accompanying change from report back to enforce.
    let replacement_listener = StdListener::bind("127.0.0.1:0").unwrap();
    std::fs::write(
        &process.config,
        config(
            replacement_listener.local_addr().unwrap(),
            process.admin,
            "enforce",
        ),
    )
    .unwrap();
    process.signal("-HUP");
    process.wait_log("reload rejected").await;
    assert!(
        request(process.proxy, "http://localhost:1/")
            .await
            .starts_with("HTTP/1.1 403")
    );
    assert_eq!(
        metric(
            &request(process.admin, "/metrics").await,
            "smokescreen_reported_total"
        ),
        3
    );

    process.signal("-TERM");
    let status = timeout(Duration::from_secs(5), async {
        loop {
            if let Some(status) = process.child.try_wait().unwrap() {
                break status;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(status.success());
}

#[test]
fn cli_check_rejects_unknown_options_without_starting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.toml");
    std::fs::write(&path, "listen = \"127.0.0.1:0\"\nallow_everything = true\n").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_smokescreen-rs"))
        .args(["--config", path.to_str().unwrap(), "--check"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("allow_everything"));
}

#[test]
fn cli_check_resolves_relative_acl_paths() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("acl.yaml"),
        "version: v1\nservices: []\ndefault:\n  action: enforce\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        "listen = \"127.0.0.1:0\"\nacl_file = \"acl.yaml\"\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_smokescreen-rs"))
        .args([
            "--config",
            dir.path().join("config.toml").to_str().unwrap(),
            "--check",
        ])
        .current_dir(Path::new("/"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[path = "../src/runtime.rs"]
mod runtime;

use egress_proxy_core::{BoxFuture, Decision, Policy, Proxy, RequestContext, Resolver};
use std::{io, net::IpAddr, sync::Arc};

// Exists only in this integration-test executable, with no production flag or
// environment escape hatch. Preserve snapshots and the real destination ACL.
struct LocalPolicy(Arc<dyn Policy>);
impl Policy for LocalPolicy {
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        self.0
            .snapshot()
            .map(|p| Arc::new(Self(p)) as Arc<dyn Policy>)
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

#[tokio::test]
#[ignore = "child-process entry point, launched explicitly by the process harness"]
async fn local_transport_fixture() {
    let path = std::env::var_os("SMOKESCREEN_TEST_CONFIG").expect("fixture config path");
    runtime::run(
        smokescreen_rs::Startup {
            config: Some(path.into()),
            ..Default::default()
        },
        |policy, limits| Proxy::new(LocalPolicy(policy), limits).with_resolver(LocalResolver),
    )
    .await
    .unwrap();
}

fn local_config(
    proxy: SocketAddr,
    admin: SocketAddr,
    port: u16,
    grace: u64,
    allow: bool,
) -> String {
    format!(
        "listen = \"{proxy}\"\nadmin_listen = \"{admin}\"\nallowed_ports = [{port}]\nshutdown_grace_seconds = {grace}\n[default]\naction = \"enforce\"\nallowed_domains = {:?}\n",
        if allow { vec!["origin.test"] } else { vec![] }
    )
}
async fn read_headers(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        bytes.push(stream.read_u8().await.unwrap());
        assert!(bytes.len() < 8192);
    }
    String::from_utf8(bytes).unwrap()
}
#[cfg(unix)]
impl Process {
    async fn exit_cleanly(&mut self) {
        timeout(Duration::from_secs(3), async {
            loop {
                if let Some(status) = self.child.try_wait().unwrap() {
                    assert!(status.success());
                    return;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("process failed to exit within deadline");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn sighup_preserves_admitted_connect_and_denies_fresh_tunnel() {
    timeout(Duration::from_secs(10), async {
        let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = origin.local_addr().unwrap().port();
        let mut process = Process::start_with(Some((port, 1))).await;
        let mut tunnel = TcpStream::connect(process.proxy).await.unwrap();
        tunnel.write_all(format!("CONNECT origin.test:{port} HTTP/1.1\r\nHost: origin.test:{port}\r\n\r\n").as_bytes()).await.unwrap();
        let (mut upstream, _) = origin.accept().await.unwrap();
        assert!(read_headers(&mut tunnel).await.starts_with("HTTP/1.1 200"));
        for payload in [b"live", b"kept"] {
            tunnel.write_all(payload).await.unwrap();
            let mut received = [0; 4];
            upstream.read_exact(&mut received).await.unwrap();
            assert_eq!(&received, payload);
            upstream.write_all(payload).await.unwrap();
            tunnel.read_exact(&mut received).await.unwrap();
            assert_eq!(&received, payload);
            if payload == b"live" {
                std::fs::write(&process.config, local_config(process.proxy, process.admin, port, 1, false)).unwrap();
                process.signal("-HUP");
                process.wait_log("policy reloaded").await;
                let mut fresh = TcpStream::connect(process.proxy).await.unwrap();
                fresh.write_all(format!("CONNECT origin.test:{port} HTTP/1.1\r\nHost: origin.test:{port}\r\n\r\n").as_bytes()).await.unwrap();
                assert!(read_headers(&mut fresh).await.starts_with("HTTP/1.1 403"));
                assert_eq!(metric(&request(process.admin, "/metrics").await, "smokescreen_denied_total"), 1);
            }
        }
        drop(tunnel);
        drop(upstream);
        process.signal("-TERM");
        process.exit_cleanly().await;
    }).await.expect("SIGHUP tunnel retention stalled");
}

#[cfg(unix)]
async fn drain_response(finish: bool) {
    timeout(Duration::from_secs(12), async {
        let origin = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = origin.local_addr().unwrap().port();
        let grace = if finish { 5 } else { 1 };
        let mut process = Process::start_with(Some((port, grace))).await;
        let mut client = TcpStream::connect(process.proxy).await.unwrap();
        client.write_all(format!("GET http://origin.test:{port}/ HTTP/1.1\r\nHost: origin.test:{port}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let (mut upstream, _) = origin.accept().await.unwrap();
        assert!(read_headers(&mut upstream).await.starts_with("GET / HTTP/1.1"));
        upstream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nhead").await.unwrap();
        assert!(read_headers(&mut client).await.starts_with("HTTP/1.1 200"));
        let mut head = [0; 4];
        client.read_exact(&mut head).await.unwrap();
        assert_eq!(&head, b"head");
        let started = std::time::Instant::now();
        process.signal("-TERM");
        process.wait_log("shutdown requested").await;
        let mut byte = [0];
        assert!(timeout(Duration::from_millis(100), client.read(&mut byte)).await.is_err(), "active response closed before grace");
        assert!(process.child.try_wait().unwrap().is_none());
        if finish {
            upstream.write_all(b"tail").await.unwrap();
        }
        let mut remaining = Vec::new();
        let result = timeout(Duration::from_secs(3), client.read_to_end(&mut remaining)).await.expect("response outlived shutdown deadline");
        if finish {
            result.unwrap();
            assert_eq!(&remaining, b"tail");
        } else {
            if let Err(error) = result { assert_eq!(error.kind(), io::ErrorKind::ConnectionReset); }
            assert!(remaining.is_empty());
            assert!(started.elapsed() >= Duration::from_secs(grace));
        }
        process.exit_cleanly().await;
        assert!(started.elapsed() < Duration::from_secs(4), "drain ignored completion or deadline");
        if !finish {
            assert_eq!(timeout(Duration::from_secs(1), upstream.read(&mut byte)).await.unwrap().unwrap(), 0, "cancelled upstream remained open");
        }
    }).await.expect("SIGTERM drain stalled");
}
#[cfg(unix)]
#[tokio::test]
async fn sigterm_allows_active_response_to_complete_within_grace() {
    drain_response(true).await;
}
#[cfg(unix)]
#[tokio::test]
async fn sigterm_cancels_unfinished_response_at_grace_deadline() {
    drain_response(false).await;
}

#[test]
fn go_cli_resolves_from_working_directory_and_rejects_unsupported_inputs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("nested")).unwrap();
    let file = dir.path().join("nested/config.yaml");
    std::fs::write(dir.path().join("acl.yaml"),"version: v2\nservices: [{name: client, action: enforce, allow: [{domains: [example.org]}]}]").unwrap();
    let check = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_smokescreen-rs"))
            .current_dir(dir.path())
            .arg("--check")
            .args(flags)
            .output()
            .unwrap()
    };
    let args = ["--config-file", "nested/config.yaml"];
    std::fs::write(&file, "acl_file: acl.yaml\n").unwrap();
    let output = check(&args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        check(&["--egress-acl-file", "acl.yaml", "--listen-port", "0"])
            .status
            .success()
    );
    assert!(
        !check(&[
            "--config",
            "config.toml",
            "--config-file",
            "nested/config.yaml"
        ])
        .status
        .success()
    );
    assert!(!check(&["--listen-port", "0"]).status.success());
    for field in [
        "allow_ranges: [10.0.0.0/8]",
        "support_proxy_protocol: true",
        "port: 65536",
        "connect_timeout: 0s",
        "deny_ranges: [invalid]",
    ] {
        std::fs::write(&file, format!("acl_file: acl.yaml\n{field}\n")).unwrap();
        assert!(!check(&args).status.success(), "{field}");
    }
}
