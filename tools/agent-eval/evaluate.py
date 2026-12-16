"""A6. Replay is offline. Live calls require both an operator flag and env consent."""
import argparse
import hashlib
import json
from datetime import datetime, timezone
import http.client
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit

from grading import TASKS, grade, number
from workspace import ROOT, TOOLS, Workspace, allowed, decode, demand, encode, schemas, validate

USAGE = ('prompt_tokens', 'completion_tokens', 'total_tokens')
COMPACT_LIMIT = 32000
NL1 = {'deepseek-flash': {'j3': 4, 'j7': 4}}
PROFILES = (*NL1, 'custom')


def selected_tasks(task, profile):
    """One exclusive report per profile and day, even when two gates apply."""
    if task == 'nl1':
        demand(profile in NL1, 'no_nl1_gate_for_profile')
        return list(NL1[profile])
    return list(TASKS) if task == 'all' else [task]


def recipe_hash(args):
    return hashlib.sha256(json.dumps(args, sort_keys=True, separators=(',', ':')).encode()).hexdigest()


def clean(obj, secrets=()):
    """Redact before provider context, before logging, and on replay output."""
    if isinstance(obj, dict):
        return {clean(k, secrets): '[redacted]' if re.search(
            r'path|secret|password|authorization|api[_-]?key|token$|endpoint|^auth$', k, re.I)
                else clean(v, secrets) for k, v in obj.items()}
    if isinstance(obj, list):
        return [clean(v, secrets) for v in obj]
    if not isinstance(obj, str):
        return obj
    for secret in secrets:
        if secret:
            obj = obj.replace(secret, '[redacted]')
    if re.search(r'''(?i)bearer\s+|\bsk-[\w-]+|(?:authorization|password|secret|token|api[_-]?key)["']?\s*[:=]''', obj):
        return '[redacted]'
    # Preserve sync divisions and factory names. Suppress the entire field for
    # paths (including embedded spaces) instead of trying to guess their end.
    stripped = re.sub(r'\b1/(?:1|2|4|8|16|32|64)[DT]?\b', '', obj)
    if '/' in stripped or '\\' in stripped or re.search(r'\b\S+\.rizz(?:\.json)?\b', obj):
        return '[path]'
    return obj


def configuration(profile, opt_in, env):
    demand(opt_in and env.get('RIZZ_EVAL_LIVE') == 'I_AUTHORIZE_MODEL_CALLS', 'live_disabled')
    demand(profile in PROFILES, 'unsupported_live_profile')
    if profile == 'deepseek-flash':
        url, model = 'https://api.deepseek.com', profile
    else:
        url, model = env.get('RIZZ_EVAL_BASE_URL', ''), env.get('RIZZ_EVAL_MODEL', '')
    parsed = urlsplit(url)
    demand(parsed.scheme == 'https' and parsed.hostname and not parsed.query and not parsed.fragment
           and parsed.username is None and re.fullmatch(r'[A-Za-z0-9./_-]+', model), 'bad_provider')
    key = env.get('RIZZ_EVAL_API_KEY', '')
    demand(key and key.isascii() and key.isprintable() and key.strip() == key, 'missing_key')
    return parsed, model, key


def complete(config, messages, tools):
    url, model, key = config
    request = encode(dict(model=model, messages=messages, tools=tools, max_tokens=4096, stream=False))
    demand(len(request) <= 1 << 20, 'context_limit')
    conn = http.client.HTTPSConnection(url.hostname, url.port, timeout=90)
    try:
        conn.request('POST', url.path.rstrip('/') + '/chat/completions', request.encode(),
                     {'Authorization': 'Bearer ' + key, 'Content-Type': 'application/json'})
        response = conn.getresponse()
        demand(response.status == 200, 'endpoint_http_' + str(response.status))
        raw = response.read((1 << 20) + 1)
        demand(len(raw) <= 1 << 20, 'model_output_limit')
        payload = decode(raw)
        choice = payload['choices'][0]
        demand(choice['finish_reason'] in ('tool_calls', 'stop'), 'incomplete_completion')
        return choice['message'], payload.get('usage') or {}
    finally:
        conn.close()


def error_code(exc):
    if type(exc) is ValueError and re.fullmatch('[a-z0-9_]{1,60}', str(exc)):
        return str(exc)
    return type(exc).__name__


def compact(value):
    if len(encode(value)) <= COMPACT_LIMIT:
        return value
    if 'tap' in value and 'kicks' in value:
        # The summary is a median. Keep the complete event list, including
        # unknown dips, so a late or weak kick isn't hidden by compaction.
        events = {k: v for k, v in value.items() if k not in ('per_bar', 'per_beat')}
        events['truncated'] = True
        if len(encode(events)) <= COMPACT_LIMIT:
            return events
    if 'state' in value:
        value = {**value, 'state': compact(value['state'])}
    if 'tracks' in value:
        tracks = [{k: row[k] for k in ('name', 'id', 'volume_db', 'mute') if k in row}
                  for row in value['tracks'][:64]]
        value = {k: v for k, v in value.items() if k not in ('tracks', 'media')}
        value['tracks'] = tracks
    if len(encode(value)) > COMPACT_LIMIT:
        value = {k: v for k, v in value.items() if k in (
            'summary', 'ok', 'revision', 'error', 'source_revision', 'dry_run', 'changed', 'actions')
            and (k != 'actions' or type(v) is int)}
    return {**value, 'truncated': True}


