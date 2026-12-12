# smokescreen-rs

Experimental Rust egress proxy with streaming HTTP/1, opaque CONNECT, service ACLs, mTLS and DNS-pinned dialing.

**Migration from Go requires configuration changes.** Rust uses TOML and accepts a subset of v1 YAML ACLs. See [input compatibility](docs/COMPATIBILITY.md) and [feature gaps](docs/PARITY.md).

## Run locally

```sh
cargo run --locked -p smokescreen-rs -- --check --config config.example.toml
cargo run --locked -p smokescreen-rs -- --config config.example.toml
```

In another terminal, try `curl --proxy http://127.0.0.1:4750 https://example.com/`. The [example](config.example.toml) listens on loopback without authentication. For client certificate roles, see [mTLS configuration](config.roles.example.toml).

## Performance

In [24 shared-host trials](docs/perf/README.md), Rust recorded 14–36% lower p99 latency than Go across four workloads. The scheduler missed four of 288,000 planned arrivals.

[![Go and Rust p99 latency across HTTP and CONNECT workloads](docs/perf/latency.png)](docs/perf/README.md)

[Memory comparison](docs/perf/README.md#memory) · [Tests](docs/TESTING.md) · [Benchmark instructions](tools/perf/README.md)
