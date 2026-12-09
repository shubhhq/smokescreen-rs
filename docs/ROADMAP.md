# Rewrite roadmap

## 0 — Runnable core (initial commit)

Implemented: HTTP/1 forwarding, opaque CONNECT, policy trait, domain/port ACL, DNS-pinned socket dialing, IP/CIDR denial, streaming, timeouts/capacity, logs, cancellation, CLI and local-socket regression tests.

## 1 — Transport reuse decision and security coverage

- Prototype Hudsucker with an injectable raw CONNECT dialer; compare integration effort with Rama.
- Inject a resolver into the core to deterministically test mixed DNS answers, rebinding, IPv6 and address fallback.
- Test chunked request/response bodies, keep-alive, partial writes, stalled origin/client, parser edge cases, header limits and framing ambiguity.
- Add fuzz targets for authorities, domain patterns and proxy request parsing; verify behavior with independent clients.
- Select explicit IP-registry update strategy and test against IANA special-purpose ranges.
- Separate tunnel idle timeout from absolute lifetime; add orderly draining and Unix SIGTERM handling.

## 2 — Smokescreen application parity

- Define client identity trait and mTLS authentication, including trust roots, certificate validation and revocation requirements.
- Per-role/project ACLs, enforcement/report modes and policy reload.
- Compare versioned Smokescreen YAML and CLI behavior; select a documented compatibility target.
- Structured canonical decisions, metrics and connection accounting.
- Upstream proxy selection and chaining with explicit policy evaluation at each boundary.

## 3 — goproxy customization parity

- Request/response hooks with shared typed context and documented ordering.
- WebSocket forwarding and interception.
- Optional TLS interception with explicit CA/key lifecycle and per-destination decisions.
- Pooling keyed by security context and validated endpoint, HTTP/2 where needed.

## 4 — Release qualification

- Upstream behavioral fixture suite and a published compatibility matrix.
- Load/soak benchmarks and memory/connection resource checks.
- Independent security review, container hardening, release artifacts and supply-chain checks.

No production replacement claim until the required compatibility target and security checks pass.
