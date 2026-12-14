"""Independent Q2 comparator mutations. No engine required."""
import unittest

import matrix


def runs(case="near-dense", pairs=5, calls=256):
    rows = []
    for pair in range(pairs):
        for mode in ("scan", "index")[::1 if pair % 2 == 0 else -1]:
            rows.append(dict(case=case, pair=pair, mode=mode, seed=188,
                             rate=48000, block=256, channels=2, warmup=32,
                             workers=0, starvation=None, worker_misses=None,
                             lookup=("Small" if case == "deep" else "Indexed") if mode == "index" else "Scan",
                             fixture="f" * 64, pcm="a" * 64, hits=calls if case == "deep" else 256*calls,
                             xruns=0, plan_misses=0, retire_peak=0, installs=0,
                             elapsed_ns=10**9, rss_kib=None,
                             ns=[1000 if mode == "scan" else 800] * calls))
    return rows


class Comparison(unittest.TestCase):
    def test_deep_balanced_pairs_do_not_cancel_regressions(self):
        rows = runs("deep", 6, 1024)
        # AB gains three deadlines, BA loses two and regresses despite a good median.
        rows[0]["ns"][:3] = [6000000]*3
        rows[2]["ns"] = [1200]*1022 + [6000000]*2
        rows[2]["xruns"] = 1
        result = matrix.compare("deep", rows)
        self.assertEqual(result["median_pct"], 20)
        self.assertEqual(result["worst_regression_pct"], 20)
        self.assertEqual(result["worst_pair"], 1)
        self.assertEqual(result["positive_misses"], 2)
        self.assertEqual(result["positive_xruns"], 1)
        self.assertEqual(result["miss_deltas"], [-3, 2, 0, 0, 0, 0])
        self.assertIn("missing independent oracle", result["blockers"])
        self.assertIn("additional misses or xruns", result["blockers"])
        self.assertIn("p99 bound", result["blockers"])

    def test_duration_balance_and_order(self):
        for pairs, calls in ((5, 256), (6, 256), (7, 1024), (6, 1024), (8, 1024)):
            result = matrix.compare("near-dense", runs(pairs=pairs, calls=calls))
            self.assertEqual(result["balanced"], pairs % 2 == 0)
            self.assertEqual(not result["blockers"], calls >= 1024 and pairs % 2 == 0)
        rows = runs(pairs=6, calls=1024)
        rows[2], rows[3] = rows[3], rows[2]
        with self.assertRaises(ValueError):
            matrix.compare("near-dense", rows)

    def test_archive_checksum_and_no_clobber(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as directory:
            raw = Path(directory) / "trial.json"
            matrix.archive(raw, {"x": [1]})
            with self.assertRaises(FileExistsError):
                matrix.archive(raw, {})
            self.assertEqual(matrix.read_trial(raw)[0], {"x": [1]})
            raw.write_bytes(b'{"x":[2]}')
            with self.assertRaisesRegex(ValueError, "checksum"):
                matrix.read_trial(raw)

    def test_injected_delay_vectors(self):
        for case, counters in (("late-worker", (0, None, 1)), ("slow-reader", (0, 256, None))):
            audio = [0.25]*256 + [0.125]*256 + [0.5]*256
            matrix.check_delayed_completion(case, counters, audio, True, 0)
            for i, value in ((256, 0.), (511, 0.25), (512, 0.375), (767, 0.875)):
                mutated = audio.copy()
                mutated[i] = value
                with self.assertRaises(ValueError):
                    matrix.check_delayed_completion(case, counters, mutated, True, 0)
            for error, frames in ((False, 0), (True, 256)):
                with self.assertRaises(ValueError):
                    matrix.check_delayed_completion(case, counters, audio, error, frames)

    def test_repeatable_wrong_audio_cannot_override_schedule(self):
        import struct
        # Deterministic silence, shifted first impulse and quiet wrong channel.
        for frame, right in ((0, 0.), (24001, 0.), (24000, 0.01)):
            data = bytearray(262144*8)
            if frame:
                struct.pack_into("<ff", data, (frame-8192)*8, 0.5, right)
                struct.pack_into("<ff", data, (36000-8192)*8, 0.125, 0.)
            with self.assertRaises(ValueError):
                matrix.check_audio("routing", data)

    def test_median_of_paired_changes_not_change_of_medians(self):
        rows = runs()
        for row in rows:
            i = row["pair"]
            series = [100, 200, 300, 400, 500] if row["mode"] == "scan" else [90, 160, 90, 320, 550]
            row["ns"] = [series[i]] * 256
        result = matrix.compare("near-dense", rows)
        self.assertAlmostEqual(result["median_pct"], 20)
        self.assertTrue(result["noisy"])

    def test_tail_and_dropout_never_hidden_by_throughput(self):
        rows = runs()
        rows[1]["ns"][-3:] = [10000, 30000, 6000000]
        rows[1]["xruns"] = 1
        report = matrix.compare("near-dense", rows)
        self.assertEqual(report["runs"][1]["p99_ns"], 10000)
        self.assertEqual(report["runs"][1]["misses"], 1)
        self.assertTrue(report["new_dropouts"])

    def test_unpaired_mismatched_or_stale_data(self):
        for key, value in (("pcm", "b"*64), ("fixture", "b"*64), ("seed", 100),
                           ("pair", 2), ("mode", "scan"), ("lookup", "Dense"),
                           ("rate", 44100), ("block", 512), ("ns", [100]*255),
                           ("ns", [float("nan")]*256), ("hits", 65535)):
            with self.subTest(key=key), self.assertRaises(ValueError):
                rows = runs()
                rows[1][key] = value
                matrix.compare("near-dense", rows)
        with self.assertRaises(ValueError):
            matrix.compare("near-dense", runs()[:-2])

    def test_fault_contracts_are_exact(self):
        # Faults are separate from naturally observed load misses.
        for case, expected in (("retire-full", (1, None, None)),
                               ("slow-reader", (0, 256, None)),
                               ("late-worker", (0, None, 1)),
                               ("sparse", (0, None, None))):
            matrix.check_fault(case, *expected)
            for i in range(3):
                for value in [0, 2, 257]:
                    if expected[i] != value:
                        bad = list(expected)
                        bad[i] = value
                        with self.assertRaises(ValueError):
                            matrix.check_fault(case, *bad)


if __name__ == "__main__":
    unittest.main()
