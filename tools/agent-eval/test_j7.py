"""Offline synthetic routing proofs only; no executable or provider."""
from copy import deepcopy
from io import BytesIO
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import Mock, patch
import wave

import check_j7 as j7
from evaluate import score
from test_eval import routing
from workspace import STEMS, Workspace, rendered_wav, routing_stems, validate


def project_fixture():
    _, rows = routing()
    for name, row in rows.items():
        route = row.pop('mix')
        route.setdefault('role', 'Track')
        route.setdefault('output', None)
        route.setdefault('duck_from', None)
        route.setdefault('sends', [])
        route['version'] = 2
        row[j7.MIX] = route
        row.setdefault('volume_db', 0)
        row['pan'] = 0
    for name, db in [('Bass', -18), ('Pad', -15), ('Drums', -12)]:
        rows[name][j7.MIX]['sends'][0]['db'] = db
    return dict(project=dict(tracks=list(rows.values())))


class J7(unittest.TestCase):
    def test_sustained_parts_settle_before_six_unaltered_triggers(self):
        with tempfile.TemporaryDirectory() as root:
            routing_stems(Path(root))
            for name in STEMS:
                with wave.open(str(Path(root) / (name + '.wav'))) as f:
                    self.assertEqual((f.getframerate(), f.getnframes()), (44100, 226800))
                    pcm = struct.unpack('<226800h', f.readframes(226800))
                if name in ('Kick', 'Ghost'):
                    self.assertFalse(any(pcm[:9450]))
                    for start in range(9450, len(pcm), 37800):
                        self.assertGreater(max(pcm[start:start+2205]), 14000)
                        self.assertFalse(any(pcm[start+4851:start+37800]))
                else:
                    level = {'Bass': 8519, 'Pad': 4915, 'Drums': 1638}[name]
                    self.assertLess(max(map(abs, pcm[:441])), .03 * level)
                    self.assertAlmostEqual(max(pcm[4410:8820]), level, delta=2)

    def test_b8_recipe_and_unchanged_judge(self):
        record, _ = routing()
        data = record['observations']
        args = j7.recipe(data['initial'])
        validate('j7', 'apply', args, record['assets'])
        actions = args['actions']
        self.assertEqual([a['file'] for a in actions if a['op'] == 'audio'], [s+'.wav' for s in STEMS])
        self.assertEqual([(a['track'], a['sends'][0]['db']) for a in actions if 'sends' in a],
                         [('Drums', -12), ('Bass', -18), ('Pad', -15)])
        self.assertEqual(actions[-1]['duck']['from'], 'Ghost')
        self.assertNotIn('routing_recipe', {a['op'] for a in actions})
        log = dict(initial=data['initial'], final=data['final'])
        data['errors'] = []
        record['transcript'] = []
        ws = Mock(assets=set(record['assets']))
        ws.spec.cap = 15
        for name, value in [('plan', dict(ok=True)), ('apply', dict(ok=True, dry_run=False, changed=True,
                            actions=len(actions), revision=data['final'], source_revision=data['initial'])),
                            ('render', data['render']), ('listen', data['master'])]:
            ws.run.return_value = value
            j7.tool(ws, record, name, args if name in ('plan', 'apply') else {})
        for dip, passed in [(3, True), (2.99, False)]:
            data['master']['summary']['sidechain_dip_db'] = dip
            grade = score(record)
            self.assertEqual(grade['passed'], passed, grade['failures'])
            j7.verify(log, grade, data, data['render'], data['master'])
        data['master']['summary']['sidechain_dip_db'] = 3
        for count in (1, 0):
            data['master']['kicks'] = data['master']['kicks'][:count]
            grade = score(record)
            expected = {'half_time_kicks', 'max_kick_spacing_error'}
            if count == 0:
                expected.add('kick_grid_error_seconds')
            self.assertEqual(set(grade['failures']), expected)
            j7.verify(log, grade, data, data['render'], data['master'])
        for invalid in [dict(data, final='d'*64), dict(data, errors=['timeout'])]:
            with self.assertRaises(ValueError):
                j7.verify(log, grade, invalid, data['render'], data['master'])
        with self.assertRaises(ValueError):
            j7.verify(log, grade, data, dict(data['render'], sha256='c'*64), data['master'])

    def test_copies_keep_detector_and_preserve_final(self):
        project = project_fixture()
        saved = deepcopy(project)
        j7.bindings(project)
        for name in j7.SENDS:
            only = j7.tracks(j7.control(project, 'only', name))
            self.assertEqual([k for k, v in only.items() if v[j7.MIX]['sends']], [name])
            self.assertEqual(only['Drums']['volume_db'], -60)
            direct = j7.tracks(j7.control(project, 'direct', name))
            self.assertFalse(any(v[j7.MIX]['sends'] for v in direct.values()))
            self.assertTrue(direct['Ghost']['mute'] and direct['Ghost']['clips'])
            self.assertEqual({k for k, v in direct.items() if v['clips']}, {'Ghost', name})
            target = 'Parallel' if name == 'Drums' else 'Space'
            self.assertEqual(direct[name][j7.MIX]['output'], target)
            self.assertEqual(direct[target]['devices'], only[target]['devices'])
        self.assertEqual(saved, project)
        rows = j7.tracks(project)
        rows['Bass'][j7.MIX]['sends'][0]['db'] = -15
        rows['Pad'][j7.MIX]['sends'][0]['db'] = -18
        with self.assertRaisesRegex(ValueError, 'unexpected_send'):
            j7.bindings(project)

    def test_ghost_audio_is_the_only_change_and_all_six_bursts_matter(self):
        for name in ('Bass', 'Pad'):
            project = project_fixture()
            keyed = j7.control(project, 'reference', name)
            dry = j7.control(project, 'no-ghost', name)
            rows = j7.tracks(keyed)
            self.assertTrue(rows['Ghost']['clips'] and rows['Ghost']['mute'])
            self.assertFalse(rows['Kick']['clips'])
            rows['Ghost']['clips'] = []
            self.assertEqual(keyed, dry)
        solo = j7.tracks(j7.control(project, 'ghost-only'))
        self.assertEqual([n for n, t in solo.items() if t['clips']], ['Ghost'])
        self.assertTrue(solo['Ghost']['mute'])
        dry = [.25] * (2 * 226800)
        keyed = dry.copy()
        for frame in range(9450, 226800, 37800):
            keyed[2*frame:2*(frame+4851)] = [.25 * 10**(-12/20)] * 9702
        self.assertTrue(j7.ghost_depth(keyed, dry, 44100)['passed'])
        # A continuous full-depth gate cannot stand in for the alternating
        # release/attack of a sine. Conversely the sine is not a DC reference.
        self.assertFalse(j7.ghost_depth(keyed, dry, 44100, sine_hz=320)['passed'])
        self.assertFalse(j7.ghost_depth([.25 * 10**(-12/20)] * len(dry), dry, 44100)['passed'])
        burst = dry.copy()
        for frame in range(9450, 226800, 37800):
            burst[2*frame:2*(frame+4851)] = [.25 * 10**(-11.867/20)] * 9702
        self.assertFalse(j7.ghost_depth(burst, dry, 44100)['passed'])
        self.assertTrue(j7.ghost_depth(burst, dry, 44100, sine_hz=400)['passed'])
        burst[2*220500:] = [.125] * (2 * 6300)
        self.assertFalse(j7.ghost_depth(burst, dry, 44100, sine_hz=400)['passed'])
        keyed[2*198450:] = dry[2*198450:]
        self.assertFalse(j7.ghost_depth(keyed, dry, 44100)['passed'])
        self.assertFalse(j7.ghost_depth(dry, dry, 44100)['passed'])

    def test_signed_stereo_controls_reject_false_positives(self):
        off = [.5, .5, .25, .25]
        ref = [1, 1, -1, -1]
        wet = [.01, -.02, .015, .005]
        def add(a, b, scale=1):
            return [x + y * scale for x, y in zip(a, b)]
        other = [.1, -.1, .1, -.1]
        without = add(off, other)
        full = add(without, wet)
        for name, db in [('Bass', -18), ('Pad', -15), ('Drums', -12)]:
            takes = dict(reference=ref, direct=wet, only=add(off, wet), minus=without, muted=off,
                         flat=add(off, ref, 10**(db/20)), lower=add(off, ref, 10**((db-6)/20)))
            takes['fader-off'] = other
            takes['fader'] = add(other, ref, 10**((db if name == 'Drums' else db-9)/20))
            result = j7.measure(name, full, off, takes.__getitem__)
            self.assertTrue(result['passed'])
            self.assertAlmostEqual(result['tests']['flat']['measured_db'], db)
            for kind, value in [('flat', add(off, ref, 10**((db+3)/20))),  # swapped level
                                ('flat', add(takes['flat'], other)),  # orthogonal bleed, right fitted dB
                                ('flat', add(off, [1, -1, 1, -1], 10**(db/20))),  # same RMS
                                ('lower', takes['flat']), ('fader', other), ('only', off), ('minus', full),
                                ('muted', add(off, wet)), ('direct', wet[::-1])]:
                bad = dict(takes, **{kind: value})
                self.assertFalse(j7.measure(name, full, off, bad.__getitem__)['passed'], (name, kind))
        for ref in ([0]*4, [1]*3, [float('nan')]*4):
            with self.assertRaises(ValueError):
                j7.compare(full, off, ref, 0)

    def test_whole_mix_reconstruction_catches_shared_bleed(self):
        # Three independent stereo signatures. A fault active whenever at
        # least two sends exist cancels in each leave-one-out comparison.
        reference = {'Bass': [.2, .2, -.2, -.2], 'Pad': [.1, -.1, .1, -.1], 'Drums': [.05]*4}
        wet = {'Bass': [.01, .02, .03, .04], 'Pad': [.02, .01, -.04, .03], 'Drums': [-.03]*4}
        off = [.25]*4
        def mix(names, bleed):
            return [x + bleed + sum(wet[n][i] for n in names) for i, x in enumerate(off)]

        def capture(ws, log, project, geometry, kind, name=None):
            doc = j7.control(project, kind, name)
            rows = j7.tracks(doc)
            active = [k for k, v in rows.items() if v[j7.MIX]['sends']]
            if kind == 'reference':
                return reference[name]
            if kind == 'direct':
                return wet[name]
            if kind in ('flat', 'lower', 'fader'):
                send, = rows[name][j7.MIX]['sends']
                db = send['db'] + (rows[name]['volume_db'] if send['tap'] == 'PostFader' else 0)
                return [x + y * 10**(db/20) for x, y in zip(off, reference[name])]
            if kind == 'muted':
                return off
            return mix(active, bleed if len(active) >= 2 else 0)

        receipt = dict(rate=44100, frames=2)
        for bleed in (0, .02):
            log = {}
            with patch.object(j7, 'capture', side_effect=capture), \
                 patch.object(j7, 'ghost_controls', return_value={'passed': True}), \
                 patch.object(j7, 'audio', return_value=mix(reference, bleed)), \
                 patch.object(j7, 'rendered_wav', return_value=receipt):
                passed = j7.isolate(None, log, project_fixture(), None, receipt)
            self.assertTrue(all(item['passed'] for item in log['sends'].values()))
            self.assertEqual(passed, bleed == 0)

    def test_pcm_is_bound_to_the_receipt_and_geometry(self):
        path = Mock()
        path.stat.return_value.st_size = 52
        def wav(left):
            return BytesIO(struct.pack('<4sI8sIHHIIHH4sIff', b'RIFF', 44, b'WAVEfmt ', 16,
                                       3, 2, 48000, 384000, 8, 32, b'data', 8, left, -.5))
        with patch('workspace.local'):
            path.open.side_effect = lambda _: wav(.25)
            result = rendered_wav(path)
            self.assertEqual(list(j7.audio(path, result, (48000, 1))), [.25, -.5])
            with self.assertRaises(ValueError):
                j7.audio(path, result, (44100, 1))
            path.open.side_effect = lambda _: wav(float('inf'))
            with self.assertRaisesRegex(ValueError, 'wrong_render'):
                j7.audio(path, result, (48000, 1))
            with self.assertRaisesRegex(ValueError, 'invalid_pcm'):
                j7.audio(path, rendered_wav(path), (48000, 1))

    def test_stale_and_unverified_measurements_fail_closed(self):
        ws = Mock(current='mix.rizz', revision='a'*64, root=Path('private'))
        log = dict(selected=ws.current, final=ws.revision, pins={'Bass.wav': 'original'})
        with patch.object(j7, 'sha', return_value='changed'), self.assertRaisesRegex(ValueError, 'source_changed'):
            j7.pins(ws, log)
        for state in [dict(revision='b'*64), dict(warnings=['fallback']), dict(read_only=True)]:
            ws.invoke.return_value = dict(dict(ok=True, revision=ws.revision, warnings=[], read_only=False), **state)
            with self.assertRaisesRegex(ValueError, 'unverified_revision'):
                j7.inspect(ws, ws.current, ws.revision)
        probe = object.__new__(j7.RoutingProbe)
        probe.task, probe.revision, probe.root = 'j7', ws.revision, ws.root
        probe.log = dict(commands=[], phase='judge')
        with patch.object(Workspace, 'invoke', return_value=dict(revision='b'*64)), \
             patch('check_j3.save'), self.assertRaisesRegex(ValueError, 'stale_listen'):
            probe.invoke(['listen', ws.current])
