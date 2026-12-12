# Go/Rust performance evaluation

`matrix.json` defines 12 local screening scenarios. `run.py` starts separate origin, proxy and load-generator processes for every trial, validates every successful response body/status and records raw timings, process CPU from `wait4`, and executed-proxy peak RSS from Linux `/proc/<pid>/status` VmHWM before shutdown (macOS `wait4`). Go adapters use the same pinned sources as the differential tests. Rust uses a release build of the actual proxy/application policy through a local-only benchmark example; the shipped CLI is unchanged.

```sh
python3 tools/perf/run.py /tmp/smokescreen-upstreams/smokescreen /tmp/smokescreen-upstreams/goproxy --out artifacts/perf/my-run
```

Use clean upstream checkouts at the pins in `docs/COMPATIBILITY.md`. Requires Go 1.26, stable Rust, Python 3.9+ and Unix `wait4`. Run from an otherwise quiet host. The runner builds both release proxies, records binary SHA-256 values, source revisions, toolchains, hardware and matrix configuration, randomizes implementation order deterministically within each repetition, and checkpoints `results.json` after every valid trial. Per-trial logs/configuration remain in the artifact directory. A dirty Rust checkout is explicitly recorded; commit the harness before collecting comparison evidence.

## Matrix

| Dimension | Cases |
| --- | --- |
| HTTP responses | Fresh downstream/upstream; 1 KiB at concurrency 1/32, 64 KiB at 32, 1 MiB at 8. |
| HTTP reuse | Reused downstream at concurrency 32, with matched fresh upstreams, then Go native upstream pooling. Rust has no upstream pool in either case. |
| HTTP upload | 64 KiB request and 1 KiB response, concurrency 16, fresh connections. |
| Canonical logging | 1 KiB HTTP at concurrency 16 with each implementation's normal INFO decision logging to a regular file. Different log formats/buffering are part of this scenario. |
| CONNECT setup | Fresh tunnel plus 1 KiB echo at concurrency 1, 64 KiB echo at 32. |
| CONNECT transfer | Reused tunnel carrying 1 KiB echo transactions, concurrency 32. |
| ACL deny | Fresh HTTP at concurrency 32; expected Go 407 versus Rust 403; no origin access. |

Each trial performs 1,000 warmup operations, synchronizes workers, then measures 5,000 operations. Three repetitions are aggregated as median throughput and median per-trial p50/p95/p99, with min/max ranges. These percentiles are not pooled across trials. The fixed request budget bounds ephemeral-port churn. Fresh HTTP operations wait for server EOF after validating the full response, and matched-profile origins close each upstream explicitly. A read-only macOS port-pressure guard waits for TIME_WAIT expiry between trials when worst-case headroom is insufficient; no kernel settings are changed. Failed attempts are retained and never silently retried into the same comparison. Samples can be short, especially for reused connections; this is a correctness-checked local screen, not sustained capacity, an open-loop latency distribution, or a soak test.

Matched HTTP profiles disable Go's upstream connection pool because Rust does not implement one. The native-pooling row leaves Go's normal pool settings enabled; the distinction must remain visible. Direct-origin baselines are included for nine data-path scenarios. Direct reused HTTP has one connection per worker, whereas the matched proxies still open a new upstream per HTTP request.

## Measurement boundaries

- Proxy runtimes: four Tokio workers / `GOMAXPROCS=4`. Origin and driver: two Tokio workers each. All processes share one machine and its scheduler/network stack.
- Real compiled ACL, fixed local DNS and test-only loopback allowance. No external DNS latency, inbound TLS/mTLS, CRL checking, proxy chaining, MITM, large ACLs or real WAN traffic.
- All sockets use TCP_NODELAY on the Rust driver/origin. Successful HTTP body lengths and bytes are checked; echo bytes are checked after each transaction. Expected denies count as successful policy operations, not upstream errors.
- Fresh HTTP latency includes downstream connection, authorization/DNS, upstream connection, complete response and server EOF. Fresh CONNECT includes handshake plus an echo. Reused CONNECT measures echo transactions after warmup; it does not reevaluate the ACL on each payload.
- Throughput uses successful measured operations divided by wall time from the synchronized start through final completion. Closed-loop workers introduce coordinated omission under stalls; do not interpret p99 as an offered-load SLO.
- Payload MiB/s counts upload + response bytes (both directions for echo), excluding framing. It is not network wire bandwidth.
- CPU figures cover process lifetime including startup/warmup/teardown. Linux executed-process RSS is VmHWM read before shutdown, including startup/warmup/measurement but excluding later teardown; raw wait4 RSS is retained only as diagnostic evidence because of its inherited-launcher floor. They are not steady-state RSS, allocation counts or CPU solely during the timed window. Origin/driver resources are saved to reveal harness limits.
- Logging disabled means request logs are filtered before formatting; startup readiness is still logged. INFO logs use each implementation's own buffering/format, to files on this machine; they are not equal-byte log workloads.
- Treat differences within run-to-run ranges cautiously. Report per-scenario results, never a single combined speedup across unlike workloads. Broaden to time-based load, independent machines, longer samples, representative policy/TLS settings and profiling before setting production budgets.

