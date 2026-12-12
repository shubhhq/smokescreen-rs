#!/usr/bin/env python3
"""Compare shared ACL and wire corpora with clean, pinned upstream checkouts."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

SMOKESCREEN_PIN = "dfc1430b2d14ecbe2624d1805314ec34deaa320f"
GOPROXY_PIN = "96784eea89f8aa308c0a95ad82959aa5aceca96c"
ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "crates/smokescreen/tests/fixtures"


def run(args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def verify(path, pin):
    path = path.resolve()
    sha = run(["git", "-C", str(path), "rev-parse", "HEAD"], capture_output=True).stdout.strip()
    if sha != pin:
        raise RuntimeError(f"expected upstream {pin}, got {sha}")
    if run(["git", "-C", str(path), "status", "--porcelain"], capture_output=True).stdout:
        raise RuntimeError(f"upstream checkout must be clean: {path}")
    return path


def results(path, mode):
    rows = {}
    for line in path.read_text().splitlines():
        fields = line.split("\t")
        case = fields[0]
        if case in rows:
            raise RuntimeError(f"duplicate result: {case}")
        if mode == "acl":
            _, result, project = fields
            rows[case] = {"result": result, "project": project}
        else:
            _, status, body, origin = fields
            if origin not in ("true", "false"):
                raise RuntimeError(f"invalid origin flag: {origin}")
            rows[case] = {"status": int(status), "body": bytes.fromhex(body).decode(), "origin": origin == "true"}
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("smokescreen", type=Path, help=f"clean checkout at {SMOKESCREEN_PIN}")
    parser.add_argument("goproxy", type=Path, help=f"clean checkout at {GOPROXY_PIN}")
    args = parser.parse_args()
    upstream = verify(args.smokescreen, SMOKESCREEN_PIN)
    goproxy = verify(args.goproxy, GOPROXY_PIN)
    with tempfile.TemporaryDirectory(prefix="smokescreen-compat-") as temp:
        temp = Path(temp)
        for source in (ROOT / "tools/compat").glob("*.go"):
            shutil.copy(source, temp / source.name)
        # Exact dependency versions come from pinned upstream go.mod. Retain its
        # checksums; the adapters add only standard-library imports of their own.
        shutil.copy(upstream / "go.sum", temp / "go.sum")
        with (temp / "go.sum").open("a") as out:
            out.write((goproxy / "go.sum").read_text())
        (temp / "go.mod").write_text("module smokescreen-compat\n\ngo 1.26.0\n\nrequire github.com/stripe/smokescreen/v2 v2.0.0\n")
        # A caller's ambient HTTP(S)_PROXY must not turn local fixture traffic
        # into an external request. Both adapters use only loopback origins.
        env = {key: value for key, value in os.environ.items() if key.lower() not in ("http_proxy", "https_proxy", "all_proxy")}
        env["GOWORK"] = "off"
        run(["go", "mod", "edit", f"-replace=github.com/stripe/smokescreen/v2={upstream}", f"-replace=github.com/stripe/goproxy={goproxy}"], cwd=temp, env=env)
        # Use the upstream working directory so both binaries resolve the
        # sample's relative ACL path exactly as written.
        cmd = upstream / "cmd"
        sample = "testdata/config.yaml"
        run(["go", "run", "-mod=vendor", "./check_config", sample],
            cwd=cmd, env=env, stdout=subprocess.DEVNULL)
        run(["cargo", "run", "--locked", "--manifest-path", str(ROOT / "Cargo.toml"),
             "-p", "smokescreen-rs", "--", "--config-file", sample, "--check"],
            cwd=cmd, env=env)
        print("PASS: Go and Rust accepted the upstream runtime YAML and v2 ACL")
        rust_outputs = {}
        for mode in ("acl", "wire"):
            with (temp / f"go-{mode}.tsv").open("w") as out:
                run(["go", "run", "-mod=mod", ".", mode, str(FIXTURES / f"{mode}.json")], cwd=temp, env=env, stdout=out)
            rust_outputs[f"SMOKESCREEN_RUST_{mode.upper()}_RESULTS"] = str(temp / f"rust-{mode}.tsv")
        run(["cargo", "test", "-p", "smokescreen-rs", "--locked", "--test", "compatibility", "--test", "wire_compatibility"], cwd=ROOT, env=dict(env, **rust_outputs))
        for mode in ("acl", "wire"):
            corpus = json.loads((FIXTURES / f"{mode}.json").read_text())
            for implementation in ("go", "rust"):
                actual = results(temp / f"{implementation}-{mode}.tsv", mode)
                expected = {case["id"]: case[f"expected_{implementation}"] for case in corpus["cases"]}
                if actual != expected:
                    differences = {key: {"actual": actual.get(key), "expected": expected.get(key)} for key in actual.keys() | expected.keys() if actual.get(key) != expected.get(key)}
                    raise RuntimeError(f"{implementation} {mode} mismatches: {json.dumps(differences, indent=2)}")
            common = sum(c["expected_go"] == c["expected_rust"] for c in corpus["cases"])
            print(f"PASS: {len(corpus['cases'])} {mode} cases, {common} common, {len(corpus['cases']) - common} documented differences")
        print(f"Pins: Smokescreen {SMOKESCREEN_PIN}, goproxy {GOPROXY_PIN}")


if __name__ == "__main__":
    main()
