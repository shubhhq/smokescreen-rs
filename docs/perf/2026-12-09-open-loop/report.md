# Time-based open-loop qualification

2 offered-load scenarios; 18 trials; 18 valid measurements. Status: `complete_with_loss`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival more than one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. INFO, TLS, real DNS and independent hosts remain outside this phase.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| http-fresh-1m-c8-500rps / go | 22,500 / 22,500 | 0 | 0 | 0 | 500.0 | 1,989.1 | 1,851.8 |
| http-fresh-1m-c8-500rps / rust | 22,500 / 22,500 | 0 | 0 | 0 | 500.0 | 1,286.6 | 1,142.9 |
| http-fresh-1m-c8-500rps / direct | 22,500 / 22,500 | 0 | 0 | 0 | 500.0 | 906.8 | 802.6 |
| http-fresh-1m-c8-1000rps / go (generator limited) | 44,540 / 45,000 | 127 | 333 | 0 | 996.6 | 4,272.6 | 3,928.5 |
| http-fresh-1m-c8-1000rps / rust (generator limited) | 44,966 / 45,000 | 0 | 34 | 0 | 999.0 | 2,069.1 | 1,819.7 |
| http-fresh-1m-c8-1000rps / direct (generator limited) | 44,994 / 45,000 | 0 | 6 | 0 | 999.8 | 1,007.7 | 883.9 |

Scheduler misses occurred in 9 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Workload and provenance

- `http-fresh-1m-c8-500rps`: 500 planned arrivals/s for 15 seconds after 3 seconds of warmup; concurrency 8; 1,048,576-byte response and 0-byte upload; fresh connections.
- `http-fresh-1m-c8-1000rps`: 1000 planned arrivals/s for 15 seconds after 3 seconds of warmup; concurrency 8; 1,048,576-byte response and 0-byte upload; fresh connections.

Rust source `c0a53da98e5d672866bf1768c8e0811fbd1368f3`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