## Isolated Linux run

The manual `Performance evaluation` workflow checks out the same pinned Go sources and runs the complete matrix on its own Ubuntu runner. Launch with `gh workflow run perf.yml --ref main`. Its `performance-evidence` artifact contains all raw trials, process logs/configs, report and chart. A completed evaluation may contain invalid trials; inspect `status`, `comparison_valid`, `valid_trials` and errors before interpreting any rate. `report.py <results.json>` refuses incomplete runs and labels invalid comparisons.

The first Mac attempts are retained as failed diagnostics: fresh-connection rows developed extreme variability, Rust returned an unexpected 502 in one attempt, and later Go/Rust operations timed out in payload/EOF phases. The exact cause remains unresolved; do not promote those partial attempts into a ranking or blame either implementation from that evidence alone. Waiting for EOF and monitoring TIME_WAIT pressure did not eliminate the problem. No kernel settings were changed.

Recorded first results and limitations: [docs/perf/README.md](../../docs/perf/README.md). The validated screen uses `--requests 1000` (200 warmup requests); the default 5,000-operation evaluation exposed failures and remains a separate stress result. The Linux proxy VmHWM correction leaves unavailable driver RSS marked as such rather than substituting inherited wait4 memory.

## Failure qualification

The driver now stops issuing work across all workers after the first measured failure, finishes already-started operations, and records `unmeasured_operations`. Every accepted trial must account for the entire request budget with no errors or skipped operations. A 120-second wall watchdog bounds each driver process; shutdown has a separate 10-second bound. `--trial-timeout` can reduce the driver deadline, and `--cooldown` records an explicit pause between trials. Neither retries failed measurements.

Read-only Linux telemetry is captured before/after the driver and after proxy/origin cleanup, plus once per second in each `.telemetry.jsonl` file: TCP/IP and TcpExt counters, socket/TIME_WAIT counts, ephemeral range/reuse settings, available conntrack counts/limits, CPU ticks/pressure/throttling and the benchmark processes' memory/thread/context-switch status. Missing kernel interfaces are recorded as unavailable, never guessed. Namespace-wide counters include unrelated runner activity and are diagnostic evidence, not exact per-proxy packet accounting. Sampling changes the measurement envelope; qualification runs must not silently replace earlier screening numbers.

Run `cargo build --release --locked -p egress-proxy-core --example perf_io` and `python3 tools/perf/test_harness.py` to exercise a genuinely stalled child and a blackhole TCP origin. These checks prove the supervisor reaps timed-out children and the driver bounds a failing 1,000-operation workload while accounting for skipped operations. Normal CI runs them on Linux/macOS.

`--guard-conntrack` is an opt-in Linux control: it waits for the exposed flow table to have space for the worst-case trial TCP legs plus a safety margin. It changes no settings, does not retry measurements, records every wait/headroom observation, and fails explicitly if counters are unavailable or headroom does not recover within 180 seconds. The workflow's `guard_conntrack` input enables it. This pacing must remain visible when interpreting results. Use `python3 tools/perf/diagnose.py <results.json>` to extract failure counters without assigning a speculative cause. See [captured saturation evidence](../../docs/perf/2026-12-09-saturation-diagnostic/README.md).

[Completed conntrack-headroom control](../../docs/perf/2026-12-09-conntrack-control/README.md): 99/99 valid 5,000-operation trials, zero errors, identical binaries and unchanged kernel limits, with 205 seconds of explicit waits. This diagnoses the captured Linux failures as host flow-table saturation. It does not diagnose earlier Mac failures or qualify sustained production throughput.

## Fixed-rate time-based qualification

`open-loop.json` adds fresh HTTP 1 MiB responses at 500 and 1,000 offered requests/s, eight active slots, 15-second measured windows and three-second warmup, three repetitions each for Go, Rust and direct origin (18 trials). Run the workflow with `profile=open-loop` and `guard_conntrack=true`, or pass `--matrix tools/perf/open-loop.json` to the runner on Linux. The count-based profile remains separate.

