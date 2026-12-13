# Migrating from Go Smokescreen

Validate a [Go YAML file](../config.example.yaml) from the directory where you normally start the proxy. Relative ACL and TLS paths use the working directory. Native `--config` TOML paths remain relative to the TOML file.

```sh
cargo run --locked -p smokescreen-rs -- --config-file config.example.yaml --check
```

The example denies anonymous traffic. Configure mTLS for its named services. Without TLS, anonymous access requires both `allow_missing_role: true` and a matching default rule. A successful check validates the files only.

| Go input | Supported behavior |
| --- | --- |
| Listener and ACL | `ip`, `port`, `acl_file`, `allow_missing_role`, `deny_ranges`. The CLI accepts `--listen-ip`, `--listen-port`, `--egress-acl-file` and repeatable `--deny-range`. An ACL file is required. |
| Timeouts | `connect_timeout` (or `--timeout`), `idle_timeout`, `read_header_timeout`, `exit_timeout`. Integer h, m, s and ms components must total whole seconds. Only exit timeout can be zero. |
| mTLS | `tls.cert_file`, optional `key_file` for a separate key, one `client_ca_files` entry and at most one `crl_files` entry. CLI bundle and CA flags must be paired. Client certificates are mandatory on TLS listeners. |
| ACLs | [v1](../acl.example.yaml) and v2 service/default rules, projects, actions and global lists. v2 accepts `allow[].domains` and `deny`. Service and global denies take priority in v2. MITM, chaining and v2 per-entry options are unsupported. |

CLI overrides persist across SIGHUP. Deny ranges accumulate. Unknown settings fail validation. Rust defaults to loopback port 4750, permits destination ports 80 and 443, rejects numeric targets even when listed, and retains its connection and lifetime limits. A v2 service allow overlapping a global deny is denied at runtime. Strict Go validation can reject that policy at load time.

## Same-input comparison

In Go mode, **47 of 51 cases matched** (38/41 ACL and 9/10 wire). Both implementations accept the pinned Go runtime YAML and v2 ACL sample. Wire tests compare status, successful payload and origin admission using local origins. They exclude error text and incidental headers.

Go mode returns HTTP 407 for local denials and CONNECT without a port. Native TOML mode retains 403 and 400 respectively. The wire suite exercises both modes.

## Documented differences

| Cases | Go | Rust | Boundary |
| --- | --- | --- | --- |
| Uppercase/Unicode ACL configuration (2) | Rejects non-normalized entries | Compiles canonicalizable entries | Deliberate configuration normalization difference. |
| Numeric host passed to an open ACL (1) | v1 `ACL.Decide` assumes caller validation and allows | Application policy rejects before ACL lookup | An ACL-layer comparison, not evidence that the Go proxy permits private destinations. |
| CONNECT half-close (1) | Initial echo only | Initial echo and origin tail after client FIN | Smokescreen's InstrumentedConn selects goproxy's non-TCP copy branch, which closes the entire upstream on client EOF. Rust preserves the opposite direction. |

## Reproduce

With Go 1.26, stable Rust and Python 3.9+ installed, use clean source checkouts:

```sh
git clone https://github.com/stripe/smokescreen.git /tmp/smokescreen-compat-go
git -C /tmp/smokescreen-compat-go checkout --detach dfc1430b2d14ecbe2624d1805314ec34deaa320f
git clone https://github.com/stripe/goproxy.git /tmp/smokescreen-compat-goproxy
git -C /tmp/smokescreen-compat-goproxy checkout --detach 96784eea89f8aa308c0a95ad82959aa5aceca96c
python3 tools/compat/check.py /tmp/smokescreen-compat-go /tmp/smokescreen-compat-goproxy
```
