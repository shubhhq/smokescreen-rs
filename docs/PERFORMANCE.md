# Performance approach

The core streams bodies with Hyper/Tokio backpressure. It does not collect payloads, create an OS thread per connection, or parse configuration on requests. Exact ACL names use hash lookup; wildcard patterns and the PSL boundary compile once at startup. Canonical lowercase ASCII hosts borrow the request text. Reload uses an immutable ArcSwap snapshot once per request. Limits include in-flight CONNECT tunnels, not just HTTP connections.

Metrics use fixed-cardinality relaxed atomic counters. HTTP I/O preserves vectored writes; the usual single Connection-header case strips nominated headers without allocating a token list. TCP_NODELAY is enabled on proxy sockets. A bounded logging worker keeps normal stdout I/O off Tokio workers; the 1,024-line queue applies backpressure when full rather than dropping policy decisions or growing without bound. Only the policy decision logs at INFO; response detail is DEBUG.

These are design choices, not evidence that the rewrite is faster than Go.

## Reproduce the local baseline

```sh
cargo run --release -p egress-proxy-core --example bench_local --locked -- 5000 16 65536
```

Arguments are request count, concurrency and response payload bytes. The harness runs a local origin and a test-only local-address policy, compares direct requests with proxied requests, checks every status/body length and prints JSON. Worker count is bounded and response allocations are reused. Both cases create fresh TCP connections with TCP_NODELAY; proxy requests therefore include an extra connection and HTTP parsing/forwarding.

One illustrative run on 2026-12-09, Apple M4 (10 cores, 16 GiB), macOS 27.2.1, rustc 1.100.1, release build:

| Case | Requests/s | Response MiB/s | p50 | p95 |
| --- | ---: | ---: | ---: | ---: |
| Direct | 26,510 | 1,657 | 514 μs | 1,125 μs |
| Proxy | 14,227 | 889 | 1,108 μs | 1,250 μs |

This is a short localhost sanity baseline, not a sustained capacity claim, regression threshold or comparison with goproxy. The example has no tracing subscriber, TLS, external DNS, service ACL lookup or connection pool; all byte counters and timeout wrappers remain active. The client/origin share the same process/runtime as the proxy. Scheduling, port reuse, CPU load and OS network behavior affect results. Preserve the JSON and environment when comparing revisions.

## Before making a speed or production-capacity claim

Use separate load-generator/origin processes, representative body sizes/concurrency, warmup and sustained sampling. Profile CPU/allocations/RSS and p99 under slow peers, real DNS, mTLS, CRLs, policy size and production logging settings. Compare the same Go deployment on the same machine and workload. Then set measured budgets.

Upstream connection pooling is deliberately pending: key reuse by authenticated identity, immutable policy revision and validated endpoint before measuring its effect. Do not introduce DNS caches or bypass revalidation just to improve benchmark results.
