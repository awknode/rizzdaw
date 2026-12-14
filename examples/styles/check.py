"""Standalone schema checks. Pass a wired CLI path for the real song test."""
import copy
import json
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


class StyleTests(unittest.TestCase):
    def test_schema(self):
        schema = json.loads((HERE.parents[1] / 'docs/schema/style.schema.json').read_bytes())
        jsonschema.Draft202012Validator.check_schema(schema)
        validator = jsonschema.Draft202012Validator(schema)
        pack = json.loads((PACK / 'style.json').read_bytes())
        validator.validate(pack)
        for path, bad in [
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
            wav = root / 'mix.wav'
            run(CLI, 'render', a, wav, '--pcm24')
            with wave.open(str(wav)) as f:
                self.assertEqual(f.getsampwidth(), 3)
                pcm = f.readframes(f.getnframes())
            peak = max(abs(int.from_bytes(pcm[i:i+3], 'little', signed=True))
                       for i in range(0, len(pcm), 3))
            self.assertTrue(1000 < peak < 8388607, peak)


if __name__ == '__main__':
    unittest.main()
