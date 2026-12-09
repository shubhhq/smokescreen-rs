# Differential behavior fixtures

The shared JSON corpora in `crates/smokescreen/tests/fixtures` contain independent expected Go and Rust outcomes. `compatibility.rs` and `wire_compatibility.rs` check the Rust side during ordinary workspace tests. The adapters in `tools/compat` call the actual pinned Go packages; they do not implement another ACL or proxy. The differential runner compares both outputs with their expected results and rejects missing/extra cases. Each difference needs an explanation in the corpus.

## Reproduce

With Go 1.26, stable Rust and Python 3.9+ installed, use clean source checkouts:

```sh
git clone https://github.com/stripe/smokescreen.git /tmp/smokescreen-compat-go
git -C /tmp/smokescreen-compat-go checkout --detach dfc1430b2d14ecbe2624d1805314ec34deaa320f
git clone https://github.com/stripe/goproxy.git /tmp/smokescreen-compat-goproxy
git -C /tmp/smokescreen-compat-goproxy checkout --detach 96784eea89f8aa308c0a95ad82959aa5aceca96c
python3 tools/compat/check.py /tmp/smokescreen-compat-go /tmp/smokescreen-compat-goproxy
```

The runner refuses dirty or incorrectly pinned upstream checkouts. It builds adapters in a temporary module with local replacements for both upstreams, pinned dependency versions and upstream checksum files. Go may download build dependencies; fixture traffic uses only local sockets and injected resolvers. Ambient proxy environment variables are removed. The CI `compatibility` job runs the same command on Linux; Linux/macOS workspace jobs run the Rust corpus without Go.

The wire baseline is Smokescreen's `BuildProxy` with a v1 ACL compiled through its native v1-to-v2 conversion, a static test role and explicit local IP/port allowances. Rust uses its real compiled default ACL with a loopback-only test IP wrapper. Both resolve `origin.test` to the local origin and send the same request bytes with dynamic port substitution. HTTP requests arrive in seven-byte writes. Successful response payloads, status codes and origin admission are checked; error payload text, incidental headers and HTTP version strings are outside this corpus. The CONNECT client receives its initial echo before write shutdown, then reads to EOF, making the half-close comparison deterministic.

## Coverage and source evidence

41 ACL cases exercise service/default selection, project attribution, service allow before global deny, deny before global allow, enforce/report/open, label boundaries, normalization, wildcard validation and public suffix boundaries. 10 wire cases exercise request-target authority, chunked uploads, identical/conflicting/invalid Content-Length fields, ACL denials, CONNECT port validation and half-close behavior.

Expectations derive from the pinned [v1 decision ordering and validation](https://github.com/stripe/smokescreen/blob/dfc1430b2d14ecbe2624d1805314ec34deaa320f/pkg/smokescreen/acl/v1/acl.go), [glob matching](https://github.com/stripe/smokescreen/blob/dfc1430b2d14ecbe2624d1805314ec34deaa320f/pkg/smokescreen/acl/v2/glob.go), [Smokescreen request/error handling](https://github.com/stripe/smokescreen/blob/dfc1430b2d14ecbe2624d1805314ec34deaa320f/pkg/smokescreen/smokescreen.go), and [goproxy CONNECT copy branches](https://github.com/stripe/goproxy/blob/96784eea89f8aa308c0a95ad82959aa5aceca96c/https.go). The JSON expectations are checked in rather than generated from either implementation.

PSL assumptions are pinned independently: Rust `psl 2.1.275` in `Cargo.lock`, Go `golang.org/x/net v0.62.0` in the upstream module. Both currently agree on the `s3.amazonaws.com` and `github.io` cases. This does not prove every PSL entry is identical; dependency upgrades must deliberately recheck the corpus.

## Documented differences

| Cases | Go | Rust | Boundary |
| --- | --- | --- | --- |
| Uppercase/Unicode ACL configuration (2) | Rejects non-normalized entries | Compiles canonicalizable entries | Deliberate configuration normalization difference. |
| Numeric host passed to an open ACL (1) | v1 `ACL.Decide` assumes caller validation and allows | Application policy rejects before ACL lookup | An ACL-layer comparison, not evidence that the Go proxy permits private destinations. |
| HTTP/CONNECT ACL denial (2) | 407 | 403 | Error status/payload compatibility is not implemented. |
| CONNECT without a port (1) | 407 invalid-destination denial | 400 invalid target | Both reject before reaching the origin. |
| CONNECT half-close (1) | Initial echo only | Initial echo and origin tail after client FIN | Smokescreen's InstrumentedConn selects goproxy's non-TCP copy branch, which closes the entire upstream on client EOF. Rust preserves the opposite direction. |

Local run: 51 cases, 44 common outcomes, 7 explained differences. This is a bounded foundation, not full compatibility or release qualification. Neon’s broader audit remains pending; timeout/cancellation/reload, TLS identity and DNS pinning are covered by separate local suites rather than this differential corpus. MITM, chaining, direct upgrades, IP classifier parity and operational configuration remain outside this slice.
