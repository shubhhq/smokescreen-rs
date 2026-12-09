# Inbound mTLS evaluation

[Completed Linux run](https://github.com/shubhhq/smokescreen-rs/actions/runs/48383397451): **48/48 valid trials**, 48,000 successful measured operations, zero errors and zero skipped work. Eight scenarios pair plaintext/mTLS with fresh/reused HTTP and CONNECT, three repetitions each on a shared 2-vCPU runner. Every trial has 200 warmup and 1,000 measured operations at concurrency eight.

| mTLS scenario | Go ops/s | Rust ops/s | Go p99 ms | Rust p99 ms |
| --- | ---: | ---: | ---: | ---: |
| HTTP fresh · 1 KiB | 1,715 | 2,353 | 8.78 | 5.97 |
| HTTP reused · 1 KiB | 9,556 | 19,707 | 2.24 | 0.82 |
| CONNECT fresh · 64 KiB | 1,230 | 1,815 | 11.88 | 7.64 |
| CONNECT reused · 64 KiB | 9,163 | 8,959 | 1.74 | 1.81 |

Rates and p99 are medians of three per-trial observations, not pooled quantiles. Rust had higher median rates in fresh HTTP/CONNECT and reused HTTP. Reused CONNECT throughput ranges overlap (Go 8,884–9,167; Rust 8,915–9,029 ops/s), so its small median difference does not establish a winner. One Rust reused-HTTP trial had p99 3.30 ms versus the 0.82 ms median, showing tail variability even in this short screen.

The [full report](report.md) includes same-run plaintext controls and resources. [Interactive comparison](mtls-comparison.html) uses those exact median rows. Fresh mTLS includes full handshake; reused rows use authenticated connections/tunnels established during warmup. Reused CONNECT measures payload exchange after admission. These unlike boundaries must not be collapsed into one speedup.

## Authentication and crypto checks

- TLS 1.3, X25519, TLS_AES_128_GCM_SHA256, HTTP/1.1 ALPN; ECDSA P-256 CA/server/client certificates generated once for the run. Both proxies use the same certificate files and validate required client chains. The driver also validates server chain/name and negotiated version/cipher/ALPN.
- Certificate CN payments selects the actual enforce service rule. Each of 24 mTLS trials passed four preflight gates: allowed payments, denied trusted other despite a spoofed role header (Go 407 / Rust 403), missing certificate rejected with certificate-required alert, and untrusted certificate rejected with unknown-CA alert: **96/96 gates passed**.
- Session resumption is disabled on the client and both servers. Every fresh trial recorded exactly 1,200 driver TLS handshakes; every reused trial exactly eight. **14,496 total driver handshakes**, including warmup. All plaintext trials recorded zero. These counts were checked individually against both expected metadata and scenario semantics.
- Downloaded DER certificate hashes and their PEM encodings matched the stored public-certificate manifest. Generated private test keys are retained only in the CI/local artifact; their certificates expire after 24 hours, and no keys are committed.

## Measurement limits

For both plaintext and mTLS HTTP controls, latency stops after the complete validated body and excludes server EOF/close_notify. The earlier EOF-based screens use a different boundary. The shared driver boxes I/O on both transports; comparisons use this run’s exact binaries. Request payloads/echoes are fully checked. Upstream sockets remain plaintext and local; this measures inbound TLS only.

Executed-process peak RSS across the four mTLS scenarios was 18.0–21.6 MiB for Go and 7.6–8.6 MiB for Rust. These are VmHWM readings before shutdown, not steady-state memory. Proxy lifetime resources include startup, authentication probes, warmup and teardown as well as measured work. Driver/origin resources remain in the raw data.

This is a short closed-loop, co-located screening experiment. It does not establish offered-load TLS SLOs or independent-host sustained capacity. Real DNS, CRLs, resumed sessions, slow readers/uploads, WAN and regression budgets remain separate work. No full-parity or production-capacity claim.

## Provenance

Rust source `665d20c366211de226d7064078227207d46f28d7`, clean checkout. Exact pinned Go revisions, binary SHA-256, public-certificate hashes, toolchains, resources and all 48 trial outcomes are in [compressed raw results](results.json.gz). Archive decompression was checked byte-for-byte against the downloaded CI artifact; uncompressed SHA-256 `5371ecf7638fee69532ad26127d09baa588d76d38b1554069bdd232f1176c7e8`.

[Kernel diagnostics](diagnostics.json) and [validity summary](diagnostics.md) accompany the raw data. Full process logs/configurations and per-second telemetry remain in the linked CI artifact and local `artifacts/perf/linux-mtls/`. The published report was regenerated to correct a generic EOF caption; raw measurements are unchanged. The first local attempt failed before mTLS timing because system Python lacked TLS 1.3; the retained `mtls-pilot` artifact is not ranked, and later probes use the compiled Go TLS helper.

Reproduce: `gh workflow run perf.yml --ref main -f profile=mtls -f guard_conntrack=true`.
