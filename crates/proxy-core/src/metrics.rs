use std::{
    fmt::Write,
    sync::atomic::{AtomicU64, Ordering},
};

/// Fixed-cardinality counters: no request-path labels, locks, or map allocations.
#[derive(Default)]
pub struct Metrics {
    pub(crate) requests: AtomicU64,
    pub(crate) allowed: AtomicU64,
    pub(crate) denied: AtomicU64,
    pub(crate) reported: AtomicU64,
    pub(crate) errors: AtomicU64,
    pub(crate) connections: AtomicU64,
    pub(crate) tunnels: AtomicU64,
    pub(crate) rejected_connections: AtomicU64,
    pub(crate) bytes_sent: AtomicU64,
    pub(crate) bytes_received: AtomicU64,
}
#[derive(Debug, Clone, Copy)]
pub struct Snapshot {
    pub requests: u64,
    pub allowed: u64,
    pub denied: u64,
    pub reported: u64,
    pub errors: u64,
    pub connections: u64,
    pub tunnels: u64,
    pub rejected_connections: u64,
    pub bytes_sent: u64,
    pub bytes_received: u64,
}
impl Metrics {
    pub fn snapshot(&self) -> Snapshot {
        let read = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        Snapshot {
            requests: read(&self.requests),
            allowed: read(&self.allowed),
            denied: read(&self.denied),
            reported: read(&self.reported),
            errors: read(&self.errors),
            connections: read(&self.connections),
            tunnels: read(&self.tunnels),
            rejected_connections: read(&self.rejected_connections),
            bytes_sent: read(&self.bytes_sent),
            bytes_received: read(&self.bytes_received),
        }
    }
    pub fn render(&self) -> String {
        let s = self.snapshot();
        let mut text = String::with_capacity(1600);
        for (name, kind, value) in [
            ("requests_total", "counter", s.requests),
            ("allowed_total", "counter", s.allowed),
            ("denied_total", "counter", s.denied),
            ("reported_total", "counter", s.reported),
            ("errors_total", "counter", s.errors),
            ("active_connections", "gauge", s.connections),
            ("active_tunnels", "gauge", s.tunnels),
            (
                "rejected_connections_total",
                "counter",
                s.rejected_connections,
            ),
            ("upstream_bytes_sent_total", "counter", s.bytes_sent),
            ("upstream_bytes_received_total", "counter", s.bytes_received),
        ] {
            writeln!(
                text,
                "# TYPE smokescreen_{name} {kind}\nsmokescreen_{name} {value}"
            )
            .expect("writing to String");
        }
        text
    }
}
