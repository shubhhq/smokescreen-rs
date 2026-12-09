#!/usr/bin/env python3
"""Create a reviewable matrix report and comparison from a completed run."""
import argparse
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    data = json.loads(args.results.read_text())
    if not data.get("finished_utc"):
        raise RuntimeError("evaluation has not finished; do not report partial trials as complete")
    if data["matrix"].get("kind") == "open-loop":
        from open_loop_report import write_report
        write_report(data, args.results.parent)
        print(args.results.parent / "report.md")
        return
    matrix = data["matrix"]
    expected = sum((2 + int(c["direct_baseline"])) * matrix["repetitions"] for c in matrix["cases"])
    if len(data["trials"]) != expected:
        raise RuntimeError(f"expected {expected} trials, got {len(data['trials'])}")
    lookup = {(r["case_id"], r["implementation"]): r for r in data["summary"]}
    valid = sum(r["valid"] for r in data["trials"])
    errors = sum(r["errors"] for r in data["trials"])
    unmeasured = sum(r.get("unmeasured_operations", 0) for r in data["trials"])
    lines = ["# Go/Rust local performance matrix", "", f"Run: {data['started_utc']} to {data['finished_utc']}. {len(matrix['cases'])} scenarios, {expected} trials; {valid} valid trials; {errors} unexpected operation failures; {unmeasured:,} unmeasured operations. Raw data: [results.json](results.json).", "", f"Rust source `{data['source']['rust_commit']}` (dirty: {data['source']['rust_dirty']}); Go Smokescreen `{data['source']['go_smokescreen']}`, goproxy `{data['source']['go_goproxy']}`. Binary SHA-256 and full environment are in the raw data.", "", "## Protocol and measurement", "", f"Separate proxy, origin and correctness-checking load generator. Each trial: {matrix['warmup_requests_per_trial']:,} warmup + {matrix['requests_per_trial']:,} measured operations; {matrix['repetitions']} repetitions. Proxy workers {matrix['proxy_workers']}, origin/driver workers {matrix['origin_workers']}/{matrix['driver_workers']}. Matched profiles disable Go upstream pooling and close origin connections; native pooling is identified separately. Fresh HTTP includes server EOF; CONNECT reuse measures payload exchanges after admission. Direct rows diagnose harness limits and are in raw data.", "", "This is a fixed-budget, closed-loop localhost screen. Short samples, co-located processes, macOS TCP churn and scheduling affect results. Min/max trial ranges are not confidence intervals. Do not combine different scenarios into one speedup, infer an offered-load SLO from p99, or use these results as sustained production capacity. Real DNS, TLS/mTLS/CRLs, large policies, slow peers, WAN, chaining and soak loads are not measured.", "", "## Throughput and latency", "", "RPS and p99 below are medians of per-trial values. Throughput ranges are min/max across all three trials. A failed trial invalidates that implementation/scenario for ranking; its raw metrics/logs remain available.", "", "| Scenario | Go ops/s [range] | Rust ops/s [range] | Rust/Go | Go p99 µs | Rust p99 µs |", "| --- | ---: | ---: | ---: | ---: | ---: |"]
    if data.get("tls_profile"):
        lines = [line.replace("Fresh HTTP includes server EOF;", "Fresh HTTP ends at the validated body;") for line in lines]
        old = next(line for line in lines if line.startswith("This is a fixed-budget"))
        lines[lines.index(old)] = "This is a fixed-budget, closed-loop localhost screen. Short samples and shared-host scheduling limit generalization; p99 is not an offered-load SLO. This profile measures inbound mTLS and plaintext controls. Real DNS, CRLs, upstream TLS, WAN and sustained capacity remain unmeasured."
        index = lines.index("## Throughput and latency")
        lines[index:index] = ["## Inbound mTLS boundaries", "", "TLS 1.3, X25519, TLS_AES_128_GCM_SHA256, ECDSA P-256 certificates, HTTP/1.1 ALPN; session resumption disabled on client and both servers. The driver validates negotiated version/cipher/ALPN on every TLS connection. The same run-generated CA and client certificate are used for both proxies; hashes are in raw data. Identity comes from the verified client common name, payments, and selects an enforce service rule. Upstream traffic remains plaintext and test-local DNS/IP allowances remain explicit.", "", "Fresh rows include TCP, full mTLS handshake, authorization and complete validated response/echo. HTTP latency stops after the full validated response body for both plaintext and mTLS controls; it excludes server EOF/close_notify. Older screens waited for HTTP server EOF and are separate measurement envelopes. Reused rows retain one authenticated connection per worker after warmup; reused CONNECT measures payload exchanges after admission. The shared driver uses the same boxed I/O interface on both transports.", "", "Every mTLS trial runs authentication probes before timing: payments allowed; another trusted identity denied despite a spoofed role header; missing/untrusted certificates rejected before HTTP. Probe outcomes and actual/expected driver handshake counts are retained per trial. Proxy lifetime CPU/RSS include these probes and startup/warmup/teardown, so they are not TLS-only CPU or timed-window memory. CRL and resumption performance are outside this profile.", ""]
    def rate(row):
        if not row["comparison_valid"]:
            return f"INVALID ({row['valid_trials']}/{row['trials']} valid trials, {row['errors']} errors)"
        lo, hi = row["operations_per_second_range"]
        return f"{row['operations_per_second']:,.0f} [{lo:,.0f}–{hi:,.0f}]"
    def p99(row):
        return f"{row['p99_us']:,.0f}" if row["comparison_valid"] else "—"
    for case in matrix["cases"]:
        go, rust = [lookup[(case["id"], impl)] for impl in ("go", "rust")]
        ratio = f"{rust['operations_per_second']/go['operations_per_second']:.2f}×" if go["comparison_valid"] and rust["comparison_valid"] else "—"
        lines.append(f"| {case['id']} | {rate(go)} | {rate(rust)} | {ratio} | {p99(go)} | {p99(rust)} |")
    linux = data["environment"]["platform"].lower().startswith("linux")
    rss_usable = not linux or all(row.get("proxy_resource", {}).get("rss_method") == "proc-VmHWM-before-shutdown" for row in data["trials"] if row["implementation"] != "direct")
    lines += ["", "## Resource use", "", "Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions on Linux (wait4 on macOS). CPU is median lifetime user+system seconds; it includes startup, warmup and teardown, not just the measured window. Linux wait4 RSS retains an inherited launcher floor and is stored only as raw diagnostic evidence; it is not used for proxy memory comparisons. Origin and driver resources are retained in JSON. These are not allocation counts or steady-state footprints.", "", "| Scenario | Go peak RSS MiB | Rust peak RSS MiB | Go CPU seconds | Rust CPU seconds |", "| --- | ---: | ---: | ---: | ---: |"]
    def rss(row):
        return f"{row['proxy_peak_rss_mib']:.1f}" if rss_usable and row["proxy_peak_rss_mib"] is not None else "unavailable"
    for case in matrix["cases"]:
        go, rust = [lookup[(case["id"], impl)] for impl in ("go", "rust")]
        lines.append(f"| {case['id']} | {rss(go)} | {rss(rust)} | {go['proxy_cpu_seconds_median']:.3f} | {rust['proxy_cpu_seconds_median']:.3f} |")
    if not rss_usable:
        lines += ["", "RSS measurements in this older run are unusable: wait4 retained the launcher's pre-exec memory floor. Raw values are preserved for diagnosis, excluded from all memory comparisons.", ""]
    lines += ["", "## Interpretation and next measurements", "", "Inspect overlapping ranges before interpreting a median ratio. Large fresh-connection tails can reflect localhost TCP resource pressure; a correct response alone does not prove a stable throughput sample. Native Go pooling and matched fresh-upstream profiles answer different questions. INFO logging uses each implementation's own log format/buffering to regular files, not equal-byte log workloads.", "", "Next: diagnose any error phases, repeat unstable rows with isolated/time-based runs and host networking evidence, then use independent load/origin hosts with representative DNS, TLS, ACL sizes and sustained concurrency sweeps. Set regression budgets only after those measurements stabilize. The earlier aborted attempts remain in the artifact directory and are not merged into this run's summary.", "", "## Environment", "", "```text", data["environment"]["platform"], data["environment"].get("hardware", ""), data["environment"].get("os", ""), data["environment"]["go"], data["environment"]["rustc"], "```", ""]
    output = args.results.parent
    (output / "report.md").write_text("\n".join(lines))
    rows = []
    for row in data["summary"]:
        if row["implementation"] == "direct":
            continue
        row = dict(row)
        row["rss_usable"] = rss_usable and row["proxy_peak_rss_mib"] is not None
        row["durations"] = [trial["elapsed_seconds"] for trial in data["trials"] if trial["case_id"] == row["case_id"] and trial["implementation"] == row["implementation"] and trial["elapsed_seconds"] is not None]
        rows.append(row)
    chart = {"cases": matrix["cases"], "summary": rows, "requests": matrix["requests_per_trial"], "repetitions": matrix["repetitions"]}
    fragment = (ROOT / "tools/perf/chart.html").read_text().replace("__DATA__", json.dumps(chart).replace("<", "\\u003c"))
    (output / "go-rust-performance.html").write_text(fragment)
    print(output / "report.md")


if __name__ == "__main__":
    main()
