# smokescreen-rs

A private, experimental Rust rewrite of the core of Stripe Smokescreen and its goproxy transport. Rust 2024, Tokio and Hyper 1; no Go runtime or FFI.

The workspace separates a reusable `egress-proxy-core` library from the `smokescreen-rs` policy library and CLI. It is an initial runnable slice, not a feature-complete or production-ready replacement for either upstream.

## Run

```sh
cargo run -p smokescreen-rs -- --config config.example.toml
curl --proxy http://127.0.0.1:4750 http://example.com/
curl --proxy http://127.0.0.1:4750 https://example.com/
```

The example binds to loopback and allows `example.com` and subdomains of `example.org` on ports 80 and 443. `*.example.org` excludes the apex. Other destinations return 403. HTTPS uses an opaque CONNECT tunnel: the client handles end-to-end TLS, so no proxy CA installation is needed.

## Implemented

- HTTP/1 forward proxy with streaming request/response bodies and backpressure.
- CONNECT tunneling, established only after upstream dialing succeeds.
- A generic `Policy` trait controlling host/port and resolved addresses.
- Default-deny domain/port allowlists, explicit CIDR denies, and conservative IPv4/IPv6 special-use filtering.
- Validation of every returned DNS address; mixed permitted/denied answers reject the request. Dialing uses validated socket addresses without resolving the hostname a second time.
- Hop-by-hop header removal, including Connection-nominated headers; proxy credentials never reach the origin. The HTTP Host header is derived from the validated URI authority.
- Connection limits that continue to count upgraded tunnels, dial/header timeouts, request/tunnel lifetime limits, structured decision logs, and Ctrl-C cancellation of active tasks.
- Strict TOML configuration and a Linux/macOS CI template for formatting, Clippy and tests.

`request_timeout_seconds` is an absolute lifetime, not an idle timeout. HTTP response streaming is bounded by the upstream connection driver's lifetime; when a response has already started, timeout closes the stream rather than replacing it with 504. Over-capacity TCP connections are closed. IP literal targets are denied by the application policy. IDNs must be configured and requested in ASCII punycode. IP classification deliberately denies public exceptions within special-purpose ranges.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Tests use local sockets and an explicitly permissive **test-only** loopback policy. They cover HTTP forwarding, header sanitation, CONNECT byte relay, tunnel capacity accounting, shutdown, malformed targets, host/port/IP denials and configuration validation without external network services.

The CI definition is saved at [docs/ci-workflow.yml](docs/ci-workflow.yml). Activate it by moving it to `.github/workflows/ci.yml` with a GitHub credential that has `workflow` scope. The current credential can push code but cannot create workflow files.

## Scope and remaining parity

This version has no client authentication or per-role ACLs; keep it on loopback or behind a separately authenticated boundary. It does not implement TLS interception, goproxy request/response middleware, WebSocket upgrades outside opaque CONNECT, mTLS/CRLs, Smokescreen YAML/CLI compatibility, upstream proxy chaining, Prometheus, hot reload, connection pooling, idle timeouts or draining shutdown. See [the roadmap](docs/ROADMAP.md).

[The Rust replacement survey](docs/RUST-PROXY-SURVEY.md) explains why Hudsucker is the closest goproxy analogue and why its current CONNECT dialing needs adaptation for Smokescreen's security model. This transport is intentionally small; the survey remains the basis for reconsidering reuse rather than committing to a full goproxy rewrite.

## References

- [Stripe Smokescreen](https://github.com/stripe/smokescreen), reviewed at `dfc1430b2d14ecbe2624d1805314ec34deaa320f`.
- [Stripe goproxy fork](https://github.com/stripe/goproxy), reviewed at `96784eea89f8aa308c0a95ad82959aa5aceca96c`.
- [Original goproxy](https://github.com/elazarl/goproxy).

Implementation is original Rust code. No upstream source or CA/private-key material is vendored. No open-source license is selected for this private project.
