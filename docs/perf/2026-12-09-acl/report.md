# Time-based open-loop qualification

6 offered-load scenarios; 36 trials; 36 valid measurements. Status: `complete_with_loss`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. INFO, TLS, real DNS and independent hosts remain outside this phase.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| acl-1-domains-http-500rps / go | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 769.0 | 658.4 |
| acl-1-domains-http-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 282.2 | 205.1 |
| acl-1-domains-deny-500rps / go | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 269.9 | 184.4 |
| acl-1-domains-deny-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 208.4 | 123.8 |
| acl-1000-domains-http-500rps / go | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 1,226.9 | 1,147.8 |
| acl-1000-domains-http-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 268.8 | 188.5 |
| acl-1000-domains-deny-500rps / go (generator limited) | 14,999 / 15,000 | 0 | 1 | 0 | 500.0 | 1,189.2 | 1,107.4 |
| acl-1000-domains-deny-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 196.7 | 108.8 |
| acl-10000-domains-http-500rps / go (generator limited) | 12,093 / 15,000 | 2,774 | 133 | 0 | 407.0 | 32,599.9 | 32,080.8 |
| acl-10000-domains-http-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 265.3 | 178.1 |
| acl-10000-domains-deny-500rps / go (generator limited) | 6,719 / 15,000 | 8,138 | 143 | 0 | 223.2 | 70,101.8 | 70,021.6 |
| acl-10000-domains-deny-500rps / rust | 15,000 / 15,000 | 0 | 0 | 0 | 500.0 | 192.6 | 109.0 |

Scheduler misses occurred in 7 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Workload and provenance

- `acl-1-domains-http-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. One default rule with 1 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.
- `acl-1-domains-deny-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 0-byte upload; fresh connections. One default rule with 1 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.
- `acl-1000-domains-http-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. One default rule with 1,000 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.
- `acl-1000-domains-deny-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 0-byte upload; fresh connections. One default rule with 1,000 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.
- `acl-10000-domains-http-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. One default rule with 10,000 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.
- `acl-10000-domains-deny-500rps`: 500 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 0-byte upload; fresh connections. One default rule with 10,000 domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list.

Rust source `5d5fdfcec8247429a86548a7576367eca348c739`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
