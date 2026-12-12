# Migrating from Go Smokescreen

Rust requires a TOML runtime config. The pinned Go sample files gave these results with Rust’s `--check` command.

| Go input | Rust behavior |
| --- | --- |
| `--config-file` and `cmd/testdata/config.yaml` | Both rejected. Use `--config` with a [TOML file](../config.example.toml). |
| `pkg/smokescreen/acl/v1/testdata/acl_sample_config.yaml` | Accepted through `acl_file`. Nonempty MITM and external proxy rules remain unsupported. |
| `cmd/testdata/acl_sample_config.yaml` (v2) | Rejected. Review and translate the policy before migration. |

To reuse a supported [v1 ACL](../acl.example.yaml), replace inline ACL settings with `acl_file = "acl.example.yaml"`. Paths resolve relative to the TOML file. Service roles require [client certificates](../config.roles.example.toml). Without a matching role or default rule, access is denied.

## Same-input comparison

Of 41 ACL and 10 wire cases, **44 matched and 7 differed**. Wire tests compare status, successful payload and origin admission using local origins. They exclude error text and incidental headers.

## Documented differences

| Cases | Go | Rust | Boundary |
| --- | --- | --- | --- |
| Uppercase/Unicode ACL configuration (2) | Rejects non-normalized entries | Compiles canonicalizable entries | Deliberate configuration normalization difference. |
| Numeric host passed to an open ACL (1) | v1 `ACL.Decide` assumes caller validation and allows | Application policy rejects before ACL lookup | An ACL-layer comparison, not evidence that the Go proxy permits private destinations. |
| HTTP/CONNECT ACL denial (2) | 407 | 403 | Error status/payload compatibility is not implemented. |
| CONNECT without a port (1) | 407 invalid-destination denial | 400 invalid target | Both reject before reaching the origin. |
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
