# Time-based open-loop qualification

2 offered-load scenarios; 18 trials; 18 valid measurements. Status: `complete_with_loss`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. INFO, TLS, real DNS and independent hosts remain outside this phase.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| http-slow-origin-100ms-20rps / go | 600 / 600 | 0 | 0 | 0 | 19.9 | 103,338.0 | 103,178.2 |
| http-slow-origin-100ms-20rps / rust | 600 / 600 | 0 | 0 | 0 | 19.9 | 102,989.7 | 102,565.2 |
| http-slow-origin-100ms-20rps / direct | 600 / 600 | 0 | 0 | 0 | 19.9 | 101,961.7 | 101,820.6 |
| http-slow-origin-100ms-100rps / go | 1,092 / 3,000 | 1,908 | 0 | 0 | 36.3 | 103,190.5 | 103,065.1 |
| http-slow-origin-100ms-100rps / rust | 1,092 / 3,000 | 1,908 | 0 | 0 | 36.3 | 102,844.4 | 102,700.7 |
| http-slow-origin-100ms-100rps / direct | 1,092 / 3,000 | 1,908 | 0 | 0 | 36.3 | 101,839.0 | 101,683.6 |

Scheduler misses occurred in 0 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Workload and provenance

- `http-slow-origin-100ms-20rps`: 20 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 0-byte upload; fresh connections. Origin waits 100 ms after reading each request before writing response headers.
- `http-slow-origin-100ms-100rps`: 100 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 0-byte upload; fresh connections. Origin waits 100 ms after reading each request before writing response headers.

Rust source `4d1ead2fede096d3e3ab8da2b9d98c050151a5db`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