def run_session(task, ws, ask, secrets, log):
    spec = TASKS[task]
    guide = (ROOT / 'docs/agent-guide.md').read_text(encoding='utf-8')
    catalog = clean(ws.run('actions', {}), secrets)
    demand(catalog.get('ok') is True and catalog.get('actions'), 'catalog_missing')
    messages = [{'role': 'system', 'content': guide + '\n' + encode(catalog)},
                {'role': 'user', 'content': spec.prompt}]
    tools = list(schemas(task))
    count = 0
    while True:
        msg, usage = ask(messages, tools)
        calls = msg.get('tool_calls') or []
        demand(isinstance(calls, list), 'bad_tool_calls')
        turn = {'calls': [], 'usage': {k: usage[k] for k in USAGE
                                      if type(usage.get(k)) is int and usage[k] >= 0},
                'text': clean(msg.get('content') or '', secrets)[:2000]}
        log.append(turn)
        if not calls:
            return
        # Never execute a prefix of an oversized parallel group. Count every
        # requested call, including malformed calls and CLI errors.
        if count + len(calls) > spec.cap:
            turn['rejected'] = len(calls)
            raise ValueError('call_limit')
        messages.append({'role': 'assistant', 'content': clean(msg.get('content'), secrets),
                         'tool_calls': clean(calls, secrets)})
        for call in calls:
            count += 1
            name, args = None, None
            try:
                name = call['function']['name']
                raw = call['function']['arguments']
                demand(type(raw) is str and len(raw) <= 65536)
                args = decode(raw)
                validate(task, name, args, ws.assets)
                result = clean(compact(ws.run(name, args)), secrets)
                if name == 'apply' and result.get('ok') is True:
                    result['recipe_sha256'] = recipe_hash(clean(args, secrets))
            except (ValueError, TypeError, KeyError, ArithmeticError, OSError, subprocess.TimeoutExpired) as exc:
                result = {'ok': False, 'code': error_code(exc)}
            turn['calls'].append({'name': name if name in TOOLS else 'invalid',
                                  'args': clean(args, secrets), 'result': result})
            messages.append({'role': 'tool', 'tool_call_id': clean(call['id'], secrets), 'content': encode(result)})
        if count == spec.cap:
            return


def score(record):
    """Pure replay. Never trust a cached verdict or execute a recorded call."""
    task = record['task']
    transcript = record['transcript']
    cap = TASKS[task].cap
    usage, calls, failures, edits = {}, 0, [], []
    data = record['observations']
    revision = data.get('initial')
    def digest(s):
        return isinstance(s, str) and re.fullmatch('[0-9a-f]{64}', s)

    if not digest(revision):
        failures.append('missing_initial_revision')
    tool_errors = []
    demand(type(transcript) is list and len(transcript) <= cap + 1, 'bad_trace')
    for i, turn in enumerate(transcript):
        for k in USAGE:
            n = turn.get('usage', {}).get(k)
            if type(n) is int and n >= 0:
                usage[k] = usage.get(k, 0) + n
        refused = turn.get('rejected', 0)
        demand(type(refused) is int and refused >= 0 and isinstance(turn['calls'], list))
        calls += refused + len(turn['calls'])
        if refused:
            failures.append('call_limit')
        if not turn['calls'] and i + 1 < len(transcript):
            failures.append('calls_after_stop')
        for call in turn['calls']:
            result = call['result']
            if result.get('ok') is False:
                index = result.get('index')
                args = call.get('args')
                actions = args.get('actions') if isinstance(args, dict) else None
                op = None
                if (type(index) is int and isinstance(actions, list) and 0 <= index < len(actions)
                        and isinstance(actions[index], dict)):
                    op = actions[index].get('op')
                tool_errors.append(dict(tool=call['name'], index=index, op=op, code=result.get('code')))
                continue
            if call['name'] not in allowed(task):
                failures.append('unavailable_tool')
            if call['name'] == 'apply':
                args = call.get('args')
                try:
                    validate(task, 'apply', args, record.get('assets', []))
                except (TypeError, ValueError):
                    failures.append('invalid_apply')
                    continue
                new = result.get('revision')
                if result.get('recipe_sha256') != recipe_hash(args):
                    failures.append('recipe_mismatch')
                if not (result.get('ok') is True and result.get('dry_run') is False
                        and result.get('source_revision') == revision == args.get('revision', revision)
                        and digest(new) and result.get('actions') == len(args['actions'])):
                    failures.append('invalid_apply_receipt')
                    continue
                if result.get('changed') is True and new != revision:
                    edits.extend(args['actions'])
                revision = new
    if revision != data.get('final') or revision != data.get('inspect', {}).get('revision'):
        failures.append('disconnected_observations')
    operations = {a['op'] for a in edits}
    checks = grade(task, data)
    if not edits:
        failures.append('no_successful_apply')
    if not operations - {'loop', 'rack'} or revision == data.get('initial'):
        failures.append('no_musical_edit')
    if task == 'j3' and not (operations & {'wobble', 'forge', 'modulate', 'style'}
                             and operations & {'route', 'routing_recipe', 'style'}
                    and operations & {'audio', 'riser', 'style'}):
        failures.append('missing_drop_ops')
    if task == 'j7':
        imported = {(a.get('name'), a.get('file')) for a in edits if a['op'] == 'audio'
                    and isinstance(a.get('name'), str)}
        if not (all((s, s + '.wav') in imported for s in ('Kick', 'Ghost', 'Bass', 'Pad', 'Drums'))
                and ('routing_recipe' in operations or {'route', 'add_return'} <= operations)):
            failures.append('missing_routing_ops')
    if task == 'rise' and not any(a['op'] == 'riser' and a.get('at_bar') == 1 and a.get('bars') == 8
                                  and a.get('style') in ('noise', 'both') for a in edits):
        failures.append('missing_noise_rise')
    if calls > cap:
        failures.append('call_limit')
    if record.get('blocked'):
        failures.append(record['blocked'])
    failures.extend(data.get('errors', []))
    failures.extend(k for k, v in checks.items() if not v['passed'])
    wall = record['wall_seconds']
    demand(number(wall) and wall >= 0)
    return dict(task=task, passed=not failures, calls=calls, cap=cap, wall_seconds=wall,
                usage=usage or None, failures=list(dict.fromkeys(failures)), checks=checks,
                tool_errors=tool_errors)


