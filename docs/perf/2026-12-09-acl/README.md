# acl qualification evidence

[Completed Linux evaluation](https://github.com/shubhhq/smokescreen-rs/actions/runs/48340882457): 36/36 valid measurements; no request errors or unissued work. Exact arrival accounting, warmup accounting and full-window durations were independently checked for every trial.

All policy inputs were checked against their SHA-256, expected entry count and saved Rust configuration; each scenario used identical lists across both implementations and every repetition. At 10,000 domains the Go rows had both concurrency drops and scheduler misses; Rust completed all planned arrivals. These co-located generator-limited rows do not establish independent proxy capacity. Input order does not force compiled-engine traversal order.

Totals across paths: `{"errors": 0, "overload_dropped": 10912, "requests": 180000, "scheduler_missed": 277, "successes": 168811, "unmeasured_operations": 0}`.

[Generated report](report.md) records per-path losses and completed-only percentiles. [Compressed raw results](results.json.gz) were verified byte-for-byte against the downloaded artifact; uncompressed SHA-256 `603c2267ac53cb1ceedf9bdf59da2f2bc49d0cd81f2cb74a2d93ba978a572512`. [Extracted counters](diagnostics.json) and [diagnostic summary](diagnostics.md) accompany the raw data. Full per-second telemetry and trial logs remain in the CI artifact and local `artifacts/perf/linux-acl/`.

Source `5d5fdfcec8247429a86548a7576367eca348c739`, clean checkout. Binary hashes, exact Go pins, resources and environment are in raw results. These bounded shared-host measurements do not set production budgets. Independent hosts, inbound TLS/mTLS, real DNS and sustained samples remain separate qualification work.
