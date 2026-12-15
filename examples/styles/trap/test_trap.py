"""Offline source checks for Latchkey Rain. No CLI or media required."""
import json
from pathlib import Path
import unittest

import jsonschema


HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACK = {t['role']: t for t in PACK['tracks']}


class LatchkeyRain(unittest.TestCase):
    def test_sections_and_budget(self):
        schema = HERE.parents[2] / 'docs/schema/style.schema.json'
        jsonschema.validate(PACK, json.loads(schema.read_bytes()))
        self.assertEqual(PACK['meta']['bpm'], dict(min=140, default=144, max=150))
        self.assertEqual(PACK['meta']['feel'], 'half-time')
        self.assertEqual(len(TRACK), len(PACK['tracks']))
        sections = PACK['sections']
        self.assertEqual([s['bars'] for s in sections], [4, 8, 4, 4])
        self.assertEqual(set(sections[2]['active']), {'kick', 'snare', 'bass'})
        self.assertEqual(set(sections[1]['active']), set(TRACK))
        racks = {role: t['source']['rack']['length'] // 16 for role, t in TRACK.items()
                 if 'rack' in t['source']}
        self.assertEqual(racks, {'kick': 2, 'snare': 1, 'hats': 2})
        placements = scores = bars = 0
        for section in sections:
            for role in section['active']:
                if role in racks:
                    self.assertEqual(section['bars'] % racks[role], 0)
                    placements += section['bars'] // racks[role]
                else:
                    scores += 1
                    bars += section['bars']
        self.assertEqual((placements, scores, bars), (32, 6, 32))
        # Five mix edits, one Forge patch, one duck, inserts and rack drafts.
        inserts = sum(len(t['chain']) for t in TRACK.values()) + len(PACK['mix']['master'])
        actions = placements + scores * 2 + len(racks) + len(TRACK) + 2 + inserts
        self.assertEqual(actions, 56)
        # Stereo at 48 kHz, one dry print per rack, one padded Forge owner.
        frames = (bars + sum(racks.values()) + 20) * 80000 + 30 * 48000
        self.assertLess(frames * 8 + 10 * 4096, 64 << 20)

    def test_half_time_and_live_roll_cells(self):
        snare = TRACK['snare']['source']['rack']['pads'][0]
        self.assertEqual(snare['sound'], 'snare')
        self.assertEqual([i for i, v in enumerate(snare['steps']) if v], [8])
        hat = TRACK['hats']['source']['rack']['pads'][0]
        self.assertEqual(hat['sound'], 'hat')
        self.assertEqual(len(hat['expression']), 4)
        rolls = []
        for bar, (hits, expr) in enumerate(zip([hat['steps'], *hat['extra']], hat['expression'])):
            counts = expr.get('ratchets', [1] * 16)
            self.assertEqual((len(hits), len(counts)), (16, 16))
            for i, count in enumerate(counts):
                if count != 1:
                    self.assertGreater(hits[i], 0)
                    rolls.append((bar, i, count))
        self.assertEqual(rolls, [(0, 7, 3), (1, 13, 2), (1, 14, 4)])
        self.assertEqual(hat['expression'][1]['pitch'][13:15], [-3, -7])

    def test_stepped_808_and_dark_keys(self):
        bass = TRACK['bass']['source']
        notes = bass['compose']
        keys = TRACK['chords']['source']['compose']
        self.assertEqual((notes['style'], notes['scale'], notes['root']), ('bass', 'minor', 41))
        self.assertEqual(keys, dict(notes, style='chords', root=53))
        self.assertEqual(notes['progression'], [1, 1, 3, 2, 1, 4, 3, 2])
        self.assertEqual(bass['forge']['preset'], 'Long Chute')
        patch = bass['forge']['set']
        self.assertEqual((patch['mode'], patch['glide.time']), ('mono', 0))
        self.assertEqual(TRACK['chords']['chain'], [{'type': 'builtin.filter', 'enabled': True,
                                                   'params': {'mode': 0, 'freq_hz': 880, 'slope': 1}}])


if __name__ == '__main__':
    unittest.main()
