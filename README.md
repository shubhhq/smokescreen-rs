# smokescreen-rs

**Beta.** This Rust egress proxy is less battle-tested than [Stripe Smokescreen](https://github.com/stripe/smokescreen). It supports streaming HTTP/1, opaque CONNECT, service ACLs, mutual TLS, and DNS-pinned dialing.

Full Go feature parity and an independent security review are pending. Direct WebSocket upgrades, upstream proxy chaining, and TLS interception are unavailable. Test your policies in staging before deployment.

Use `--config` for TOML or `--config-file` for [Go YAML](config.example.yaml). Check [supported settings and ACLs](docs/COMPATIBILITY.md) and [feature gaps](docs/PARITY.md) before migrating.

## Run locally

```sh
cargo run --locked -p smokescreen-rs -- --check --config config.example.toml
cargo run --locked -p smokescreen-rs -- --config config.example.toml
```

In another terminal, try `curl --proxy http://127.0.0.1:4750 https://example.com/`. The [example](config.example.toml) listens on loopback without authentication. For client certificate roles, see [mTLS configuration](config.roles.example.toml).

## Container

The Linux amd64 image runs as UID 65532. Mount a readable config file at `/etc/smokescreen/config.toml`. The example binds to loopback inside the container. For external traffic, configure an appropriate listener and restrict who can reach it.

```sh
docker run --rm --read-only --cap-drop ALL \
  -v "$PWD/config.example.toml:/etc/smokescreen/config.toml:ro" \
  ghcr.io/shubhhq/smokescreen-rs:0.1.0-beta.1 --check
```

## Performance

[Local HTTP tests](docs/perf/README.md#wildcard-acls) measured **10.89× throughput** with 100,000 wildcard rules compared with the previous Rust implementation. The same test with 10,000 label rules reached 1.37×. Single-rule throughput was essentially unchanged.

In [24 shared-host trials](docs/perf/README.md), Rust recorded 14–36% lower p99 latency than Go across four workloads. The scheduler missed four of 288,000 planned arrivals.

[![Go and Rust p99 latency across HTTP and CONNECT workloads](docs/perf/latency.png)](docs/perf/README.md)

[Memory comparison](docs/perf/README.md#memory) · [Tests](docs/TESTING.md) · [Benchmark instructions](tools/perf/README.md)
