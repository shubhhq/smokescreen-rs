# Paced-body failures and buffered-write diagnosis

[Original Linux run](https://github.com/shubhhq/smokescreen-rs/actions/runs/48393488519) recorded 48 trials, **46 valid and two invalid**. Do not rank either mTLS upload scenario from this run.

| Failure | Phase | Outcome |
| --- | --- | --- |
| Rust mTLS unpaced 8 MiB upload, repetition 3 | Measured HTTP response headers | 19 successes, one ten-second timeout |
| Go mTLS paced 8 MiB upload, repetition 1 | Warmup HTTP response headers | Measurement not started; all 20 planned measured operations unissued |

All measured work reconciles: 960 planned = 939 successes + one measured error + 20 unissued operations. There were no recorded admission drops or scheduler misses. All 96 pre-timing authentication gates passed. Actual warmup/handshake counts for the failed warmup row are unavailable: its old fallback `expected_tls_handshakes: 0` is not an observed zero. The follow-up harness preserves that unknown as null.

The failed snapshots retained more than 261,000 free conntrack entries with no listen drops or TCP timeout-counter increments. This does not reproduce the previous conntrack-exhaustion failure. Namespace-wide resets/retransmissions alone do not establish cause.

## Confirmed load-generator defect

The driver wrote HTTP requests, CONNECT headers and echo payloads through tokio-rustls, then waited for responses without explicitly flushing the buffered writer. The pinned tokio-rustls 0.26.6 client API warns that successful writes need not send the final data and requires a manual flush. Under backpressure, an upload tail can therefore remain queued while both sides wait.

A deterministic request/response test with a bounded buffered transport reproduced a one-second stall at HTTP headers before the fix ([before log](flush-repro-before.log)). Adding explicit flushes before reads makes the same test pass for HTTP upload and echo ([after log](flush-repro-after.log)). The driver now distinguishes flush stages in future error logs. Production proxy code is unchanged.

This is a confirmed harness bug and a plausible shared explanation for both CI stalls; the [controlled full-workload repeat](../2026-12-10-slow-peer-flush-control/README.md) subsequently passed all 48 trials with matching proxy/PKI hashes. Its runner CPU model differs, so it supports correction without isolating each original timeout's cause. Keep this failed run separate rather than retrying rows into its averages. The control must preserve the exact matrix and compare proxy binary hashes while changing the driver flush behavior.

## Evidence

[Generated report](report.md), [extracted counters](diagnostics.json), [failure summary](diagnostics.md) and [compressed raw results](results.json.gz) preserve all outcomes. Raw decompression was checked byte-for-byte against the downloaded artifact; uncompressed SHA-256 `e4bfb7629fd58298f63e2b030d735c065da83e77570c1edadc7e2371264c7202`. Source `bb6c145bbfb16921eee0ad0b5fc27957277c5c7e`, clean checkout. Complete logs/configurations, temporary PKI and one-second telemetry remain in the CI artifact and local `artifacts/perf/linux-slow-peer/`.

These are sparse, shared-host tests (20 planned measured operations/trial). Even the valid rows do not establish tail-latency SLOs, steady-state memory or independent-host capacity. No keys are committed.
