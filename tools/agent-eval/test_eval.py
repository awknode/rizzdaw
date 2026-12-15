"""Synthetic replay only. No subprocess, temp output, endpoint or credentials."""
from copy import deepcopy
from pathlib import Path
import unittest

from evaluate import clean, configuration, report, run_session, score
from grading import TASKS, grade
from workspace import decode, encode, schemas, validate


def trace():
    return decode(Path(__file__).with_name('replay.json').read_bytes())['records'][0]


def drop():
    record = trace()
    record['task'] = 'j3'
    d = record['observations']
    d['inspect']['tracks'] = [dict(name='Kick', id='k', clips=[dict(end_ticks=122880)])] + [
        dict(name=role, clips=[dict(end_ticks=122880)], mute=False,
             mix={'duck_from': 'k', 'duck_db': 6}) for role in ('Sub', 'Bass')]
    d['master'].update(summary=dict(tempo_bpm=140.5, sub_correlation_ratio=.95,
                                   integrated_lufs=-11, true_peak_estimate_dbtp=-1, clipped_samples=0),
                       per_bar=[dict(bar=i + 1, snare_on_three=i < 29) for i in range(32)],
                       kicks=[dict(at_sample=4000 + i * 41000, dip_db=3) for i in range(64)])
    d['critique'] = {'findings': [dict(id='tempo_bpm', severity='ok')]}
    d['program'] = [dict(length='1/4', rate=r) for r in ('1/8', '1/8T')]
    d['sub'] = {'sample_peak_dbfs': -12}
    d['bass'] = {'per_beat': [dict(bar=i // 4 + 1, beat=i % 4 + 1, journey=dict(
        rate_hz=(140 / 30 if i % 2 == 0 else 7) if i < 96 else None,
        division='1/8' if i % 2 == 0 else '1/8T')) for i in range(128)]}
    return record


def routing():
    r = trace()
    r['task'] = 'j7'
    r['assets'] = ['Kick.wav']
    r['transcript'][1]['calls'][0]['args']['actions'] = [
        dict(op='audio', file='Kick.wav'), dict(op='route', track='Drums', output='Drum bus'),
        dict(op='add_return', name='Space', effect='reverb')]
    d = r['observations']
    tracks = {n: dict(name=n, id=n, clips=[{}], devices=[], mix={'role': 'Track'})
              for n in ('Kick', 'Ghost', 'Bass', 'Pad', 'Drums', 'Space', 'Parallel', 'Drum bus')}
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
    d.update(inspect=dict(tracks=list(tracks.values()), tempo_bpm=140),
             space=dict(sample_peak_dbfs=-24), parallel=dict(sample_peak_dbfs=-30))
    d['master']['summary']['sidechain_dip_db'] = 3
    d['master'].update(sample_rate_hz=44100, kicks=[dict(at_sample=9450 + 37800 * i) for i in range(6)])
    return r, tracks


class Replay(unittest.TestCase):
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

    def test_j3_boundary_and_wrong_program(self):
        r = drop()
        self.assertTrue(score(r)['passed'])
        d = r['observations']
        d['bass']['per_beat'][1]['journey']['rate_hz'] = 7.22
        d['bass']['per_beat'][3]['journey']['rate_hz'] = 6.78
        self.assertIn('wobble_bar_ratio', score(r)['failures'])
        d['program'].reverse()
        self.assertIn('detected_rates', score(r)['failures'])
        d['master']['per_bar'][0]['snare_on_three'] = False
        d['master']['kicks'][4]['dip_db'] = None
        d['critique']['findings'][0]['severity'] = 'missing'
        self.assertTrue({'beat_three_ratio', 'weakest_kick_dip_db_60ms', 'critique_complete'}
                        <= set(score(r)['failures']))

    def test_padded_listen_does_not_prove_duration_or_hide_a_cli_error(self):
        r = drop()
        r['observations']['inspect']['tracks'][0]['clips'][0]['end_ticks'] *= 2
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
        r['observations']['parallel']['sample_peak_dbfs'] = None
        self.assertTrue({'compressor_key', 'drums_send_db', 'pad_depth_db', 'return_order',
                         'parallel_peak_dbfs'} <= set(score(r)['failures']))

    def test_five_attempt_thresholds(self):
        group = [drop() for _ in range(5)]
        group[0]['blocked'] = 'endpoint_failure'
        self.assertIsNone(report(group, 'deepseek-flash')['summary']['j3']['gate'])
        self.assertTrue(report(group, 'deepseek-flash', True)['summary']['j3']['gate'])
        self.assertFalse(report(group, 'astra', True)['summary']['j3']['gate'])
        self.assertFalse(report(group[1:], 'deepseek-flash', True)['summary']['j3']['gate'])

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