A dedicated arrival thread schedules from fixed intended times independently of completions. Each arrival immediately acquires a bounded concurrency slot or becomes an overload drop; arrivals at least one period late become scheduler misses without a catch-up burst. Planned arrivals equal admitted + overload drops + scheduler misses + unissued work. Admitted requests equal successes + errors. Errors stop new issuance, in-flight requests have ten-second deadlines, and the supervisor retains its wall deadline. No unbounded request queue is created; phase observations are capped at one million arrivals.

Successful end-to-end latency starts at intended arrival; service latency starts at actual dispatch. Both describe completed requests only and must be read alongside losses. Completion throughput includes the full measurement window and subsequent drain. Warmup accounting is retained separately. A complete measurement may contain drops, while any scheduler misses make the nominal offered-load comparison generator limited. Processes still share a host and CPU: this phase does not establish independent-host capacity or production budgets. The slow-origin process check verifies that offered work continues while completions stall and that loss accounting stays exact.

## Larger policy qualification

`acl.json` evaluates one default enforce rule with 1, 1,000 and 10,000 domain globs, each with allow and deny requests, at 500 intended arrivals/s for ten seconds after two seconds of warmup. Three repetitions for Go/Rust yield 36 trials. Entries preceding `origin.test` alternate exact hosts and label wildcards beneath example.com; the allowed origin is last in the input. Denies target absent `blocked.test` and retain the expected Go 407 / Rust 403 distinction. This varies entries within a rule, not service/identity cardinality; it does not force either compiled engine to scan in input order.

Both adapters receive the same generated list. Each trial retains its JSON and SHA-256, and Rust uses that identical list in its startup TOML; Go compiles it with the pinned upstream ACL engine. Existing cases default to the original one-entry policy. Proxy readiness duration includes process startup, file loading, compilation and readiness polling at ten-millisecond intervals, so it is not an isolated compilation microbenchmark. RSS/CPU retain their existing lifetime boundaries. Run `gh workflow run perf.yml --ref main -f profile=acl -f guard_conntrack=true`. All other co-located/fixed-DNS/no-TLS limitations remain.

## Slow-origin qualification

`slow-origin.json` adds a 100 ms delay after the origin reads each request and before it sends response headers. Two fixed rates (20/s and 100/s), four active slots, 1 KiB responses, ten-second windows, two-second warmup and three repetitions across Go/Rust/direct yield 18 trials. The lower rate should need about two active slots; the higher rate requires roughly ten, exceeding the driver's four slots. The latter deliberately measures admission loss alongside completed-only latency, rather than treating drops as proxy errors. Real scheduler misses remain explicit.

The origin delay is asynchronous, HTTP-only, capped at 1,000 ms and defaults to zero for previous workloads. It models upstream response latency; it does not model a slow reader, a slow upload, WAN packet loss or independent hosts. The existing slow-origin integration check now launches the actual compiled origin with a 50 ms delay and proves that 100 offered arrivals are accounted for while a single active slot causes drops. Use workflow `profile=slow-origin` with `guard_conntrack=true`.

## Inbound mutual TLS

`mtls.json` pairs plaintext and mTLS for fresh/reused HTTP (1 KiB) and fresh/reused CONNECT (64 KiB echo), concurrency eight, 1,000 measured operations after 200 warmup, three repetitions on Go/Rust (48 trials). Run workflow `profile=mtls` with `guard_conntrack=true`. This first TLS phase is a bounded closed-loop screen; it does not establish time-based or independent-host TLS capacity.

The runner generates a short-lived ECDSA P-256 CA/server/client fixture once per run using Go's standard crypto library. Both proxies receive the same certificates, validate client chains, require a certificate and derive ACL role from verified client CN payments. A service enforce rule allows origin.test; the default rule denies. Go's native optional-client-cert setting is explicitly strengthened to RequireAndVerifyClientCert to match Rust's required mTLS. Both servers disable session resumption. The Rust driver pins TLS 1.3, X25519, TLS_AES_128_GCM_SHA256 and HTTP/1.1 ALPN, verifies negotiated version/cipher/ALPN, validates the server chain/name, and counts full TLS connections. Fresh rows must report warmup+measured handshakes; reused rows must report one per worker. Certificate parsing is once per driver process outside request timing.

Each mTLS trial first probes allowed payments, a trusted denied other identity with a spoofed role header, and missing/untrusted certificates. The gates run outside latency timing but inside proxy lifetime resource measurements. Only run-generated test keys are in the CI artifact; their certificates expire after 24 hours and are never production trust material. Public certificate fingerprints are retained in raw JSON; no generated keys are committed.

