from pathlib import Path
import subprocess
import tempfile
import unittest

import spike_pair as pair


class SpikeOverlay(unittest.TestCase):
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
