"""Synthetic fixture contracts, including a real process-boundary reducer test."""
import copy
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from uuid import UUID
import wave

if __package__:
    from . import seeded
else:
    import seeded

g = seeded.graph


def tracks(plan):
    return {t['name']: t for t in plan['document']['project']['tracks']}


class Seeded(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.plan = g.build(42)

    def test_seed_contract(self):
        raw = g.canonical(self.plan)
        self.assertEqual(g.sha(raw), 'cca6257b14092b48ff8ca4a192d6b16570c1635e637c752b1055c7fda525120e')
        self.assertEqual(raw, g.canonical(g.replay(json.loads(raw))))
        for bad in (True, -1, 2**32, 1.5, '42'):
            with self.assertRaises(ValueError):
                g.build(bad)

    def check_graph(self, p):
        project = p['document']['project']
        media, = project['media']
        ids = [project['id'], media['id']]
        by_id = {t['id']: t for t in project['tracks']}
        edges = []
        for t in project['tracks']:
            ids.append(t['id'])
            ids.extend(d['id'] for d in t['devices'])
            if g.FORGE in t:
                ids.append(t[g.FORGE]['id'])
                self.assertEqual(t['org.rizzdaw.live-midi'], 1)
            for c in t['clips']:
                ids.append(c['id'])
                self.assertEqual(c['media'], media['id'])
                self.assertLessEqual(c['length_ticks'] * 3000 / 96, media['frames'])
            m = t[g.MIX]
            if m['output']:
                self.assertEqual(by_id[m['output']][g.MIX]['role'], 'Group')
                edges.append((t['id'], m['output']))
            for send in m['sends']:
                self.assertEqual(by_id[send['target']][g.MIX]['role'], 'Return')
                edges.append((t['id'], send['target']))
            for key in m['device_keys']:
                self.assertIn(key['device'], [d['id'] for d in t['devices']])
                self.assertIn(key['source'], by_id)
                edges.append((key['source'], t['id']))
        self.assertEqual(len(set(ids)), len(ids))
        self.assertTrue(all(UUID(uid).version == 4 for uid in ids))
        # Independent cycle check includes non-audio detector edges.
        while edges:
            roots = {a for a, b in edges} - {b for a, b in edges}
            self.assertTrue(roots)
            edges = [(a, b) for a, b in edges if a not in roots]
        self.assertTrue(p['stems'])

    def test_seed_sweep_native_invariants(self):
        widths, tempos, patterns = set(), set(), set()
        for seed in [*range(64), 2**32 - 1]:
            p = g.build(seed)
            self.check_graph(p)
            self.assertLess(len(g.canonical(p)), 12 * 1024)
            self.assertEqual(sum(p['blocks']), 512)
            self.assertEqual(p['frames'], 32771)
            project = p['document']['project']
            tempos.add(project['tempo_bpm'])
            patterns.add(tuple(p['blocks']))
            instruments = [t for t in tracks(p).values() if g.FORGE in t]
            widths.add(len(instruments))
            for t in instruments:
                clip, = t['clips']
                first, second, *rest = clip[g.PATTERN]['midi']['notes']
                self.assertEqual(first['key'], second['key'])
                self.assertLess(second['start'], first['duration'])
                self.assertLessEqual(max(n['start'] + n['duration'] for n in rest), 960)
        self.assertEqual(widths, {2, 3, 4})
        self.assertEqual(len(tempos), 4)
        self.assertEqual(len(patterns), 3)

    def test_events_keys_and_simultaneous_lanes(self):
        p = self.plan
        tr = tracks(p)
        inner = tr['inner']
        mix = inner[g.MIX]
        self.assertEqual(mix['output'], tr['outer']['id'])
        self.assertEqual(mix['sends'][0]['target'], tr['fx']['id'])
        key, = mix['device_keys']
        self.assertEqual(key['source'], tr['pcm']['id'])
        lanes = inner[g.LANES]['lanes']
        self.assertEqual([lane['device'] for lane in lanes], [key['device']] * 2)
        curves = [mix['pan'], mix['volume']] + [lane['points'] for lane in lanes]
        self.assertEqual(len({tuple(pt['tick'] for pt in c) for c in curves}), 1)
        self.assertEqual(p['remaining_frames']['forge0'], 256)
        self.assertEqual(p['remaining_frames']['pcm'], 128)
        self.assertEqual(p['remaining_frames']['fx'], 0)
        events = p['events']
        self.assertEqual(events, sorted(events, key=lambda e: e[0]))
        self.assertIn([4096, 'replace-key', key['device'], tr['forge1']['id'], 'PostFader'], events)
        self.assertEqual([r[3] for r in events if r[1] == 'enabled'], [False, True])
        self.assertEqual([r[1] for r in events if r[0] == 511], ['pitch14', 'pressure'])
        active = set()
        pedal = False
        for frame, event, *args in events:
            if event == 'on':
                active.add(tuple(args[:4]))
            elif event == 'off':
                self.assertTrue(pedal)
                active.remove(tuple(args))
            elif event == 'cc64':
                pedal = bool(args[-1])
            elif event not in ('pitch14', 'pressure'):
                self.assertEqual(frame % 512, 0)
        self.assertFalse(active or pedal)

    def test_materialized_native_document_and_pcm(self):
        out = self.root / 'fixture'
        seeded.materialize(self.plan, out)
        with self.assertRaises(FileExistsError):
            seeded.materialize(self.plan, out)
        doc = json.loads((out / 'session.rizz.json').read_bytes())
        self.assertEqual(doc, self.plan['document'])
        root = Path(g.__file__).resolve().parents[2]
        schema = json.loads((root / 'docs/schema/rizz-project-v1.schema.json').read_bytes())
        self.assertTrue(set(schema['required']) <= doc.keys())
        for kind, rows in [('project', [doc['project']]), ('track', doc['project']['tracks']),
                           ('media', doc['project']['media'])]:
            for row in rows:
                self.assertTrue(set(schema['$defs'][kind]['required']) <= row.keys())
        path = out / doc['project']['media'][0]['rel_path']
        self.assertEqual(g.sha(path.read_bytes()), self.plan['media_sha256'])
        with wave.open(str(path), 'rb') as wav:
            self.assertEqual(wav.getparams()[:4], (2, 2, 48000, 32768))
            self.assertEqual(struct.unpack('<hh', wav.readframes(1)), (16384, -8192))
            wav.setpos(1028)
            self.assertEqual(struct.unpack('<hh', wav.readframes(1)), (-4096, 12288))

    def test_reject_invalid_evidence(self):
        path = self.root / 'input.json'
        for mutate in [lambda p: p.update(frames=0), lambda p: p.update(seed=True),
                       lambda p: p['keep'].remove('key'), lambda p: p['events'].reverse(),
                       lambda p: p['events'][0].__setitem__(2, 'missing-slot'),
                       lambda p: tracks(p)['inner'][g.MIX].update(output=tracks(p)['inner']['id']),
                       lambda p: tracks(p)['pcm'].update(volume_db=float('nan')),
                       lambda p: p['document']['project']['media'][0].update(rel_path='../input')]:
            damaged = copy.deepcopy(self.plan)
            mutate(damaged)
            path.write_text(json.dumps(damaged))
            with self.assertRaises(ValueError):
                g.load(path)
        for invalid in [b'{"seed":42,' + g.canonical(self.plan)[1:], b' ' * 32768 + b'{}']:
            path.write_bytes(invalid)
            with self.assertRaises(ValueError):
                g.load(path)

    def test_reduce_closes_dependencies_and_rechecks(self):
        calls = []

        def fails(data):
            p = g.replay(json.loads(data))
            calls.append(data)
            self.check_graph(p)
            events = {row[1] for row in p['events']}
            return {'replace-key', 'enabled'} <= events and sum(row[1] == 'on' for row in p['events']) == 2

        best, report = seeded.minimize(self.plan, fails)
        self.assertTrue(report['one_minimal'])
        self.assertEqual(calls[-1], g.canonical(best))
        self.assertEqual(report['calls'], len(calls))
        self.assertEqual(set(best['keep']), {'inner', 'forge0', 'forge1', 'pcm', 'compressor',
                                            'key', 'replace-key', 'bypass', 'live', 'overlap'})
        for name in ['forge0', 'forge1']:
            self.assertEqual(tracks(best)[name][g.FORGE], tracks(self.plan)[name][g.FORGE])
        self.assertEqual(g.build(42), self.plan)

    def test_reduce_budget_and_invalid_verdict(self):
        best, report = seeded.minimize(self.plan, lambda _: True, 3)
        self.assertFalse(report['one_minimal'])
        self.assertEqual(report['calls'], 3)
        self.assertLess(len(best['keep']), len(self.plan['keep']))
        for verdicts in ([False], [True, False]):
            with self.assertRaisesRegex(ValueError, 'did not reproduce'):
                seeded.minimize(self.plan, lambda _: verdicts.pop(0), 2)
        with self.assertRaisesRegex(ValueError, 'exited 1'):
            seeded.external([sys.executable, '-B', '-c', 'raise SystemExit(1)'])(b'')

    def test_external_reducer_and_replay_cli(self):
        cmd = [sys.executable, '-B', seeded.__file__]
        path = self.root / 'input.json'
        path.write_bytes(subprocess.check_output(cmd + ['generate', '42']))
        oracle = ('import json,sys; p=json.load(sys.stdin); '
                  'sys.exit(42 if any(e[1]=="cc64" for e in p["events"]) else 0)')
        proc = subprocess.run(cmd + ['reduce', '--budget', '64', str(path), '--',
                                     sys.executable, '-B', '-c', oracle], check=True, capture_output=True)
        self.assertTrue(json.loads(proc.stderr)['one_minimal'])
        self.assertEqual(json.loads(proc.stdout)['keep'], ['forge0', 'live', 'pedal'])
        path.write_bytes(proc.stdout)
        self.assertEqual(subprocess.check_output(cmd + ['replay', str(path)]), proc.stdout)

    def test_static_reconciliation_catches_stem_slip_and_master_leak(self):
        # A source post alone does not include the outer bus or wet return.
        p = self.plan
        size = 32771 * 8
        (self.root / 'plan.sha256').write_text(g.sha(g.canonical(p)))

        def impulse(name, frame, amplitude):
            data = bytearray(size)
            struct.pack_into('<ff', data, frame * 8, amplitude, -amplitude)
            (self.root / (name + '.f32le')).write_bytes(data)

        for name in p['stems']:
            impulse('stem-' + name, 256, .125)
            impulse('post-' + name, 128 if name == 'pcm' else 0, .125)
        impulse('post-outer', 128, .5)
        impulse('post-fx', 256, .25)
        impulse('master', 256, .875)
        self.assertEqual(seeded.reconcile(p, self.root)['failures'], [])
        impulse('stem-forge0', 255, .125)
        impulse('master', 256, .5)
        report = seeded.reconcile(p, self.root)
        self.assertEqual(report['failures'], ['stem-forge0', 'master'])
        self.assertEqual(report['max_master_error'], .375)
        impulse('master', 256, float('inf'))
        with self.assertRaisesRegex(ValueError, 'nonfinite'):
            seeded.reconcile(p, self.root)
        with self.assertRaisesRegex(ValueError, 'different plan'):
            seeded.reconcile(g.build(0), self.root)


if __name__ == '__main__':
    unittest.main()
