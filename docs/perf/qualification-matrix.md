# Performance qualification matrix

This matrix compares the coverage and outcomes of the published Go/Rust evaluations. Each linked dataset retains its workload, source pins, binary hashes, environment, latency and resource evidence. Runs use co-located processes on shared Linux CI runners; direct-origin controls are included where indicated. They do not establish independent-host production capacity.

A **valid trial** has usable measurement/accounting; open-loop validity permits admission drops and scheduling misses. **Full delivery** requires every planned measured operation to succeed. Request errors, admission drops, scheduler misses and unissued work remain separate. Completed-request latency excludes missing requests. Different timing boundaries, source adapters and environments prevent pooling these datasets into one speed score.

| Workload / purpose | Go/Rust coverage | Trials | Outcome | Remaining limit |
| --- | --- | ---: | --- | --- |
| [Counted initial screen](2026-12-09-linux-1000/report.md) | HTTP/CONNECT, fresh/reused, size/concurrency/logging/pooling cases; direct controls | 99/99 valid | 99,000 measured successes; zero request errors | Short closed-loop exposure; native Go pooling is a separate scenario |
| [Larger counted screen](2026-12-09-linux-5000/report.md) | Same binaries, 5,000 planned operations/trial; direct controls | 93/99 valid | 47 measured errors and three warmup failures retained | Invalid scenarios excluded from ranking; old Linux RSS method unusable |
| [Instrumented saturation diagnostic](2026-12-09-saturation-diagnostic/README.md) | Larger screen with fail-fast bounds/telemetry; direct controls | 85/99 valid | 16 measured errors; 62,070 unissued operations; conntrack cap reached | Namespace counters alone do not establish cause |
| [Conntrack-headroom control](2026-12-09-conntrack-control/README.md) | Same diagnostic binaries/workload; direct controls | 99/99 valid | 495,000 successes; zero errors/unissued; captured Linux saturation diagnosis supported | Explicit inter-trial waits; earlier Mac failures remain unclassified |
| [Fixed-rate payloads](2026-12-09-open-loop/README.md) | Fresh 1 MiB HTTP, 500/1,000 arrivals/s; direct controls | 18/18 valid | Full delivery at 500/s; every path group generator limited at 1,000/s | High-rate completed-only p99 cannot establish proxy capacity |
| [Larger ACLs](2026-12-09-acl/README.md) | Real compiled policies with 1/1,000/10,000 domains | 36/36 valid | Zero request errors; Go 10,000-entry rows have admission loss/scheduler misses | Co-located scheduling; rule order does not guarantee traversal order |
| [Delayed origin headers](2026-12-09-slow-origin/README.md) | 100 ms delay, four slots, 20/100 arrivals/s; direct controls | 18/18 valid | Full delivery at 20/s; identical imposed admission loss at 100/s | Intentionally overloaded driver admission limit |
| [Counted inbound mTLS](2026-12-10-mtls/README.md) | TLS 1.3/plaintext, HTTP/CONNECT, fresh/reused | 48/48 valid | 48,000 successes; zero errors; 96 auth gates passed | Closed-loop; reused CONNECT ranges overlap; tail variation retained |
| [Fixed-rate inbound mTLS](2026-12-10-mtls-open-loop/README.md) | Fresh HTTP/CONNECT, plaintext/mTLS, 200/1,000 arrivals/s | 48/48 valid | Full delivery at 200/s; all high-rate path groups miss deadlines; 96 auth gates passed | High-rate generator limitation applies to plaintext controls too |
| [Native client CRLs](2026-12-10-mtls-crl/README.md) | Disabled and 1/1,000/10,000 revoked entries; fresh mTLS HTTP/CONNECT at 200/s | 48/48 valid | 96,000 successes; zero errors/loss; 240 auth gates passed | Valid CRLs loaded at startup; refresh/expiry/multiple issuers unmeasured |
| [Initial paced-body diagnostic](2026-12-10-slow-peer-diagnostic/README.md) | 8 MiB download/upload, 0/1 ms reader pacing, plaintext/mTLS | 46/48 valid | One measured and one warmup TLS upload timeout; 96 auth gates passed | Failed mTLS upload rows remain unranked; warmup-failure counters unavailable |
| [Buffered TLS flush control](2026-12-10-slow-peer-flush-control/README.md) | Same matrix, proxy binaries and PKI; corrected driver | 48/48 valid | 960 measured successes; zero errors/loss; 96 auth gates passed | Runner CPU model changed; 20 operations/trial cannot set tail SLOs |
| [Native DNS paths](2026-12-10-dns/README.md) | Fixed/native resolvers, same hostname/ACL, fresh HTTP/CONNECT at 20/s | 24/24 valid | 4,800 successes; zero errors/loss; 24 native probes returned only loopback | Normal caches and public DNS dependency; uncached wire latency unmeasured |
| [Minute-scale exposure](2026-12-10-sustained/README.md) | Plaintext/mTLS HTTP/CONNECT at 200/s, 60 s windows + 5 s warmup | 24/24 valid | 287,996 successes, zero request errors, four scheduler misses; 48 auth gates passed | Full delivery not achieved; approximate RSS counters and co-located scheduling limit budgets |

[Machine-readable ledger](qualification.json) records raw hashes, exact revisions, trial counts, direct-control counts, status and counter coverage for every published dataset. Null totals indicate unavailable counters rather than zero. Counts include direct controls where present. No grand total or cross-run performance average is a comparative result.

## Gates still open

- Independent origin/load hosts: not exercised. Current tools expose the local Mac mini and the co-located CI workflow, without an available independent benchmark topology.
- Sustained regression budgets: unset. The minute-scale run retained four missed arrivals and approximate-memory inconsistencies; these shared-host samples cannot justify throughput, p99 or exact memory thresholds.
- Process memory: executed-process lifetime peaks are reported on Linux. All 4,680 minute-scale role points are retained, including flags for observed VmHWM decreases/final-peak discrepancies. Samples include warmup without exact phase markers; Linux RSS/HWM are approximate, and sampled maxima can miss brief peaks. No steady-state/leak assertion follows.
- Failure attribution: captured Linux conntrack exhaustion is diagnosed; earlier Mac failures remain unclassified. Buffered TLS writes are a confirmed driver defect, while individual original upload timeout attribution retains runner/control limits.
- Wider operational behavior: upstream TLS, DNS TTL/rebinding change scenarios, revocation refresh/expiry and longer soaks remain unmeasured. Existing DNS/IP authorization, identity isolation and policy boundaries must remain intact.

The broader Workboard remains active. Neon compatibility/chaining ownership and model gates are unchanged; these performance results do not authorize bypassing those gates or claim full upstream feature parity.
