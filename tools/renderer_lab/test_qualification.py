"""Synthetic captures only; never consult local capture paths or environment flags."""
import contextlib
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

if __package__:
    from . import qualification as q
else:
    import qualification as q


class Qualification(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name) / 'secret-title'
        self.folder.mkdir()
        self.pin = self.folder.parent / 'trust'
        self.manifest = self.folder / 'manifest.json'
        self.producers = {s: dict(revision=c*40, binary_sha256=c*64)
                          for s, c in [('baseline', 'a'), ('candidate', 'b')]}

    def check(self, obj, code=2, command='custodian-song'):
        if obj is not None:
            raw = obj if type(obj) is bytes else q.canonical(obj)
            self.manifest.write_bytes(raw)
            self.pin.write_text(q.sha(raw) + '\n')
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            actual = q.main([command, str(self.folder), str(self.pin)])
        self.assertEqual(err.getvalue(), '')
        self.assertEqual(actual, code)
        result = json.loads(out.getvalue())
        if code == 2:
            self.assertEqual(result, {'status': 'invalid'})
        return result

    def test_history(self):
        refs = q.references()
        self.assertEqual(len(refs), 4)
        cases = {k: dict(before=q.PINS[k], after=q.PINS[k], source_schema_version=int(k[:2] != 'v0'),
                         read_only=False, save_as=True, warnings=[], opened=v, saved=v, reopened=v,
                         baseline_reopened=v) for k, v in refs.items()}
        newer = q.sha(q.canonical(dict(refs['sample-v1.rizz'], schema_version=2)))
        bad = json.loads((q.FIXTURES / 'v0-synthetic.json').read_bytes())
        bad['song']['lanes'][0]['fx'][0]['kind'] = 'reverb'
        bad_pin = q.sha(q.canonical(bad))
        obj = dict(schema='history/v1', producers=self.producers, cases=cases,
                   newer=dict(before=newer, after=newer, source_schema_version=2,
                              read_only=True, save_refused=True, wrote=False),
                   bad_v0=dict(before=bad_pin, after=bad_pin, error='migration', wrote=False))
        self.check(obj, 0, 'history')
        for row, field, value in [(obj['newer'], 'wrote', True), (obj['bad_v0'], 'error', 'ok'),
                                  (cases['v0-synthetic.json'], 'source_schema_version', False),
                                  (cases['sample-v1.rizz'], 'after', 'c'*64),
                                  (refs['sample-v1.rizz']['project']['tracks'][0]['devices'][1],
                                   'state_b64', ''),
                                  (refs['nl1-forge-mapped.rizz.json']['project'], 'extensions', {})]:
            with self.subTest(field=field), patch.dict(row, {field: value}):
                self.check(obj, 2, 'history')

    def song(self, frames=3):
        size = patch.object(q, 'FRAMES', frames)
        size.start()
        self.addCleanup(size.stop)
        inv = dict(project=q.sha(b'project'), media=[q.sha(b'audio')])
        (self.folder / 'project.bin').write_bytes(b'project')
        (self.folder / 'media-0000.bin').write_bytes(b'audio')
        mapping = {k: q.sha(k.encode()) for k in q.OUTPUTS}
        runs = {}
        for run in q.RUNS:
            side, mode, stage = run.split('-')
            (self.folder / f'{side}-{mode}-initial.saved').write_bytes(b'saved')
            outputs = {}
            for i, output in enumerate(q.OUTPUTS):
                data = bytes(8*(frames-1)) + struct.pack('<ff', (i+1)/16, -.25)
                (self.folder / f'{run}.{output}.f32le').write_bytes(data)
                outputs[output] = q.sha(data)
            runs[run] = dict(side=side, mode=mode, stage=stage, outputs=outputs, mapping=mapping,
                             saved_sha256=q.sha(b'saved'), binary_sha256=self.producers[side]['binary_sha256'],
                             opened_sha256=q.sha(b'saved') if stage == 'reopen' else inv['project'],
                             inventory_sha256=q.sha(q.canonical(inv)), rate=48000, frames=frames,
                             channels='LR f32le', start_frame=0, block=512, warnings=[], underruns=0,
                             fallback=False)
        return dict(schema='song/v1', producers=self.producers, runs=runs, inventory=inv, mapping=mapping)

    def test_exact_stream_and_signed_zero(self):
        self.assertEqual(q.FRAMES * 16, 153600000)
        obj = self.song(8193)
        expected = dict(status='ok', comparisons=56, runs=8, samples_per_run=8193*16, different=0)
        self.assertEqual(self.check(obj, 0), expected)
        path = self.folder / 'candidate-paged-reopen.stem-07.f32le'
        data = struct.pack('<f', -0.) + path.read_bytes()[4:]
        path.write_bytes(data)
        self.check(None)  # Tampering without a fresh receipt.
        obj['runs']['candidate-paged-reopen']['outputs']['stem-07'] = q.sha(data)
        self.assertEqual(self.check(obj, 1), dict(expected, status='different', different=1))

    def test_evidence(self):
        obj = self.song()
        row = obj['runs']['baseline-resident-reopen']
        for key, value in [('frames', 2), ('rate', 44100), ('stage', 'initial'), ('mode', 'paged'),
                           ('start_frame', False), ('opened_sha256', obj['inventory']['project']),
                           ('mapping', dict(row['mapping'], master='e'*64)), ('fallback', True),
                           ('inventory_sha256', 'f'*64), ('warnings', ['secret']), ('underruns', 1)]:
            with self.subTest(key=key), patch.dict(row, {key: value}):
                self.check(obj)
        with patch.dict(obj['mapping'], master=obj['mapping']['stem-01']):
            self.check(obj)
        self.check(obj, 0)
        self.manifest.write_bytes(self.manifest.read_bytes() + b' ')
        self.check(None)
        self.check(b'{"schema":"secret-title",' + q.canonical(obj)[1:])
        del obj['runs']['candidate-resident-reopen']
        self.check(obj)

    def test_invalid_pcm(self):
        obj = self.song()
        path = self.folder / 'candidate-paged-initial.master.f32le'
        for data in [bytes(24), b'x', b'x'*25, struct.pack('<f', float('nan'))*6,
                     struct.pack('<f', float('inf'))*6]:
            path.write_bytes(data)
            obj['runs']['candidate-paged-initial']['outputs']['master'] = q.sha(data)
            self.check(obj)
        path.unlink()
        self.check(obj)

    def test_input_bytes(self):
        obj = self.song()
        for name in ('project.bin', 'media-0000.bin', 'baseline-paged-initial.saved'):
            path = self.folder / name
            data = path.read_bytes()
            path.write_bytes(b'secret-title')
            self.check(obj)
            path.write_bytes(data)
        (self.folder / 'secret-title').touch()
        self.check(obj)


if __name__ == '__main__':
    unittest.main()
