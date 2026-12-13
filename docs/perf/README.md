# Proxy performance

## Go and Rust comparison

[Linux run 48402264916](https://github.com/shubhhq/smokescreen-rs/actions/runs/48402264916) compared Go Smokescreen and Rust on the same two-vCPU host. Each workload ran three times per implementation at 200 arrivals/s for 60 seconds after five seconds of warmup. The repeated runs used fresh connections and eight active slots.

## Latency

Rust recorded 14–36% lower p99 latency. Each bar shows the median of three completed-request p99s. Of 288,000 planned arrivals, 287,996 succeeded and the scheduler missed four. No requests failed.

![Go and Rust p99 latency by workload](latency.png)

## Memory

Rust used less resident memory in all four workloads. Each bar shows the median of three per-trial maximum proxy VmRSS samples. Linux counters are approximate. Sampling includes warmup and can miss short peaks.

![Go and Rust sampled proxy resident memory by workload](memory.png)

These measurements establish neither production capacity nor steady-state memory use. Percentages use unrounded values.

[Run details](2026-12-10-sustained/README.md) · [Latency data](2026-12-10-sustained/comparison.json) · [Memory samples](2026-12-10-sustained/resources.json) · [All benchmarks and limitations](qualification-matrix.md) · [Reproduce](../../tools/perf/README.md)

## Wildcard ACLs

The [indexed matcher](https://github.com/shubhhq/smokescreen-rs/commit/f9ad31d) looks up literal portions of the hostname before comparing wildcard labels. The table compares Rust release builds from `50bb4e8` and `f9ad31d` on the same Linux i5-8250U host with rustc 1.100.1. Values are median validated HTTP requests/s across three runs.

| Policy | Before | Indexed | Ratio |
| --- | ---: | ---: | ---: |
| Single exact name | 22,018 | 21,773 | 0.99× |
| 10,000 mixed rules, exact hit | 20,356 | 22,170 | 1.09× |
| 10,000 subdomain wildcards | 22,149 | 22,995 | 1.04× |
| 10,000 label wildcards | 17,565 | 24,026 | 1.37× |
| 100,000 label wildcards | 2,007 | 21,861 | 10.89× |

[All 30 trials](wildcards.json) completed 2,000 requests each without errors after 200 warmups. The local `perf_io` driver reused eight downstream connections with a 1 KiB response, fresh upstream connections, fixed DNS, and logging off. Origin and driver each used two workers and `perf_proxy` used four.

Exact hits use the [existing matrix generator](../../tools/perf/run.py). Wildcard lists contain `*.serviceN.example.org` or `serviceN.*.example.org` with a single matching `*.test` at 25%, 50%, and 75% of the list. The old scan depended on that position. These short trials exclude startup and do not establish a general speedup or production capacity.
