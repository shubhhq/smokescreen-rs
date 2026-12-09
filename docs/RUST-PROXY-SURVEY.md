# Rust alternatives to goproxy

Research date: 2026-12-09. This is an API/source review, not a benchmark or an exhaustive security audit.

## Finding

No verified literal drop-in replacement for Go's `elazarl/goproxy` or Stripe's fork was identified. Go handler/transport APIs must be rewritten in Rust. A Rust proxy can preserve the HTTP proxy protocol used by clients, but Smokescreen compatibility additionally requires its ACL, client identity, DNS/IP validation, timeout, configuration and operational behavior.

**Hudsucker is the closest functional analogue** if the need is programmable HTTP(S) forwarding, request/response interception and MITM. For Smokescreen, secure dialing is the deciding integration issue.

| Candidate | Relevant capabilities | Fit for this project |
| --- | --- | --- |
| [Hudsucker](https://github.com/omjadas/hudsucker), 0.25.0 | Request/response/error hooks, CONNECT interception decisions, TLS MITM, WebSocket message hooks, custom HTTP connector | Closest goproxy analogue. Raw CONNECT passthrough bypasses the HTTP connector; needs adaptation for one consistent DNS/IP enforcement path. |
| [http-mitm-proxy](https://docs.rs/http-mitm-proxy/latest/http_mitm_proxy/), 0.18.0 | HTTP(S) interception, dynamic certificates, service-based request/response customization, SSE and raw WebSocket traffic | Useful for interception tooling; no Smokescreen policy compatibility was established in this review. |
| [Rama](https://ramaproxy.org/) | Composable network services, HTTP/HTTPS/SOCKS proxies, TLS, DNS, connectors and middleware | Broader framework worth a focused prototype; greater integration scope than a direct goproxy-shaped library. No claim that its default setup implements Smokescreen policy. |
| [Hyper](https://hyper.rs/) + [Tokio](https://tokio.rs/) | HTTP protocol engine and async transport primitives | Building blocks rather than a goproxy replacement. Allows explicit control over validation, socket dialing and streaming, with more proxy behavior owned by this project. |

## Hudsucker details

The [HttpHandler interface](https://docs.rs/hudsucker/0.25.0/hudsucker/trait.HttpHandler.html) can modify requests and responses or return a local response, and can decide whether to intercept CONNECT/TLS. The [builder](https://docs.rs/hudsucker/0.25.0/hudsucker/builder/struct.ProxyBuilder.html) accepts a custom HTTP connector.

Source reviewed at [7b7baf3c528f7fcaa9cb7d03f3a7d84d5250eb9a](https://github.com/omjadas/hudsucker/tree/7b7baf3c528f7fcaa9cb7d03f3a7d84d5250eb9a), whose manifest declares 0.25.0. In [`src/proxy/internal.rs`](https://github.com/omjadas/hudsucker/blob/7b7baf3c528f7fcaa9cb7d03f3a7d84d5250eb9a/src/proxy/internal.rs#L169), `process_connect` calls `TcpStream::connect(authority.as_ref())` in passthrough paths, including when TLS interception is declined. These calls do not pass through `with_http_connector`.

Consequently, a hook that resolves a hostname and checks its addresses, followed by passthrough dialing of that hostname, does not by itself pin the subsequent connection to an already validated address. This is an integration gap for Smokescreen's model, not a claim that Hudsucker promises SSRF prevention or has a confirmed vulnerability.

Options if adopting Hudsucker:

1. Add a pluggable raw tunnel dialer and use the same validating/pinning dialer for HTTP, CONNECT and any WebSocket outbound paths.
2. Test that denied IPs, mixed DNS answers and changed DNS answers never result in a forbidden connection.
3. Verify request context/identity propagation, timeouts, cancellation, middleware ordering and CONNECT success/error behavior before claiming parity.

## Initial direction

Start with a small Hyper/Tokio core plus an independent policy crate to establish tested security invariants. Keep the transport replaceable. Prototype Hudsucker with an injectable tunnel dialer, and Rama with a validating connector, before expanding transport/interception features. Reuse an existing framework if those experiments satisfy the same tests and reduce maintenance cost.
