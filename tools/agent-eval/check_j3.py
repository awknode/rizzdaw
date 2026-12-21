"""Operator-only G1 → A6 bridge. No provider or model session."""
import argparse
import hashlib
from pathlib import Path
import re
import sys
import time

from evaluate import clean, compact, recipe_hash, score
from workspace import (CLI_TIMEOUT, ROOT, Workspace, allowed, blank, decode, demand, encode,
                       local, sibling, validate)


STYLE_SHA256 = 'e2eb1c033f44a5fdc9e399de8faabcf4db9260e7ca041f9859531a30481cca4c'
BEAT = ('kick', 'snare', 'hats', 'bass')
DROP = (*BEAT, 'sub')


def recipes():
    # a2388d9f:apps/rizzdaw-cli/tests/style.rs standalone_drop_from_blank…
    def section(roles):
        return dict(op='style', style='dubstep', section='Drop', seed=7, at_bar=1, bars=32,
                    roles=list(roles))
    return ([dict(op='tempo', bpm=140), section(BEAT), dict(op='insert', track=None,
             type='builtin.limiter', params=dict(drive_db=12.5, ceiling_db=-1.6))],
            [section(['sub']), dict(op='route', track='sub', duck_from='kick', duck_db=5)])


def save(path, value):
    with path.open('x', encoding='utf-8') as f:
        f.write(encode(value) + '\n')


def sha(path):
    local(path)
    demand(path.is_file(), 'expected_regular_file')
    digest = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


class Probe(Workspace):
    """Keep full private CLI returns before Workspace strips listen frames."""
    def __init__(self, cli, root, bank, log, task='j3'):
        self.log = log
        self.style_bank = bank
        super().__init__(task, cli, root, None)

    def diagnostics(self, stdout_bytes, stderr_bytes, stderr):
        self.log['commands'][-1].update(stdout_bytes=stdout_bytes, stderr_bytes=stderr_bytes,
                                       stderr=stderr.decode('utf-8', errors='replace'))

    def invoke(self, argv, body=None):
        # Both private probes fit inside the narrower J3 set plus inspection.
        demand(argv[0] in (*allowed('j3'), 'inspect'), 'unexpected_command')
        calls = self.log['commands']
        item = dict(phase=self.log['phase'], argv=argv, body=body)
        calls.append(item)
        start = time.monotonic()
        try:
            value = super().invoke(argv, body)
            save(self.root / f'{len(calls):02}-{argv[0]}.json', value)
            return value
        except Exception as e:
            item['error'] = f'{type(e).__name__}: {e}'
            raise
        finally:
            item['seconds'] = round(time.monotonic() - start, 3)


def tool(ws, record, name, args):
    validate(record.get('task', 'j3'), name, args, ws.assets)
    demand(len(record['transcript']) < ws.spec.cap, 'call_limit')
    call = dict(name=name, args=args, result={'ok': False, 'code': 'incomplete'})
    record['transcript'].append({'calls': [call]})
    result = ws.run(name, args)
    call['result'] = clean(compact(result))
    if name == 'apply' and result.get('ok') is True:
        call['result']['recipe_sha256'] = recipe_hash(args)
    demand(result.get('ok') is not False, name + ':' + result.get('code', 'cli_failed'))
    return result


def receipt(result, args, dry):
    demand(result.get('ok') is True and result['dry_run'] is dry and result['changed'] is True
           and result['actions'] == len(args['actions']) and result['source_revision'] == args['revision'],
           'bad_recipe_receipt')
    if not dry:
        demand(re.fullmatch('[0-9a-f]{64}', result['revision']) and result['revision'] != args['revision'],
               'unchanged_revision')


