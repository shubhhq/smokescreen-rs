# smokescreen-rs

[![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/shubhhq/smokescreen-rs)

> [!NOTE]
> I started this project to play around with GPT-6.3 Astra and see how far I could get building an egress proxy in Rust. I’m not trying to replace the [Go version of Smokescreen](https://github.com/stripe/smokescreen). I love it and would happily use it in my own projects.

A Rust egress proxy that controls which destinations your services can reach over HTTP and HTTPS.

> [!WARNING]
> **Beta.** smokescreen-rs is less battle-tested than the Go version of Smokescreen. Some Go features are missing. Test your policies in staging before deploying.

For example, a webhook worker can reach approved partner domains while other destinations stay blocked. The proxy checks the hostname and port, validates DNS results, then connects to a validated IP. HTTPS traffic stays encrypted inside a CONNECT tunnel.

## When to choose Rust over Go

I’d try smokescreen-rs if one of these fits your deployment.

- **You run a proxy alongside every service instance.** Across four single-host workloads, Rust used [64–68% less peak resident memory](docs/perf/README.md#proxy-memory) than Go, about 13 MiB less per proxy. That can add up across a large fleet of sidecars.
- **You have a tight latency budget.** In the [HTTP test with mTLS](#benchmarks), p99 latency was 1.85 ms with Rust and 2.63 ms with Go. If a fraction of a millisecond matters, replay your own traffic in staging to see whether the difference holds.
- **You want to embed the proxy in a Rust service.** The proxy core lets you [plug in your own policy, DNS resolver, and middleware](crates/proxy-core/tests/extensibility.rs) directly in Rust.

## When to stick with the Go version

If the Go version of Smokescreen already meets your needs, I’d keep using it.

- **Production experience.** This Rust beta has seen less real-world use. There’s less evidence about how it handles prolonged traffic spikes, DNS outages, or weeks of continuous operation.
- **Benchmark limits.** The [Go and Rust comparisons](#benchmarks) ran in isolated 60-second trials on one machine. The p99 latency differences were under a millisecond and may be hard to notice over a real network.
- **Smaller fleets.** If you run a few lightly loaded proxies, lower memory use may save you nothing on hosting. Unless you can downsize an instance or run fewer of them, switching may cost more than it saves.
- **Feature gaps.** If you rely on upstream proxy chaining, TLS interception, or direct WebSocket upgrades, the Rust version [doesn’t support them yet](docs/PARITY.md).

## Try it locally

From the repository root with stable Rust installed, start the proxy on `127.0.0.1:4750`.

```sh
cargo run --locked -p smokescreen-rs -- --config config.example.toml
```

In another terminal, try an allowed request and a blocked one.

```sh
curl --noproxy '' --proxy http://127.0.0.1:4750 https://example.com/
curl --noproxy '' --proxy http://127.0.0.1:4750 -i http://blocked.invalid/
```

The first request needs internet access. The second returns **403** before DNS resolution. The [example policy](config.example.toml) allows `example.com` and subdomains of `example.org` on ports 80 and 443.

## Configure a service

| Goal | Where to start |
| --- | --- |
| Set different rules for each service | [mTLS and service roles](config.roles.example.toml) |
| Bring an existing Go policy | [Supported YAML and CLI options](docs/COMPATIBILITY.md) |
| Reload policy or check metrics | [Operations and tests](docs/TESTING.md) |
| Check support for a protocol | [Feature matrix](docs/PARITY.md) |

## Run with Docker

Download the [Docker archive and checksums](https://github.com/shubhhq/smokescreen-rs/releases/tag/v0.1.0-beta.2) into the repository root. Verify and load the image, then validate the example without opening a listener. The Linux amd64 image runs as UID 65532 and needs read access to the mounted configuration.

```sh
sha256sum --ignore-missing -c SHA256SUMS
docker load -i smokescreen-rs-docker-amd64.tar.gz
docker run --rm --read-only --cap-drop ALL \
  -v "$PWD/config.example.toml:/etc/smokescreen/config.toml:ro" \
  ghcr.io/shubhhq/smokescreen-rs:0.1.0-beta.2 --check
```

To serve traffic, omit `--check` and configure a listener reachable from your clients. The example listens only on loopback inside the container.

## Benchmarks

**How long did requests take?** The table shows p99 latency for completed requests. Lower is better.

| Workload | Go version of Smokescreen | smokescreen-rs | Reduction |
| --- | ---: | ---: | ---: |
| HTTP · 1 KiB | 1.29 ms | 0.82 ms | 36% |
| HTTP with mTLS · 1 KiB | 2.63 ms | 1.85 ms | 30% |
| CONNECT · 64 KiB | 1.64 ms | 1.41 ms | 14% |
| CONNECT with mTLS · 64 KiB | 3.12 ms | 2.28 ms | 27% |

Each workload ran three times for 60 seconds at 200 arrivals/s on a shared two-vCPU Linux host. The driver missed four of 288,000 planned arrivals. These results describe this setup only.

[Memory use and large policy tests](docs/perf/README.md) · [Reproduce the benchmarks](tools/perf/README.md)
