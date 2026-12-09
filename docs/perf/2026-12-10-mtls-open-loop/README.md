# Fixed-rate inbound mTLS qualification

[Completed Linux evaluation](https://github.com/shubhhq/smokescreen-rs/actions/runs/48386506621): 48 valid measurements, zero request errors and zero unissued work. **At 200 arrivals/s every path delivered every planned arrival. At 1,000/s every scenario/path group had scheduler misses**, so the nominal high-rate comparison is generator limited and cannot establish proxy capacity.

Fresh HTTP returns 1 KiB; fresh CONNECT transfers a 64 KiB echo. Each path uses eight active slots, ten-second measurement windows after two-second warmup and three repetitions, with matched plaintext/mTLS Go/Rust controls on a shared 2-vCPU runner. The driver drops arrivals without a free active slot and separately records scheduling deadlines missed by at least one arrival period.

| mTLS scenario / offered rate | Go completed / planned | Rust completed / planned | Go completed p99 ms | Rust completed p99 ms |
| --- | ---: | ---: | ---: | ---: |
| HTTP / 200/s | 6,000 / 6,000 | 6,000 / 6,000 | 1.95 | 1.53 |
| HTTP / 1,000/s | 29,876 / 30,000 | 29,998 / 30,000 | 4.01 | 1.51 |
| CONNECT / 200/s | 6,000 / 6,000 | 6,000 / 6,000 | 2.23 | 1.93 |
| CONNECT / 1,000/s | 29,757 / 30,000 | 29,992 / 30,000 | 5.93 | 2.22 |

Percentiles are medians of per-trial completed-only percentiles, not pooled quantiles and not a distribution over lost requests. At 200/s every implementation/transport/protocol completed all 6,000 planned arrivals across its repetitions, with zero drops or misses. All 24 low-rate trials delivered full load.

At 1,000/s, the Go mTLS HTTP path had 43 admission drops and 81 scheduler misses; its CONNECT path had 58 drops and 185 misses. Rust mTLS had no admission drops and two/eight scheduler misses for HTTP/CONNECT. Plaintext controls also missed 14 arrivals in total. Misses occurred in 18 of the 24 high-rate trials and in every high-rate path group. Co-located load-generation/dispatch contention remains in the envelope; these observations do not establish a proxy-capacity ranking or a proxy correctness defect.

**All measured arrivals reconcile:** 288,000 planned = 287,609 validated successes + 101 admission drops + 290 scheduler misses, with zero request errors and zero unissued operations. Every trial separately passed warmup accounting and full-window duration checks.

## Authentication and measurement checks

- All 24 mTLS trials passed four authentication probes each: payments allowed, other trusted identity denied despite a spoofed role header, missing certificate rejected with a certificate-required alert, untrusted certificate rejected with an unknown-CA alert: **96/96 gates passed**.
- **172,352 driver TLS handshakes** were checked individually against successful warmup admissions plus measured admissions. All plaintext trials recorded zero. Dropped/missed arrivals are excluded from handshake expectations rather than counted as requests sent.
- Both proxies used the same run-generated ECDSA P-256 CA/server/client fixtures; public DER hashes and corresponding PEM encodings were checked. Driver negotiated TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 and HTTP/1.1 ALPN, with client/server resumption disabled. Verified certificate CN selects the real enforce service ACL.
- HTTP ends at the full validated body on both transports, excluding EOF/close_notify. CONNECT includes admission plus a validated echo. Intended-arrival latency includes dispatch delay; service latency starts at actual dispatch. Authentication probes run outside timed windows but inside lifetime resource measurements.
- Conntrack headroom was verified before every trial; peak recorded entries were 188,068 below the unchanged 262,144 cap. Guard checks took 0.003805 seconds total; no wait for flow expiry was needed. No host settings changed.

## Evidence and limits

[Full report](report.md) includes plaintext controls, all loss categories, intended-arrival/service percentiles, executed-process peak RSS and lifetime CPU. [Comparison](time-based-mtls.html) shows low-rate p99 together with high-rate loss counts. [Compressed raw results](results.json.gz), [extracted counters](diagnostics.json) and [diagnostic summary](diagnostics.md) retain exact source pins, binary hashes, public-certificate fingerprints, environment and per-trial outcomes. Raw decompression was verified byte-for-byte against the downloaded artifact.

Uncompressed results SHA-256: `cf2b699f3c1417d456075b3e18c95aa12696ea57b122151cd2452f85e1103bef`. Source `66ed4a8491e25aff4b442415e2556c8395774d36`, clean checkout. Full process/config logs, generated temporary test PKI and one-second telemetry remain in the CI artifact and local `artifacts/perf/linux-mtls-open-loop/`; no keys are committed.

These are bounded co-located samples, not sustained independent-host capacity or production regression budgets. CRLs, real DNS, slow readers/uploads and longer TLS load remain open. The [counted mTLS screen](../2026-12-10-mtls/README.md) is separate evidence, with different load scheduling. This result does not erase its variability or earlier failed stress runs.

Reproduce: `gh workflow run perf.yml --ref main -f profile=mtls-open-loop -f guard_conntrack=true`.
