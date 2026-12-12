# Go and Rust performance

[Linux run 48402264916](https://github.com/shubhhq/smokescreen-rs/actions/runs/48402264916) compared Go Smokescreen and Rust on the same two-vCPU host. Each workload ran three times per implementation at 200 arrivals/s for 60 seconds after five seconds of warmup. The repeated runs used fresh connections and eight active slots.

## Latency

Rust recorded 14–36% lower p99 latency. Each bar shows the median of three completed-request p99s. Of 288,000 planned arrivals, 287,996 succeeded and the scheduler missed four. No requests failed.

![Go and Rust p99 latency by workload](latency.png)

## Memory

Rust used less resident memory in all four workloads. Each bar shows the median of three per-trial maximum proxy VmRSS samples. Linux counters are approximate. Sampling includes warmup and can miss short peaks.

![Go and Rust sampled proxy resident memory by workload](memory.png)

These measurements establish neither production capacity nor steady-state memory use. Percentages use unrounded values.

[Run details](2026-12-10-sustained/README.md) · [Latency data](2026-12-10-sustained/comparison.json) · [Memory samples](2026-12-10-sustained/resources.json) · [All benchmarks and limitations](qualification-matrix.md) · [Reproduce](../../tools/perf/README.md)