def snapshot(ws, roles, sources):
    state = ws.run('inspect', {})  # harness only
    demand(state['revision'] == ws.revision and state['warnings'] == [] and state['ppq'] == 960
           and state['tempo_bpm'] == 140 and state['sample_rate_hint'] == 48000, 'reopen_failed')
    ws.project_motion(state)
    tracks = {t['name']: t for t in state['tracks']}
    demand(len(state['tracks']) == len(roles) and set(tracks) == set(roles), 'wrong_roles')
    demand(any(d['enabled'] and d['type'] == 'builtin.limiter' for d in state['master']['devices']),
           'missing_master_limiter')
    path = ws.root / ws.current
    raw = decode(path.read_bytes())['project']
    saved = {t['id']: t for t in raw['tracks']}
    refs = {c['media'] for t in tracks.values() for c in t['clips']}
    for name in ('bass', 'sub'):
        if name not in tracks:
            continue
        t = tracks[name]
        demand(t['forge']['enabled'] is True and t['mix']['duck_from'] == tracks['kick']['id']
               and t['score_ends'] == [61440, 122880], 'wrong_forge_binding')
        wrapper, = saved[t['id']]['clips']
        score_data = wrapper['org.rizzdaw.forge-score']
        demand(score_data['device'] == t['forge']['id'] and
               [(c['start'], c['length']) for c in score_data['clips']] == [(0, 61440), (61440, 61440)],
               'wrong_score_sources')
        for c in score_data['clips']:
            pattern = c['passthrough']['org.rizzdaw.pattern']
            demand(pattern['instrument'] == 'synth' and pattern['midi']['notes'], 'empty_score')
            refs.add(c['media'])
    demand(refs == {m['id'] for m in state['media']}, 'unbound_source')
    for media in state['media']:
        rel = media['path_relative']
        demand(re.fullmatch(r'Forge-[a-zA-Z0-9-]+/(?:part|forge)-[a-zA-Z0-9-]+\.wav', rel), 'unsafe_media')
        file = ws.root / rel
        local(file)
        demand(0 < file.stat().st_size <= 64 << 20, 'source_size')
        sources[media['id']] = dict(file=rel, bytes=file.stat().st_size, sha256=sha(file),
                                    content_hash=media['content_hash'])
    return tracks


def build(ws, log, record):
    original = ws.root / ws.current
    demand(not ws.assets and original.read_bytes() == encode(blank()).encode(), 'wrong_blank')
    initial = ws.run('inspect', {})
    demand(initial['revision'] == ws.initial and not initial['tracks'] and not initial['media'], 'not_blank')
    demand(re.fullmatch('[0-9a-f]{64}', ws.initial), 'bad_blank_revision')
    log['revisions'] = [ws.initial]
    previous, media = {}, {}
    for stage, roles, actions in zip(('beat', 'drop'), (BEAT, DROP), recipes()):
        args = dict(version=1, revision=ws.revision, actions=actions)
        log['phase'] = stage + '_plan'
        before = set(ws.root.rglob('*.wav'))
        source = ws.root / ws.current
        digest = sha(source)
        plan = tool(ws, record, 'plan', args)
        receipt(plan, args, True)
        demand(ws.revision == args['revision'] and sha(source) == digest and set(ws.root.rglob('*.wav')) == before
               and {t['name'] for t in plan['state']['tracks']} == set(roles), 'bad_plan_transition')
        log['phase'] = stage + '_apply'
        result = tool(ws, record, 'apply', args)
        receipt(result, args, False)
        demand(ws.revision == result['revision'] and ws.revision not in log['revisions']
               and sha(source) == digest, 'revision_chain')
        log['revisions'].append(ws.revision)
        alias = ws.root / ws.current
        published = alias.with_suffix('.rizz.json')
        demand(alias.read_bytes() == published.read_bytes(), 'alias_differs')
        log['projects'][ws.current] = dict(bytes=alias.stat().st_size, sha256=sha(alias), revision=ws.revision)
        sources = log['sources'][stage] = {}
        tracks = snapshot(ws, roles, sources)
        demand({ws.root / v['file'] for v in sources.values()} == set(ws.root.rglob('*.wav')),
               'unexpected_generated_files')
        demand(all(tracks[k]['id'] == t['id'] for k, t in previous.items()) and
               (not previous or previous['bass']['forge'] == tracks['bass']['forge']) and
               all(sources.get(k) == v for k, v in media.items()), 'first_apply_changed')
        added = sum(v['bytes'] for k, v in sources.items() if k not in media)
        log['projects'][ws.current]['added_wav_bytes'] = added
        demand(0 < added <= 64 << 20, 'recipe_media_budget')
        previous, media = tracks, sources
    demand(original.read_bytes() == encode(blank()).encode(), 'blank_modified')


