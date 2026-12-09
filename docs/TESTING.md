# Repeatable validation

Run from the repository root with the stable Rust toolchain:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Run just the application end-to-end suite:

```sh
cargo test -p smokescreen-rs --locked --test mtls --test process --test streaming
```

These tests are offline/local-socket tests. TLS tests generate ephemeral certificates and CRLs in a temporary directory; no CA keys are committed. They use the production TLS/ACL implementation with a test-only policy wrapper allowing the test origin on loopback. The shipped application continues to deny private IPs.

- `mtls`: HTTP and CONNECT successes, per-certificate roles, spoofed role headers, missing/untrusted certificates, unknown roles and revoked certificates.
- `process`: starts the actual CLI; checks config validation, relative YAML paths, admin isolation, counters, SIGHUP reload, preservation after invalid reload and clean SIGTERM. Signal cases run on Unix.
- `streaming`: sends a 1 MiB chunked upload and verifies a 4 MiB chunked response; the origin waits for the first chunk to reach the client before sending the tail.
- Core socket tests cover header sanitation, malformed targets, mixed DNS answers, pinning/fallback, middleware order/rewrite authorization, idle timeout, tunnel capacity and graceful response completion.

## Manual smoke test

```sh
cargo run -p smokescreen-rs -- --check --config config.example.toml
cargo run -p smokescreen-rs -- --config config.example.toml
```

In another terminal:

```sh
curl --fail --proxy http://127.0.0.1:4750 http://example.com/
curl --fail --proxy http://127.0.0.1:4750 https://example.com/
curl -i --proxy http://127.0.0.1:4750 http://not-allowed.invalid/
```

The last request returns 403 without DNS resolution. The first two require internet access. To inspect local counters, enable `admin_listen = "127.0.0.1:9090"` in the configuration, restart, then request `/healthz` and `/metrics` on that port.

For authenticated operation, use `config.roles.example.toml` with your server key/certificate and client CA; the client certificate CN must match the service name. `--check` validates those files before opening listeners. All relative certificate/ACL paths resolve against the config file's directory.

On Unix, send `kill -HUP <pid>` after editing ACL policy. Logs report `policy reloaded` or `reload rejected`; listen addresses, TLS material and timeouts require a restart. Send `kill -TERM <pid>` to drain up to `shutdown_grace_seconds` before remaining connections close.
