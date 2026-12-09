# smokescreen-rs

A private Rust rewrite of the core of Stripe Smokescreen and its goproxy transport. Rust 2024, Tokio and Hyper 1; original Rust implementation, no Go runtime or FFI.

The first parity milestone is implemented: streaming HTTP/1 and opaque CONNECT; service ACLs with enforce/report/open modes; mTLS certificate identity and CRLs; DNS-pinned IP enforcement; request/response hooks; idle/lifetime limits; atomic policy reload; and health/Prometheus endpoints.

**Full feature parity is not complete.** [The scope matrix](docs/PARITY.md) records implemented behavior, compatibility differences and acceptance gates. MITM, direct WebSocket upgrades, upstream proxy chaining and pooling remain pending.

## Run

```sh
cargo run -p smokescreen-rs -- --check --config config.example.toml
cargo run -p smokescreen-rs -- --config config.example.toml
curl --proxy http://127.0.0.1:4750 http://example.com/
curl --proxy http://127.0.0.1:4750 https://example.com/
```

The example binds to loopback and permits `example.com` and subdomains of `example.org` on ports 80/443. Other destinations return 403. HTTPS stays end-to-end inside CONNECT; no proxy CA is installed. The simple example has no client authentication. Use [the role/mTLS example](config.roles.example.toml) to authenticate clients by certificate CN. Client-supplied headers cannot select a role.

The operational config is TOML. `acl_file` optionally loads a supported Smokescreen v1 YAML ACL; see [acl.example.yaml](acl.example.yaml). Unsupported nonempty MITM/upstream-proxy settings are rejected. The service allowlist takes precedence over global deny, matching upstream v1. Report/open modes still enforce ports and IP ranges.

`SIGHUP` atomically reloads ACL policy on Unix. Invalid updates keep the old snapshot; listener, TLS and timeout changes require restart. `SIGTERM`/Ctrl-C stop admission and drain to the configured deadline. Idle and absolute request lifetimes are separate. Timeouts after HTTP headers have been sent close the stream. Over-capacity TCP connections close immediately.

## Test and measure

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --release -p egress-proxy-core --example bench_local --locked -- 2000 16 65536
```

[End-to-end test instructions](docs/TESTING.md) cover real TLS, revocation, the CLI process, signals and chunked streaming. [Performance notes](docs/PERFORMANCE.md) explain the local direct/proxy comparison and its limits. CI runs formatting, Clippy and tests on Linux/macOS.

`egress-proxy-core` is reusable independently of the application: `Policy`, `Resolver`, `Middleware` and certificate-identity traits expose the customization boundaries. ACLs compile at startup; ordinary ASCII matching does not allocate. Bodies stream with backpressure, and connection/tunnel capacity stays bounded.

## References

- [Stripe Smokescreen](https://github.com/stripe/smokescreen), baseline `dfc1430b2d14ecbe2624d1805314ec34deaa320f`.
- [Stripe goproxy](https://github.com/stripe/goproxy), baseline `96784eea89f8aa308c0a95ad82959aa5aceca96c`.
- [Rust proxy library survey](docs/RUST-PROXY-SURVEY.md).

No upstream source or private keys are vendored. No open-source license has been selected for this private project.
