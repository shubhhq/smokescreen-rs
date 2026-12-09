# Time-based open-loop qualification

8 offered-load scenarios; 48 trials; 46 valid measurements. Status: `complete_with_errors`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This phase measures inbound mTLS and paired plaintext controls. INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.

TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.

Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.

Slow-peer cases validate complete 8 MiB bodies while adding an asynchronous pause between 32 KiB reads, either at the downstream driver or at the upstream origin consuming an upload. Paced receivers request a 128 KiB socket receive buffer to encourage earlier flow control; this is not a measured wire-window size. Unpaced controls retain default buffering. Actual wake-up and completion times include runtime/OS scheduling. These low-count samples primarily qualify streaming/resource behavior, not p99 SLOs.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| plain-reader-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 8,209.0 | 8,015.4 |
| plain-reader-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 7,217.0 | 7,053.8 |
| mtls-reader-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 14,957.9 | 14,794.4 |
| mtls-reader-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 11,146.8 | 11,008.6 |
| plain-reader-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 534,221.8 | 534,085.2 |
| plain-reader-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 534,160.7 | 534,020.9 |
| mtls-reader-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 536,784.9 | 536,670.6 |
| mtls-reader-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 536,065.3 | 535,951.6 |
| plain-upload-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 8,295.8 | 8,123.5 |
| plain-upload-0ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 8,477.6 | 8,301.7 |
| mtls-upload-0ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 12,564.8 | 12,398.2 |
| mtls-upload-0ms-8m-2rps / rust (invalid trial present) | 59 / 60 | 0 | 0 | 1 | 2.0 | 11,665.7 | 11,497.6 |
| plain-upload-1ms-8m-2rps / go | 60 / 60 | 0 | 0 | 0 | 2.0 | 534,096.9 | 533,964.8 |
| plain-upload-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 533,868.8 | 533,735.5 |
| mtls-upload-1ms-8m-2rps / go (invalid trial present) | 40 / 60 | 0 | 0 | 0 | 2.0 | 536,746.0 | 536,615.4 |
| mtls-upload-1ms-8m-2rps / rust | 60 / 60 | 0 | 0 | 0 | 2.0 | 535,784.8 | 535,654.9 |

Scheduler misses occurred in 0 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| plain-reader-0ms-8m-2rps / go | 15.65 | 0.117 |
| plain-reader-0ms-8m-2rps / rust | 11.20 | 0.074 |
| mtls-reader-0ms-8m-2rps / go | 18.00 | 0.270 |
| mtls-reader-0ms-8m-2rps / rust | 12.43 | 0.143 |
| plain-reader-1ms-8m-2rps / go | 15.91 | 0.123 |
| plain-reader-1ms-8m-2rps / rust | 11.38 | 0.083 |
| mtls-reader-1ms-8m-2rps / go | 17.88 | 0.222 |
| mtls-reader-1ms-8m-2rps / rust | 12.82 | 0.136 |
| plain-upload-0ms-8m-2rps / go | 16.54 | 0.124 |
| plain-upload-0ms-8m-2rps / rust | 7.30 | 0.131 |
| mtls-upload-0ms-8m-2rps / go | 18.84 | 0.244 |
| mtls-upload-0ms-8m-2rps / rust | 8.25 | 0.220 |
| plain-upload-1ms-8m-2rps / go | 16.58 | 0.128 |
| plain-upload-1ms-8m-2rps / rust | 8.07 | 0.156 |
| mtls-upload-1ms-8m-2rps / go | 18.80 | 0.221 |
| mtls-upload-1ms-8m-2rps / rust | 8.73 | 0.235 |

## Workload and provenance

- `plain-reader-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections.
- `mtls-reader-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections.
- `plain-reader-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections. Driver pauses 1 ms between 32 KiB response-body reads.
- `mtls-reader-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 8,388,608-byte response and 0-byte upload; fresh connections. Driver pauses 1 ms between 32 KiB response-body reads.
- `plain-upload-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections.
- `mtls-upload-0ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections.
- `plain-upload-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections. Origin pauses 1 ms between 32 KiB upload-body reads.
- `mtls-upload-1ms-8m-2rps`: 2 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 4; 1,024-byte response and 8,388,608-byte upload; fresh connections. Origin pauses 1 ms between 32 KiB upload-body reads.

Rust source `bb6c145bbfb16921eee0ad0b5fc27957277c5c7e`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
