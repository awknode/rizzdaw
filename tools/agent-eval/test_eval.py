"""Synthetic replay only. No subprocess, temp output, endpoint or credentials."""
from copy import deepcopy
from io import BytesIO
from pathlib import Path
import struct
import unittest
from unittest.mock import Mock, patch

from evaluate import clean, compact, configuration, recipe_hash, report, run_session, score, selected_tasks
from grading import TASKS, grade, kick_grid
from workspace import STEMS, Workspace, decode, encode, rendered_wav, schemas, validate


def trace():
    return decode(Path(__file__).with_name('replay.json').read_bytes())['records'][0]


def evidence(record, actions, stems):
    # Synthetic observations for boundary tests, not a CLI creation recipe.
    call = record['transcript'][1]['calls'][0]
    call['args']['actions'] = actions
    call['result']['actions'] = len(actions)
    call['result']['recipe_sha256'] = recipe_hash(call['args'])
    d = record['observations']
    d['inspect']['tempo_bpm'] = 140
    n = 75600 * TASKS[record['task']].bars
    d['render'].update(rate=44100, frames=n)
    for name in ['master', *stems]:
        report = d.setdefault(name.lower(), {})
        report.update(revision=d['final'], tap='master' if name == 'master' else 'track_post_fader',
                      track=None if name == 'master' else name, start_sample=0, end_sample=n,
                      grid_bpm=140, sample_rate_hz=44100)
        report.setdefault('summary', {'sample_peak_dbfs': -12, 'sidechain_dip_db': 6})


def drop():
    record = trace()
    record['task'] = 'j3'
    d = record['observations']
    d['inspect']['ppq'] = 960
    pads = [dict(sound='kick', gain_db=0, steps=[110] + [0]*15, cycle=8)] + [
        dict(sound=name, gain_db=-9, steps=[0]*16) for name in ('perc', 'snare', 'hat')]
    clips = [dict(start_ticks=i, end_ticks=i+15360, length_ticks=15360, source_offset_frames=0,
                  rack=dict(version=2, length=64, swing=0, pads=deepcopy(pads)))
             for i in range(0, 122880, 15360)]
    d['inspect']['tracks'] = [dict(name='Kick', id='k', mute=False, clips=clips)] + [
        dict(name=role, id=role, clips=[dict(end_ticks=122880)], mute=False,
             mix={'duck_from': 'k', 'duck_db': 6}) for role in ('Sub', 'Bass')]
    d['master'].update(summary=dict(tempo_bpm=140.5, sub_correlation_ratio=.95,
                                   integrated_lufs=-11, true_peak_estimate_dbtp=-1, clipped_samples=0),
                       per_bar=[dict(bar=i + 1, snare_on_three=i < 29) for i in range(32)],
                       kicks=[dict(at_sample=i * 37800, dip_db=3) for i in range(64)])
    ids = ('tempo_bpm integrated_lufs true_peak_estimate_dbtp clipped_samples sidechain_dip_db '
           'sub_mono half_time_snare wobble tilt_db_per_octave').split()
    d['critique'] = {'revision': d['final'], 'range': dict(first_bar=1, last_bar=32),
                     'findings': [dict(id=k, severity='ok', measured=1) for k in ids]}
    for name in ('Snare', 'Hats'):
        d['inspect']['tracks'].append(dict(name=name, id=name, mute=False, clips=[dict(end_ticks=122880)]))
    roles = {t['name'].lower(): dict(track=t['name'], severity='ok', peak_dbfs=-12)
             for t in d['inspect']['tracks']}
    d['critique']['findings'].append(dict(id='section_activity.1', severity='ok',
        target=dict(section='Drop', active=list(roles)), measured=dict(roles=roles)))
    steps = [dict(length='1/4', rate=r) for r in ('1/8', '1/8T')]
    bass = d['inspect']['tracks'][2]
    bass.update(forge={'patch': {'set': {}, 'route': []}}, score_ends=[122880], motion=[dict(
        source=dict(type='lfo', pattern={'steps': steps}), targets=[dict(param='forge.filter1.cutoff', depth=.2)])])
    d['bass'] = {'kicks': deepcopy(d['master']['kicks']), 'per_bar': [dict(bar=i+1) for i in range(32)],
                 'per_beat': [dict(bar=i // 4 + 1, beat=i % 4 + 1, journey=dict(
        rate_hz=(140 / 30 if i % 2 == 0 else 7) if i < 96 else None,
        division='1/8' if i % 2 == 0 else '1/8T')) for i in range(128)]}
    evidence(record, [dict(op='riser', at_bar=1, bars=4, style='noise'),
                      dict(op='route', track='Bass', duck_from='Kick', duck_db=6),
                      dict(op='wobble', track='Bass', pattern=['1/8','1/8T'])], ['Bass','Sub','Kick'])
    return record


