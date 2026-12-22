from pathlib import Path
import subprocess
import tempfile
import unittest

import spike_pair as pair
import pair_report


class SpikeOverlay(unittest.TestCase):
    def test_coverage_order_and_hash_drift(self):
        rows = []
        for n, block, sec in pair_report.WORKLOADS:
            for i in range(16):
                timing = dict(wall_ns=100000000, p95_ns=20, p99_ns=25, max_ns=32, misses=0,
                              callbacks=sec*48000//block, deadline_ns=block*10**9//48000,
                              finite=True, fnv1a64='1'*16)
                rows.append(dict(tracks=n, block=block, frames=sec*48000, rate=48000, spread=bool(i&8),
                                 limiter=bool(i&4), pair=i%4, order='BA' if i%2 else 'AB', a=timing,
                                 b=dict(timing, wall_ns=90000000 if i%2 else 110000000),
                                 residual=dict(first=None, peak=0., rms=0.)))
        report = pair_report.analyze(reversed(rows))
        self.assertEqual(len(report), 24)
        self.assertEqual(report[0]['wall_B_over_A']['BA'], .9)
        self.assertEqual(report[0]['wall_B_over_A']['AB'], 1.1)
        for corrupt in (rows[:-1], rows+[rows[0]], [dict(rows[0], order='BA')]+rows[1:]):
            with self.assertRaises(ValueError):
                pair_report.analyze(corrupt)
        rows[1]['a']['fnv1a64'] = '2'*16
        with self.assertRaisesRegex(ValueError, 'false parity'):
            pair_report.analyze(rows)
        rows[1]['b']['fnv1a64'] = '2'*16
        with self.assertRaisesRegex(ValueError, 'unstable'):
            pair_report.analyze(rows)

    def test_signed_zero_and_invalid_first_difference(self):
        timing = dict(wall_ns=10000000, p95_ns=10, p99_ns=20, max_ns=30, misses=0, callbacks=375,
                      deadline_ns=5333333, finite=True, fnv1a64='1'*16)
        first = dict(frame=0, channel='R', a_bits=0, b_bits=0x80000000)
        row = dict(tracks=1, block=256, frames=96000, rate=48000, spread=False, limiter=False,
                   pair=0, order='AB', a=timing, b=dict(timing, fnv1a64='2'*16),
                   residual=dict(first=first, peak=0., rms=0.))
        pair_report.validate(row)
        for invalid in (0x7f800000, 0x3f800000, 0):
            first['b_bits'] = invalid
            with self.assertRaises(ValueError):
                pair_report.validate(row)

    def test_pinned_fixture_and_single_entrypoint(self):
        try:
            bench = subprocess.check_output(
                ["git", "show", "68c49b0f:experimental/manifold-spike/src/bin/bench.rs"],
                cwd=pair.ROOT, stderr=subprocess.PIPE,
            )
        except subprocess.CalledProcessError:
            self.skipTest("requires local spike history at 68c49b0f")
        self.assertEqual(bench, pair.source())
        result = pair.generate(bench)
        fixture = bench[bench.index(b"fn build_session("):bench.index(b"fn summarize(")]
        self.assertIn(fixture.decode(), result)
        self.assertEqual(result.count("fn main()"), 1)
        self.assertNotIn("render_into(", result)
        with self.assertRaises(ValueError):
            pair.generate(bench.replace(b"64usize", b"32usize"))

    def test_refuses_existing_directory_and_nested_checkout(self):
        with tempfile.TemporaryDirectory() as path:
            with self.assertRaises(FileExistsError):
                pair.prepare(Path(path))
        with self.assertRaises(ValueError):
            pair.prepare(pair.ROOT / "forbidden-nested-checkout")
