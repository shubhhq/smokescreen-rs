# Go/Rust performance evidence — 2026-12-09

[Qualification matrix](qualification-matrix.md) summarizes all coverage, failed controls, full-delivery limits and remaining gates; [the raw-evidence ledger](qualification.json) records exact counts and hashes.

The validated **1,000-operation screen** completed all 99 trials with zero errors. It measures 12 scenarios on a 2-vCPU Linux CI runner, with three repetitions and 200 warmup operations per trial. Rust had higher median throughput in every scenario in this run; this is not a production-capacity or universal speed claim. The report includes min/max trial ranges, per-trial latency percentiles, process CPU and executed-process peak RSS.

- [Validated screen report](2026-12-09-linux-1000/report.md) and [raw JSON](2026-12-09-linux-1000/results.json).
- [1,000-operation CI run and complete logs/artifact](https://github.com/shubhhq/smokescreen-rs/actions/runs/48326285357).
- [Earlier 5,000-operation report](2026-12-09-linux-5000/report.md) and [raw JSON](2026-12-09-linux-5000/results.json): 93/99 valid trials, 47 unexpected measured-operation failures, plus three warmup failures. The 1 MiB HTTP and fresh 1 KiB CONNECT scenarios are excluded from speed ranking; a direct-origin baseline also failed. Its inherited-launcher RSS floor is unusable and excluded from memory comparisons.
- [5,000-operation CI run and complete logs/artifact](https://github.com/shubhhq/smokescreen-rs/actions/runs/48324118891).
- [Mac attempt ledger](2026-12-09-linux-5000/local-attempts.json): partial attempts with large variance, a Rust 502 and later Go/Rust payload/EOF timeouts. Full local logs remain under `artifacts/perf/2026-12-09-matrix*` in the active checkout.

The Go proxy, Rust proxy and load-generator SHA-256 hashes are identical between the two Linux runs. The second run changes the sample budget and corrects RSS measurement; it does not change either proxy. The subsequent [instrumented saturation run and headroom control](2026-12-09-conntrack-control/README.md) identified conntrack exhaustion as the captured Linux failure mode. Earlier Mac failures remain unclassified. No kernel settings were changed. A smaller successful screen does not erase those failures or establish sustained reliability.

## Example measurements from the validated screen

| Scenario | Go ops/s | Rust ops/s | Go p99 µs | Rust p99 µs |
| --- | ---: | ---: | ---: | ---: |
| HTTP fresh, 1 KiB, concurrency 32 | 5,111 | 10,642 | 12,190 | 4,816 |
| HTTP reuse, matched fresh upstreams, concurrency 32 | 5,987 | 15,726 | 10,942 | 3,361 |
| HTTP reuse, Go native upstream pooling, concurrency 32 | 7,094 | 16,123 | 12,243 | 3,287 |
| CONNECT reused, 1 KiB, concurrency 32 | 57,878 | 64,980 | 2,576 | 767 |

Executed-proxy peak RSS across scenarios was 16.2–24.2 MiB for Go and 6.2–13.6 MiB for Rust. These are per-process high-water marks measured before shutdown, not steady-state allocation counts. CPU figures include startup/warmup/teardown. Inspect the complete ranges and sample durations before generalizing small differences. The runtimes were configured for four workers on a shared 2-vCPU runner; origin and driver each used two workers. Co-located scheduling and a short closed-loop budget limit generalization.

## Reproduce and extend

See [the harness](../../tools/perf/README.md) and [matrix](../../tools/perf/matrix.json). `gh workflow run perf.yml --ref main -f requests=1000` repeats the successful screening budget; `requests=5000` retains the larger stress screen. All artifacts record exact source pins, toolchains, binary hashes and per-trial outcomes.

Bounded trial cancellation, kernel/process telemetry and the conntrack-headroom control are now implemented. Next move to time-based/open-loop runs on separate driver/origin hosts with representative TLS/mTLS, DNS and ACL sizes. Establish regression budgets after those measurements stabilize. Do not optimize away identity isolation or DNS/IP enforcement to improve these scores.

The [larger headroom-control run](2026-12-09-conntrack-control/README.md) completed 99/99 trials without errors, using identical binaries and unchanged kernel limits; its 205 seconds of explicit inter-trial waits make it a diagnostic control, not a sustained-throughput result.

## Fixed-rate follow-up

[Open-loop results](2026-12-09-open-loop/README.md): 18/18 measurements, zero request errors. At 500 offered requests/s both proxies completed every arrival; median completed p99 was 1.99 ms for Go and 1.29 ms for Rust. At 1,000/s all paths missed scheduling deadlines, including direct origin, so that rate cannot establish proxy capacity. Raw arrival counts and completed-only latency are published together. Independent-host and broader workload qualification remain open.

## Larger policies and slow origins

- [Policy-size evaluation](2026-12-09-acl/README.md): 36/36 valid measurements, equal policy inputs, zero request errors. Go's 10,000-entry rows showed concurrency drops and missed arrivals; retain the generator limitation alongside completed-only latency.
- [Slow-origin controls](2026-12-09-slow-origin/README.md): 18/18 valid measurements, zero errors or scheduler misses. The intentionally overloaded row produced identical admission loss in Go, Rust and direct origin.

## Inbound mTLS

[Inbound TLS 1.3 evaluation](2026-12-10-mtls/README.md): 48/48 valid trials with plaintext controls, zero errors, 96 authentication gates passed, and fresh/reused handshake counts verified. Rust led fresh HTTP/CONNECT and reused HTTP in this screen; reused CONNECT ranges overlap. Full report records boundary differences, p99 variability and resource limits. This is an initial bounded closed-loop TLS screen, not independent-host sustained capacity.

## Fixed-rate inbound mTLS

[Fixed-rate TLS 1.3 qualification](2026-12-10-mtls-open-loop/README.md): 48 valid measurements, zero request errors, 96 authentication gates passed and 172,352 handshakes accounted for. Every path delivered all arrivals at 200/s. At 1,000/s every path group missed deadlines, including plaintext controls; the high-rate comparison is generator limited. Raw loss counts accompany completed-only latency. No independent-host capacity or sustained-budget claim.

## Native client CRLs

[CRL-disabled and 1/1,000/10,000-entry evaluation](2026-12-10-mtls-crl/README.md): 48/48 valid measurements, full 200/s delivery, 96,000 successes, zero errors/loss, 240 authentication gates passed and 115,200 handshakes accounted for. The same trusted allowed identity was accepted in disabled controls and rejected when listed in enabled CRLs. Downloaded signatures, list sizes and fingerprints were independently checked. CRL refresh/expiry and multi-issuer behavior remain outside this bounded comparison.

## Paced-body failure retained

[Initial slow-peer diagnostic](2026-12-10-slow-peer-diagnostic/README.md): 46/48 valid trials, one measured TLS upload timeout and one warmup failure. A missing driver flush on buffered transports is reproduced by a deterministic regression; the [matched workload/proxy/PKI control](2026-12-10-slow-peer-flush-control/README.md) completed 48/48 trials with 960 measured successes, zero errors/loss and 96 authentication gates passed. The CPU model changed between runners, so this supports the correction without proving each original timeout's cause. Original mTLS upload rows remain excluded from ranking. Failed rows are retained rather than retried into their averages.

## Native DNS paths

[Native versus fixed resolver evaluation](2026-12-10-dns/README.md): 24/24 valid trials, 4,800 measured successes and zero errors/loss. All 24 compiled Go/Rust native resolver probes returned only loopback; fixed/native trials use identical hostname/ACL inputs. Native cache behavior remains enabled, so this measures configured resolution paths rather than uncached wire latency. Full report retains protocol-dependent latency ordering and external-service/shared-host limits.

## Minute-scale plaintext and inbound mTLS

[Longer exposure](2026-12-10-sustained/README.md): 24/24 valid measurements, 287,996 successes, zero request errors and four missed arrivals out of 288,000 planned. All 48 authentication gates and 155,997 admitted-operation TLS handshakes passed accounting. Every process role has all 65 sampled points/trial, with no sampler errors. Observed approximate VmHWM inconsistencies remain flagged beside the raw values. This did not achieve full delivery or establish throughput/p99/memory regression budgets.
