# Time-based open-loop qualification

4 offered-load scenarios; 24 trials; 24 valid measurements. Status: `complete_with_loss`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This phase measures inbound mTLS and paired plaintext controls. INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.

TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.

Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain-http-fresh-c8-200rps-60s / go | 36,000 / 36,000 | 0 | 0 | 0 | 200.0 | 1,290.8 | 1,144.8 |
| plain-http-fresh-c8-200rps-60s / rust | 36,000 / 36,000 | 0 | 0 | 0 | 200.0 | 824.0 | 672.4 |
| mtls-http-fresh-c8-200rps-60s / go (generator limited) | 35,998 / 36,000 | 0 | 2 | 0 | 200.0 | 2,629.1 | 2,381.7 |
| mtls-http-fresh-c8-200rps-60s / rust (generator limited) | 35,999 / 36,000 | 0 | 1 | 0 | 200.0 | 1,850.0 | 1,667.6 |
| plain-echo-fresh-c8-200rps-60s / go | 36,000 / 36,000 | 0 | 0 | 0 | 200.0 | 1,637.6 | 1,499.6 |
| plain-echo-fresh-c8-200rps-60s / rust (generator limited) | 35,999 / 36,000 | 0 | 1 | 0 | 200.0 | 1,405.7 | 1,146.5 |
| mtls-echo-fresh-c8-200rps-60s / go | 36,000 / 36,000 | 0 | 0 | 0 | 200.0 | 3,120.1 | 2,896.5 |
| mtls-echo-fresh-c8-200rps-60s / rust | 36,000 / 36,000 | 0 | 0 | 0 | 200.0 | 2,279.8 | 2,103.4 |

Scheduler misses occurred in 3 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| plain-http-fresh-c8-200rps-60s / go | 19.45 | 10.002 |
| plain-http-fresh-c8-200rps-60s / rust | 6.55 | 4.493 |
| mtls-http-fresh-c8-200rps-60s / go | 20.71 | 19.122 |
| mtls-http-fresh-c8-200rps-60s / rust | 7.40 | 9.400 |
| plain-echo-fresh-c8-200rps-60s / go | 20.04 | 11.778 |
| plain-echo-fresh-c8-200rps-60s / rust | 6.30 | 7.574 |
| mtls-echo-fresh-c8-200rps-60s / go | 20.51 | 23.757 |
| mtls-echo-fresh-c8-200rps-60s / rust | 7.39 | 12.487 |

## Workload and provenance

- `plain-http-fresh-c8-200rps-60s`: 200 planned arrivals/s for 60 seconds after 5 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `mtls-http-fresh-c8-200rps-60s`: 200 planned arrivals/s for 60 seconds after 5 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections.
- `plain-echo-fresh-c8-200rps-60s`: 200 planned arrivals/s for 60 seconds after 5 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.
- `mtls-echo-fresh-c8-200rps-60s`: 200 planned arrivals/s for 60 seconds after 5 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections.

Rust source `6f8572f603194f7a6e302e97fa202ad5fee0fa70`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
