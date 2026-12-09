# Time-based open-loop qualification

8 offered-load scenarios; 48 trials; 48 valid measurements. Status: `complete`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This phase measures inbound mTLS and paired plaintext controls. INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.

TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.

Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.

Slow-peer cases validate complete 8 MiB bodies while adding an asynchronous pause between 32 KiB reads, either at the downstream driver or at the upstream origin consuming an upload. Paced receivers request a 128 KiB socket receive buffer to encourage earlier flow control; this is not a measured wire-window size. Unpaced controls retain default buffering. Actual wake-up and completion times include runtime/OS scheduling. These low-count samples primarily qualify streaming/resource behavior, not p99 SLOs.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain-reader-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 12,173.5 | 11,982.0 |
| plain-reader-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 10,646.8 | 10,447.2 |
| mtls-reader-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 21,322.4 | 21,125.0 |
| mtls-reader-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 14,817.5 | 14,665.9 |
| plain-reader-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 536,074.1 | 535,944.2 |
| plain-reader-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 537,134.7 | 536,999.5 |
| mtls-reader-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 541,335.6 | 541,198.6 |
| mtls-reader-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 539,747.5 | 539,624.8 |
| plain-upload-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 10,636.7 | 10,501.1 |
| plain-upload-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 13,091.4 | 11,564.2 |
| mtls-upload-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 19,579.3 | 19,426.1 |
| mtls-upload-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 15,483.0 | 15,307.1 |
| plain-upload-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 536,723.7 | 536,577.0 |
| plain-upload-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 535,543.7 | 535,394.3 |
| mtls-upload-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 539,737.8 | 539,600.7 |
| mtls-upload-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 538,301.1 | 538,148.3 |

Scheduler misses occurred in 0 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| plain-reader-0ms-8m-2rps / go | 15.54 | 0.155 |
| plain-reader-0ms-8m-2rps / rust | 11.06 | 0.094 |
| mtls-reader-0ms-8m-2rps / go | 17.91 | 0.400 |
| mtls-reader-0ms-8m-2rps / rust | 12.44 | 0.182 |
| plain-reader-1ms-8m-2rps / go | 15.62 | 0.154 |
| plain-reader-1ms-8m-2rps / rust | 11.11 | 0.097 |
| mtls-reader-1ms-8m-2rps / go | 17.81 | 0.296 |
| mtls-reader-1ms-8m-2rps / rust | 12.93 | 0.167 |
| plain-upload-0ms-8m-2rps / go | 16.32 | 0.170 |
| plain-upload-0ms-8m-2rps / rust | 7.51 | 0.184 |
| mtls-upload-0ms-8m-2rps / go | 18.95 | 0.342 |
| mtls-upload-0ms-8m-2rps / rust | 8.46 | 0.297 |
| plain-upload-1ms-8m-2rps / go | 16.23 | 0.172 |
| plain-upload-1ms-8m-2rps / rust | 7.94 | 0.216 |
| mtls-upload-1ms-8m-2rps / go | 18.89 | 0.297 |
| mtls-upload-1ms-8m-2rps / rust | 8.68 | 0.304 |

## Workload and provenance

- `plain-reader-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections.
- `mtls-reader-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections.
- `plain-reader-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections. Driver pauses 1 ms between 32 KiB response-body reads.
- `mtls-reader-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections. Driver pauses 1 ms between 32 KiB response-body reads.
- `plain-upload-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections.
- `mtls-upload-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections.
- `plain-upload-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections. Origin pauses 1 ms between 32 KiB upload-body reads.
- `mtls-upload-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections. Origin pauses 1 ms between 32 KiB upload-body reads.

Rust source `3b222ca1ee3124ade7bddcdd5dae8276acd0d50b`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
