# Native DNS path qualification

[Linux run 48400704207](https://github.com/shubhhq/smokescreen-rs/actions/runs/48400704207) completed **24/24 valid trials**, with 4,800 measured and 960 warmup successes. No errors, admission drops, scheduler misses or unissued work occurred; every measurement covered the full ten-second window. All 24 compiled native resolver probes returned only 127.0.0.1.

Fresh HTTP (1 KiB) and CONNECT echo (64 KiB) compare the fixed test resolver with Go net.DefaultResolver and Rust's production SystemResolver/Tokio lookup_host. All cases use the same hostname, compiled ACL input hash and local origin: c8, 20 intended arrivals/s, two-second warmup, three repetitions per implementation. Transport is plaintext. Existing test-only loopback permission, resolved-IP validation and validated-address dialing remain in force. No system DNS/hosts-file configuration changed.

| Protocol | Resolver | Go completed p99 ms | Rust completed p99 ms |
| --- | --- | ---: | ---: |
| HTTP | Fixed | 1.68 | 1.02 |
| HTTP | Native | 10.84 | 6.14 |
| CONNECT | Fixed | 1.92 | 1.24 |
| CONNECT | Native | 5.31 | 8.52 |

Values are medians of three per-trial completed-request p99 values; full ranges, lifetime CPU and executed-process peak RSS appear in the [report](report.md). Native DNS shows additional latency in this run, with the implementation ordering differing by protocol. Host/recursive caches remain unmodified; preflight probes warm them before normal warmup. This is neither uncached DNS wire latency nor a one-query-per-request guarantee. Probe wall times include process startup and are excluded from request timing. No DNS packet counts or resolver cache-hit attribution were measured.

The public embedded-loopback DNS fixture is an external dependency, subject to availability and resolver rebinding filtering. A probe failure would invalidate that evaluation rather than trigger a fixed-resolver fallback. Driver, proxy and origin share a two-vCPU runner; differences cannot establish independent-host capacity, a universal resolver ranking or sustained regression budgets.

## Evidence

Clean source `f6b2dea838e169759af68f894c928124226e9da8`, pinned Go revisions and exact binary hashes are in [comparison.json](comparison.json). [Raw gzip](results.json.gz) was verified byte-for-byte against the downloaded artifact; uncompressed SHA-256 `b76fd2daabbe0f8779044f36fbe8ecb34ff48df16d8f37ee780817a2901fb0a7`. [Counters](diagnostics.json) and [diagnostic summary](diagnostics.md) retain all trials. Complete process logs, generated configurations and one-second telemetry remain in the CI artifact/local `artifacts/perf/linux-dns/`.
