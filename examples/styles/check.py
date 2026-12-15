"""Standalone schema checks. Pass a wired CLI path for the real song test."""
import copy
import json
import subprocess
from pathlib import Path
import sys
import tempfile
import unittest
import wave

import jsonschema

from generate import build, canonical, run

HERE = Path(__file__).resolve().parent
PACK = HERE / 'minimal'
CLI = sys.argv.pop() if len(sys.argv) == 2 else None
INVALID_VOICES = [(('tracks', 0, 'modulators'), {}),
                  (('tracks', 0, 'source', 'forge'), dict(version=2, preset='Probe', set={}))]


def rack_track(role, sound):
    pads = [dict(sound=s, gain_db=-6, steps=[v] + [0] * 15)
            for s, v in [(sound, 96), ('hat', 0), ('perc', 0), ('clap', 0)]]
    rack = dict(version=2, length=16, swing=0, pads=pads)
    return dict(role=role, source=dict(rack=rack), chain=[], mix=dict(gain_db=-6, pan=0))


class StyleTests(unittest.TestCase):
    def assertRejected(self, root, pack, reason):
        (root / 'style.json').write_text(json.dumps(pack))
        for args in [('--check', root), ('--generate', root, '--seed', '7')]:
            result = subprocess.run([CLI, 'style', *args], capture_output=True)
            self.assertEqual(result.returncode, 64, result.stderr)
            error = json.loads(result.stdout)['error']
            self.assertEqual(error['code'], 'invalid_style')
            self.assertIn(reason, error['message'])

    @unittest.skipUnless(CLI, 'pass a wired rizzdaw-cli path')
    def test_rack(self):
        pack = json.loads((PACK / 'style.json').read_bytes())
        pack['tracks'] = [rack_track('kick', 'slice:1')]
        pack['sections'] = [dict(name='Probe', bars=1, energy=1, active=['kick'], variations=[0])]
        pack['mix'].update(buses=[], ducks=[])
        pack['agent'] = []
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertRejected(root, pack, 'slice')
            pack['tracks'] = [rack_track('kick', 'kick')]
            (root / 'style.json').write_text(json.dumps(pack))
            run(CLI, 'style', '--check', root)
            song = build(CLI, root, 7, root / 'rack')
            clip = json.loads(song.read_bytes())['project']['tracks'][0]['clips'][0]
            self.assertEqual(clip['org.rizzdaw.rack'], pack['tracks'][0]['source']['rack'])
            self.assertAudible(song, root / 'rack.wav')

    @unittest.skipUnless(CLI, 'pass a wired rizzdaw-cli path')
    def test_snare_roll_replays_two_editable_halves_and_reuses_only_matching_prints(self):
        pack = json.loads((HERE / 'dubstep/style.json').read_bytes())
        pack['tracks'] = [t for t in pack['tracks'] if t['role'] == 'perc']
        pack['sections'] = [dict(s, active=['perc']) for s in pack['sections'] if 'perc' in s['active']]
        pack['mix'].update(ducks=[], master=[])
        pack['agent'] = [dict(request='Soften roll', actions=[dict(op='mix', track='perc', volume_db=-9)])]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'style.json').write_text(json.dumps(pack))
            song = build(CLI, root, 7, root / 'roll')
            project = json.loads(song.read_bytes())['project']
            clips = project['tracks'][0]['clips']
            self.assertEqual(len(clips), 4)
            self.assertEqual(len(project['media']), 2)
            self.assertNotEqual(clips[0]['media'], clips[1]['media'])
            self.assertEqual([c['media'] for c in clips[:2]], [c['media'] for c in clips[2:]])
            for clip in clips[1::2]:
                last = clip['org.rizzdaw.rack']['pads'][0]
                self.assertEqual(last['extra'][2], [124] * 13 + [0] * 3)
                self.assertEqual(last['expression'][3]['ratchets'], [2] * 13 + [1] * 3)

    @unittest.skipUnless(CLI, 'pass a wired rizzdaw-cli path')
    def test_arrangement_budget(self):
        pack = json.loads((PACK / 'style.json').read_bytes())
        pack['tracks'].append(dict(copy.deepcopy(pack['tracks'][1]), role='sub'))
        drums = [rack_track(role, sound) for role, sound in
                 [('kick', 'kick'), ('snare', 'snare'), ('hats', 'hat')]]
        pack['tracks'].extend(drums)
        roles = [t['role'] for t in pack['tracks']]
        pack['sections'] = [dict(name=f'Test {i}', bars=bars, energy=i / 6,
                                 active=roles, variations=[0])
                            for i, bars in enumerate([16, 8, 16, 8, 8, 8], 1)]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertRejected(root, pack, '128 actions')
            for track in drums:
                rack = track['source']['rack']
                rack['length'] = 64
                for pad in rack['pads']:
                    pad['cycle'] = 16
            (root / 'style.json').write_text(json.dumps(pack))
            plan = json.loads(run(CLI, 'style', '--generate', root, '--seed', '7'))
            self.assertEqual(plan['bars'], 64)
            self.assertLessEqual(len(plan['recipe']['actions']), 128)
            self.assertEqual(len(plan['clips']), 48 + 18)
            song = build(CLI, root, 7, root / 'budget')
            project = json.loads(song.read_bytes())['project']
            tracks = {t['name']: t for t in project['tracks']}
            for role in roles:
                clips = tracks[role]['clips']
                self.assertEqual(len(clips), 16 if role in ('kick', 'snare', 'hats') else 6)
                self.assertEqual(sum(c['length_ticks'] for c in clips), 64 * 3840)

    @unittest.skipUnless(CLI, 'pass a wired rizzdaw-cli path')
    def test_instrument_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            for path, value in INVALID_VOICES:
                pack = json.loads((PACK / 'style.json').read_bytes())
                obj = pack
                for k in path[:-1]:
                    obj = obj[k]
                obj[path[-1]] = value
                self.assertRejected(Path(tmp), pack, path[-1])
            pack = json.loads((PACK / 'style.json').read_bytes())
            row = pack['tracks'][0]
            row['source']['forge'] = dict(version=1, preset='Probe', set={})
            self.assertRejected(Path(tmp), pack, 'unknown Forge preset')
            row['source']['forge']['preset'] = 'Crosswalk'
            row['modulators'] = [dict(source=dict(type='lfo', sync='1/8T'),
                                      targets=[dict(param='forge:osc1.pos', depth=0.125)])]
            (Path(tmp) / 'style.json').write_text(json.dumps(pack))
            for args in [('--check', tmp), ('--generate', tmp, '--seed', '7')]:
                result = subprocess.run([CLI, 'style', *args], capture_output=True)
                self.assertEqual(result.returncode, 0, result.stdout)
            actions = json.loads(result.stdout)['recipe']['actions']
            self.assertEqual([a['op'] for a in actions[-2:]], ['forge', 'modulate'])
            self.assertEqual(actions[-2]['preset'], 'Crosswalk')

    def test_schema(self):
        schema = json.loads((HERE.parents[1] / 'docs/schema/style.schema.json').read_bytes())
        jsonschema.Draft202012Validator.check_schema(schema)
        validator = jsonschema.Draft202012Validator(schema)
        pack = json.loads((PACK / 'style.json').read_bytes())
        validator.validate(pack)
        validator.validate(dict(pack, tracks=[rack_track('kick', 'kick')]))
        for path, bad in [
            *INVALID_VOICES,
            (('tracks', 0), rack_track('kick', 'slice:1')),
            (('tracks', 0, 'source'), {'sample': '../other.wav'}),
            (('tracks', 0, 'source', 'compose', 'root'), 85),
            (('tracks', 1, 'mix', 'pan'), 1.01),
            (('sections', 0, 'bars'), 0),
            (('sections', 0, 'active'), ['lead', 'lead']),
            (('meta', 'feel'), 'swing:90'),
            (('mix', 'targets', 'sidechain_dip_db'), [-1, 4]),
            (('agent', 0, 'actions', 0, 'op'), 'audio'),
        ]:
            obj = broken = copy.deepcopy(pack)
            for k in path[:-1]:
                obj = obj[k]
            obj[path[-1]] = bad
            self.assertFalse(validator.is_valid(broken), path)

    def test_rekey(self):
        def doc(a, b):
            return {'project': {'media': [{'id': a, 'rel_path': 'lead.wav', 'abs_path': a}],
                                'tracks': [{'id': b, 'clips': [{'media': a}]}], 'bus': b}}
        song = canonical(doc('a', 'b'), 5)
        self.assertEqual(song, canonical(doc('x', 'y'), 5))
        p = song['project']
        self.assertEqual(p['tracks'][0]['clips'][0]['media'], p['media'][0]['id'])
        self.assertEqual(p['bus'], p['tracks'][0]['id'])

    @unittest.skipUnless(CLI, 'pass a wired rizzdaw-cli path')
    def test_render(self):
        run(CLI, 'style', '--check', PACK)
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            a, b = (build(CLI, PACK, 7, root / name) for name in ['a', 'b'])
            self.assertEqual(a.read_bytes(), b.read_bytes())
            self.assertAudible(a, root / 'mix.wav')

    def assertAudible(self, song, wav):
        run(CLI, 'render', song, wav, '--pcm24')
        with wave.open(str(wav)) as f:
            self.assertEqual(f.getsampwidth(), 3)
            pcm = f.readframes(f.getnframes())
        peak = max(abs(int.from_bytes(pcm[i:i+3], 'little', signed=True))
                   for i in range(0, len(pcm), 3))
        self.assertTrue(1000 < peak < 8388607, peak)


if __name__ == '__main__':
    unittest.main()
