# Minute-scale plaintext and inbound mTLS exposure

[Linux run 48402264916](https://github.com/shubhhq/smokescreen-rs/actions/runs/48402264916) recorded **24/24 valid measurements**, but **full offered load was not delivered**: 288,000 planned = 287,996 validated successes + four scheduler misses. No request errors, admission drops or unissued work occurred. Every trial completed the full 60-second measurement window. All 24,000 warmup operations succeeded without drops or misses.

Fresh HTTP (1 KiB) and CONNECT echo (64 KiB) use paired plaintext/mTLS, eight active slots, 200 intended arrivals/s, five-second warmup and three Go/Rust repetitions. All 48 authentication gates passed. Each of the 155,997 driver TLS handshakes matched actual warmup plus measured admissions; the three missed mTLS arrivals correctly produced no handshakes. Plaintext trials recorded zero TLS handshakes. Public certificate/CRL file hashes were independently checked against the downloaded artifact; CRLs are generated fixtures but disabled in this profile.

| Protocol / transport | Go successes / planned | Rust successes / planned | Go completed p99 ms | Rust completed p99 ms |
| --- | ---: | ---: | ---: | ---: |
| HTTP / plaintext | 36,000 / 36,000 | 36,000 / 36,000 | 1.29 | 0.82 |
| HTTP / mTLS | 35,998 / 36,000 | 35,999 / 36,000 | 2.63 | 1.85 |
| CONNECT / plaintext | 36,000 / 36,000 | 35,999 / 36,000 | 1.64 | 1.41 |
| CONNECT / mTLS | 36,000 / 36,000 | 36,000 / 36,000 | 3.12 | 2.28 |

Percentiles are medians of three per-trial completed-only p99 values, not pooled quantiles or latency assigned to missed arrivals. Two Go mTLS HTTP arrivals, one Rust mTLS HTTP arrival and one Rust plaintext CONNECT arrival were missed across three trials. Recorded maximum scheduler lag in those trials was 5.47–6.47 ms, exceeding the five-millisecond arrival period. The driver skipped these arrivals before dispatch. This is an observed generator scheduling limitation, not evidence of proxy rejection/capacity or a specific process causing the delay. Minimum recorded conntrack headroom was 211,128; this did not reproduce the earlier conntrack cap.

## Sampled process memory

All 24 telemetry streams provided 65 snapshots, each spanning 64.10–64.12 seconds, with maximum inter-snapshot gap 1.004 seconds. All 4,680 proxy/origin/driver role points were available; no sampler failures occurred. The [resource report](resources.md) and [point data](resources.json) preserve each process separately and hash every original telemetry stream.

| Process role | Go-path sampled VmRSS range MiB | Rust-path sampled VmRSS range MiB |
| --- | ---: | ---: |
| Proxy | 12.77–20.85 | 5.46–7.40 |
| Origin | 3.33–3.82 | 3.40–3.84 |
| Driver | 3.54–5.51 | 3.40–5.46 |

Ranges cover every sampled point across all scenarios/repetitions, including startup/warmup, and do not represent steady-state bounds. Relative positions start at the first snapshot; exact measurement-phase markers are unavailable. Sampling can miss short peaks. Lifetime CPU in the [main report](report.md) includes startup, warmup, authentication probes and teardown. Inherited-launcher Linux wait4 driver RSS stays unavailable.

Five Go proxy trials have sampled VmHWM above their final pre-shutdown VmHWM; 30 decreases were observed in the sampled Go proxy high-water sequences. Maximum sampled Go VmRSS/VmHWM was 20.85 MiB, while final per-trial recorded peaks reached 20.71 MiB. Preserve both values rather than replacing raw measurements with a synthesized peak. Linux documents VmRSS/VmHWM as inaccurate ([proc_pid_status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)); the extractor flags these observed inconsistencies. No specific kernel mechanism, memory leak or exact resident ceiling is established by this evidence.

## Qualification limits and provenance

This longer exposure revealed rare arrival misses that the earlier ten-second 200/s sample did not observe. It does not reproduce or invalidate that earlier bounded observation. The new run also has a different kernel revision and newer harness adapters/driver, so cross-run differences cannot be attributed solely to duration. Within this run both implementations share the same matrix, generated PKI and host envelope.

Clean source `6f8572f603194f7a6e302e97fa202ad5fee0fa70`; kernel `7.0.0-1024-azure`, two logical CPUs. [Comparison](comparison.json) and raw results retain exact pins, binaries, toolchains, counts and environment. [Raw gzip](results.json.gz) was checked byte-for-byte; uncompressed SHA-256 `a2dcb7b44fb6e5890887179839aaf21450ea021d36d025b9c307c311781e6f70`. [Extracted counters](diagnostics.json) and [diagnostic summary](diagnostics.md) retain every trial. Complete logs, configurations, temporary PKI and original telemetry remain in the CI artifact/local `artifacts/perf/linux-sustained/`. No keys committed.

These are co-located minute-scale samples, not independent-host production capacity or a long soak. Four missed arrivals, approximate memory counters, unaligned warmup samples and shared-runner variability leave throughput/p99/memory regression budgets unset. Independent origin/load hosts and stronger sustained evidence remain open.
