# Feature scope and acceptance

The target is equivalent proxy behavior and security boundaries in idiomatic Rust, not a source-level translation of Go interfaces. This milestone implements the forward-proxy and service-ACL foundation. Full upstream parity is still incomplete.

Reference commits: [Smokescreen dfc1430](https://github.com/stripe/smokescreen/tree/dfc1430b2d14ecbe2624d1805314ec34deaa320f) and [Stripe goproxy 96784ee](https://github.com/stripe/goproxy/tree/96784eea89f8aa308c0a95ad82959aa5aceca96c). Rebaseline deliberately; upstream changes do not silently expand the release target.

| Feature | Status | Acceptance evidence / remaining boundary |
| --- | --- | --- |
| HTTP/1 forward proxy and opaque CONNECT | Implemented | Real-socket HTTP and CONNECT tests; CONNECT returns success after dialing. |
| Streaming and backpressure | Implemented | 1 MiB chunked upload, 4 MiB chunked response; origin cannot send the tail until client observes first chunk. |
| DNS/IP enforcement | Implemented | Host authorization before DNS, validation of all answers before any dial, pinned addresses, requested-port enforcement, fallback and resolver timeout tests. |
| Service identity and mTLS | Implemented | Trusted client chain; CN becomes role once per connection. Missing/untrusted certificates, unknown services and spoofed headers covered. |
| Client certificate revocation | Implemented | Optional PEM CRL, strict rustls checks; revoked client rejected and non-revoked client accepted. Trust material changes require restart. |
| Per-service/default ACL and project | Implemented | Missing role uses default or denies; project included in decision logs. |
| Enforce/report/open and global lists | Implemented | Upstream v1 ordering: service allow, global deny, global allow, then action. Report mode never bypasses port/IP checks. |
| Domain normalization and globs | Implemented with differences | Exact hosts hashed; leading subdomain, whole-label and prefix/suffix label wildcards compiled once. IDNA and PSL checks. Config accepts canonicalizable case/Unicode instead of requiring upstream-normalized text. Embedded PSL version follows Cargo.lock. |
| Smokescreen v1 YAML ACL | Supported subset | Services, default, projects, modes, global lists and unsafe cross-PSL flag. Unsupported nonempty MITM/external-proxy settings fail startup. Operational config remains TOML; no v2 policy format. |
| goproxy request/response hooks | Implemented subset | Async ordered hooks, local responses, URI rewrites reauthorized after hooks, shared typed request context. Response hooks apply to errors/local/upstream responses. No Go-style predicate DSL or arbitrary hijack API. |
| Timeouts, capacity and lifecycle | Implemented subset | Separate dial/header/TLS/idle/lifetime limits; tunnel retains connection permit; SIGINT/SIGTERM stop admission, drain to deadline, then cancel tasks. No per-role rate/tunnel quotas or Einhorn socket inheritance. |
| Policy reload | Implemented | SIGHUP compiles off runtime, atomic swap; one immutable policy per request. Invalid or transport-changing reload retains old policy. Existing CONNECT tunnels retain their admission decision. |
| Observability | Implemented subset | Request/identity/project/decision logs, fixed-cardinality Prometheus counters/gauges and upstream wire byte counters. Separate loopback health/metrics listener. Upstream log/metric naming and error payloads are not wire-compatible. |
| Upstream proxy chaining/selection | Pending | Must preserve destination and proxy authorization, identity context, and validated dialing through every path. |
| TLS interception/MITM | Pending | Requires explicit CA lifecycle, certificate cache, inner-request identity/destination validation, and end-to-end tests. Opaque CONNECT already carries TLS/WebSockets without inspection. |
| Direct WebSocket upgrades | Pending | Upgrade forwarding, message hooks and cancellation tests before exposing this path. Requests currently fail explicitly. |
| IP allow overrides and exact IP classifier parity | Pending | Current classifier is conservative; built-in special-use denies cannot be overridden. Numeric IP targets denied by application policy. |
| Connection pooling / HTTP/2 | Pending | No upstream pool. Pooling must key by policy/identity and pinned endpoint; benchmark before and after. No HTTP/2 proxy listener. |
| Upstream CLI/config/auth/PROXY-protocol parity | Pending | CLI only implements --config and --check. Authentication is mTLS or anonymous default ACL; no trusted-header role source, proxy auth or PROXY protocol. |
| Release qualification | Pending | 51 differential ACL/wire fixtures established; broader fixtures, parser fuzzing, sustained load/memory checks, and independent security review pending. See [COMPATIBILITY.md](COMPATIBILITY.md). |

## Implementation boundaries

`egress-proxy-core` owns HTTP, hooks, resolution, validated dialing, streaming and task lifetime. `smokescreen-rs` owns immutable compiled ACLs, certificate identity, configuration, reload and process signals. Neither layer depends on Go or buffers whole request bodies. Hooks deliberately have access to streaming bodies; a custom hook can choose to buffer, but the default path does not.

The transport is still replaceable. Reconsider Hudsucker/Rama when adding interception if it reduces maintenance and can pass the same DNS/policy/streaming tests. No framework migration is necessary for this milestone.

## Next acceptance gates

1. Add upstream-derived behavior fixtures before claiming full v1 ACL/HTTP compatibility; exercise numeric/IDNA authorities, framing ambiguity, partial writes, half-close and slow peers.
2. Add upstream proxy chaining and direct WebSocket forwarding behind the same validated dial boundary.
3. Implement optional MITM with inner/outer authorization and identity tests. Keep it disabled by default.
4. Measure pooling, TLS, logging and ACL-heavy workloads, then set reproducible throughput, tail latency and memory budgets. Never trade correctness for a local benchmark number.