def verify(log, result, data):
    checks = result['checks']
    revision = log['revisions'][-1]
    demand(len(log['revisions']) == len(set(log['revisions'])) == 3 and
           data['initial'] == log['revisions'][0] and data['final'] == data['inspect']['revision'] == revision,
           'disconnected_judge')
    demand(not data['errors'] and not result['tool_errors'] and result['calls'] == 7,
           'incomplete_measurements')
    demand(not {'invalid_apply', 'invalid_apply_receipt', 'recipe_mismatch', 'no_successful_apply',
                'disconnected_observations', 'missing_drop_ops', 'no_musical_edit'} & set(result['failures']),
           'invalid_transcript')
    demand(all(checks[k]['passed'] for k in ('rendered', 'master_capture', 'bass_capture', 'kick_capture',
               'sub_capture', 'complete_scores', 'arrangement_end_ticks', 'kick_schedule', '32_bars')),
           'invalid_geometry_or_sources')
    critique = data['critique']
    sections = [f for f in critique['findings'] if f['id'].startswith('section_activity.')]
    demand(critique['revision'] == revision and critique['range'] == dict(first_bar=1, last_bar=32)
           and len(sections) == 1 and sections[0]['id'] == 'section_activity.1'
           and sections[0]['target']['section'] == 'Drop' and set(sections[0]['measured']['roles']) == set(DROP),
           'wrong_section')
    demand(len(data['bass']['per_beat']) == 128 and len(checks['kick_coverage']['expected_samples']) == 72
           and 'detected_rates' in checks, 'incomplete_judge')


def check(cli, root, bank):
    demand(cli.is_absolute() and cli.is_file() and root.is_absolute(), 'absolute_paths')
    local(root.parent)
    root.mkdir(mode=0o700)
    start = time.monotonic()
    log = dict(mode='offline_operator', model_gate=None, technical=False, musical=None,
               phase='setup', timeout_seconds=CLI_TIMEOUT, commands=[], projects={}, sources={}, errors=[])
    record = dict(task='j3', assets=[], transcript=[], observations={})
    try:
        log['cli_sha256'] = sha(cli)
        # Split branches can supply the exact frozen style over stdin. It is
        # only staged for critique, never supplied to plan/apply as a fixture.
        if bank is None:
            style = sys.stdin.buffer.read((256 << 10) + 1)
        else:
            demand(bank.is_absolute(), 'absolute_style_directory')
            style = sibling(bank, 'style.json', 256 << 10)
        log['style_sha256'] = hashlib.sha256(style).hexdigest()
        demand(log['style_sha256'] == STYLE_SHA256, 'wrong_style_pin')
        log['phase'] = 'blank'
        ws = Probe(cli, root, bank, log)
        build(ws, log, record)
        if bank is None:
            ws.style_bank = root / 'pin'
            ws.style_bank.mkdir(mode=0o700)
            with (ws.style_bank / 'style.json').open('xb') as f:
                f.write(style)
        captures = {}
        for name in ('render', 'listen', 'critique'):
            log['phase'] = 'operator_' + name
            try:
                captures[name] = tool(ws, record, name, {})
            except Exception as e:
                log['errors'].append(f'{name}: {e}')
        log['phase'] = 'judge'
        data = record['observations'] = ws.observe()
        record['wall_seconds'] = round(time.monotonic() - start, 3)
        result = log['grade'] = score(record)
        verify(log, result, data)
        demand(not log['errors'], 'operator_measurement_failed')
        demand(captures['render']['sha256'] == data['render']['sha256']
               and captures['listen']['tap'] == 'master' and captures['listen']['start_sample'] == 0
               and captures['listen']['end_sample'] == data['master']['end_sample']
               and captures['critique']['revision'] == ws.revision
               and captures['critique']['range'] == data['critique']['range'], 'operator_judge_mismatch')
        for name, project in log['projects'].items():
            demand(sha(root / name) == sha(root / (name + '.json')) == project['sha256'], 'source_changed')
        for item in log['sources']['drop'].values():
            demand(sha(root / item['file']) == item['sha256'], 'media_changed')
        demand(sha(root / 'bank/style.json') == STYLE_SHA256 and sha(cli) == log['cli_sha256'], 'pin_changed')
        log.update(phase='complete', technical=True, musical=result['passed'])
    except Exception as e:
        log['errors'].append(f'{type(e).__name__}: {e}')
    finally:
        save(root / 'record.json', record)
        save(root / 'bootstrap.json', log)
    print(encode({k: log[k] for k in ('phase', 'technical', 'musical', 'model_gate', 'errors')}))
    return 2 if not log['technical'] else int(not log['musical'])


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('new_directory', type=Path)
    parser.add_argument('--style-stdin', action='store_true', help='read the frozen style.json from stdin')
    args = parser.parse_args()
    try:
        bank = None if args.style_stdin else ROOT / 'examples/styles/dubstep'
        raise SystemExit(check(args.cli, args.new_directory, bank))
    except (OSError, ValueError) as e:
        parser.error(str(e))
