"""Platform-independent checks. Never launch an application."""

import argparse
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import bench


class Results(unittest.TestCase):
    def test_order(self):
        self.assertEqual(list(bench.schedule(3, "egui")), [
            (1, "egui"), (1, "rune"), (2, "rune"), (2, "egui"), (3, "egui"), (3, "rune")])
        self.assertEqual(list(bench.schedule(1, "rune")), [(1, "rune"), (1, "egui")])

    def test_cpu_uses_elapsed_time_and_machine_capacity(self):
        # 0.8 CPU seconds in 10 seconds across 4 logical processors = 2%.
        run = {"visible_ms": 180, "samples": [
            {"elapsed_s": 5, "cpu_100ns": 10_000_000, "working_set_bytes": 10485760},
            {"elapsed_s": 6, "cpu_100ns": 18_000_000, "working_set_bytes": 12582912},
            {"elapsed_s": 15, "cpu_100ns": 18_000_000, "working_set_bytes": 6291456},
        ]}
        self.assertEqual(bench.metrics(run, 4), {
            "visible_ms": 180, "idle_cpu_pct": 2, "working_set_mib": 28 / 3, "growth_mib": -4})
        with self.assertRaises(ValueError):
            bench.cpu_pct(run["samples"][1], run["samples"][0], 4)

    def test_delta_is_paired_and_excludes_partial_and_failed_pairs(self):
        samples = [{"elapsed_s": t, "cpu_100ns": 0, "working_set_bytes": 1} for t in (1, 2)]
        runs = [{"pair": n, "app": app, "visible_ms": ms, "samples": samples}
                for n, app, ms in [(1, "egui", 10), (1, "rune", 50), (2, "rune", 10),
                                   (2, "egui", 20), (3, "egui", 60), (3, "rune", 30),
                                   (4, "rune", 500), (5, "egui", 600)]]
        runs.append({"pair": 5, "app": "rune", "error": "timeout"})
        result = bench.summarize(runs, 8)
        self.assertEqual(result["complete_pairs"], 3)
        self.assertEqual(result["excluded_pairs"], 2)
        self.assertEqual(result["visible_ms"], {
            "egui_median": 20, "rune_median": 30, "paired_delta_median": -10})
        with self.assertRaises(ValueError):
            bench.summarize(runs + runs, 8)


class Launch(unittest.TestCase):
    def test_requires_explicit_exe(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder).resolve() / "my build.exe"
            path.touch()
            script = path.with_suffix(".cmd")
            script.touch()
            self.assertEqual(bench.executable(str(path)), str(path.resolve()))
            for invalid in (path.name, str(script), str(path.with_name("missing.exe"))):
                with self.assertRaises(argparse.ArgumentTypeError):
                    bench.executable(invalid)

    @patch("bench.subprocess.Popen")
    @patch("bench.time.sleep")
    @patch("bench.time.perf_counter", side_effect=[100, 100.125, 105.125, 106.125])
    def test_measure_timing_and_graceful_close(self, clock, sleep, popen):
        child = popen.return_value
        child.pid = 42
        child.poll.return_value = None
        child.wait.return_value = 0
        native = Mock()
        native.find_window.return_value = 123
        native.counters.side_effect = [(12_000_000, 100), (12_400_000, 110)]
        run = {"samples": []}
        options = argparse.Namespace(seconds=1, timeout=30, settle=5)
        bench.measure(native, ["test.exe"], run, options, 4)
        self.assertEqual(run["visible_ms"], 125)
        self.assertEqual(run["samples"][1]["cpu_pct"], 1)
        native.find_window.assert_called_once_with(42)
        native.request_close.assert_called_once_with(child, 123)
        child.wait.assert_called_once_with(timeout=10)

    @patch("bench.subprocess.Popen")
    @patch("bench.time.sleep")
    def test_lost_window_stops_launches_and_preserves_evidence(self, sleep, popen):
        child = popen.return_value
        child.pid = 42
        child.poll.return_value = None
        native = Mock()
        native.find_window.return_value = 123
        native.visible.side_effect = [True, False]
        native.counters.return_value = (12345, 1048576)
        options = argparse.Namespace(pairs=6, first="egui", seconds=10, timeout=30, settle=5, note="")
        output = io.StringIO()
        commands = {"egui": ["my build.exe", "a b&c"], "rune": ["other.exe"]}
        with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(bench.benchmark(options, commands, native, output, 8), 1)
        popen.assert_called_once_with(commands["egui"], executable="my build.exe", shell=False)
        native.request_close.assert_not_called()
        child.kill.assert_not_called()
        child.terminate.assert_not_called()
        config, run, summary = map(json.loads, output.getvalue().splitlines())
        self.assertEqual(config["commands"], commands)
        self.assertIn("no longer visible", run["error"])
        self.assertEqual(run["samples"][0]["working_set_bytes"], 1048576)
        self.assertEqual(summary["complete_pairs"], 0)


if __name__ == "__main__":
    unittest.main()