def routing():
    r = trace()
    r['task'] = 'j7'
    r['assets'] = [s + '.wav' for s in STEMS]
    d = r['observations']
    tracks = {n: dict(name=n, id=n, mute=False, solo=False, clips=[], devices=[], mix={'role': 'Track'})
              for n in ('Kick', 'Ghost', 'Bass', 'Pad', 'Drums', 'Space', 'Parallel', 'Drum bus')}
    d['sources'] = {n: n + '.wav' for n in STEMS}
    for n in STEMS:
        tracks[n]['clips'] = [dict(media=n, start_ticks=0, end_ticks=11520, source_offset_frames=0)]
    tracks['Ghost']['mute'] = True
    for name, db in [('Bass', -9), ('Pad', -12)]:
        tracks[name]['mix'].update(duck_from='Ghost', duck=dict(key_tap='PreFader', amount_db=12),
                                   sends=[dict(target='Space', db=db, tap='PostFader')])
    tracks['Drums'].update(volume_db=-60, mix=dict(output='Drum bus', sends=[
        dict(target='Parallel', db=-6, tap='PreFader')]))
    for name, kinds in [('Space', ['reverb', 'equalizer']), ('Parallel', ['crush']),
                        ('Drum bus', ['compressor'])]:
        tracks[name]['mix']['role'] = 'Group' if name == 'Drum bus' else 'Return'
        tracks[name]['devices'] = [dict(id=k, type='builtin.' + k, enabled=True) for k in kinds]
    tracks['Drum bus']['mix']['device_keys'] = [dict(source='Kick', device='compressor')]
    tracks['Drum bus']['devices'][0]['params'] = {'key': 1.0}
    d['inspect']['tracks'] = list(tracks.values())
    evidence(r, [dict(op='audio', name=n, file=n+'.wav') for n in STEMS] + [
        dict(op='route', track='Drums', output='Drum bus'),
        dict(op='add_return', name='Space', effect='reverb')], ['Bass','Pad','Kick','Space','Parallel'])
    d['master']['summary']['sidechain_dip_db'] = 3
    d['master'].update(sample_rate_hz=44100, kicks=[dict(at_sample=9450 + 37800 * i) for i in range(6)])
    return r, tracks


