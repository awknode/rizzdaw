"""End-to-end subprocess controls; no native binaries or user data required."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

if __package__:
    from . import seeded_graph as g
else:
    import seeded_graph as g


FAKE = r'''
import hashlib, json, os, struct, sys, time
from pathlib import Path

def sha(data):
    return hashlib.sha256(data).hexdigest()

mode = sys.argv[1]
assert Path.home() == Path.cwd()
raw = Path('plan.json').read_bytes()
p = json.loads(raw)
assert sha(Path('pulses.wav').read_bytes()) == p['media_sha256']
if fault == 'slow': time.sleep(10)
if fault == 'crash': sys.exit(42)
if fault == 'unsupported': sys.exit(77)
if fault == 'warning': print('warning: fallback', file=sys.stderr)
if mode in ('validate', 'render'):
    assert json.loads(Path(sys.argv[2]).read_bytes()) == p['document']
    if mode == 'validate':
        Path('validated').touch()
        print('valid')
        sys.exit()
    assert Path('validated').exists()
    assert sys.argv[4:] == ['--range','0.25','--rate','48000','--block','512']
    frames = round(2880000 / p['document']['project']['tempo_bpm'])
    data = struct.pack('<ff', .125, .5 if fault == 'delta' else .25) * frames
    if fault == 'short': data = data[:-8]
    if fault == 'silent': data = bytes(len(data))
    header = struct.pack('<4sI8sIHHIIHH4sI', b'RIFF', 36+len(data), b'WAVEfmt ',
                         16, 3, 2, 48000, 384000, 8, 32, b'data', len(data))
    Path(sys.argv[3]).write_bytes(header + data)
    sys.exit()

assert [Path(a) for a in sys.argv[2:]] == [Path.cwd() / x for x in ('plan.json','session.rizz.json','')]
frames = p['frames']
spans = []
at = 0
while at < frames:
    for block in p['blocks']:
        n = min(block, frames-at)
        spans.append([at,n])
        at += n
        if at == frames: break
outputs = {}
def write(name, data):
    Path(name + '.f32le').write_bytes(data)
    outputs[name] = sha(data)

r = dict(schema='rizz-seed-capture/v1', mode=mode, plan_sha256=sha(raw), rate=48000,
         frames=frames, spans=spans, outputs=outputs, warnings=[], gaps=[])
if mode == 'live':
    value = .25
    if fault == 'unstable': value = os.getpid()
    if fault == 'nan': value = float('nan')
    state = dict(position_ticks=24, playing=True, latency_frames=128)
    if fault == 'pedal':
        if 'pedal' in p['keep']: value = .5
        else: state['playing'] = False  # A different failure must not shrink the first.
    write('master', struct.pack('<ff',value,0) + bytes(8*(frames-1)))
    r.update(applied=p['events'], state=state)
    if fault == 'omitted': r['applied'].pop()
else:
    Path('plan.sha256').write_text(sha(raw))
    master = [0.] * frames
    for name in set(p['stems'] + p['master_inputs']):
        post = struct.pack('<ff',.125,0) + bytes(8*(frames-1))
        write('post-' + name, post)
        d = p['remaining_frames'][name]
        if name in p['stems']:
            aligned = (bytes(8*d) + post)[:frames*8]
            if fault == 'badstem' and name == 'pcm': aligned = bytes(frames*8)
            write('stem-' + name, aligned)
        if name in p['master_inputs']: master[d] += .125
    write('master', b''.join(struct.pack('<ff', x,0) for x in master))
if fault == 'gaps': r['gaps'] = ['no pressure']
if fault == 'span': spans[-1][1] = 4
if fault == 'digest': outputs['master'] = 'a'*64
if fault == 'stale': r['plan_sha256'] = 'a'*64
Path('receipt.json').write_text(json.dumps(r, sort_keys=True))
'''


class Suite(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def check(self, mode, fault='', code=0, extra=(), plan=None):
        folder = Path(tempfile.mkdtemp(dir=self.root))
        out = folder / 'run'
        exe = Path(__file__).with_name('seed_suite.py')
        cmd = [sys.executable, '-B', exe, '--output', out, '--mode', mode, *extra]
        for side, bug in [('left',''), ('right',fault)]:
            path = folder / (side + '.py')
            path.write_text(f'fault = {bug!r}\n' + FAKE)
            cmd.extend(['--' + side, path, '--' + side + '-revision', 'b'*40])
        if plan:
            path = folder / 'plan.json'
            path.write_bytes(g.canonical(plan))
            cmd.extend(['--replay', path])
        else:
            cmd.extend(['--seed', '42'])
        proc = subprocess.run(cmd, capture_output=True, timeout=20)
        report = json.loads((out / 'report.json').read_bytes())
        case = report['cases'][0]
        self.assertEqual(proc.returncode, code, (proc.stderr, case))
        self.assertEqual(report['producers']['right']['sha256'],
                         hashlib.sha256((folder / 'right.py').read_bytes()).hexdigest())
        self.assertEqual(report['untested'], sorted({'studio','static','live'} - {mode}))
        self.out = out / '42'
        return case

    def test_native_commands_and_float_bits(self):
        self.assertEqual(self.check('studio')['status'], 'pass')
        case = self.check('studio', 'delta', 1)
        self.assertEqual(case['failures'], ['studio:pcm:master'])
        self.assertEqual(case['comparison']['master']['first_bit_difference'], [0,'R'])
        for fault in ('short', 'warning', 'silent'):
            self.assertEqual(self.check('studio', fault, 2)['status'], 'error')

    def test_static_reconcile_and_pairwise(self):
        self.assertEqual(self.check('static')['status'], 'pass')
        case = self.check('static', 'badstem', 1)
        self.assertEqual(case['failures'], ['static:right:reconcile:stem-pcm', 'static:pcm:stem-pcm'])

    def test_bad_live_evidence(self):
        self.assertEqual(self.check('live')['status'], 'pass')
        for fault in ('omitted', 'digest', 'stale', 'span', 'nan', 'crash', 'unsupported', 'gaps'):
            with self.subTest(fault=fault):
                case = self.check('live', fault, 2, ['--reduce-budget','4'])
                expected = 'unsupported' if fault in ('unsupported','gaps') else 'error'
                self.assertEqual(case['status'], expected)
                self.assertNotIn('reduction', case)

    def test_timeout(self):
        self.assertIn('timeout', self.check('live', 'slow', 2, ['--timeout','.4'])['error'])

    def test_reduction_and_replay(self):
        plan = g.build(42, {'forge0','live','pedal','pcm','overlap'})
        case = self.check('live', 'pedal', 1, ['--reduce-budget','24'], plan)
        reduced = g.load(self.out / 'reduced' / 'plan.json')
        self.assertEqual(reduced['keep'], ['forge0','live','pedal'])
        self.assertTrue(case['reduction']['stats']['one_minimal'])
        self.assertEqual(case['reduction']['replay']['failures'], ['live:pcm:master'])
        self.assertEqual(self.check('live', 'pedal', 1, plan=reduced)['failures'], case['failures'])

    def test_unstable_replay_is_not_reduced(self):
        case = self.check('live', 'unstable', 2, ['--reduce-budget','4'])
        self.assertIn('unstable replay', case['error'])
        self.assertNotIn('reduction', case)


if __name__ == '__main__':
    unittest.main()
