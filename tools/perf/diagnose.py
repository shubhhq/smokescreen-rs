#!/usr/bin/env python3
"""Extract bounded-trial evidence without assigning a speculative root cause."""
import argparse
import json
from pathlib import Path

COUNTERS = (
    "Tcp.AttemptFails", "Tcp.EstabResets", "Tcp.RetransSegs", "Tcp.OutRsts",
    "TcpExt.ListenOverflows", "TcpExt.ListenDrops", "TcpExt.TCPTimeouts",
    "TcpExt.TCPSynRetrans", "TcpExt.TCPMemoryPressures", "TcpExt.TCPTimeWaitOverflow",
    "TcpExt.TCPAbortOnMemory", "TcpExt.TCPBacklogDrop",
)


def delta(before, after, key):
    a, b = before.get(key), after.get(key)
    return b - a if isinstance(a, int) and isinstance(b, int) and b >= a else None


def values(text):
    return {parts[0]: int(parts[1]) for line in (text or "").splitlines()
            if len(parts := line.split()) == 2 and parts[1].isdigit()}


def maximum(samples, key):
    found = [s.get("network", {}).get(key) for s in samples]
    found = [v for v in found if v is not None]
    return max(found) if found else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    data = json.loads(args.results.read_text())
    output = []
    for trial in data["trials"]:
        before, after = trial.get("telemetry_before", {}), trial.get("telemetry_after", {})
        prefix = f"{trial['case_id']}-{trial['implementation']}-{trial['repetition']}"
        path = args.results.parent / (prefix + ".telemetry.jsonl")
        samples = [before, after, trial.get("telemetry_after_cleanup", {})]
        if path.exists():
            samples += [json.loads(line) for line in path.read_text().splitlines()]
        headrooms = []
        for sample in samples:
            settings = sample.get("settings", {})
            count, cap = settings.get("nf_conntrack_count"), settings.get("nf_conntrack_max")
            if count is not None and cap is not None:
                headrooms.append(cap - count)
        conntrack_counts = [s.get("settings", {}).get("nf_conntrack_count") for s in samples]
        conntrack_counts = [count for count in conntrack_counts if count is not None]
        cgroup_before = values(before.get("cpu", {}).get("cgroup_stat"))
        cgroup_after = values(after.get("cpu", {}).get("cgroup_stat"))
        row = {"case_id": trial["case_id"], "implementation": trial["implementation"],
               "repetition": trial["repetition"], "valid": trial["valid"],
               "errors": trial["errors"], "unmeasured_operations": trial.get("unmeasured_operations", 0),
               "failure": trial.get("failure"), "telemetry_failure": trial.get("telemetry_failure"),
               "telemetry_samples": len(samples),
               "network_delta": {key: delta(before.get("network", {}), after.get("network", {}), key) for key in COUNTERS},
               "peak_time_wait": maximum(samples, "sockstat.TCP.tw"),
               "peak_tcp_orphans": maximum(samples, "sockstat.TCP.orphan"),
               "peak_tcp_allocated": maximum(samples, "sockstat.TCP.alloc"),
               "minimum_conntrack_headroom": min(headrooms) if headrooms else None,
               "conntrack_before": before.get("settings", {}).get("nf_conntrack_count"),
               "conntrack_after": after.get("settings", {}).get("nf_conntrack_count"),
               "conntrack_capacity": after.get("settings", {}).get("nf_conntrack_max"),
               "maximum_conntrack_entries": max(conntrack_counts) if conntrack_counts else None,
               "cpu_throttled_usec": delta(cgroup_before, cgroup_after, "throttled_usec"),
               "cpu_throttled_periods": delta(cgroup_before, cgroup_after, "nr_throttled")}
        output.append(row)
    payload = {"source": data["source"], "matrix": data["matrix"], "trials": output}
    (args.results.parent / "diagnostics.json").write_text(json.dumps(payload, indent=2) + "\n")
    invalid = [r for r in output if not r["valid"]]
    lines = ["# Bounded-trial diagnostics", "", f"{len(output)} trials recorded; {len(invalid)} invalid. This table includes all invalid trials; every trial's extracted counters are in diagnostics.json.", "", "Counters cover the runner's network namespace, including background activity and effects of aborted requests. Missing interfaces remain unavailable. Deltas and correlations do not alone establish which process caused a drop or why a request timed out. CPU throttling is reported only when the cgroup exposes it.", "", "| Case / implementation / trial | Errors / unmeasured | Retransmissions | Listen drops | TCP timeouts | Peak TIME_WAIT | Conntrack headroom min |", "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"]
    def show(value):
        return str(value) if value is not None else "unavailable"
    for row in invalid:
        n = row["network_delta"]
        lines.append(f"| {row['case_id']} / {row['implementation']} / {row['repetition'] + 1} | {row['errors']} / {row['unmeasured_operations']} | {show(n['Tcp.RetransSegs'])} | {show(n['TcpExt.ListenDrops'])} | {show(n['TcpExt.TCPTimeouts'])} | {show(row['peak_time_wait'])} | {show(row['minimum_conntrack_headroom'])} |")
    if not invalid:
        lines += ["", "No failure reproduced in this run. Earlier failures remain open; this is not proof that they are fixed."]
    (args.results.parent / "diagnostics.md").write_text("\n".join(lines) + "\n")
    print(args.results.parent / "diagnostics.md")


if __name__ == "__main__":
    main()
