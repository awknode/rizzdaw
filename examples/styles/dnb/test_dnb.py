"""Offline G2 content checks. No CLI or generated media required."""
import json
import math
from pathlib import Path
import unittest

import jsonschema


HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACKS = {t['role']: t for t in PACK['tracks']}


class GlassViaduct(unittest.TestCase):
    def test_schema_and_sections(self):
        schema = HERE.parents[2] / 'docs/schema/style.schema.json'
        jsonschema.validate(PACK, json.loads(schema.read_bytes()))
        self.assertEqual(PACK['meta']['bpm'], dict(min=172, default=174, max=176))
        self.assertEqual(PACK['mix']['targets']['integrated_lufs'], [-11, -7])
        self.assertEqual(len(TRACKS), len(PACK['tracks']))
        self.assertEqual([(s['name'], s['bars']) for s in PACK['sections']],
                         [('Intro', 4), ('Drop', 8), ('Roller', 4), ('Break', 4)])
        intro, drop, roller, outro = (set(s['active']) for s in PACK['sections'])
        self.assertEqual(intro, {'pad', 'hats'})
        self.assertEqual(drop, {'kick', 'snare', 'hats', 'bass', 'sub'})
        self.assertEqual(roller, drop | {'perc'})
        self.assertEqual(outro, {'pad', 'snare'})

    def test_two_step_and_backbeat(self):
        for role, hits in [('kick', [0, 10]), ('snare', [4, 12])]:
            rack = TRACKS[role]['source']['rack']
            primary = rack['pads'][0]
            self.assertEqual((primary['sound'], primary['cycle']), (role, 16))
            self.assertEqual([i for i, v in enumerate(primary['steps']) if v >= 110], hits)
        for role in ('kick', 'snare', 'hats', 'perc'):
            rack = TRACKS[role]['source']['rack']
            for pad in rack['pads']:
                self.assertIn(pad['sound'], ('kick', 'snare', 'clap', 'hat', 'perc'))
                for i, page in enumerate(pad.get('extra', []), 1):
                    self.assertEqual(len(page), 16)
                    self.assertTrue(all(0 <= v <= 127 for v in page))
                    if i * 16 >= rack['length']:
                        self.assertFalse(any(page))

    def test_same_pitch_under_both_halves_of_the_sweep(self):
        bass, sub = (TRACKS[r]['source'] for r in ('bass', 'sub'))
        self.assertEqual(sub['forge']['route'], [])
        self.assertEqual(sub['forge']['set']['osc1.pos'], 0)
        for src in (bass, sub):
            self.assertEqual(src['forge']['set']['mode'], 'mono')
            self.assertEqual(src['compose']['style'], 'chords')
            self.assertEqual(src['compose']['scale'], 'minor')
        degrees = bass['compose']['progression']
        self.assertEqual(degrees, sub['compose']['progression'])
        self.assertEqual(bass['compose']['root'] - sub['compose']['root'], 24)
        # Last-note priority chooses the diatonic fifth, not the chord root.
        fifths = [7, 8, 10, 12, 14, 15, 17]
        self.assertEqual({sub['compose']['root'] + fifths[d-1] for d in degrees}, {33, 36, 38})
        for section in PACK['sections'][1:3]:
            for shift in section['variations']:
                line = degrees[shift:] + degrees[:shift]
                self.assertEqual(line[::2], line[1::2])
        patch = bass['forge']
        p = patch['set']
        self.assertEqual((p['osc1.table'], p['osc1.unison']), ('Basic', 2))
        self.assertGreater(p['osc1.detune'], 0)
        self.assertEqual((p['lfo1.shape'], p['lfo1.sync'], p['lfo1.fine']), ('sine', '1/1', 0))
        self.assertEqual((p['lfo1.origin'], p['lfo1.global'], p['lfo1.bipolar']), ('transport', True, True))
        self.assertEqual(patch['route'], [dict(slot=1, source='lfo1', dest='osc1.pos', depth=0.24)])
        self.assertLess(p['osc1.pos'] - 0.24, 0.1)
        self.assertGreater(p['osc1.pos'] + 0.24, 0.5)

    def test_recipe_and_stereo_media_budget(self):
        # Worst tempo, 48 kHz stereo float, reserve a tick plus header per file.
        def cost(bars, tail=0):
            return 4096 + 8 * math.ceil(48000 * ((bars + 1/3840) * 240/172 + tail))

        mix = PACK['mix']
        actions = len(mix['master']) + len(mix['ducks'])
        total = 0
        for role, track in TRACKS.items():
            actions += 1 + len(track['chain'])
            source = track['source']
            rack = source.get('rack')
            if rack:
                actions += 1
                total += cost(rack['length'] // 16)
            end = last = 0
            for section in PACK['sections']:
                bars = section['bars']
                end += bars
                if role not in section['active']:
                    continue
                last = end
                if rack:
                    actions += math.ceil(bars * 16 / rack['length'])
                else:
                    actions += 2  # compose and clip
                    total += cost(bars)
            if 'forge' in source:
                actions += 1
                total += cost(last, 30)
        self.assertEqual(actions, 53)
        self.assertLess(total, 64 << 20)


if __name__ == '__main__':
    unittest.main()
