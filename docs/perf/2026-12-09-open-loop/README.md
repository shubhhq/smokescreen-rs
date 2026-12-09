# Fixed-rate Go/Rust evaluation

The [Linux run](https://github.com/shubhhq/smokescreen-rs/actions/runs/48338229965) completed 18/18 measurements with zero request errors and exact arrival accounting. This is a co-located 2-vCPU experiment, with three repetitions per path, fresh HTTP connections, 1 MiB responses, eight active slots and 15-second measurement windows after three-second warmup. Go upstream pooling is disabled for the matched comparison.

| Offered rate | Go completed / planned | Rust completed / planned | Direct completed / planned | Go completed p99 | Rust completed p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 500/s | 22,500 / 22,500 | 22,500 / 22,500 | 22,500 / 22,500 | 1.99 ms | 1.29 ms |
| 1,000/s | 44,540 / 45,000 | 44,966 / 45,000 | 44,994 / 45,000 | 4.27 ms | 2.07 ms |

At 500/s all paths completed every planned arrival with zero drops or scheduler misses in every repetition. At 1,000/s Go had 127 concurrency drops and 333 scheduler misses, Rust had zero drops and 34 misses, and direct origin had zero drops and six misses. Every 1,000/s trial missed arrivals. That rate is generator limited and cannot establish proxy capacity. Differences may include co-located CPU/dispatch contention; the drops are not demonstrated proxy defects. Completed-only p99 values are medians of per-trial percentiles and exclude lost arrivals.

Across all paths: 202,500 planned arrivals = 202,000 successes + 127 overload drops + 373 scheduler misses; zero errors and zero unissued operations. Every trial also passed separate warmup accounting and full-window duration checks.

| Offered rate | Go peak RSS MiB | Rust peak RSS MiB | Go lifetime CPU seconds | Rust lifetime CPU seconds |
| --- | ---: | ---: | ---: | ---: |
| 500/s | 20.05 | 10.23 | 7.12 | 4.62 |
| 1,000/s | 20.07 | 11.94 | 13.65 | 8.99 |

RSS is maximum executed-process VmHWM before shutdown across repetitions; CPU is median process-lifetime user+system time including warmup/startup/teardown. These are not steady-state memory or measurement-window CPU. All processes share the runner.

Conntrack peaked at 129,556 entries below its unchanged 262,144 limit. The guard was enabled; its total headroom-check elapsed time was 0.001721 seconds, with no waiting for flow expiry. This experiment does not reproduce the earlier conntrack exhaustion.

## Evidence

- [Generated report](report.md): exact per-path loss, completion rates and intended-arrival/service percentiles.
- [Compressed raw results](results.json.gz): source pins, binary hashes, environment, every trial, process resources and before/after telemetry. Decompression was checked byte-for-byte against the downloaded artifact.
- [Extracted diagnostics](diagnostics.json) and [validity summary](diagnostics.md). Full per-second samples and process logs are retained in the linked CI artifact and locally under `artifacts/perf/linux-open-loop/`.
- Rust source `c0a53da98e5d672866bf1768c8e0811fbd1368f3`, clean checkout. Uncompressed results SHA-256: `36997c7ca7e26cc8113574019cb9ab757108efa928aa597c235c9c4dc568d8cc`.

The original [12-scenario count-based screen](../2026-12-09-linux-1000/report.md) remains separate evidence. Independent origin/load hosts, representative DNS/TLS/mTLS/CRLs, larger ACLs, slow peers and stable sustained regression budgets remain open. No production capacity or full-parity claim.

Reproduce: `gh workflow run perf.yml --ref main -f profile=open-loop -f guard_conntrack=true`.
