# Time-based open-loop qualification

8 offered-load scenarios; 48 trials; 48 valid measurements. Status: `complete_with_loss`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This phase measures inbound mTLS and paired plaintext controls. INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.

TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.

Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain-http-fresh-c8-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,165.3 | 1,000.7 |
| plain-http-fresh-c8-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 980.9 | 704.0 |
| mtls-http-fresh-c8-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,950.7 | 1,857.0 |
| mtls-http-fresh-c8-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,534.1 | 1,348.6 |
| plain-http-fresh-c8-1000rps / go (generator limited) | 29,998 / 30,000 | 0 | 2 | 0 | 999.9 | 1,332.2 | 1,006.9 |
| plain-http-fresh-c8-1000rps / rust (generator limited) | 29,999 / 30,000 | 0 | 1 | 0 | 1,000.0 | 699.4 | 490.5 |
| mtls-http-fresh-c8-1000rps / go (generator limited) | 29,876 / 30,000 | 43 | 81 | 0 | 995.6 | 4,011.7 | 3,583.0 |
| mtls-http-fresh-c8-1000rps / rust (generator limited) | 29,998 / 30,000 | 0 | 2 | 0 | 999.9 | 1,509.7 | 1,313.9 |
| plain-echo-fresh-c8-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,499.7 | 1,260.6 |
| plain-echo-fresh-c8-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,350.4 | 988.8 |
| mtls-echo-fresh-c8-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,234.8 | 2,134.9 |
| mtls-echo-fresh-c8-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,926.9 | 1,693.4 |
| plain-echo-fresh-c8-1000rps / go (generator limited) | 29,992 / 30,000 | 0 | 8 | 0 | 999.7 | 1,143.3 | 964.3 |
| plain-echo-fresh-c8-1000rps / rust (generator limited) | 29,997 / 30,000 | 0 | 3 | 0 | 1,000.0 | 924.9 | 755.3 |
| mtls-echo-fresh-c8-1000rps / go (generator limited) | 29,757 / 30,000 | 58 | 185 | 0 | 992.5 | 5,926.0 | 5,761.5 |
| mtls-echo-fresh-c8-1000rps / rust (generator limited) | 29,992 / 30,000 | 0 | 8 | 0 | 999.9 | 2,219.9 | 1,957.4 |

Scheduler misses occurred in 18 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| plain-http-fresh-c8-200rps / go | 18.96 | 1.215 |
| plain-http-fresh-c8-200rps / rust | 6.33 | 0.544 |
| mtls-http-fresh-c8-200rps / go | 20.57 | 2.128 |
| mtls-http-fresh-c8-200rps / rust | 7.43 | 1.067 |
| plain-http-fresh-c8-1000rps / go | 19.22 | 4.898 |
| plain-http-fresh-c8-1000rps / rust | 6.56 | 2.126 |
| mtls-http-fresh-c8-1000rps / go | 21.28 | 9.594 |
| mtls-http-fresh-c8-1000rps / rust | 7.78 | 5.010 |
| plain-echo-fresh-c8-200rps / go | 19.33 | 1.394 |
| plain-echo-fresh-c8-200rps / rust | 6.34 | 0.926 |
| mtls-echo-fresh-c8-200rps / go | 20.15 | 2.762 |
| mtls-echo-fresh-c8-200rps / rust | 7.50 | 1.472 |
| plain-echo-fresh-c8-1000rps / go | 19.83 | 5.389 |
| plain-echo-fresh-c8-1000rps / rust | 6.58 | 3.787 |
| mtls-echo-fresh-c8-1000rps / go | 20.67 | 12.253 |
| mtls-echo-fresh-c8-1000rps / rust | 7.79 | 6.846 |

## Workload and provenance

- `plain-http-fresh-c8-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `mtls-http-fresh-c8-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `plain-http-fresh-c8-1000rps`: 1000 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `mtls-http-fresh-c8-1000rps`: 1000 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `plain-echo-fresh-c8-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.
- `mtls-echo-fresh-c8-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.
- `plain-echo-fresh-c8-1000rps`: 1000 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.
- `mtls-echo-fresh-c8-1000rps`: 1000 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.

Rust source `66ed4a8491e25aff4b442415e2556c8395774d36`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
