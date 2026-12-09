# Time-based open-loop qualification

8 offered-load scenarios; 48 trials; 48 valid measurements. Status: `complete`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.

One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.

End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. This phase compares native client-CRL checks with CRL-disabled mTLS controls. This profile measures native client-CRL checks. INFO logging, upstream TLS, real DNS and independent hosts remain outside this phase.

TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.

Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.

The same signed CRLs contain 1, 1,000 or 10,000 revoked serials and load once at proxy startup. Timed payments is absent from every CRL. A separate trusted certificate with the same allowed CN payments is listed in each CRL; every trial must accept it in the disabled control and reject it before HTTP when enabled. This distinguishes revocation from an ACL identity denial. Freshness is valid for this run; CRL refresh, expiration and multi-issuer chains are not measured.

| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mtls-http-crl-0-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,392.2 | 2,303.3 |
| mtls-http-crl-0-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,829.1 | 1,609.4 |
| mtls-http-crl-1-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,465.3 | 2,342.1 |
| mtls-http-crl-1-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,840.2 | 1,635.9 |
| mtls-http-crl-1000-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,413.9 | 2,328.7 |
| mtls-http-crl-1000-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,614.1 | 1,417.0 |
| mtls-http-crl-10000-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,682.2 | 2,579.1 |
| mtls-http-crl-10000-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 1,821.4 | 1,682.5 |
| mtls-echo-crl-0-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,863.4 | 2,720.0 |
| mtls-echo-crl-0-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,213.2 | 1,825.1 |
| mtls-echo-crl-1-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,809.4 | 2,698.2 |
| mtls-echo-crl-1-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,131.5 | 1,980.9 |
| mtls-echo-crl-1000-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,903.3 | 2,768.2 |
| mtls-echo-crl-1000-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,081.3 | 1,932.9 |
| mtls-echo-crl-10000-200rps / go | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 3,427.8 | 3,310.6 |
| mtls-echo-crl-10000-200rps / rust | 6,000 / 6,000 | 0 | 0 | 0 | 200.0 | 2,220.9 | 2,063.2 |

Scheduler misses occurred in 0 trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.

## Proxy resources

Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.

| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |
| --- | ---: | ---: |
| mtls-http-crl-0-200rps / go | 20.45 | 3.440 |
| mtls-http-crl-0-200rps / rust | 7.45 | 1.681 |
| mtls-http-crl-1-200rps / go | 20.78 | 3.442 |
| mtls-http-crl-1-200rps / rust | 7.45 | 1.855 |
| mtls-http-crl-1000-200rps / go | 20.55 | 3.448 |
| mtls-http-crl-1000-200rps / rust | 7.76 | 1.903 |
| mtls-http-crl-10000-200rps / go | 22.26 | 3.581 |
| mtls-http-crl-10000-200rps / rust | 9.12 | 2.139 |
| mtls-echo-crl-0-200rps / go | 20.31 | 4.400 |
| mtls-echo-crl-0-200rps / rust | 7.42 | 2.310 |
| mtls-echo-crl-1-200rps / go | 20.21 | 4.378 |
| mtls-echo-crl-1-200rps / rust | 7.57 | 2.416 |
| mtls-echo-crl-1000-200rps / go | 20.52 | 4.438 |
| mtls-echo-crl-1000-200rps / rust | 7.68 | 2.519 |
| mtls-echo-crl-10000-200rps / go | 21.64 | 4.821 |
| mtls-echo-crl-10000-200rps / rust | 9.17 | 2.726 |

## Workload and provenance

- `mtls-http-crl-0-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Client CRL disabled control.
- `mtls-http-crl-1-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Native client CRL with 1 revoked entries.
- `mtls-http-crl-1000-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Native client CRL with 1,000 revoked entries.
- `mtls-http-crl-10000-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 1,024-byte response and 0-byte upload; fresh connections. Native client CRL with 10,000 revoked entries.
- `mtls-echo-crl-0-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Client CRL disabled control.
- `mtls-echo-crl-1-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Native client CRL with 1 revoked entries.
- `mtls-echo-crl-1000-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Native client CRL with 1,000 revoked entries.
- `mtls-echo-crl-10000-200rps`: 200 planned arrivals/s for 10 seconds after 2 seconds of warmup; concurrency 8; 0-byte response and 65,536-byte upload; fresh connections. Native client CRL with 10,000 revoked entries.

Rust source `722d0a180c089bb259a88e550033dfffbcb71129`; dirty `False`. Proxy workers 4; driver/origin Tokio workers 2/2; one extra arrival scheduler thread. Conntrack guard: `True`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.

These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.
