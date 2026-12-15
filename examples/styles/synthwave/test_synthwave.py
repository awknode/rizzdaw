"""Static arrangement, articulation and signal-path checks."""
import json
from pathlib import Path
import unittest

import jsonschema

HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACKS = {t['role']: t for t in PACK['tracks']}


class FlyoverLights(unittest.TestCase):
    def test_plate_is_cut_after_the_backbeat(self):
        jsonschema.validate(PACK, json.loads((HERE.parents[2] / 'docs/schema/style.schema.json').read_bytes()))
        self.assertEqual(PACK['meta']['bpm'], dict(min=90, default=100, max=110))
        snare = TRACKS['snare']
        pads = snare['source']['rack']['pads']
        self.assertEqual({i for p in pads for i, v in enumerate(p['steps']) if v}, {4, 12})
        self.assertTrue(any(p['sound'] == 'snare' and min(p['steps'][4::8]) > 100 for p in pads))
        self.assertEqual([d['type'] for d in snare['chain'] if d['enabled']],
                         ['builtin.reverb', 'builtin.gate'])
        plate, gate = [d['params'] for d in snare['chain']]
        self.assertEqual(plate['mode'], 2)
        self.assertTrue(20 < plate['mix'] < 80)
        self.assertGreater(plate['decay_ms'], 120000 / 90)
        self.assertLess(gate['hold_ms'] + gate['release_ms'], 60000 / 110)
        self.assertGreater(gate['range_db'], 40)

    def test_lead_and_arp_answer_in_separate_registers(self):
        bass, lead = [TRACKS[r]['source'] for r in ('bass', 'lead')]
        b, l = bass['compose'], lead['compose']
        self.assertEqual((b['style'], l['style']), ('arp', 'bass'))
        self.assertEqual(l['root'] - 12 - b['root'], 24)
        self.assertEqual(l['progression'], b['progression'])
        self.assertEqual(bass['forge']['set']['mode'], 'mono')
        patch = lead['forge']['set']
        self.assertEqual(patch['osc1.unison'], 5)
        self.assertTrue(0.08 < patch['osc1.detune'] < 0.2 and patch['osc1.blend'] > 0)
        bars = [s['active'] for s in PACK['sections'] for _ in range(s['bars'])]
        self.assertEqual([i for i, roles in enumerate(bars, 1) if 'lead' in roles], [3, 4, 5, 6])
        self.assertTrue(all({'bass', 'kick'} <= set(roles) for roles in bars))
        answer = PACK['sections'][1]
        for seed, expected in [(7, [1, 6, 4, 7]), (8, [3, 4, 5, 1])]:
            start = answer['variations'][(seed + 1) % len(answer['variations'])]
            self.assertEqual(b['progression'][start:start + answer['bars']], expected)


if __name__ == '__main__':
    unittest.main()
