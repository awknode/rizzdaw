"""Check the drumless phrase, source envelopes and moving timbre offline."""
import json
from pathlib import Path
import unittest

import jsonschema

HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACKS = {t['role']: t for t in PACK['tracks']}


class TidalGlass(unittest.TestCase):
    def test_sustained_octave_reflection(self):
        jsonschema.validate(PACK, json.loads((HERE.parents[2] / 'docs/schema/style.schema.json').read_bytes()))
        self.assertEqual(PACK['meta']['bpm'], dict(min=60, default=72, max=80))
        self.assertEqual(set(TRACKS), {'pad', 'chords'})
        low, high = [TRACKS[r]['source'] for r in ('pad', 'chords')]
        self.assertEqual(high['compose']['root'] - low['compose']['root'], 12)
        self.assertEqual(high['compose']['progression'], low['compose']['progression'])
        for source in (low, high):
            self.assertEqual(source['compose']['style'], 'chords')
            patch = source['forge']['set']
            self.assertGreaterEqual(patch['env1.attack'], 0.08)
            self.assertGreater(patch['env1.sustain'], 0.8)
            self.assertGreater(patch['env1.release'], 0.75)
        bars = [s['active'] for s in PACK['sections'] for _ in range(s['bars'])]
        self.assertEqual(len(bars), 10)
        self.assertTrue(all('pad' in roles for roles in bars))
        self.assertEqual([i for i, roles in enumerate(bars, 1) if 'chords' in roles], [5, 6])

    def test_seeded_cadence(self):
        progression = TRACKS['pad']['source']['compose']['progression']
        for seed, last in [(7, 1), (8, 5)]:
            phrase = []
            for i, section in enumerate(PACK['sections']):
                choices = section['variations']
                rotation = choices[(seed + i) % len(choices)]
                phrase.extend((progression * 2)[rotation:rotation + section['bars']])
            self.assertEqual(phrase[-1], last)
            if seed == 7:
                self.assertEqual(phrase[4:6], [3, 5])

    def test_slow_gliding_steps_keep_headroom(self):
        for role, sync, count in [('pad', '1/1', 5), ('chords', '1/2', 3)]:
            motion, = TRACKS[role]['modulators']
            source = motion['source']
            self.assertEqual((source['type'], source['sync']), ('steps', sync))
            self.assertEqual(len(source['steps']), count)
            self.assertTrue(all(0.75 <= s['glide'] <= 1 for s in source['steps']))
            values = [s['value'] for s in source['steps']]
            self.assertGreater(max(values) - min(values), 1)
            patch = TRACKS[role]['source']['forge']['set']
            for target in motion['targets']:
                base = patch[target['param'].removeprefix('forge:')]
                self.assertGreater(abs(target['depth']), 0.1)
                self.assertTrue(all(0 < base + v * target['depth'] < 1 for v in values))
        cutoff, position = TRACKS['pad']['modulators'][0]['targets']
        self.assertLess(cutoff['depth'] * position['depth'], 0)


if __name__ == '__main__':
    unittest.main()
