"""Negative process checks for the benchmark supervisor and load driver."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import threading
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import run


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
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0)); listener.listen(); listener.settimeout(0.1)
        port = listener.getsockname()[1]
        stop = threading.Event()
        def slow_origin():
            while not stop.is_set():
                try:
                    connection, _ = listener.accept()
                except socket.timeout:
                    continue
                with connection:
                    connection.settimeout(1)
                    request = b""
                    while not request.endswith(b"\r\n\r\n"):
                        chunk = connection.recv(1)
                        if not chunk: break
                        request += chunk
                    time.sleep(0.05)
                    connection.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx")
        server = threading.Thread(target=slow_origin); server.start()
        try:
            result = subprocess.run([str(binary), "open-loop", f"127.0.0.1:{port}", str(port), "http", "direct", "1", "0", "1", "1", "100", "0", "200"], capture_output=True, text=True, timeout=4)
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
            stop.set(); server.join(); listener.close()


if __name__ == "__main__":
    unittest.main()
