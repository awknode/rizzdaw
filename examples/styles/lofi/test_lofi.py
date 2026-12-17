"""Offline score checks; no CLI or audio required."""
import json
from pathlib import Path
import unittest

import jsonschema

HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACKS = {t['role']: t for t in PACK['tracks']}


class ReceiptDrawer(unittest.TestCase):
    def test_schema_and_pocket(self):
        jsonschema.validate(PACK, json.loads((HERE.parents[2] / 'docs/schema/style.schema.json').read_bytes()))
        self.assertEqual(PACK['meta']['feel'], 'swing:58')
        self.assertEqual(TRACKS['bass']['source']['compose']['style'], 'bass')
        rack = TRACKS['perc']['source']['rack']
        self.assertEqual((rack['length'], rack['swing']), (16, 16))
        hits = {p['sound']: p['steps'] for p in rack['pads']}
        self.assertEqual([i for i, v in enumerate(hits['snare']) if v > 70], [4, 12])
        self.assertTrue(0 < hits['snare'][9] < 40)
        self.assertGreater(sum(v > 0 for v in hits['hat'][1::2]), 1)

    def test_keys_feed_and_noise_break(self):
        keys, = PACK['mix']['buses']
        self.assertEqual((keys['name'], keys['role']), ('Keys', 'group'))
        self.assertEqual([r for r, t in TRACKS.items() if t['mix'].get('bus') == 'Keys'], ['chords'])
        self.assertEqual(TRACKS['chords']['chain'], [])
        crush, tape = keys['chain']
        self.assertEqual((crush['type'], tape['type']), ('builtin.crush', 'builtin.saturation'))
        self.assertTrue(all(d['enabled'] and d['params']['mix'] > 0 for d in (crush, tape)))
        self.assertEqual(crush['params'], {'bits': 9, 'rate_hz': 9200, 'jitter': 0, 'mix': 42})
        self.assertGreater(tape['params']['drive_db'], 0)
        patch = TRACKS['fx']['source']['forge']['set']
        self.assertEqual((patch['osc1.table'], patch['osc2.level']), ('Library Air', 0))
        self.assertGreater(patch['osc1.level'], 0)
        bars = [s['active'] for s in PACK['sections'] for _ in range(s['bars'])]
        self.assertEqual([i for i, roles in enumerate(bars, 1) if 'fx' in roles], list(range(1, 7)))
        self.assertEqual(bars[6:8], [['chords'], ['chords']])

    def test_turnaround_changes_without_splitting_harmony(self):
        keys, bass = [TRACKS[r]['source']['compose'] for r in ('chords', 'bass')]
        for field in ('root', 'scale', 'progression'):
            self.assertEqual(keys[field], bass[field])
        degrees = keys['progression']
        for i, section in enumerate(PACK['sections']):
            choices = section['variations']
            a, b = [choices[(seed + i) % len(choices)] for seed in (7, 8)]
            self.assertNotEqual(degrees[a], degrees[b])
            if section['name'] == 'Clean Copy':
                self.assertEqual(degrees[a:a + 4], [4, 1, 7, 5])


if __name__ == '__main__':
    unittest.main()
