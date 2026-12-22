import json
from pathlib import Path
import random
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import architecture_pcm as pcm


class Diagnostics(unittest.TestCase):
    def test_gain_delay_and_polarity(self):
        rng = random.Random(17)
        x = [rng.uniform(-1, 1) for _ in range(1031)]
        gain = pcm.channel(x, [s*1.01 for s in x], 48000)
        self.assertAlmostEqual(gain['relative_rms'], .01)
        self.assertAlmostEqual(gain['magnitude_l2_ratio'], .01)
        self.assertEqual(gain['best_lag_frames'], 0)
        delayed = pcm.channel(x, [0., 0.] + x[:-2], 48000)
        self.assertEqual(delayed['best_lag_frames'], 2)
        self.assertGreater(delayed['relative_rms'], 1.)
        inverted = pcm.channel(x, [-s for s in x], 48000)
        self.assertEqual(inverted['magnitude_l2_ratio'], 0.)
        self.assertEqual(inverted['relative_rms'], 2.)

    def test_two_changes_and_missing_checkpoint(self):
        spec = pcm.v.plan()
        def row(i, end):
            return dict(index=i, frame=end, end=end, keys=[0]*32, notes=[0]*32,
                        parameters=[0]*14, cutoff_hz=[0]*32, events='', tail=False, sustain=False, serial=0)
        rows = [row(c['index'], n) for c in spec['cases'] for n in (1, 2, 256, 1024, c['frames'])]
        rows.append(row(128, 10000))
        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp)/'a', Path(tmp)/'b'
            a.write_text(json.dumps(rows))
            rows[6]['keys'][3] = 24
            rows[-1]['cutoff_hz'][2] = .25
            b.write_text(json.dumps(rows))
            result = pcm.compare_state(a, b, spec)
            self.assertEqual(len(result['changes']), 2)
            self.assertEqual(result['maximum_cutoff_error_hz'], .25)
            b.write_text(json.dumps(rows[1:]))
            with self.assertRaisesRegex(ValueError, 'incomplete trace'):
                pcm.compare_state(a, b, spec)


if __name__ == '__main__':
    unittest.main()
