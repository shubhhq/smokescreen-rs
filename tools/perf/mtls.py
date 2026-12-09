"""Run TLS 1.3 authentication gates with the compiled Go helper."""
import json
import os
import subprocess


def preflight(binary, target, origin_port, case, directory, implementation):
    result = subprocess.run([str(binary), "probe", target, origin_port, case["mode"], str(case["response_bytes"]), str(directory)], env=dict(os.environ, PERF_PROBE_IMPLEMENTATION=implementation), capture_output=True, text=True, timeout=20)
    if result.returncode:
        raise RuntimeError("mTLS authentication gate failed: " + result.stderr)
    return json.loads(result.stdout)
