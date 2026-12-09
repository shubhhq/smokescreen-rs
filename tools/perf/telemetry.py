"""Read-only Linux kernel and process evidence for benchmark diagnosis."""
import json
from pathlib import Path
import threading
import time


def read(path):
    try:
        return Path(path).read_text()
    except (OSError, ValueError):
        return None


def pairs(text):
    output = {}
    if text:
        lines = text.splitlines()
        for header, values in zip(lines[::2], lines[1::2]):
            names, numbers = header.split(), values.split()
            if names and numbers and names[0] == numbers[0]:
                for name, number in zip(names[1:], numbers[1:]):
                    try:
                        output[names[0].rstrip(":") + "." + name] = int(number)
                    except ValueError:
                        pass
    return output


def snapshot(pids=None):
    counters = pairs(read("/proc/net/snmp"))
    counters.update(pairs(read("/proc/net/netstat")))
    conntrack_stat = read("/proc/net/stat/nf_conntrack")
    for name in ("sockstat", "sockstat6"):
        text = read("/proc/net/" + name)
        for line in (text or "").splitlines():
            fields = line.split()
            for key, value in zip(fields[1::2], fields[2::2]):
                counters[name + "." + fields[0].rstrip(":") + "." + key] = int(value)
    settings = {}
    for name in ("ip_local_port_range", "tcp_tw_reuse", "tcp_max_tw_buckets", "tcp_fin_timeout"):
        settings[name] = read("/proc/sys/net/ipv4/" + name)
    for name in ("nf_conntrack_count", "nf_conntrack_max", "nf_conntrack_tcp_timeout_time_wait"):
        value = read("/proc/sys/net/netfilter/" + name)
        settings[name] = int(value) if value is not None else None
    stat = read("/proc/stat")
    cpu = {}
    for line in (stat or "").splitlines():
        fields = line.split()
        if fields[0] == "cpu":
            cpu["ticks"] = list(map(int, fields[1:]))
        elif fields[0] in ("ctxt", "procs_running", "procs_blocked"):
            cpu[fields[0]] = int(fields[1])
    cpu["cgroup_stat"] = read("/sys/fs/cgroup/cpu.stat")
    cpu["cgroup_max"] = read("/sys/fs/cgroup/cpu.max")
    pressure = {kind: read("/proc/pressure/" + kind) for kind in ("cpu", "memory", "io")}
    processes = {}
    for role, pid in (pids or {}).items():
        text = read(f"/proc/{pid}/status")
        process = {"pid": pid, "present": text is not None}
        for line in (text or "").splitlines():
            key, _, value = line.partition(":")
            if key in ("State", "VmRSS", "VmHWM", "Threads", "voluntary_ctxt_switches", "nonvoluntary_ctxt_switches"):
                process[key] = value.strip()
        processes[role] = process
    return {"available": bool(counters), "monotonic_seconds": time.monotonic(), "network": counters,
            "settings": settings, "conntrack_stat": conntrack_stat, "cpu": cpu, "pressure": pressure, "processes": processes}


class Sampler:
    def __init__(self, path, pids):
        self.path, self.pids = path, pids
        self.stop = threading.Event()
        self.thread = threading.Thread(target=self.sample, daemon=True)
        self.failure = None

    def sample(self):
        try:
            with self.path.open("w") as output:
                while True:
                    output.write(json.dumps(snapshot(self.pids)) + "\n")
                    output.flush()
                    if self.stop.wait(1):
                        return
        except Exception as error:
            # Diagnostics must never silently disappear or invalidate the load
            # process itself; the caller records this failure explicitly.
            self.failure = str(error)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_):
        self.stop.set()
        self.thread.join()
