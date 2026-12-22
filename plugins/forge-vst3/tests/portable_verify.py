"""Run with python3 -B tests/portable_verify.py. No Cargo or native dependency."""
import math
from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import verify_portable as v


class PortableTests(unittest.TestCase):
    def test_checked_in_matrix_and_harness(self):
        cases = v.plan()['cases']
        self.assertEqual(len(cases), 129)
        self.assertEqual({c['rate'] for c in cases[:-1]}, set(v.RATES))
        self.assertEqual([cases[i]['key'] for i in (0, 1)], [38, 38])
        self.assertEqual(cases[-1]['frames'], 116129)
        source = (v.ROOT / 'src' / 'tests.rs').read_text(encoding='utf-8')
        for test in v.TESTS:
            self.assertIn(f'#[test]\nfn {test}()', source)

    @patch.object(v.subprocess, 'run')
    def test_do_not_count_filtered_or_ignored(self, cargo):
        cargo.return_value.stdout = 'test tests::a ... ok\ntest tests::b ... ignored\n'
        v.suite(['--lib'], ['tests::a'], {})
        with self.assertRaises(ValueError):
            v.suite(['--lib'], ['tests::a', 'tests::b'], {})

    def test_spectral_residual(self):
        samples = [math.sin(2*math.pi*8*i/256) for i in range(256)]
        d = v.diagnostics([0.] * 512, [x for s in samples for x in (s, -s)], 48000)
        self.assertEqual(d['dominant_error_hz'], 1500)
        self.assertAlmostEqual(d['rms_error'], math.sqrt(.5))

    def test_exact_even_when_numerically_equal(self):
        spec = dict(required=['test'], cases=[dict(index=0, frames=2, name='a', rate=48000)])

        def save(folder, last):
            folder.mkdir(exist_ok=True)
            data = struct.pack('<4f', 1., .5, .25, last)
            (folder / '000.f32le').write_bytes(data)
            v.dump(folder / 'plan.json', spec)
            v.dump(folder / 'report.json', dict(passed=['test'], pcm_sha256=[v.sha(data)]))

        with tempfile.TemporaryDirectory() as temp:
            a, b = Path(temp) / 'a', Path(temp) / 'b'
            save(a, 0.)
            save(b, 0.)
            reference = a / 'reference.json'
            v.dump(reference, dict(plan_sha256=v.sha((a / 'plan.json').read_bytes()),
                                   pcm_sha256=[v.sha((a / '000.f32le').read_bytes())]))
            self.assertTrue(v.compare(a, b, spec)['exact'])
            self.assertTrue(v.compare_hashes(reference, b, spec)['exact'])
            save(b, -0.)
            self.assertFalse(v.compare_hashes(reference, b, spec)['exact'])
            result = v.compare(a, b, spec)
            self.assertFalse(result['exact'])
            diff = result['differences'][0]
            self.assertEqual((diff['first_frame'], diff['channel'], diff['peak_error']), (1, 'R', 0.))
            (b / '000.f32le').write_bytes((a / '000.f32le').read_bytes())
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                v.compare(a, b, spec)
            with self.assertRaisesRegex(ValueError, 'digest mismatch'):
                v.compare_hashes(reference, b, spec)
            with self.assertRaisesRegex(ValueError, 'reference plan mismatch'):
                v.compare_hashes(reference, b, dict(spec, required=[]))
            save(b, float('nan'))
            with self.assertRaisesRegex(ValueError, 'nonfinite'):
                v.compare(a, b, spec)


if __name__ == '__main__':
    unittest.main()
