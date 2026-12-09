# Native client-CRL qualification

[Completed Linux run](https://github.com/shubhhq/smokescreen-rs/actions/runs/48391553016): **48/48 valid measurements**, all 96,000 planned measured operations completed, zero request errors, zero admission drops, zero scheduler misses and zero unissued work. Every path delivered its full 200 arrivals/s during each bounded ten-second window.

Fresh inbound mTLS HTTP (1 KiB) and CONNECT (64 KiB echo), eight active slots, two-second warmup, three repetitions, four CRL modes: disabled and signed lists with 1, 1,000 or 10,000 revoked entries. All proxy/origin/driver processes share one 2-vCPU Linux runner. TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 and ECDSA P-256 fixtures remain fixed; client/server resumption is disabled.

| Protocol | CRL entries | Go completed p99 ms | Rust completed p99 ms | Go peak RSS MiB | Rust peak RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Disabled | 2.39 | 1.83 | 20.45 | 7.45 |
| HTTP | 1 | 2.47 | 1.84 | 20.78 | 7.45 |
| HTTP | 1,000 | 2.41 | 1.61 | 20.55 | 7.76 |
| HTTP | 10,000 | 2.68 | 1.82 | 22.26 | 9.12 |
| CONNECT | Disabled | 2.86 | 2.21 | 20.31 | 7.42 |
| CONNECT | 1 | 2.81 | 2.13 | 20.21 | 7.57 |
| CONNECT | 1,000 | 2.90 | 2.08 | 20.52 | 7.68 |
| CONNECT | 10,000 | 3.43 | 2.22 | 21.64 | 9.17 |

P99 values are medians of three per-trial percentiles, not pooled quantiles or confidence bounds. The [full report](report.md) includes service latency and lifetime CPU; the [comparison](client-crl-latency.html) shows both protocols on a shared latency scale. These observations do not prove small differences are caused solely by CRL size or establish production capacity.

## Revocation actually enforced

**240/240 authentication gates passed.** Every one of the 48 mTLS trials allowed the ordinary payments certificate, denied trusted other despite a spoofed role header, and rejected missing/untrusted certificates before HTTP. The fifth gate used a separate valid trusted certificate with the same allowed CN payments and serial 6: all 12 disabled-control probes succeeded with validated HTTP/echo; all 36 enabled probes were rejected before HTTP. Thus an ACL identity denial is not masquerading as revocation enforcement. Go returned a bad-certificate alert; Rust returned a revoked-certificate alert.

Each enabled proxy loaded the same signed CRL file through its native verifier: pinned Go SetupCrls/VerifyConnection and Rust WebPkiClientVerifier. Downloaded CRL signatures, exact 1/1,000/10,000 entry counts and inclusion of serial 6 were independently verified with OpenSSL. Certificate DER/PEM equivalence and all certificate/CRL fingerprints were checked against raw metadata. The timed payments certificate is absent from every CRL.

**115,200 driver TLS handshakes** matched 400 warmup admissions plus 2,000 measured admissions in each trial. All request/warmup counts, full-window durations, pre-trial conntrack headroom and executed-process RSS method were checked individually. Authentication probes occur outside timing but inside proxy lifetime resources.

## Boundaries and provenance

HTTP ends at the complete validated body, excluding server EOF/close_notify. CONNECT includes a fresh admission and validated echo. Intended-arrival latency includes scheduling/dispatch delay; service latency starts at actual dispatch. Peak RSS is maximum executed-process VmHWM before shutdown across repetitions, not steady-state memory. Lifetime CPU includes startup/CRL parsing, probes, warmup and teardown as well as measured work.

CRLs are fresh and load once at startup. This does not measure periodic refresh, expiry/unknown-status behavior, multiple issuers or intermediates, real DNS, WAN or independent hosts. Do not infer general Go/Rust revocation-policy equivalence from this valid single-issuer fixture. The bounded 200/s delivery is not a sustained regression budget.

Source `722d0a180c089bb259a88e550033dfffbcb71129`, clean checkout. [Compressed raw results](results.json.gz) were verified byte-for-byte against the downloaded artifact; uncompressed SHA-256 `a0281d4e4f5ee7ca4c8d86f0377519e3ecb80642d59d78dcbbd5e0104ca56a38`. Exact Go pins, binaries, fixtures, environment and all outcomes/resources are retained. [Extracted counters](diagnostics.json) and [diagnostic summary](diagnostics.md) accompany the raw data.

Full per-second telemetry, configurations/logs and generated temporary PKI remain in the linked CI artifact and local `artifacts/perf/linux-mtls-crl/`; no keys are committed. Earlier counted/fixed-rate mTLS runs remain separate evidence.

Reproduce: `gh workflow run perf.yml --ref main -f profile=mtls-crl -f guard_conntrack=true`.
