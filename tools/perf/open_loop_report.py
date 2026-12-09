"""Keep open-loop loss and scheduling evidence separate from closed-loop scores."""


def write_report(data, output):
    matrix = data["matrix"]
    expected = sum((2 + int(case["direct_baseline"])) * matrix["repetitions"] for case in matrix["cases"])
    if not data.get("finished_utc") or len(data["trials"]) != expected:
        raise RuntimeError("open-loop evaluation is incomplete")
    valid = sum(row["valid"] for row in data["trials"])
    lines = ["# Time-based open-loop qualification", "", f"{len(matrix['cases'])} offered-load scenarios; {len(data['trials'])} trials; {valid} valid measurements. Status: `{data['status']}`. A valid measurement may contain overload drops or missed arrival deadlines; those are outcomes, not successes.", "", "One dedicated scheduling thread uses fixed intended arrival times, independent of response completion. Each request needs an immediately available concurrency permit; otherwise it is counted as an overload drop. An arrival at least one period late is counted as a scheduler miss rather than replayed as a catch-up burst. No unbounded request queue is created.", "", "End-to-end latency runs from intended arrival to full validated response and includes dispatch delay. Service latency runs from actual dispatch. Both distributions describe completed requests only; missing/dropped/error outcomes must be assessed alongside them. Completion rate divides successful cohort operations by the full measurement/drain elapsed time. INFO, TLS, real DNS and independent hosts remain outside this phase.", "", "| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |", "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
    if data.get("tls_profile"):
        lines = [line.replace("INFO, TLS, real DNS and independent hosts remain outside this phase.", "This phase measures inbound mTLS and paired plaintext controls. INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.") for line in lines]
        index = lines.index("| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |")
        lines[index:index] = ["TLS 1.3/X25519/TLS_AES_128_GCM_SHA256 with ECDSA P-256 certificates and HTTP/1.1 ALPN. Session resumption is disabled on client and both servers. Fresh requests include TCP, full client/server certificate verification, authorization and validated response/echo; HTTP stops at the complete validated body for both transports, excluding EOF/close_notify. Warmup and measured admitted work must match total driver TLS handshake counts exactly.", "", "Every mTLS trial gates allowed payments, denied trusted other despite a spoofed role header, and missing/untrusted certificates rejected before HTTP. The same run-generated certificate files serve both implementations. Probes occur outside timing but inside proxy lifetime CPU/RSS. Raw results retain each probe, public-certificate hashes and actual/expected handshake counts.", ""]
    if data.get("crl_profile"):
        lines = [line.replace("This phase measures inbound mTLS and paired plaintext controls.", "This phase compares native client-CRL checks with CRL-disabled mTLS controls.").replace("INFO logging, CRLs, upstream TLS, real DNS and independent hosts remain outside this phase.", "This profile measures native client-CRL checks. INFO logging, upstream TLS, real DNS and independent hosts remain outside this phase.") for line in lines]
        index = lines.index("| Scenario / path | Completed / planned | Overload drops | Scheduler misses | Errors | Completed ops/s | Completed p99 µs | Service p99 µs |")
        lines[index:index] = ["The same signed CRLs contain 1, 1,000 or 10,000 revoked serials and load once at proxy startup. Timed payments is absent from every CRL. A separate trusted certificate with the same allowed CN payments is listed in each CRL; every trial must accept it in the disabled control and reject it before HTTP when enabled. This distinguishes revocation from an ACL identity denial. Freshness is valid for this run; CRL refresh, expiration and multi-issuer chains are not measured.", ""]
    def number(value):
        return f"{value:,.1f}" if value is not None else "unavailable"
    for case in matrix["cases"]:
        for implementation in ["go", "rust"] + (["direct"] if case["direct_baseline"] else []):
            summary = next(row for row in data["summary"] if row["case_id"] == case["id"] and row["implementation"] == implementation)
            label = case["id"] + " / " + implementation
            if summary["valid_trials"] != matrix["repetitions"]:
                label += " (invalid trial present)"
            elif not summary["offered_load_achieved"]:
                label += " (generator limited)"
            lines.append(f"| {label} | {summary['successes']:,} / {summary['requests']:,} | {summary['overload_dropped']:,} | {summary['scheduler_missed']:,} | {summary['errors']:,} | {number(summary['operations_per_second'])} | {number(summary['p99_us'])} | {number(summary['service_p99_us'])} |")
    generator_limited = sum(row.get("scheduler_missed", 0) > 0 for row in data["trials"])
    lines += ["", f"Scheduler misses occurred in {generator_limited} trials. A run with missed arrival deadlines did not deliver the full nominal offered rate; do not attribute that deficit to proxy capacity. Concurrency drops can also include driver dispatch contention because the processes share a host. Percentiles are medians of per-trial percentiles, not pooled quantiles.", "", "## Workload and provenance", ""]
    resource_lines = ["## Proxy resources", "", "Peak RSS is the maximum executed-process VmHWM before shutdown across repetitions (Linux), not steady-state memory. CPU is median process-lifetime user+system time including startup, warmup, authentication probes where applicable and teardown; it is not confined to the timed window. Driver/origin resources remain in raw results.", "", "| Scenario / path | Peak RSS MiB | Lifetime CPU seconds |", "| --- | ---: | ---: |"]
    for case in matrix["cases"]:
        for implementation in ["go", "rust"]:
            summary = next(row for row in data["summary"] if row["case_id"] == case["id"] and row["implementation"] == implementation)
            rss = summary.get("proxy_peak_rss_mib")
            cpu = summary.get("proxy_cpu_seconds_median")
            resource_lines.append(f"| {case['id']} / {implementation} | {f'{rss:.2f}' if rss is not None else 'unavailable'} | {f'{cpu:.3f}' if cpu is not None else 'unavailable'} |")
    index = lines.index("## Workload and provenance")
    lines[index:index] = resource_lines + [""]
    for case in matrix["cases"]:
        lines.append(f"- `{case['id']}`: {case['offered_rate']} planned arrivals/s for {case['duration_seconds']} seconds after {case['warmup_seconds']} seconds of warmup; concurrency {case['concurrency']}; {case['response_bytes']:,}-byte response and {case['upload_bytes']:,}-byte upload; fresh connections." + ((f" Native client CRL with {case['client_crl_entries']:,} revoked entries." if case["client_crl_entries"] else " Client CRL disabled control.") if "client_crl_entries" in case else "") + (f" Origin waits {case['origin_header_delay_ms']} ms after reading each request before writing response headers." if case.get("origin_header_delay_ms") else "") + (f" One default rule with {case['policy_domain_count']:,} domain globs; preceding entries alternate exact/wildcard nonmatches, with origin.test last. Deny requests use blocked.test, absent from the list." if "policy_domain_count" in case else ""))
    lines += ["", f"Rust source `{data['source']['rust_commit']}`; dirty `{data['source']['rust_dirty']}`. Proxy workers {matrix['proxy_workers']}; driver/origin Tokio workers {matrix['driver_workers']}/{matrix['origin_workers']}; one extra arrival scheduler thread. Conntrack guard: `{matrix['guard_conntrack']}`. Exact pins, hashes, resources, request accounting, process/kernel telemetry and durations are in results.json.", "", "These co-located, bounded tests do not establish independent-host sustained capacity or production regression budgets. Keep prior count-based screens and their failures as separate evidence. Next qualify the generator on an independent load host and extend representative DNS/TLS/ACL/slow-peer cases.", ""]
    (output / "report.md").write_text("\n".join(lines))
