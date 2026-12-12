"""Checks for benchmark supervision, load generation and resource reporting."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import resources
import run


class ResourceEvidence(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.results = Path(directory.name) / "results.json"
        self.telemetry = self.results.with_name("small-rust-0.telemetry.jsonl")
        trial = {"case_id": "small", "implementation": "rust", "repetition": 0,
                 "valid": True, "telemetry_failure": "sampler stopped"}
        self.results.write_text(json.dumps({"source": "test", "finished_utc": "done",
                                            "trials": [trial]}))

    def test_missing_and_empty_files_preserve_sampler_failure(self):
        for present, reason in [(False, "telemetry file missing"), (True, "telemetry file empty")]:
            with self.subTest(reason=reason):
                if present:
                    self.telemetry.touch()
                trial, = resources.extract(self.results)["trials"]
                self.assertFalse(trial["available"])
                self.assertTrue(trial["valid"])
                self.assertEqual(trial["sampler_failure"], "sampler stopped")
                self.assertEqual(trial["reason"], reason)
                self.assertEqual("telemetry_sha256" in trial, present)

    def test_partial_telemetry_keeps_samples_and_failure(self):
        process = {"present": True, "VmRSS": "1024 kB"}
        self.telemetry.write_text(json.dumps({"monotonic_seconds": 1, "processes": {"proxy": process}}))
        trial, = resources.extract(self.results)["trials"]
        self.assertTrue(trial["available"])
        self.assertEqual(trial["sampler_failure"], "sampler stopped")
        self.assertEqual(trial["roles"]["proxy"]["sampled_rss_mib_max"], 1)
        self.assertIsNone(trial["roles"]["driver"]["sampled_rss_mib_max"])


class Bounds(unittest.TestCase):
    def test_supervisor_kills_and_reaps_a_stalled_child(self):
        child = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(60)"], stdout=subprocess.PIPE)
        def cleanup():
            if child.returncode is None:
                child.kill()
                child.wait()
            child.stdout.close()
        self.addCleanup(cleanup)
        started = time.monotonic()
        usage = run.reap(child, timeout_seconds=0.1)
        child.stdout.close()
        self.assertTrue(usage["watchdog_timed_out"])
        self.assertLess(time.monotonic() - started, 2)
        self.assertNotEqual(usage["exit_code"], 0)
        with self.assertRaises(ChildProcessError):
            os.waitpid(child.pid, os.WNOHANG)

    def test_driver_stops_after_first_failure_and_accounts_for_skipped_work(self):
        metadata = json.loads(run.info(["cargo", "metadata", "--no-deps", "--format-version=1"]))
        binary = Path(metadata["target_directory"]) / "release/examples/perf_io"
        if not binary.exists():
            self.fail("build the release perf_io example before this integration check")
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        port = listener.getsockname()[1]
        stop = threading.Event()
        connections = []

        def blackhole():
            listener.settimeout(0.1)
            while not stop.is_set():
                try:
                    connection, _ = listener.accept()
                    connections.append(connection)
                except socket.timeout:
                    pass
        server = threading.Thread(target=blackhole)
        server.start()
        try:
            started = time.monotonic()
            result = subprocess.run([str(binary), "drive", f"127.0.0.1:{port}", str(port), "http", "direct", "fresh", "1024", "0", "2", "1000", "0", "200"], capture_output=True, text=True, timeout=15)
            measured = json.loads(result.stdout)
            self.assertNotEqual(result.returncode, 0)
            self.assertGreater(measured["errors"], 0)
            self.assertLessEqual(measured["errors"], 2)
            self.assertEqual(measured["successes"] + measured["errors"] + measured["unmeasured_operations"], 1000)
            self.assertGreater(measured["unmeasured_operations"], 990)
            self.assertIn("HTTP headers", result.stderr)
            self.assertLess(time.monotonic() - started, 13)
        finally:
            stop.set()
            server.join()
            listener.close()
            for connection in connections:
                connection.close()

    def test_open_loop_keeps_offering_arrivals_when_origin_is_slow(self):
        metadata = json.loads(run.info(["cargo", "metadata", "--no-deps", "--format-version=1"]))
        binary = Path(metadata["target_directory"]) / "release/examples/perf_io"
        with tempfile.TemporaryDirectory() as directory:
            log_path = Path(directory) / "origin.log"
            with log_path.open("w") as output:
                origin = subprocess.Popen([str(binary), "origin", "http", "1", "close", "50"], stdout=output, stderr=output)
                try:
                    target = run.ready(origin, log_path)
                    port = target.rsplit(":", 1)[1]
                    result = subprocess.run([str(binary), "open-loop", target, port, "http", "direct", "1", "0", "1", "1", "100", "0", "200"], capture_output=True, text=True, timeout=4)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    measured = json.loads(result.stdout)
                    self.assertEqual(measured["requests"], 100)
                    self.assertEqual(measured["successes"], measured["admitted"])
                    self.assertEqual(measured["admitted"] + measured["overload_dropped"] + measured["scheduler_missed"] + measured["unmeasured_operations"], 100)
                    self.assertGreater(measured["overload_dropped"], 0)
                    self.assertEqual(measured["errors"], 0)
                    self.assertEqual(measured["unmeasured_operations"], 0)
                    self.assertGreater(measured["p99_us"], 40000)
                    self.assertGreaterEqual(measured["elapsed_seconds"], 1)
                finally:
                    run.reap(origin, stop=True)

    def test_body_pacing_is_applied_to_download_and_upload_consumers(self):
        metadata = json.loads(run.info(["cargo", "metadata", "--no-deps", "--format-version=1"]))
        binary = Path(metadata["target_directory"]) / "release/examples/perf_io"
        for direction in ("download", "upload"):
            with self.subTest(direction=direction), tempfile.TemporaryDirectory() as directory:
                response = 1048576 if direction == "download" else 1
                upload = 1048576 if direction == "upload" else 0
                origin_env = run.clean_env()
                driver_env = run.clean_env()
                if direction == "download":
                    driver_env["PERF_DRIVER_READ_DELAY_MS"] = "2"
                else:
                    origin_env["PERF_ORIGIN_READ_DELAY_MS"] = "2"
                path = Path(directory) / "origin.log"
                with path.open("w") as output:
                    origin = subprocess.Popen([str(binary), "origin", "http", str(response), "close"], stdout=output, stderr=output, env=origin_env)
                    try:
                        target = run.ready(origin, path)
                        port = target.rsplit(":", 1)[1]
                        result = subprocess.run([str(binary), "drive", target, port, "http", "direct", "fresh", str(response), str(upload), "1", "1", "0", "200"], env=driver_env, capture_output=True, text=True, timeout=4)
                        self.assertEqual(result.returncode, 0, result.stderr)
                        sample = json.loads(result.stdout)
                        self.assertEqual(sample["successes"], 1)
                        self.assertEqual(sample["errors"], 0)
                        self.assertGreater(sample["p50_us"], 50000)
                    finally:
                        run.reap(origin, stop=True)



if __name__ == "__main__":
    unittest.main()