class Replay(unittest.TestCase):
    def test_render_geometry(self):
        fmt = struct.pack('<HHIIHH', 3, 2, 48000, 384000, 8, 32)
        samples = struct.pack('<ff', .5, -.5)
        wav = b'RIFF' + struct.pack('<I', 44) + b'WAVEfmt \x10\0\0\0' + fmt + b'data\x08\0\0\0' + samples
        path = Mock()
        with patch('workspace.local'):
            for payload in (wav, wav[:-1], b'x' * len(wav)):
                path.stat.return_value.st_size = len(payload)
                path.open.return_value = BytesIO(payload)
                if payload == wav:
                    self.assertEqual(rendered_wav(path)['frames'], 1)
                else:
                    with self.assertRaises(ValueError):
                        rendered_wav(path)

    def test_disconnected_and_noop(self):
        r = drop()
        r['transcript'][1]['calls'][0]['args']['actions'][-1]['bars'] = [32,32]
        self.assertIn('recipe_mismatch', score(r)['failures'])
        for key, value in [('dry_run', True), ('changed', False), ('source_revision', 'f'*64),
                           ('actions', 0), ('revision', 'e'*64)]:
            r = trace()
            r['transcript'][1]['calls'][0]['result'][key] = value
            self.assertFalse(score(r)['passed'], key)
        for key in ('master', 'render', 'inspect'):
            r = trace()
            r['observations'][key]['revision'] = 'f'*64
            self.assertFalse(score(r)['passed'], key)
        r = trace()
        r['observations']['baseline']['sha256'] = r['observations']['render']['sha256']
        self.assertIn('audio_changed', score(r)['failures'])
        r = trace()
        r['transcript'][1]['calls'][0]['args']['actions'] = [dict(op='loop', enabled=False)]
        self.assertIn('no_musical_edit', score(r)['failures'])
        r = drop()
        r['transcript'] = trace()['transcript']
        self.assertIn('missing_drop_ops', score(r)['failures'])

    def test_drop_evidence_and_window(self):
        for failure, change in [
                ('kick_coverage', lambda d: d['master'].update(kicks=d['master']['kicks'][:1])),
                ('bass_kick_clock', lambda d: d['bass']['kicks'].pop()),
                ('kick_unmuted', lambda d: d['inspect']['tracks'][0].update(mute=True)),
                ('critique_complete', lambda d: d['critique']['findings'].pop()),
                ('bass_capture', lambda d: d['bass'].update(tap='master')),
                ('master_capture', lambda d: d['master'].update(end_sample=100)),
                ('rendered', lambda d: d['render'].update(frames=1)),
                ('arrangement_end_ticks', lambda d: d['inspect']['tracks'][2].update(score_ends=[130000]))]:
            r = drop()
            change(r['observations'])
            self.assertIn(failure, score(r)['failures'])
        r = drop()
        d = r['observations']
        slots = d['inspect']['tracks'][2]['motion']
        slots[0]['source']['depth_window'] = dict(start_tick=31*3840, end_tick=32*3840)
        self.assertIn('wobble_bar_ratio', score(r)['failures'])
        del slots[0]['source']['depth_window']
        slots.append(deepcopy(slots[0]))
        self.assertIn('wobble_bar_ratio', score(r)['failures'])
        slots.pop()
        for beat in d['bass']['per_beat']:
            beat['wobble'] = dict(rate_hz=100, division='1/4')
        self.assertTrue(score(r)['passed'])
        slots[0]['targets'][0]['depth'] = 0
        self.assertIn('detected_rates', score(r)['failures'])

    def test_bad_j7_evidence(self):
        for failure, change in [
                ('bass_unmuted', lambda d, t: t['Bass'].update(mute=True)),
                ('kick_source', lambda d, t: d['sources'].update(Kick='Pad.wav')),
                ('compressor_key', lambda d, t: t['Drum bus']['devices'][0]['params'].update(key=0)),
                ('pad_measured_dip_db', lambda d, t: d['pad']['summary'].update(sidechain_dip_db=0)),
                ('kick_grid_error_seconds', lambda d, t: [k.update(at_sample=k['at_sample']+4000)
                                                         for k in d['master']['kicks']])]:
            r, tracks = routing()
            change(r['observations'], tracks)
            self.assertIn(failure, score(r)['failures'])
        r, _ = routing()
        call = r['transcript'][1]['calls'][0]
        call['args']['actions'].pop(0)
        call['result']['actions'] -= 1
        self.assertIn('missing_routing_ops', score(r)['failures'])

    def test_working_extension_and_range_argv(self):
        # Exercise staging without touching files or starting a CLI.
        with patch('workspace.sibling', return_value=b'{"project":{"tracks":[],"master":{"devices":[]},"media":[]}}'), \
             patch.object(Path, 'is_symlink', return_value=False), patch.object(Path, 'open'), \
             patch.object(Workspace, 'invoke', return_value={'revision': 'a'*64, 'summary': {}}) as run:
            ws = Workspace('mud', None, Path('temp'), Path('fixtures'))
            self.assertEqual(run.call_args_list[1].args[0], ['render','Song.rizz','mix-2.wav','--range','8'])
            self.assertEqual(run.call_args_list[2].args[0], ['listen','Song.rizz','--range','1:8'])
            ws.run('listen', {'bars':[2, 4], 'track':'Bass'})
            self.assertEqual(run.call_args.args[0], ['listen','Song.rizz','--range','2:4','--track','Bass'])

    def test_j3_final_judge_argv(self):
        # No CLI, pack, filesystem or model required. Observe uses the last
        # inspected alias for all taps, including the critique's internal listen.
        with patch.object(Path, 'open'), patch.object(Path, 'mkdir'), \
             patch.object(Path, 'is_dir', return_value=True), patch.object(Path, 'is_symlink', return_value=False), \
             patch('workspace.sibling', return_value=b'{}'), patch.object(Workspace, 'project_motion'), \
             patch.object(Workspace, 'invoke', side_effect=lambda cmd: {'revision':'b'*64, 'tracks':[], 'ppq':960}) as invoke:
            ws = Workspace('j3', None, Path('private'), None)
            ws.current = 'edit-4.rizz'
            invoke.reset_mock()
            self.assertEqual(ws.observe()['inspect']['ppq'], 960)
            calls = [call.args[0] for call in invoke.call_args_list]
        self.assertEqual(calls[0], ['inspect', ws.current])
        self.assertEqual(calls[-1], calls[0])
        self.assertEqual(calls[1][0:2], ['render', ws.current])
        self.assertEqual(calls[1][-2:], ['--range', '32'])
        master = ['listen', ws.current, '--range', '1:32']
        self.assertEqual(calls[2], master)
        self.assertEqual(calls[3], ['critique', ws.current, '--style', './bank', '--range', '1:32', '--section', 'Drop'])
        self.assertEqual(calls[4:-1], [master + ['--track', t] for t in ('Bass','Sub','Kick')])

    def test_failed_selection_preserves_revision(self):
        ws = Workspace.__new__(Workspace)
        ws.root, ws.current, ws.revision = Path('private'), 'Song.rizz', 'a'*64
        receipt = dict(source_revision=ws.revision, dry_run=False, revision='b'*64)
        with patch('workspace.local'), patch.object(Path, 'is_file', return_value=True), \
             patch.object(Path, 'stat', return_value=Mock(st_size=8)), patch.object(Path, 'open'), \
             patch.object(Path, 'read_bytes', side_effect=[b'RIZZPROJ', b'{}']), \
             patch.object(ws, 'invoke', return_value=dict(ok=True, revision='c'*64)):
            for reason in ('expected_json_project', 'apply_revision_mismatch'):
                with self.assertRaisesRegex(ValueError, reason):
                    ws.select('edit-2.rizz.json', receipt)
                self.assertEqual((ws.current, ws.revision), ('Song.rizz', 'a'*64))

    def test_usage_and_ignored_cached_verdict(self):
        r = trace()
        self.assertEqual(score(r)['usage'], {'total_tokens': 243})
        self.assertEqual(score(r)['calls'], 2)
        self.assertTrue(score(r)['passed'])
        r['passed'] = True
        r['observations']['master']['summary']['clipped_samples'] = 1
        self.assertIn('clipped_samples', score(r)['failures'])
        r = trace()
        r['transcript'][1]['calls'][0]['result']['ok'] = False
        self.assertIn('no_successful_apply', score(r)['failures'])

    def test_all_caps_and_missing_measurements(self):
        self.assertGreaterEqual(len(TASKS), 10)
        self.assertEqual((TASKS['j3'].cap, TASKS['j7'].cap), (40, 15))
        for task, spec in TASKS.items():
            self.assertFalse(all(c['passed'] for c in grade(task, {}).values()))
            r = trace()
            r['task'] = task
            r['transcript'][0]['calls'] *= spec.cap - 1
            self.assertNotIn('call_limit', score(r)['failures'])
            r['transcript'][0]['calls'].append(r['transcript'][0]['calls'][0])
            self.assertIn('call_limit', score(r)['failures'])

    def test_numeric_fail_closed(self):
        for v in [None, '0', False, float('nan'), float('inf')]:
            r = trace()
            r['observations']['master']['summary']['clipped_samples'] = v
            self.assertFalse(score(r)['passed'])
        for raw in ['{"op":1,"op":2}', '[1e400]', '[NaN]']:
            with self.assertRaises(ValueError):
                decode(raw)

    def test_drop_critique_requires_one_complete_section(self):
        r = drop()
        findings = r['observations']['critique']['findings']
        section = findings[-1]
        section['severity'] = 'low'
        r['observations']['inspect']['tracks'][-1]['name'] = 'Hat'
        section['measured']['roles']['hats'].update(track='Hat', severity='low', peak_dbfs=-70)
        self.assertTrue(score(r)['passed'])
        for change in (lambda f: f.pop(), lambda f: f.append(deepcopy(f[-1])),
                       lambda f: f[-1].update(id='section_activity.2'),
                       lambda f: f[-1]['target'].update(section='Intro'),
                       lambda f: f[-1]['target']['active'].pop(),
                       lambda f: f[-1]['measured']['roles'].pop('snare'),
                       lambda f: f[-1]['measured']['roles']['kick'].update(track='Bass'),
                       lambda f: f[-1]['measured']['roles']['bass'].update(peak_dbfs=None),
                       lambda f: f[-1]['measured']['roles']['sub'].update(severity='missing')):
            altered = deepcopy(r)
            change(altered['observations']['critique']['findings'])
            self.assertIn('drop_activity', score(altered)['failures'])

    def test_drop_programmed_kicks(self):
        r = drop()
        d = r['observations']
        clips = d['inspect']['tracks'][0]['clips']
        for c in clips:
            pad = c['rack']['pads'][0]
            del pad['cycle']
            pages = [[100 if i in hits else 0 for i in range(16)]
                     for hits in [(0, 6), (0, 11), (0, 6, 14), (0, 12)]]
            pad.update(steps=pages[0], extra=pages[1:])
            c['rack']['pads'][1]['steps'][2] = 90  # not a kick
        steps = [64*i+s for i in range(8) for s in (0, 6, 16, 27, 32, 38, 46, 48, 60)]
        expected = [s*4725 for s in steps]
        self.assertEqual(kick_grid(clips[::-1], 140, 44100), (expected, 32))
        for name in ('master', 'bass'):
            d[name]['kicks'] = [dict(at_sample=t, dip_db=3) for t in expected]
            d[name]['kicks'][1]['at_sample'] += 1323  # exactly 30 ms
        self.assertTrue(score(r)['passed'])
        for mutate in (lambda hits: hits[1].update(at_sample=expected[1]+1324),
                       lambda hits: hits.pop(1), lambda hits: hits.insert(1, dict(at_sample=2000, dip_db=4)),
                       lambda hits: hits[1].update(at_sample=hits[0]['at_sample'])):
            altered = deepcopy(r)
            for name in ('master', 'bass'):
                mutate(altered['observations'][name]['kicks'])
            self.assertIn('kick_coverage', score(altered)['failures'])
        d['bass']['kicks'][0]['dip_db'] = 2.99
        self.assertIn('weakest_kick_dip_db_60ms', score(r)['failures'])

    def test_drop_rejects_ambiguous_or_missing_timing(self):
        for change in (lambda c: c.pop('rack'), lambda c: c.update(source_offset_frames=1),
                       lambda c: c['rack'].update(humanize=20),
                       lambda c: c['rack']['pads'][0].update(expression=[]),
                       lambda c: c['rack']['pads'][0].update(extra=[[1]*16])):
            r = drop()
            change(r['observations']['inspect']['tracks'][0]['clips'][0])
            self.assertIn('kick_schedule', score(r)['failures'])
        r = drop()
        clip = r['observations']['inspect']['tracks'][0]['clips'][0]
        clip['rack']['swing'] = 60
        clip['rack']['pads'][0]['steps'][1:3] = [100, 100]
        self.assertEqual(kick_grid([clip], 140, 44100)[0][:3], [0, 7560, 9450])
        self.assertIn('unambiguous_kick_grid', score(r)['failures'])

    def test_j3_boundary_and_wrong_program(self):
        r = drop()
        self.assertTrue(score(r)['passed'])
        d = r['observations']
        d['bass']['per_beat'][1]['journey']['rate_hz'] = 7.22
        self.assertIn('wobble_bar_ratio', score(r)['failures'])
        d['bass']['per_beat'][3]['journey']['rate_hz'] = 6.78
        self.assertIn('wobble_bar_ratio', score(r)['failures'])
        d['inspect']['tracks'][2]['motion'][0]['source']['pattern']['steps'].reverse()
        self.assertIn('detected_rates', score(r)['failures'])
        d['master']['per_bar'][0]['snare_on_three'] = False
        d['bass']['kicks'][4]['dip_db'] = None
        d['critique']['findings'][0]['severity'] = 'missing'
        self.assertTrue({'beat_three_ratio', 'weakest_kick_dip_db_60ms', 'critique_complete'}
                        <= set(score(r)['failures']))

    def test_uniform_drop_requires_bar_journey(self):
        r = drop()
        d = r['observations']
        d['inspect']['tracks'][2]['motion'][0]['source']['pattern']['steps'] = [
            {'length': '1/4', 'rate': rate} for rate in ('1/8', '1/8T') for _ in range(4)]
        for i, bar in enumerate(d['bass']['per_bar'][:24]):
            bar['journey'] = dict(division='1/8T' if i % 2 else '1/8', rate_hz=7 if i % 2 else 140 / 30)
        self.assertTrue(score(r)['passed'])
        d['bass']['per_bar'][0]['journey'] = None
        self.assertIn('wobble_bar_ratio', score(r)['failures'])

    def test_padded_listen_does_not_prove_duration_or_hide_a_cli_error(self):
        r = drop()
        r['observations']['inspect']['tracks'][0]['clips'][-1]['end_ticks'] *= 2
        r['transcript'][0]['calls'][0]['result'] = dict(ok=False, code='invalid_action', index=0)
        result = score(r)
        self.assertIn('arrangement_end_ticks', result['failures'])
        self.assertEqual(result['tool_errors'], [dict(tool='plan', op='master', index=0, code='invalid_action')])

    def test_j7_wrong_key_and_silent_return(self):
        r, tracks = routing()
        self.assertTrue(score(r)['passed'])
        tracks['Drum bus']['mix']['device_keys'][0]['device'] = 'unrelated'
        tracks['Drums']['mix']['sends'][0]['tap'] = 'PostFader'
        tracks['Pad']['mix']['duck']['amount_db'] = 11.8
        tracks['Space']['devices'].reverse()
        r['observations']['parallel']['summary']['sample_peak_dbfs'] = None
        self.assertTrue({'compressor_key', 'drums_send_db', 'pad_depth_db', 'return_order',
                          'parallel_peak_dbfs'} <= set(score(r)['failures']))

    def test_long_listen_keeps_complete_tap_dips_or_no_prefix(self):
        kicks = [dict(at_sample=i * 24000, dip_db=6.0) for i in range(72)]
        kicks[1]['dip_db'] = None
        kicks[-1]['dip_db'] = 2.4
        original = dict(tap='track_post_fader', track='Bass', sample_rate_hz=48000,
                        summary={'sidechain_dip_db': 6.0}, kicks=kicks,
                        per_bar=[{}] * 32, per_beat=[{'details': 'x' * 300}] * 128)
        before = deepcopy(original)
        answer = compact(original)
        self.assertTrue(answer['truncated'])
        self.assertLessEqual(len(encode(answer)), 32000)
        for key in ('tap', 'track', 'sample_rate_hz', 'summary', 'kicks'):
            self.assertEqual(answer[key], before[key])
        self.assertEqual(original, before)
        oversized = compact({**original, 'kicks': kicks * 20})
        self.assertTrue(oversized['truncated'])
        self.assertNotIn('kicks', oversized)
        self.assertEqual(oversized['summary'], before['summary'])

    def test_five_attempt_thresholds(self):
        group = [drop() for _ in range(5)]
        group[0]['blocked'] = 'endpoint_failure'
        self.assertIsNone(report(group, 'deepseek-flash')['summary']['j3']['gate'])
        self.assertTrue(report(group, 'deepseek-flash', True)['summary']['j3']['gate'])
        self.assertIsNone(report(group, 'custom', True)['summary']['j3']['gate'])
        self.assertFalse(report(group[1:], 'deepseek-flash', True)['summary']['j3']['gate'])

    def test_nl1_scope_excludes_unrelated_trials(self):
        self.assertEqual(selected_tasks('nl1', 'deepseek-flash'), ['j3', 'j7'])
        for profile in ('astra', 'custom'):
            with self.assertRaisesRegex(ValueError, 'no_nl1_gate_for_profile'):
                selected_tasks('nl1', profile)
        self.assertEqual(selected_tasks('j3', 'deepseek-flash'), ['j3'])
        self.assertEqual(selected_tasks('all', 'custom'), list(TASKS))

    def test_retired_profile_replays_without_a_live_gate(self):
        group = [drop() for _ in range(5)]
        summary = report(group, 'astra')['summary']['j3']
        self.assertEqual(summary, dict(passed=5, runs=5, required_of_five=None, gate=None))
        with self.assertRaisesRegex(ValueError, 'unsupported_live_profile'):
            configuration('astra', True, {'RIZZ_EVAL_LIVE': 'I_AUTHORIZE_MODEL_CALLS'})

    def test_same_archive_scores_each_journey_separately(self):
        group = [drop() for _ in range(5)] + [routing()[0] for _ in range(5)]
        group[0]['blocked'] = group[5]['blocked'] = 'endpoint_failure'
        summary = report(group, 'deepseek-flash', True)['summary']
        self.assertEqual({k: (v['passed'], v['runs'], v['gate']) for k, v in summary.items()},
                         {'j3': (4, 5, True), 'j7': (4, 5, True)})
        group[6]['blocked'] = 'endpoint_failure'
        summary = report(group, 'deepseek-flash', True)['summary']
        self.assertTrue(summary['j3']['gate'])
        self.assertFalse(summary['j7']['gate'])
        replay = report(group, 'deepseek-flash')['summary']
        self.assertIsNone(replay['j3']['gate'])
        self.assertIsNone(replay['j7']['gate'])

    def test_bounded_arguments(self):
        files = {'Kick.wav'}
        validate('j7', 'apply', dict(version=1, actions=[dict(op='audio', file='Kick.wav')]), files)
        validate('j3', 'plan', dict(version=1, actions=[dict(op='wobble', pattern=['1/8T'])]), files)
        for a in [dict(op='audio', file=f) for f in ('../Kick.wav', 'C:\\Kick.wav', '/Kick.wav', 'Pad.wav')] + [
                dict(op='insert', type='clap'), dict(op='exec'), dict(op='style', style='../escape'),
                dict(op='mix', params={'file': 'Kick.wav'}), dict(op='compose', spec={'path': '/etc'})]:
            with self.assertRaises(ValueError):
                validate('j7', 'apply', dict(version=1, actions=[a]), files)
        for tool, args in [('actions', {}), ('render', {'out': 'a'}), ('listen', {'track': '--bpm'}),
                           ('listen', {'bars': [False, 2]}), ('listen', {'bars': [1, 33]}),
                           ('plan', dict(version=1, actions=[dict(op='master')] * 129))]:
            with self.assertRaises(ValueError):
                validate('j3', tool, args, files)

    def test_no_implicit_live_and_redaction(self):
        for flag, env in [(True, {}), (False, {'RIZZ_EVAL_LIVE': 'I_AUTHORIZE_MODEL_CALLS'})]:
            with self.assertRaisesRegex(ValueError, 'live_disabled'):
                configuration('custom', flag, env)
        safe = clean({'auth': 'Bearer abc', 'arg': 'a /home/private folder/x', 'rel_path': 'private',
                      'error': 'C:\\private\\x', 'text': 'private-secret', 'sync': '1/8T'}, ('private-secret',))
        self.assertNotIn('private', encode(safe))
        self.assertNotIn('abc', encode(safe))
        self.assertEqual(safe['sync'], '1/8T')
        nested = clean({'token':'marker', 'text':'{"api_key":"marker"}', 'auth':'marker',
                        'args':[{'accessToken':'marker'}], 'preset':'Wobble 1/8T'})
        self.assertNotIn('marker', encode(nested))
        self.assertEqual(nested['preset'], 'Wobble 1/8T')

    def test_only_exact_range_diagnostic_reaches_the_agent(self):
        ws = Workspace.__new__(Workspace)
        ws.root, ws.cli = Path('private'), Path('cli')
        message = '--range: expected complete bars inside the source'

        def invoke(tool, stderr):
            def fail(*args, **kwargs):
                kwargs['stderr'].write(stderr)
                return Mock(returncode=1)

            with patch('workspace.tempfile.TemporaryFile', side_effect=lambda **kw: BytesIO()), \
                 patch('workspace.subprocess.run', side_effect=fail):
                return ws.invoke([tool, 'private.rizz'])

        for tool, verb in [('listen', 'listen to'), ('critique', 'critique')]:
            diagnostic = f'Cannot {verb} private.rizz: {message}'.encode()
            for end in (b'\n', b'\r\n'):
                self.assertEqual(invoke(tool, diagnostic + end),
                                 dict(ok=False, code=tool + '_failed', message=message))
            for other in (diagnostic.replace(b'private', b'secrets') + b'\n',
                          diagnostic + b'\nprivate error\n', b'private error\n'):
                with self.assertRaisesRegex(ValueError, '^' + tool + '_failed$'):
                    invoke(tool, other)

    def test_replay_tool_turns_and_budget(self):
        class Stub:
            assets = set()

            def run(self, name, args):
                if name == 'actions':
                    return {'ok': True, 'actions': [{'op': 'master'}]}
                if name != 'apply':
                    raise AssertionError(name)
                return {'ok': True}

        call = {'id': 't1', 'function': {'name': 'apply', 'arguments': encode(
            trace()['transcript'][1]['calls'][0]['args'])}}
        invalid = deepcopy(call)
        invalid['function']['name'] = 'exec'
        turns = iter([({'tool_calls': [invalid, call]}, {}), ({'tool_calls': [call] * 39}, {})])
        log = []
        with self.assertRaisesRegex(ValueError, 'call_limit'):
            run_session('j3', Stub(), lambda *_: next(turns), (), log)
        self.assertEqual(len(list(schemas('j3'))), 5)
        self.assertFalse(log[0]['calls'][0]['result']['ok'])
        self.assertTrue(log[0]['calls'][1]['result']['ok'])
        self.assertEqual(log[1]['rejected'], 39)


if __name__ == '__main__':
    unittest.main()
