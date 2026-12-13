# Benchmark results

Each trial directory includes compressed results. The original CI logs and temporary test fixtures are unavailable.

## Proxy memory

The [latency trials](../../README.md#benchmarks) also sampled each proxy’s resident memory once per second. Each value is the median of three trial maxima. Lower is better.

| Workload | Go version of Smokescreen | smokescreen-rs | Reduction |
| --- | ---: | ---: | ---: |
| HTTP | 19.34 MiB | 6.39 MiB | 67% |
| HTTP with mTLS | 20.50 MiB | 7.40 MiB | 64% |
| CONNECT | 19.81 MiB | 6.30 MiB | 68% |
| CONNECT with mTLS | 20.21 MiB | 7.34 MiB | 64% |

Linux VmRSS is approximate. Samples include warmup and can miss brief peaks. Percentages use unrounded measurements.

[Trial details](2026-12-10-sustained/README.md) · [Latency data](2026-12-10-sustained/comparison.json) · [Memory samples](2026-12-10-sustained/resources.json)

## Wildcard ACLs

Indexing wildcard rules has the largest effect on long lists of label patterns such as `service42.*.example.org`. The table shows median HTTP requests per second across three trials. Higher is better.

| Policy | Linear scan | Indexed lookup | Throughput ratio |
| --- | ---: | ---: | ---: |
| Single exact name | 22,018 | 21,773 | 0.99× |
| 10,000 mixed rules, exact hit | 20,356 | 22,170 | 1.09× |
| 10,000 subdomain wildcards | 22,149 | 22,995 | 1.04× |
| 10,000 label wildcards | 17,565 | 24,026 | 1.37× |
| 100,000 label wildcards | 2,007 | 21,861 | 10.89× |

[All 30 trials](wildcards.json) completed 2,000 requests each without errors after 200 warmups. The local `perf_io` driver reused eight downstream connections with a 1 KiB response, fresh upstream connections, fixed DNS, and logging off. Origin and driver each used two workers and `perf_proxy` used four.

Exact hits use the [existing matrix generator](../../tools/perf/run.py). Wildcard lists contain `*.serviceN.example.org` or `serviceN.*.example.org` with a single matching `*.test` at 25%, 50%, and 75% of the list. The cost of a linear scan depends on the match position. These short trials exclude startup and do not establish a general speedup or production capacity.

Test environment — Linux, Intel Core i5-8250U, Rust 1.100.1, release builds `50bb4e8` (linear scan) and `f9ad31d` (index).

[All workloads and limitations](qualification-matrix.md) · [Run the harness](../../tools/perf/README.md)
