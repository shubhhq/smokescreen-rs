#!/usr/bin/env python3
"""Run local separate-process Go/Rust proxy screening with raw evidence."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import resource
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/compat"))
from check import verify, SMOKESCREEN_PIN, GOPROXY_PIN  # noqa: E402
from mtls import preflight as mtls_preflight
from telemetry import Sampler, snapshot  # noqa: E402


def command(args, **kwargs):
    return subprocess.run(args, check=True, text=True, **kwargs)


def info(args):
    return command(args, capture_output=True, cwd=ROOT).stdout.strip()


def clean_env():
    return {key: value for key, value in os.environ.items() if key.lower() not in ("http_proxy", "https_proxy", "all_proxy", "perf_mtls_dir", "perf_mtls_identity", "perf_finish_at_body", "perf_mtls_crl", "perf_probe_crl", "perf_driver_read_delay_ms", "perf_origin_read_delay_ms", "perf_destination_host", "perf_dns_mode")}


def reap(process, stop=False, timeout_seconds=10):
    # Linux wait4's maximum RSS can retain the Python launcher's pre-exec high
    # water mark. Read the executed proxy's own high water mark before shutdown.
    executable_rss = None
    if sys.platform.startswith("linux") and stop:
        try:
            for line in Path(f"/proc/{process.pid}/status").read_text().splitlines():
                if line.startswith("VmHWM:"):
                    executable_rss = int(line.split()[1]) / 1024
        except (FileNotFoundError, ProcessLookupError):
            pass
    if stop:
        os.kill(process.pid, signal.SIGTERM)
    deadline = time.monotonic() + timeout_seconds
    timed_out = False
    while True:
        pid, status, usage = os.wait4(process.pid, os.WNOHANG)
        if pid:
            break
        if time.monotonic() >= deadline:
            os.kill(process.pid, signal.SIGKILL)
            _, status, usage = os.wait4(process.pid, 0)
            timed_out = True
            break
        time.sleep(0.01)
    process.returncode = os.waitstatus_to_exitcode(status)
    scale = 1048576 if sys.platform == "darwin" else 1024
    raw_rss = usage.ru_maxrss / scale
    return {"exit_code": process.returncode, "watchdog_timed_out": timed_out, "user_seconds": usage.ru_utime,
            "system_seconds": usage.ru_stime,
            "peak_rss_mib": executable_rss if sys.platform.startswith("linux") else raw_rss,
            "wait4_peak_rss_mib": raw_rss,
            "rss_method": "proc-VmHWM-before-shutdown" if executable_rss is not None else "wait4-preexec-floor-unusable" if sys.platform.startswith("linux") else "wait4"}


def ready(process, log):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        text = log.read_text(errors="replace")
        for line in text.splitlines():
            if "READY " in line or "listening" in line:
                match = re.search(r"127\.0\.0\.1:(\d+)", line)
                if match and int(match[1]):
                    return f"127.0.0.1:{match[1]}"
        # poll() reaps exited children, so only use it for failed startup.
        if process.poll() is not None:
            raise RuntimeError(f"process exited during startup: {text[-2000:]}")
        time.sleep(0.01)
    raise RuntimeError(f"readiness timeout: {log}")


def build(upstream, goproxy, temp):
    command(["cargo", "build", "--release", "--locked", "-p", "smokescreen-rs", "--example", "perf_proxy", "-p", "egress-proxy-core", "--example", "perf_io"], cwd=ROOT)
    shutil.copy(ROOT / "tools/perf/proxy.go", temp / "main.go")
    shutil.copy(ROOT / "tools/perf/certs.go", temp / "certs.go")
    shutil.copy(ROOT / "tools/perf/mtls_probe.go", temp / "mtls_probe.go")
    shutil.copy(upstream / "go.sum", temp / "go.sum")
    with (temp / "go.sum").open("a") as out:
        out.write((goproxy / "go.sum").read_text())
    (temp / "go.mod").write_text("module smokescreen-perf\n\ngo 1.26.0\nrequire github.com/stripe/smokescreen/v2 v2.0.0\n")
    env = dict(clean_env(), GOWORK="off")
    command(["go", "mod", "edit", f"-replace=github.com/stripe/smokescreen/v2={upstream}", f"-replace=github.com/stripe/goproxy={goproxy}"], cwd=temp, env=env)
    go = temp / "go-proxy"
    command(["go", "build", "-mod=mod", "-trimpath", "-o", str(go), "."], cwd=temp, env=env)
    # Cargo's actual target directory can be configured outside the repository.
    metadata = json.loads(info(["cargo", "metadata", "--no-deps", "--format-version=1"]))
    examples = Path(metadata["target_directory"]) / "release/examples"
    return {"go": go, "rust": examples / "perf_proxy", "io": examples / "perf_io"}


def origin_delay(case):
    delay = case.get("origin_header_delay_ms", 0)
    if type(delay) is not int or not 0 <= delay <= 1000 or (delay and case["mode"] != "http"):
        raise RuntimeError("origin_header_delay_ms must be 0..1000 and HTTP-only")
    return delay


def policy_domains(case):
    count = case.get("policy_domain_count", 1)
    if type(count) is not int or not 1 <= count <= 10000:
        raise RuntimeError("policy_domain_count must be 1..10000")
    # One default rule; equal exact/wildcard nonmatches, followed by the hit.
    return [("*." if index % 2 else "") + f"service{index:05}.example.com"
            for index in range(count - 1)] + [case.get("destination_host", "origin.test")]


def operation_budget(matrix, case):
    if matrix.get("kind") == "open-loop":
        return case["offered_rate"] * case["duration_seconds"], case["offered_rate"] * case["warmup_seconds"]
    return matrix["requests_per_trial"], matrix["warmup_requests_per_trial"]


def port_pressure():
    if sys.platform != "darwin":
        return None
    output = info(["netstat", "-an", "-p", "tcp"])
    first, last = [int(info(["sysctl", "-n", name])) for name in ("net.inet.ip.portrange.first", "net.inet.ip.portrange.last")]
    ports = set()
    for line in output.splitlines():
        fields = line.split()
        if len(fields) > 5 and fields[3].startswith("127.0.0.1.") and fields[4].startswith("127.0.0.1.") and fields[5] == "TIME_WAIT":
            port = int(fields[3].rsplit(".", 1)[1])
            if first <= port <= last:
                ports.add(port)
    return {"time_wait_local_ephemeral_ports": len(ports), "range_size": last - first + 1}


def wait_for_ports(matrix, case):
    # Read-only host guard. Never alter kernel settings or silently retry a bad
    # measurement. Reserve worst-case headroom for both fresh TCP legs.
    pressure = port_pressure()
    if pressure is None:
        return None
    requests, warmup = operation_budget(matrix, case)
    reserve = 2 * (requests + warmup) + 1024
    if reserve >= pressure["range_size"]:
        raise RuntimeError("request budget exceeds safe local ephemeral-port headroom")
    deadline = time.monotonic() + 45
    announced = False
    while pressure["time_wait_local_ephemeral_ports"] + reserve > pressure["range_size"]:
        if not announced:
            print(f"COOLDOWN: local TIME_WAIT pressure {pressure}; awaiting kernel expiry", flush=True)
            announced = True
        if time.monotonic() > deadline:
            raise RuntimeError("local port pressure did not clear; run on a quieter host")
        time.sleep(1)
        pressure = port_pressure()
    return pressure


def wait_for_conntrack(matrix, case, implementation):
    if not matrix["guard_conntrack"]:
        return None
    if not sys.platform.startswith("linux"):
        raise RuntimeError("conntrack headroom control requires Linux counters")
    legs = 1 if implementation == "direct" else 2
    requests, warmup = operation_budget(matrix, case)
    reserve = legs * (requests + warmup) + 4 * case["concurrency"] + 1024
    started = time.monotonic()
    announced = False
    while True:
        try:
            count = int(Path("/proc/sys/net/netfilter/nf_conntrack_count").read_text())
            capacity = int(Path("/proc/sys/net/netfilter/nf_conntrack_max").read_text())
        except OSError as error:
            raise RuntimeError("conntrack control requested but counters unavailable") from error
        if reserve >= capacity:
            raise RuntimeError("trial flow budget exceeds conntrack capacity")
        if count + reserve <= capacity:
            return {"count": count, "capacity": capacity, "reserved_entries": reserve,
                    "waited_seconds": time.monotonic() - started}
        if not announced:
            print(f"COOLDOWN: conntrack {count}/{capacity}; need {reserve} free entries", flush=True)
            announced = True
        if time.monotonic() - started >= 180:
            raise RuntimeError("conntrack headroom did not recover within 180 seconds")
        time.sleep(1)


def trial(case, implementation, repetition, matrix, binaries, out):
    prefix = out / f"{case['id']}-{implementation}-{repetition}"
    origin_log = prefix.with_suffix(".origin.log")
    proxy_log = prefix.with_suffix(".proxy.log")
    origin = proxy = None
    handles = []
    metrics = {}
    requests, warmup = operation_budget(matrix, case)
    domains_json = json.dumps(policy_domains(case))
    open_loop = matrix.get("kind") == "open-loop"
    mtls = case.get("inbound_transport", "plain") == "mtls"
    crl_entries = case.get("client_crl_entries", 0)
    destination_host = case.get("destination_host", "origin.test")
    dns_mode = case.get("dns_mode", "fixed")
    tls_directory = out / "tls"
    try:
        if dns_mode == "system":
            probes = {}
            for name in ("go", "io"):
                started = time.monotonic()
                try:
                    result = command([str(binaries[name]), "resolve", destination_host], capture_output=True, env=clean_env(), timeout=5)
                except subprocess.CalledProcessError as error:
                    prefix.with_suffix(f".dns-{name}.log").write_text((error.stdout or "") + (error.stderr or ""))
                    raise RuntimeError(f"native DNS preflight failed for {name}: {error.stderr}") from error
                except subprocess.TimeoutExpired as error:
                    prefix.with_suffix(f".dns-{name}.log").write_text(str(error))
                    raise RuntimeError(f"native DNS preflight deadline for {name}") from error
                addresses = sorted(set(json.loads(result.stdout)))
                if addresses != ["127.0.0.1"]:
                    raise RuntimeError(f"native DNS fixture returned unexpected answers for {name}: {addresses}")
                probes["go" if name == "go" else "rust"] = {"addresses": addresses, "process_wall_seconds": time.monotonic() - started}
            metrics["dns_preflight"] = probes
        origin_output = origin_log.open("w"); handles.append(origin_output)
        origin_mode = "echo" if case["mode"] == "echo" else "http"
        env = dict(clean_env(), TOKIO_WORKER_THREADS=str(matrix["origin_workers"]))
        env["PERF_ORIGIN_READ_DELAY_MS"] = str(case.get("origin_read_delay_ms", 0))
        origin = subprocess.Popen([str(binaries["io"]), "origin", origin_mode, str(case["response_bytes"]), "close" if implementation != "direct" and case["upstream_pool"] == "matched" else "keep", str(origin_delay(case))], stdout=origin_output, stderr=origin_output, env=env)
        origin_address = ready(origin, origin_log)
        port = origin_address.rsplit(":", 1)[1]
        target = origin_address
        if implementation != "direct":
            domains_path = prefix.with_suffix(".domains.json")
            domains_path.write_text(domains_json)
            metrics["policy_domains_sha256"] = hashlib.sha256(domains_json.encode()).hexdigest()
            proxy_output = proxy_log.open("w"); handles.append(proxy_output)
            env = dict(clean_env(), TOKIO_WORKER_THREADS=str(matrix["proxy_workers"]), GOMAXPROCS=str(matrix["proxy_workers"]))
            env["PERF_DESTINATION_HOST"] = destination_host
            env["PERF_DNS_MODE"] = dns_mode
            if mtls:
                env["PERF_MTLS_DIR"] = str(tls_directory)
                if crl_entries:
                    crl_path = tls_directory / f"clients-{crl_entries}.crl"
                    env["PERF_MTLS_CRL"] = str(crl_path)
                    metrics["client_crl_sha256"] = hashlib.sha256(crl_path.read_bytes()).hexdigest()
            if implementation == "go":
                args = [str(binaries["go"]), "127.0.0.1:0", port, case["upstream_pool"], case["logging"], str(domains_path)]
            else:
                config = prefix.with_suffix(".toml")
                config.write_text(f'listen = "127.0.0.1:0"\nallowed_ports = [{port}]\nmax_connections = 1024\nshutdown_grace_seconds = 0\n[default]\naction = "enforce"\nallowed_domains = {domains_json}\n')
                if mtls:
                    config.write_text(f'listen = "127.0.0.1:0"\nallowed_ports = [{port}]\nmax_connections = 1024\nshutdown_grace_seconds = 0\n[default]\naction = "enforce"\n[services.payments]\naction = "enforce"\nallowed_domains = {domains_json}\n[tls]\ncertificate = "{tls_directory / "server.pem"}"\nkey = "{tls_directory / "server.key"}"\nclient_ca = "{tls_directory / "ca.pem"}"\n')
                if crl_entries:
                    with config.open("a") as output:
                        output.write(f'client_crl = "{crl_path}"\n')
                env["RUST_LOG"] = "info" if case["logging"] == "info" else "error,perf_proxy::runtime=info"
                args = [str(binaries["rust"]), str(config)]
            startup_started = time.monotonic()
            proxy = subprocess.Popen(args, stdout=proxy_output, stderr=proxy_output, env=env)
            target = ready(proxy, proxy_log)
            metrics["proxy_startup_ready_seconds"] = time.monotonic() - startup_started
            if mtls:
                metrics["mtls_preflight"] = mtls_preflight(binaries["go"], target, port, case, tls_directory, implementation)
        expected = (407 if implementation == "go" else 403) if case["mode"] == "deny" else 200
        if open_loop:
            args = [str(binaries["io"]), "open-loop", target, port, case["mode"], "direct" if implementation == "direct" else "proxy", str(case["response_bytes"]), str(case["upload_bytes"]), str(case["concurrency"]), str(case["duration_seconds"]), str(case["offered_rate"]), str(case["warmup_seconds"]), str(expected)]
        else:
            args = [str(binaries["io"]), "drive", target, port, case["mode"], "direct" if implementation == "direct" else "proxy", "reuse" if case["reuse"] else "fresh", str(case["response_bytes"]), str(case["upload_bytes"]), str(case["concurrency"]), str(requests), str(warmup), str(expected)]
        started = time.monotonic()
        error_log = prefix.with_suffix(".driver.log")
        with error_log.open("w") as errors:
            driver_env = dict(clean_env(), TOKIO_WORKER_THREADS=str(matrix["driver_workers"]))
            if mtls:
                driver_env["PERF_MTLS_DIR"] = str(tls_directory)
            driver_env["PERF_DESTINATION_HOST"] = destination_host
            driver_env["PERF_DRIVER_READ_DELAY_MS"] = str(case.get("driver_read_delay_ms", 0))
            if case.get("finish_boundary") == "validated-body":
                driver_env["PERF_FINISH_AT_BODY"] = "1"
            driver = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=errors, text=True, env=driver_env)
            pids = {"origin": origin.pid, "driver": driver.pid}
            if proxy:
                pids["proxy"] = proxy.pid
            metrics["telemetry_before"] = snapshot(pids)
            with Sampler(prefix.with_suffix(".telemetry.jsonl"), pids) as sampler:
                # The driver emits a single bounded JSON line, smaller than a
                # pipe buffer. Reap with a deadline before reading that line.
                driver_usage = reap(driver, timeout_seconds=matrix["trial_timeout_seconds"])
                stdout = driver.stdout.read()
                driver.stdout.close()
            metrics["telemetry_after"] = snapshot(pids)
            metrics["telemetry_failure"] = sampler.failure
        if stdout.strip():
            metrics.update(json.loads(stdout))
        else:
            metrics.update(requests=requests, warmup_requests=warmup, successes=0, errors=0, unmeasured_operations=requests, elapsed_seconds=None, operations_per_second=None, payload_mib_per_second=None, p50_us=None, p95_us=None, p99_us=None, max_us=None)
        metrics["driver_lifetime_seconds"] = time.monotonic() - started
        metrics["driver_resource"] = driver_usage
        complete = metrics["successes"] == requests
        if open_loop:
            complete = all(key in metrics for key in ("admitted", "overload_dropped", "scheduler_missed"))
            if complete:
                complete = metrics["successes"] + metrics["errors"] == metrics["admitted"] and metrics["admitted"] + metrics["overload_dropped"] + metrics["scheduler_missed"] + metrics.get("unmeasured_operations", 0) == requests
            metrics["offered_load_achieved"] = metrics.get("scheduler_missed") == 0
        if mtls:
            if open_loop:
                expected_handshakes = metrics["admitted"] + metrics["warmup_successes"] if "admitted" in metrics and "warmup_successes" in metrics else None
            else:
                expected_handshakes = case["concurrency"] if case["reuse"] else requests + warmup
            metrics["expected_tls_handshakes"] = expected_handshakes
            complete = complete and expected_handshakes is not None and metrics.get("tls_handshakes") == expected_handshakes
        metrics["valid"] = driver.returncode == 0 and metrics["errors"] == 0 and bool(stdout.strip()) and complete and metrics.get("unmeasured_operations", 0) == 0
        if not metrics["valid"]:
            metrics["failure"] = error_log.read_text()
            if driver_usage["watchdog_timed_out"]:
                metrics["failure"] += "\ntrial watchdog deadline reached"
            prefix.with_suffix(".failed.json").write_text(json.dumps(metrics, indent=2) + "\n")
        if proxy:
            metrics["proxy_resource"] = reap(proxy, stop=True); proxy = None
            if metrics["proxy_resource"]["exit_code"] != 0:
                raise RuntimeError(f"proxy failed: {proxy_log.read_text()[-2000:]}")
            metrics["proxy_log_bytes"] = proxy_log.stat().st_size
        metrics["origin_resource"] = reap(origin, stop=True); origin = None
        metrics["telemetry_after_cleanup"] = snapshot()
        metrics.update(case_id=case["id"], implementation=implementation, repetition=repetition)
        return metrics
    finally:
        for process in (proxy, origin):
            if process is not None and process.returncode is None:
                reap(process, stop=True)
        for handle in handles:
            handle.close()


def summarize(data, out):
    groups = {}
    for row in data["trials"]:
        groups.setdefault((row["case_id"], row["implementation"]), []).append(row)
    summary = []
    for (case, implementation), rows in groups.items():
        entry = {"case_id": case, "implementation": implementation, "trials": len(rows)}
        for key in ("operations_per_second", "payload_mib_per_second", "p50_us", "p95_us", "p99_us"):
            values = [row[key] for row in rows if row[key] is not None]
            entry[key] = statistics.median(values) if values else None
            entry[key + "_range"] = [min(values), max(values)] if values else [None, None]
        if data["matrix"].get("kind") == "open-loop":
            for key in ("requests", "successes", "admitted", "overload_dropped", "scheduler_missed"):
                entry[key] = sum(row.get(key, 0) for row in rows)
            entry["offered_load_achieved"] = all(row.get("offered_load_achieved", False) for row in rows)
            values = [row["service_p99_us"] for row in rows if row.get("service_p99_us") is not None]
            entry["service_p99_us"] = statistics.median(values) if values else None
        entry["errors"] = sum(row["errors"] for row in rows)
        entry["unmeasured_operations"] = sum(row.get("unmeasured_operations", 0) for row in rows)
        entry["valid_trials"] = sum(row.get("valid", True) for row in rows)
        entry["comparison_valid"] = entry["valid_trials"] == data["matrix"]["repetitions"] and not entry["errors"]
        if data["matrix"].get("kind") == "open-loop" and not entry["offered_load_achieved"]:
            entry["comparison_valid"] = False
        if implementation != "direct":
            rss_values = [row["proxy_resource"]["peak_rss_mib"] for row in rows if row["proxy_resource"]["peak_rss_mib"] is not None]
            entry["proxy_peak_rss_mib"] = max(rss_values) if rss_values else None
            entry["proxy_cpu_seconds_median"] = statistics.median(row["proxy_resource"]["user_seconds"] + row["proxy_resource"]["system_seconds"] for row in rows)
        entry["driver_cpu_seconds_median"] = statistics.median(row["driver_resource"]["user_seconds"] + row["driver_resource"]["system_seconds"] for row in rows)
        summary.append(entry)
    data["summary"] = summary
    (out / "results.json").write_text(json.dumps(data, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("smokescreen", type=Path)
    parser.add_argument("goproxy", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--tls-fixtures", type=Path, help="reuse a prior run's test PKI directory; native authentication gates still apply")
    parser.add_argument("--matrix", type=Path, default=ROOT / "tools/perf/matrix.json")
    parser.add_argument("--case", action="append", help="limit to case IDs (pilot only)")
    parser.add_argument("--requests", type=int)
    parser.add_argument("--trial-timeout", type=float, default=120)
    parser.add_argument("--guard-conntrack", action="store_true", help="wait for measured Linux flow-table headroom, without changing kernel limits")
    parser.add_argument("--cooldown", type=float, default=0, help="explicit pause between trials for isolated controls")
    parser.add_argument("--repetitions", type=int)
    args = parser.parse_args()
    upstream = verify(args.smokescreen, SMOKESCREEN_PIN)
    goproxy = verify(args.goproxy, GOPROXY_PIN)
    matrix = json.loads(args.matrix.read_text())
    if matrix.get("kind") == "open-loop":
        if args.requests is not None:
            raise RuntimeError("open-loop rate/duration come from its matrix, not --requests")
        for case in matrix["cases"]:
            policy_domains(case)
            origin_delay(case)
            if case["reuse"]:
                raise RuntimeError("open-loop qualification currently requires fresh connections")
            rate, seconds, warmup = case["offered_rate"], case["duration_seconds"], case["warmup_seconds"]
            if not all(type(value) is int for value in (rate, seconds, warmup)) or not 1 <= rate <= 100000 or not 1 <= seconds <= 120 or not 0 <= warmup <= 30 or max(rate * seconds, rate * warmup) > 1000000:
                raise RuntimeError("invalid open-loop arrival budget")
            if args.trial_timeout < seconds + warmup + 22:
                raise RuntimeError("trial deadline must allow warmup, measurement and bounded in-flight draining")
    for case in matrix["cases"]:
        dns_mode = case.get("dns_mode", "fixed")
        host = case.get("destination_host", "origin.test")
        if dns_mode not in ("fixed", "system") or host not in ("origin.test", "127.0.0.1.sslip.io") or (dns_mode == "system" and host != "127.0.0.1.sslip.io"):
            raise RuntimeError("unknown DNS mode/destination fixture")
        for key in ("driver_read_delay_ms", "origin_read_delay_ms"):
            value = case.get(key, 0)
            if type(value) is not int or not 0 <= value <= 20 or (value and case["mode"] != "http"):
                raise RuntimeError(f"{key} must be 0..20 ms and HTTP-only")
        entries = case.get("client_crl_entries", 0)
        if type(entries) is not int or entries not in (0, 1, 1000, 10000) or (entries and case.get("inbound_transport") != "mtls"):
            raise RuntimeError("client_crl_entries must be 0/1/1000/10000 and require inbound mTLS")
        if case.get("inbound_transport", "plain") not in ("plain", "mtls") or (case.get("inbound_transport") == "mtls" and case["direct_baseline"]):
            raise RuntimeError("mTLS must terminate at the proxy; direct TLS origins are outside this profile")
    if not 0 < args.trial_timeout <= 600 or not 0 <= args.cooldown <= 120:
        raise RuntimeError("invalid trial timeout/cooldown")
    matrix["guard_conntrack"] = args.guard_conntrack
    matrix["trial_timeout_seconds"] = args.trial_timeout
    matrix["cooldown_seconds"] = args.cooldown
    matrix["telemetry"] = "read-only kernel/process snapshots at one-second intervals"
    if args.requests:
        matrix["requests_per_trial"] = args.requests
        matrix["warmup_requests_per_trial"] = min(1000, args.requests // 5)
    if args.repetitions:
        matrix["repetitions"] = args.repetitions
    if args.case:
        matrix["cases"] = [case for case in matrix["cases"] if case["id"] in args.case]
        if len(matrix["cases"]) != len(set(args.case)):
            raise RuntimeError("unknown/duplicate case selection")
    if args.tls_fixtures and not any(case.get("inbound_transport") == "mtls" for case in matrix["cases"]):
        raise RuntimeError("reused TLS fixtures require mTLS scenarios")
    out = args.out.resolve(); out.mkdir(parents=True, exist_ok=False)
    data = {"started_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "matrix": matrix, "source": {"rust_commit": info(["git", "rev-parse", "HEAD"]), "rust_dirty": bool(info(["git", "status", "--porcelain"])), "go_smokescreen": SMOKESCREEN_PIN, "go_goproxy": GOPROXY_PIN},
            "environment": {"platform": platform.platform(), "machine": platform.machine(), "logical_cpus": os.cpu_count(), "rustc": info(["rustc", "-Vv"]), "go": info(["go", "version"]), "file_descriptor_limit": list(resource.getrlimit(resource.RLIMIT_NOFILE))}, "trials": []}
    if sys.platform == "darwin":
        data["environment"]["hardware"] = info(["sysctl", "-n", "hw.model", "hw.ncpu", "hw.memsize"])
        data["environment"]["os"] = info(["sw_vers"])
    elif sys.platform.startswith("linux"):
        data["environment"]["hardware"] = info(["lscpu"])
    with tempfile.TemporaryDirectory(prefix="smokescreen-perf-build-") as temp:
        binaries = build(upstream, goproxy, Path(temp))
        if any(case.get("inbound_transport") == "mtls" for case in matrix["cases"]):
            if args.tls_fixtures:
                fixture_source = args.tls_fixtures.resolve()
                shutil.copytree(fixture_source, out / "tls")
                data["tls_fixture_source"] = {"mode": "reused", "directory": str(fixture_source)}
            else:
                command([str(binaries["go"]), "certs", str(out / "tls")])
                data["tls_fixture_source"] = {"mode": "generated"}
            data["tls_fixture_sha256"] = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in (out / "tls").glob("*.der") if not path.name.endswith((".key.der", ".crl.der"))}
            data["crl_fixture_sha256"] = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in (out / "tls").glob("*.crl*")}
            data["tls_profile"] = {"version": "TLS1.3", "cipher": "TLS_AES_128_GCM_SHA256", "key_exchange": "X25519", "certificates": "ECDSA P-256; one generated CA; client CN payments", "resumption": "disabled on client and both servers", "alpn": "http/1.1", "preflight": "every mTLS trial: allowed payments, denied other with spoofed role header, rejected missing/untrusted certificate"}
        if any("client_crl_entries" in case for case in matrix["cases"]):
            data["crl_profile"] = {"entries": sorted({case.get("client_crl_entries", 0) for case in matrix["cases"]}), "verification": "native Go SetupCrls/VerifyConnection and Rust WebPkiClientVerifier", "loading": "once at startup; periodic reload not measured", "freshness": "fresh signed CRLs valid for twelve hours; expiration behavior not measured", "probe": "same trusted client CN payments, serial 6: accepted when CRL is disabled, rejected before HTTP when enabled"}
        if any(case.get("driver_read_delay_ms") or case.get("origin_read_delay_ms") for case in matrix["cases"]):
            data["body_pacing_profile"] = {"validation_chunk_bytes": 32768, "requested_receive_buffer_bytes": 131072, "timing": "asynchronous pause between validated body chunks; actual timer wake-up may exceed requested delay", "scope": "driver response reads or origin request-body reads, as configured per case; no claim about exact wire-window size"}
        if any(case.get("dns_mode") == "system" for case in matrix["cases"]):
            data["dns_profile"] = {"native": "Go net.DefaultResolver; Rust SystemResolver / Tokio lookup_host", "fixture": "127.0.0.1.sslip.io", "control": "same destination hostname/policy with a fixed test resolver", "caching": "native host/recursive caches unmodified; not guaranteed uncached DNS or one wire query per request", "preflight": "both compiled native resolver probes must return only 127.0.0.1 before each system-DNS trial; wall time includes process startup"}
        data["binary_sha256"] = {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in binaries.items()}
        for case in matrix["cases"]:
            for repetition in range(matrix["repetitions"]):
                implementations = ["go", "rust"] + (["direct"] if case["direct_baseline"] else [])
                random.Random(20261209 + repetition).shuffle(implementations)
                for implementation in implementations:
                    print(f"RUN {case['id']} {implementation} trial {repetition+1}/{matrix['repetitions']}", flush=True)
                    if data["trials"] and args.cooldown:
                        time.sleep(args.cooldown)
                    pressure = wait_for_ports(matrix, case)
                    headroom = wait_for_conntrack(matrix, case, implementation)
                    try:
                        row = trial(case, implementation, repetition, matrix, binaries, out)
                    except Exception as error:
                        data["failed_trial"] = {"case_id": case["id"], "implementation": implementation, "repetition": repetition, "error": str(error)}
                        summarize(data, out)
                        raise
                    row["port_pressure_before"] = pressure
                    row["conntrack_headroom_before"] = headroom
                    data["trials"].append(row)
                    summarize(data, out)
                    if row["operations_per_second"] is None:
                        print(f"  INVALID: warmup/process failure; {row.get('failure', '')}", flush=True)
                    else:
                        latency = f"{row['p99_us']:.0f}" if row["p99_us"] is not None else "unavailable"
                        print(f"  {row['operations_per_second']:.0f} ops/s, p99 {latency} us, errors {row['errors']}", flush=True)
    data["finished_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    data["status"] = "complete" if all(row["valid"] for row in data["trials"]) else "complete_with_errors"
    if data["status"] == "complete" and any(row.get("overload_dropped", 0) or row.get("scheduler_missed", 0) for row in data["trials"]):
        data["status"] = "complete_with_loss"
    summarize(data, out)
    print(f"RESULTS {out / 'results.json'}", flush=True)


if __name__ == "__main__":
    main()
