# Paced-body control after driver flush correction

[Control run 48398095365](https://github.com/shubhhq/smokescreen-rs/actions/runs/48398095365) completed **48/48 valid trials**, with all 960 measured operations and 192 warmup operations successful. No errors, admission drops, scheduler misses or unissued measured work occurred. All 96 authentication gates passed; all 576 measured-plus-warmup TLS handshakes matched exact expected counts. Plaintext rows recorded zero TLS handshakes.

The eight scenarios pair unpaced/paced 8 MiB downloads and uploads over plaintext/mTLS: c4, two intended arrivals/s, ten-second measurement windows, two-second warmup, three repetitions per implementation. Paced consumers pause between validated 32 KiB reads and request a 128 KiB receive buffer. Complete-body validation and full measurement windows passed in every trial.

## Controlled inputs and limits

The matrix, Go/Rust proxy binary hashes and all public certificate/CRL hashes match the [original failed run](../2026-12-10-slow-peer-diagnostic/README.md). The driver binary changed with explicit HTTP/CONNECT/echo flushes. Source is clean `3b222ca1ee3124ade7bddcdd5dae8276acd0d50b`; pinned Go source revisions, kernel, language toolchains, CPU count and file descriptor limits match. See [comparison.json](comparison.json) for exact inputs.

The runner hardware changed from AMD EPYC 9V74 to EPYC 7763, including cache sizes and exposed CPU flags. This is a matched workload/proxy/PKI control on another shared runner, not an identical-host causal experiment. The deterministic buffered-transport reproducer establishes the driver defect; zero errors in this repeat supports its practical correction but does not prove it caused each original intermittent timeout. Neither production proxy changed. Original failures remain separate, with no pooled before/after latency averages.

All trials delivered the full offered load. Paced median completed p99 values were approximately 535–541 ms across both implementations and transports; runtime scheduling exceeds the nominal one-millisecond pause. Every trial has only 20 measured operations, so these tails qualify bounded streaming behavior and do not establish latency SLOs. Proxy peak RSS used executed-process `/proc` VmHWM; lifetime CPU/RSS includes startup, warmup, authentication probes and teardown. Unusable inherited-launcher driver RSS remains unavailable. No steady-state memory, independent-host capacity or actual TCP-window claim follows.

## Evidence

[Report](report.md), [comparison](comparison.json), [extracted counters](diagnostics.json), [diagnostic summary](diagnostics.md), and [compressed raw results](results.json.gz). Gzip decompression was checked byte-for-byte; uncompressed SHA-256 `2a4b156d75e0b0d08ce8143a6111005fff57bb406488b0d5b02888528a16050a`. Complete process logs, configurations, telemetry and reused temporary PKI remain in the run artifact. No private keys are committed.
