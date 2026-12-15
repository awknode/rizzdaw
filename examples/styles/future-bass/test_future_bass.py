"""Static score and patch checks for Kite Relay. No generated audio required."""
import json
from pathlib import Path
import unittest

import jsonschema


HERE = Path(__file__).resolve().parent
PACK = json.loads((HERE / 'style.json').read_bytes())
TRACK = {t['role']: t for t in PACK['tracks']}


class KiteRelay(unittest.TestCase):
    def test_sections_and_rise(self):
        schema = HERE.parents[2] / 'docs/schema/style.schema.json'
        jsonschema.validate(PACK, json.loads(schema.read_bytes()))
        self.assertEqual(PACK['meta']['bpm'], dict(min=140, default=160, max=160))
        self.assertEqual(len(TRACK), len(PACK['tracks']))
        build, drop = PACK['sections']
        self.assertEqual((build['name'], build['bars']), ('Build', 8))
        self.assertEqual(set(build['active']), {'fx', 'lead', 'hats'})
        self.assertEqual((drop['name'], drop['bars']), ('Drop', 4))
        self.assertEqual(set(drop['active']), {'chords', 'bass', 'kick', 'snare', 'hats'})
        rise = TRACK['fx']
        self.assertEqual(rise['build'], 'cutoff_rise')
        patch = rise['source']['forge']['set']
        self.assertEqual((patch['osc1.table'], patch['filter1.mode']), ('White Rapids', 'low'))
        self.assertEqual(patch['osc2.level'], 0)
        self.assertGreater(patch['osc1.level'], 0)
        self.assertEqual(rise['source']['forge']['route'], [])

    def test_chord_handoff_and_quarter_pump(self):
        chords = TRACK['chords']
        spec = chords['source']['compose']
        self.assertEqual((spec['style'], spec['root'], spec['scale']), ('chords', 44, 'major'))
        self.assertEqual(TRACK['bass']['source']['compose'], dict(spec, style='bass'))
        self.assertEqual(TRACK['lead']['source']['compose'], dict(spec, style='arp', root=56))
        patch = chords['source']['forge']['set']
        self.assertEqual((patch['mode'], patch['osc1.table'], patch['osc1.pos']), ('poly', 'Basic', 0.5))
        self.assertEqual(patch['osc1.unison'], 7)
        self.assertGreater(patch['osc1.detune'], 0)
        pump, = chords['chain']
        self.assertTrue(pump['enabled'])
        self.assertEqual((pump['type'], pump['params']['curve']), ('builtin.pump', 0))
        self.assertEqual(pump['params']['depth'], 84)

    def test_alternating_vowel_ends_before_next_eighth(self):
        lead = TRACK['lead']['source']['forge']
        patch = lead['set']
        self.assertEqual(patch['osc1.table'], 'Velvet Mouth')
        self.assertEqual((patch['lfo1.sync'], patch['lfo1.phase']), ('1/4', 0.25))
        self.assertTrue(patch['lfo1.global'] and patch['lfo1.bipolar'])
        self.assertEqual(lead['route'], [dict(slot=1, source='lfo1', dest='osc1.pos', depth=0.34)])
        self.assertEqual(patch['env1.sustain'], 0)
        attack = 10 * patch['env1.attack']
        decay = 0.001 * 20000 ** patch['env1.decay']
        self.assertLess(attack + decay, 0.9 * 30 / PACK['meta']['bpm']['max'])

    def test_stereo_budget_at_default_tempo(self):
        # Upper bound: count stereo MIDI backings, one print for each rack,
        # and each Forge owner's entire timeline plus 30 seconds of padding.
        ends = {}
        racks = {}
        elapsed = scores = clips = dry_bars = 0
        for section in PACK['sections']:
            bars = section['bars']
            elapsed += bars
            for role in section['active']:
                source = TRACK[role]['source']
                if 'rack' in source:
                    stride = source['rack']['length'] // 16
                    self.assertEqual(bars % stride, 0)
                    racks[role] = stride
                    clips += bars // stride
                else:
                    scores += 1
                    dry_bars += bars
                    if 'forge' in source:
                        ends[role] = elapsed
        self.assertEqual(ends, {'lead': 8, 'fx': 8, 'chords': 12})
        files = scores + len(racks) + len(ends)
        seconds = (dry_bars + sum(racks.values()) + sum(ends.values())) * 240 / PACK['meta']['bpm']['default']
        self.assertLess((seconds + 30 * len(ends)) * 48000 * 8 + files * 4096, 64 << 20)
        inserts = sum(len(t['chain']) for t in TRACK.values()) + len(PACK['mix']['master'])
        # One cutoff lane, one kick duck, one mix per track.
        actions = clips + 2 * scores + len(racks) + len(ends) + len(TRACK) + inserts + 2
        self.assertEqual(actions, 44)


if __name__ == '__main__':
    unittest.main()