For these paired rows HTTP timing ends at the complete validated body, excluding server EOF/close_notify on both transports. This avoids conflating TLS shutdown behavior with body/handshake latency; earlier EOF-based screens remain separate. CONNECT timings retain the stated handshake/echo boundary. Reused rows start after warmup has established authenticated connections/tunnels. The shared driver boxes plain/TLS I/O uniformly, so use same-run controls rather than treating archived driver revisions as identical. Upstream traffic remains plaintext; DNS remains fixed/test-local. CRL checking, TLS resumption, WAN and real DNS are not measured here.

## Time-based inbound mTLS

`mtls-open-loop.json` adds fixed-rate fresh HTTP (1 KiB) and CONNECT (64 KiB echo) at 200/s and 1,000/s, each with plaintext/mTLS controls, eight active slots, ten-second windows after two-second warmup and three Go/Rust repetitions (48 trials). Use workflow `profile=mtls-open-loop` with `guard_conntrack=true`. It retains the same authentication gates, fixed TLS profile, verified-body boundary and resumption-disabled policy as the counted TLS screen.

Planned arrivals remain independent of completions. Every measurement retains overload drops, scheduler misses, unissued work and completed-only intended-arrival/service latency. Successful warmup admissions plus measured admissions must equal actual TLS handshakes in each valid fresh-connection trial. A scheduler miss limits the nominal offered-rate comparison even with zero request errors. This extends the co-located qualification envelope; independent-host sustained capacity, CRLs, real DNS and production budgets remain open.

## Client CRL qualification

`mtls-crl.json` pairs CRL-disabled controls with signed client CRLs containing 1, 1,000 and 10,000 entries for fresh HTTP (1 KiB) and CONNECT (64 KiB echo), all at 200 intended arrivals/s, eight active slots, ten-second windows after two-second warmup, three Go/Rust repetitions (48 trials). Use workflow `profile=mtls-crl` with `guard_conntrack=true`.

Both implementations load the same CRL files at startup through their native verifiers: pinned Go SetupCrls/VerifyConnection and Rust WebPkiClientVerifier. The regular timed payments certificate is not revoked. A second trusted certificate has the same allowed CN payments but serial 6, listed in every CRL. Each trial adds a fifth authentication gate: this certificate must succeed in the disabled control and fail before HTTP with CRL checks enabled, in addition to the existing identity/trust probes. The same-run on/off comparison prevents an ACL denial from masquerading as revocation enforcement.

CRLs are signed by the shared client CA, valid for twelve hours and fingerprinted in raw data; exact files/configurations remain in the artifact. Startup-to-ready time and lifetime CPU/RSS include CRL loading, while timed handshakes exercise serial lookup on an unrevoked client. Existing fixed TLS profile, disabled resumption, body/echo validation and loss accounting remain. This phase does not measure periodic CRL refresh, expired/unknown status, intermediate/multiple issuers or independent-host capacity.

## Paced body readers and uploads

`slow-peer.json` pairs unpaced and paced bodies for an 8 MiB download and an 8 MiB upload (1 KiB reply), each over plaintext/mTLS, four active slots and two intended arrivals/s. Ten-second windows after two-second warmup with three Go/Rust repetitions produce 48 trials. Run workflow `profile=slow-peer` with `guard_conntrack=true`.

Paced cases pause asynchronously for one requested millisecond between validated 32 KiB reads, either in the downstream driver or in the origin consuming uploads. Paced receivers request a 128 KiB socket receive buffer; actual kernel buffer/window sizes and timer wake-up may differ. Controls keep ordinary reads/default receive buffers. This combines read pacing and receive-buffer configuration, not a pure timer-cost microbenchmark. Every byte is still verified; responses to uploads begin only after the origin validates the full request. Existing ten-second operation deadlines, admission accounting and authentication/handshake gates remain.

This exercises complete-body handling with a slow consumer rather than an initial header delay. Large bodies plus a bounded receive-buffer request encourage TCP flow control; they do not alone prove a specific backpressure event on every request. There are only 20 planned measured operations per trial, so tail percentiles are sparse and cannot set SLOs. Report intended/completed counts and lifetime proxy resources, and keep origin/driver memory separate. This remains a co-located screen, not a WAN or sustained capacity result. Pacing defaults to zero and is capped at 20 ms; earlier workloads retain ordinary reads.

## Buffered TLS write control

