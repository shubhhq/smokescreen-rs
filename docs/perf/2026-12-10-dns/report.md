# Time-based open-loop qualification

4 offered-load scenarios; 24 trials; 24 valid measurements. Status: `complete`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This profile exercises native DNS paths. INFO logging, TLS and independent hosts remain outside this phase.

Fixed and native resolver cases share the same loopback destination hostname and compiled ACL. Native cases use Go net.DefaultResolver and Rust SystemResolver/Tokio lookup_host; normal host/recursive caches remain enabled. This is not an uncached DNS microbenchmark, and no one-query-per-request claim is made. Before each native trial, both compiled resolver probes must return only 127.0.0.1. Probe wall time includes process startup and runs outside request timing. The public DNS fixture is an external dependency; no system DNS or hosts-file settings are changed, and normal resolved-IP validation/dial pinning remain in place.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| http-fixed-dns-20rps / go | 600 / 600 | 0 | 0 | 0 | 20.0 | 1,675.6 | 1,516.1 |
| http-fixed-dns-20rps / rust | 600 / 600 | 0 | 0 | 0 | 20.0 | 1,018.3 | 840.6 |
| http-system-dns-20rps / go | 600 / 600 | 0 | 0 | 0 | 20.0 | 10,842.7 | 10,666.2 |
| http-system-dns-20rps / rust | 600 / 600 | 0 | 0 | 0 | 20.0 | 6,144.7 | 5,954.6 |
| echo-fixed-dns-20rps / go | 600 / 600 | 0 | 0 | 0 | 20.0 | 1,921.1 | 1,697.9 |
| echo-fixed-dns-20rps / rust | 600 / 600 | 0 | 0 | 0 | 20.0 | 1,238.4 | 1,052.3 |
| echo-system-dns-20rps / go | 600 / 600 | 0 | 0 | 0 | 20.0 | 5,309.0 | 5,146.4 |
| echo-system-dns-20rps / rust | 600 / 600 | 0 | 0 | 0 | 20.0 | 8,520.6 | 8,359.9 |

Scheduler misses occurred in 0 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| http-fixed-dns-20rps / go | 18.92 | 0.280 |
| http-fixed-dns-20rps / rust | 6.33 | 0.125 |
| http-system-dns-20rps / go | 19.16 | 0.397 |
| http-system-dns-20rps / rust | 6.63 | 0.201 |
| echo-fixed-dns-20rps / go | 19.25 | 0.287 |
| echo-fixed-dns-20rps / rust | 6.41 | 0.179 |
| echo-system-dns-20rps / go | 19.54 | 0.408 |
| echo-system-dns-20rps / rust | 6.42 | 0.249 |

## Workload and provenance

- `http-fixed-dns-20rps`: 20 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Destination 127.0.0.1.sslip.io; DNS mode fixed.
- `http-system-dns-20rps`: 20 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Destination 127.0.0.1.sslip.io; DNS mode system.
- `echo-fixed-dns-20rps`: 20 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Destination 127.0.0.1.sslip.io; DNS mode fixed.
- `echo-system-dns-20rps`: 20 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Destination 127.0.0.1.sslip.io; DNS mode system.

Rust source `f6b2dea838e169759af68f894c928124226e9da8`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
