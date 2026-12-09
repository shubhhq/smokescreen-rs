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
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let proxy = available_address();
        let admin = loop {
            let candidate = available_address();
            if candidate != proxy {
                break candidate;
            }
        };
        std::fs::write(&path, config(proxy, admin, "enforce")).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_smokescreen-rs"))
            .args(["--config", path.to_str().unwrap()])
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