def attempt(task, cli, fixtures, config):
    started = time.monotonic()
    secrets = (config[2], config[0].geturl())
    record = dict(task=task, transcript=[], observations={}, prompt=TASKS[task].prompt)
    try:
        with tempfile.TemporaryDirectory(prefix='rizz-eval-') as folder:
            ws = Workspace(task, cli, Path(folder), fixtures)
            record['assets'] = sorted(ws.assets)
            try:
                run_session(task, ws, lambda m, t: complete(config, m, t), secrets, record['transcript'])
            finally:
                record['observations'] = clean(ws.observe(), secrets)
    except Exception as exc:  # retain failed attempts in the denominator; never log exception text
        record['blocked'] = error_code(exc)
    record['wall_seconds'] = round(time.monotonic() - started, 3)
    return clean(record, secrets)


def report(records, profile, live=False):
    results = [score(record) for record in records]
    summary = {}
    for task in sorted({r['task'] for r in results}):
        group = [r for r in results if r['task'] == task]
        wins = sum(r['passed'] for r in group)
        threshold = NL1.get(profile, {}).get(task)
        summary[task] = dict(passed=wins, runs=len(group), required_of_five=threshold,
                             gate=(len(group) == 5 and wins >= threshold) if live and threshold else None)
    return dict(version=1, mode='live' if live else 'replay', profile=profile,
                summary=summary, results=results)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument('--replay', type=Path)
    modes.add_argument('--live', choices=PROFILES)
    parser.add_argument('--task', choices=[*TASKS, 'nl1', 'all'], default='j3',
                        help='nl1: J3 and J7 on deepseek-flash only. --runs is per task.')
    parser.add_argument('--runs', type=int, choices=range(1, 6), default=1)
    parser.add_argument('--cli', type=Path)
    parser.add_argument('--fixtures', type=Path)
    args = parser.parse_args()
    if args.replay:
        demand(args.replay.is_file() and args.replay.stat().st_size <= 128 << 20, 'bad_replay')
        archive = decode(args.replay.read_bytes())
        demand(archive['version'] == 1 and 1 <= len(archive['records']) <= 55, 'bad_replay')
        output = report(archive['records'], archive['profile'])
    else:
        tasks = selected_tasks(args.task, args.live)
        config = configuration(args.live, bool(args.live), os.environ)
        demand(args.cli and args.cli.is_file(), 'missing_cli')
        directory = ROOT / 'docs/evidence/agent-eval'
        demand(not any(p.is_symlink() for p in (directory, directory.parent, directory.parent.parent)))
        directory.mkdir(parents=True, exist_ok=True)
        date = datetime.now(timezone.utc).strftime('%Y-%m-%d')
        path = directory / f'{date}-{args.live}.json'
        with path.open('x', encoding='utf-8') as out:
            records = [attempt(t, args.cli.resolve(), args.fixtures, config)
                       for t in tasks for _ in range(args.runs)]
            output = report(records, args.live, live=True)
            out.write(encode({**output, 'model': clean(config[1], (config[2],)), 'records': records}) + '\n')
    print(encode(clean(output)))
    return int(any(not r['passed'] for r in output['results']))


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception as error:
        print('Evaluation blocked:', error_code(error), file=sys.stderr)
        sys.exit(2)
