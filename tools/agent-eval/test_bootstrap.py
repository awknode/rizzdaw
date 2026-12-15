"""In-memory J3 operator boundaries. Never execute a CLI or provider."""
from copy import deepcopy
from pathlib import Path
import subprocess
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import check_j3 as probe
from evaluate import score
from grading import TASKS
from test_eval import drop
from workspace import Workspace, blank, encode


class Bootstrap(unittest.TestCase):
    def test_plans_and_applies_must_transition_from_the_selected_revision(self):
        ws = SimpleNamespace(root=Path('private'), current='Song.rizz', assets=set(), spec=TASKS['j3'],
                             revision='a'*64, initial='a'*64)
        record = {'transcript': []}
        log = {'projects': {}, 'sources': {}}
        files = []

        def run(name, args):
            if name == 'inspect':
                return dict(tracks=[], media=[], revision=ws.initial)
            self.assertEqual(args['revision'], ws.revision)
            result = dict(ok=True, source_revision=ws.revision, actions=len(args['actions']),
                          dry_run=name == 'plan', changed=True)
            if name == 'plan':
                roles = probe.BEAT if not files else probe.DROP
                result['state'] = dict(tracks=[dict(name=k) for k in roles])
            else:
                ws.revision = result['revision'] = ('b' if not files else 'c')*64
                ws.current = f'edit-{len(files)}.rizz'
                files.append(ws.root / f'{len(files)}.wav')
            return result

        def snapshot(_, roles, sources):
            sources.update({f.name: dict(file=f.name, bytes=1024) for f in files})
            return {role: dict(id=role, forge={'enabled': True}) for role in roles}

        ws.run = run
        with patch.object(Path, 'read_bytes', return_value=encode(blank()).encode()), \
             patch.object(Path, 'rglob', side_effect=lambda _: iter(files)), \
             patch.object(Path, 'stat', return_value=Mock(st_size=42)), \
             patch.object(probe, 'sha', return_value='stable'), patch.object(probe, 'snapshot', snapshot):
            probe.build(ws, log, record)
        self.assertEqual(log['revisions'], [c*64 for c in 'abc'])
        calls = [t['calls'][0] for t in record['transcript']]
        self.assertEqual([c['name'] for c in calls], ['plan', 'apply']*2)
        self.assertEqual(calls[0]['args'], calls[1]['args'])
        self.assertEqual(calls[2]['args'], calls[3]['args'])
        self.assertEqual(calls[1]['args']['actions'][1]['roles'], ['kick', 'snare', 'hats', 'bass'])
        self.assertEqual(calls[3]['args']['actions'][0]['roles'], ['sub'])
        self.assertEqual(calls[3]['args']['actions'][1]['duck_from'], 'kick')
        for change in (dict(dry_run=True), dict(changed=False), dict(source_revision='a'*64),
                       dict(revision='b'*64), dict(actions=1)):
            with self.assertRaises(ValueError):
                probe.receipt({**calls[3]['result'], **change}, calls[3]['args'], False)

    def test_snapshot_uses_score_sources_not_padded_print_lengths(self):
        ws = Workspace.__new__(Workspace)
        ws.root, ws.current, ws.revision = Path('private'), 'edit-4.rizz', 'a'*64
        tracks = [dict(name=k, id=k, clips=[dict(media=k)]) for k in probe.BEAT]
        tracks[-1].update(forge=dict(enabled=True, id='slot'), mix=dict(duck_from='kick'))
        clips = [dict(start=i*61440, length=61440, media=str(i), passthrough={
            'org.rizzdaw.pattern': dict(instrument='synth', midi=dict(notes=[{}]))}) for i in (0, 1)]
        saved = deepcopy(tracks)
        wrapper = saved[-1]['clips'][0]
        wrapper.update(length_ticks=190080, start_ticks=0)
        wrapper['org.rizzdaw.forge-score'] = dict(device='slot', clips=clips)
        media = [dict(id=k, path_relative=f'Forge-1/part-{k}.wav', content_hash='a'*64)
                 for k in (*probe.BEAT, '0', '1')]
        ws.run = Mock(return_value=dict(tracks=tracks, media=media, tempo_bpm=140, ppq=960,
            revision=ws.revision, warnings=[], sample_rate_hint=48000,
            master=dict(devices=[dict(enabled=True, type='builtin.limiter')])))
        with patch('workspace.local'), patch.object(probe, 'local'), patch.object(probe, 'sha'), \
             patch.object(Path, 'stat', return_value=Mock(st_size=1234)), \
             patch.object(Path, 'read_bytes', side_effect=lambda: encode({'project': {'tracks': saved}}).encode()):
            sources = {}
            result = probe.snapshot(ws, probe.BEAT, sources)
            self.assertEqual(result['bass']['score_ends'], [61440, 122880])
            self.assertIn('1', sources)
            wrapper['org.rizzdaw.forge-score']['device'] = 'other'
            with self.assertRaisesRegex(ValueError, 'wrong_score_sources'):
                probe.snapshot(ws, probe.BEAT, {})
            wrapper['org.rizzdaw.forge-score']['device'] = 'slot'
            media.pop()
            with self.assertRaisesRegex(ValueError, 'unbound_source'):
                probe.snapshot(ws, probe.BEAT, {})

    def test_diagnostics_preserve_failure_and_timeout_without_exposing_stderr(self):
        ws = probe.Probe.__new__(probe.Probe)
        ws.log = {'phase': 'judge', 'commands': []}
        ws.root, ws.cli = Path('private'), Path('cli')
        from io import BytesIO

        def timeout(*args, **kwargs):
            kwargs['stderr'].write(b'private error')
            raise subprocess.TimeoutExpired('listen', kwargs['timeout'])

        with patch('workspace.tempfile.TemporaryFile', side_effect=lambda **kw: BytesIO()), \
             patch('workspace.subprocess.run', side_effect=timeout):
            with self.assertRaises(subprocess.TimeoutExpired):
                ws.invoke(['listen', 'song.rizz'])
        self.assertEqual(ws.log['commands'][0]['stderr'], 'private error')
        self.assertIn('TimeoutExpired', ws.log['commands'][0]['error'])
        self.assertIsNone(Workspace.diagnostics)
        with self.assertRaises(ValueError):
            ws.invoke(['new-song'])

    def test_musical_failure_can_be_technically_complete_but_missing_capture_cannot(self):
        record = drop()
        data = record['observations']
        data['errors'] = []
        for clip in data['inspect']['tracks'][0]['clips']:
            pad = clip['rack']['pads'][0]
            del pad['cycle']
            pad['steps'] = [100 if i % 4 == 0 else 0 for i in range(16)]
            pad['extra'] = [[100]+[0]*15, [100, 0, 100]+[0]*13, [100, 0, 100]+[0]*13]
        # Nine programmed hits per four bars but only eight detections.
        data['master']['summary']['integrated_lufs'] = -15
        log = dict(revisions=[data['initial'], 'e'*64, data['final']])
        record['transcript'][-1:-1] = [dict(calls=[dict(name='listen', args={}, result={})]) for _ in range(5)]
        result = score(record)
        self.assertIn('kick_coverage', result['failures'])
        self.assertIn('integrated_lufs', result['failures'])
        probe.verify(log, result, data)
        for change in (dict(errors=['Bass:TimeoutExpired']), dict(final='x'*64)):
            with self.assertRaises(ValueError):
                probe.verify(log, result, {**data, **change})
        wrong = deepcopy(data)
        wrong['critique']['findings'][-1]['target']['section'] = 'Intro'
        with self.assertRaisesRegex(ValueError, 'wrong_section'):
            probe.verify(log, result, wrong)
