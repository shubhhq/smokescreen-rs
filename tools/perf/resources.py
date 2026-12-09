#!/usr/bin/env python3
"""Extract sampled process memory without inventing measurement-phase boundaries."""
import argparse
import hashlib
import json
import statistics
from pathlib import Path


def kib(value):
    if value is None:
        return None
    amount, unit = value.split()
    if unit != "kB":
        raise ValueError(f"unexpected proc memory unit: {unit}")
    return int(amount) / 1024


def extract(results):
    raw = results.read_bytes()
    data = json.loads(raw)
    if not data.get("finished_utc"):
        raise ValueError("resource extraction requires a finished evaluation")
    trials = []
    for row in data["trials"]:
        name = f"{row['case_id']}-{row['implementation']}-{row['repetition']}.telemetry.jsonl"
        path = results.parent / name
        # A missing file is unavailable evidence, never a zero-memory sample.
        if not path.is_file():
            trials.append({"case_id": row["case_id"], "implementation": row["implementation"],
                           "repetition": row["repetition"], "available": False,
                           "reason": "telemetry file missing", "telemetry_file": name})
            continue
        payload = path.read_bytes()
        samples = [json.loads(line) for line in payload.splitlines() if line.strip()]
        stamps = [sample["monotonic_seconds"] for sample in samples]
        if any(b <= a for a, b in zip(stamps, stamps[1:])):
            raise ValueError(f"non-increasing telemetry timestamps: {name}")
        roles = {}
        for role in ["proxy", "origin", "driver"]:
            points = []
            for sample in samples:
                process = sample.get("processes", {}).get(role, {})
                rss = kib(process.get("VmRSS"))
                if not process.get("present") or rss is None:
                    continue
                points.append([sample["monotonic_seconds"] - stamps[0], rss,
                               kib(process.get("VmHWM")), int(process["Threads"]) if "Threads" in process else None])
            values = [point[1] for point in points]
            high_water = [point[2] for point in points if point[2] is not None]
            reported_peak = row.get(f"{role}_resource", {}).get("peak_rss_mib")
            roles[role] = {"available": bool(points), "sample_count": len(points),
                           "missing_sample_count": len(samples) - len(points),
                           "sampled_rss_mib_min": min(values) if values else None,
                           "sampled_rss_mib_median": statistics.median(values) if values else None,
                           "sampled_rss_mib_max": max(values) if values else None,
                           "sampled_hwm_mib_max": max(high_water) if high_water else None,
                           "hwm_decrease_count": sum(b < a for a, b in zip(high_water, high_water[1:])),
                           "reported_peak_rss_mib": reported_peak,
                           "reported_peak_below_sampled_hwm": (reported_peak < max(high_water)) if reported_peak is not None and high_water else None,
                           "points": points}
        trials.append({"case_id": row["case_id"], "implementation": row["implementation"],
                       "repetition": row["repetition"], "valid": row["valid"], "available": bool(samples),
                       "telemetry_file": name, "telemetry_sha256": hashlib.sha256(payload).hexdigest(),
                       "sample_count": len(samples), "sample_span_seconds": stamps[-1] - stamps[0] if stamps else None,
                       "maximum_sample_gap_seconds": max((b - a for a, b in zip(stamps, stamps[1:])), default=None),
                       "sampler_failure": row.get("telemetry_failure"), "roles": roles})
    return {"source": data["source"], "results_sha256": hashlib.sha256(raw).hexdigest(),
            "scope": "one-second process samples during driver lifetime, including warmup; exact measurement boundaries unavailable",
            "point_columns": ["seconds_since_first_snapshot", "VmRSS_mib", "VmHWM_mib", "threads"],
            "limits": "sampled maxima can miss short peaks; Linux VmRSS/VmHWM are approximate, and observed VmHWM can decrease; no leak or steady-state inference",
            "trials": trials}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    evidence = extract(args.results)
    output = args.results.parent
    (output / "resources.json").write_text(json.dumps(evidence, indent=2) + "\n")
    lines = ["# Sampled process memory", "", evidence["scope"] + ".", "", evidence["limits"] + ".",
             "", "VmRSS describes sampled resident memory; VmHWM is retained separately in each point. Roles remain separate. Missing samples are counted, and missing files remain unavailable. Sampling gaps and sampler failures are retained in resources.json. No phase-aligned or steady-state claim is made.",
             "", "Linux documents these RSS counters as inaccurate ([proc_pid_status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html)). resources.json records observed high-water decreases and flags final reported peaks below earlier sampled VmHWM without replacing either value.",
             "", "| Case / path / repetition | Role | Samples / snapshots | Span s | VmRSS min / median / max MiB |",
             "| --- | --- | ---: | ---: | ---: |"]
    for row in evidence["trials"]:
        label = f"{row['case_id']} / {row['implementation']} / {row['repetition'] + 1}"
        if not row["available"]:
            lines.append(f"| {label} | unavailable | 0 | unavailable | unavailable |")
            continue
        for role, values in row["roles"].items():
            memory = " / ".join(f"{values[key]:.2f}" for key in ["sampled_rss_mib_min", "sampled_rss_mib_median", "sampled_rss_mib_max"]) if values["available"] else "unavailable"
            lines.append(f"| {label} | {role} | {values['sample_count']} / {row['sample_count']} | {row['sample_span_seconds']:.2f} | {memory} |")
    (output / "resources.md").write_text("\n".join(lines) + "\n")
    print(output / "resources.md")


if __name__ == "__main__":
    main()
