# slow-origin qualification evidence

[Completed Linux evaluation](https://github.com/shubhhq/smokescreen-rs/actions/runs/48341563909): 18/18 valid measurements; no request errors or unissued work. Exact arrival accounting, warmup accounting and full-window durations were independently checked for every trial.

At 20 arrivals/s all paths completed every arrival. At 100/s every path completed 1,092/3,000 arrivals and dropped 1,908 with zero scheduler misses. This deliberately exceeds four active slots against a 100 ms origin delay; matching direct-origin loss identifies the imposed harness admission limit rather than a proxy error. It covers delayed response headers, not slow readers or uploads.

Totals across paths: `{"errors": 0, "overload_dropped": 5724, "requests": 10800, "scheduler_missed": 0, "successes": 5076, "unmeasured_operations": 0}`.

[Generated report](report.md) records per-path losses and completed-only percentiles. [Compressed raw results](results.json.gz) were verified byte-for-byte against the downloaded artifact; uncompressed SHA-256 `d041e009c79bff25b3f4c41de63af27f545f1e23ca7a5b15a733056490419d4c`. [Extracted counters](diagnostics.json) and [diagnostic summary](diagnostics.md) accompany the raw data. Full per-second telemetry and trial logs remain in the CI artifact and local `artifacts/perf/linux-slow-origin/`.

Source `4d1ead2fede096d3e3ab8da2b9d98c050151a5db`, clean checkout. Binary hashes, exact Go pins, resources and environment are in raw results. These bounded shared-host measurements do not set production budgets. Independent hosts, inbound TLS/mTLS, real DNS and sustained samples remain separate qualification work.