The first slow-peer Linux run retained two mTLS upload timeouts (one measured, one warmup). See [the diagnostic](../../docs/perf/2026-12-10-slow-peer-diagnostic/README.md). The driver omitted explicit flushes between buffered TLS writes and response reads. A deterministic bounded-buffer HTTP/echo regression fails before the fix and passes with it; normal CI now runs that example test. Requests, CONNECT headers and echo payloads are explicitly flushed, without raising deadlines or altering proxy code. Unknown handshake counters from a failed warmup stay null rather than becoming a fabricated zero.

`--tls-fixtures <prior-artifact>/tls` reuses the original generated test PKI for a matched control. The workflow's optional `reuse_tls_fixture_from_run` input downloads an existing same-repository evaluation artifact and supplies that directory; it requires read-only Actions access. All native trust/authentication gates still run, and expired fixtures fail instead of being silently regenerated. Compare proxy binary hashes, exact matrix and public fixture hashes before interpreting the control. Keep original failures and control results separate.

## Native DNS path qualification

`dns.json` pairs the existing fixed test resolver with Go net.DefaultResolver and Rust's production SystemResolver/Tokio lookup_host path for fresh HTTP (1 KiB) and CONNECT (64 KiB). Both modes use the same compiled ACL hostname `127.0.0.1.sslip.io` and the same local origin. The [nip.io/sslip.io service](https://nip.io/) maps embedded-address hostnames; the runner requires both compiled native resolver probes to return only 127.0.0.1 before each native trial. Unexpected/unavailable answers fail instead of silently reverting to the fixed resolver. Proxy destination/IP authorization and validated-address dialing remain unchanged; the existing test-only loopback allowance is still explicit.

The first bounded phase uses 20 intended arrivals/s, eight active slots, ten-second windows after two-second warmup and three Go/Rust repetitions (24 trials), limiting load on the public DNS dependency. Normal OS/recursive caches are not modified or bypassed. This measures the configured native resolver path including cache behavior, not guaranteed uncached wire latency or one DNS packet/request. Probes warm caches before normal warmup and their recorded process wall times are not request latency. No resolver/hosts-file settings, kernel limits or production proxy source are changed. A public-service or DNS rebinding-policy failure remains an incomplete evaluation rather than an invented ranking. Use workflow `profile=dns` with `guard_conntrack=true`.

## Minute-scale plaintext/mTLS qualification

`sustained.json` extends the previously full-delivery 200/s fresh HTTP (1 KiB) and CONNECT (64 KiB) cases to 60-second measurement windows after five-second warmup, keeping eight active slots, paired plaintext/inbound mTLS and three Go/Rust repetitions (24 trials). Each trial plans 12,000 measured and 1,000 warmup operations. All authentication, complete-byte, arrival/loss, handshake and resolved-IP gates still apply. This is a longer co-located exposure, not independent-host capacity or a production soak.

Use workflow `profile=sustained` with `guard_conntrack=true`. This profile has a 40-minute job bound for its roughly 26-minute minimum measurement/warmup budget plus builds, cleanup and explicit headroom waits; other profiles retain 20 minutes. Each driver retains the 120-second watchdog and bounded operation/drain deadlines. The existing one-second process telemetry records VmRSS/VmHWM for proxy, origin and driver separately. Inspect coverage, warmup/measurement boundaries and within-window resource variability before proposing any regression budget; endpoint RSS changes alone cannot prove a leak. No budget is set by adding the matrix.

### Sampled memory evidence

Run `python3 tools/perf/resources.py <artifact>/results.json` on a finished artifact alongside its original `*.telemetry.jsonl` files. The extractor writes `resources.json` and `resources.md`, retaining each role's RSS/high-water/thread samples, elapsed sampling positions, source-file hashes, sample spans/gaps and missing counts. Workflow runs generate it automatically; older artifacts can be processed locally without rerunning measurements. Missing and empty telemetry files have separate reasons in both reports. The JSON preserves trial validity and sampler errors even when no samples were written. Malformed or non-increasing sample times fail extraction.

These samples cover driver lifetime including warmup, without exact measurement-phase markers. Sampled RSS maxima may miss brief peaks; executed-process VmHWM remains the recorded lifetime high-water method, with Linux counter accuracy limits. Neither a first/last difference nor a short flat sequence establishes a memory leak, steady-state bound or production budget. The extractor is offline and changes no timed proxy/driver behavior. It also records sampled VmHWM decreases and final reported peaks below earlier sampled VmHWM. Linux documents these RSS/HWM counters as inaccurate ([proc_pid_status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)); raw values are retained rather than silently replaced with a synthesized peak.
