"""Execute seeded Studio, static-tap or live differential cases and shrink failures."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import signal
import struct
import subprocess
import sys
import tempfile
import time

# capture and compare are also standalone scripts with sibling imports.
if __package__:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import capture
from compare import require, stream
import seeded
if __package__:
    sys.path.pop(0)

g = seeded.graph
SIDES = ('left', 'right')
SESSION = 'session.rizz.json'


class Unsupported(ValueError):
    pass


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def bounded(path, limit):
    require(path.is_file() and not path.is_symlink() and path.stat().st_size <= limit,
            f'missing, linked or oversized {path.name}')
    return path.read_bytes()


def invoke(binary, args, root, deadline, *, external=False):
    env = {k: os.environ[k] for k in ('PATH', 'SYSTEMROOT', 'WINDIR', 'LANG') if k in os.environ}
    env.update(dict.fromkeys(('HOME', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'TMP', 'TEMP',
                              'TMPDIR', 'XDG_DATA_HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME'), str(root)))
    command = [binary, *args]
    if binary.suffix == '.py':
        command[:0] = [sys.executable, '-B']
    with tempfile.TemporaryFile(dir=root) as out, tempfile.TemporaryFile(dir=root) as err:
        require(time.monotonic() < deadline, 'case timeout')
        child = subprocess.Popen(command, cwd=root, env=env, stdin=subprocess.DEVNULL,
                                 stdout=out, stderr=err, start_new_session=os.name == 'posix')
        try:
            code = child.wait(timeout=deadline - time.monotonic())
        except subprocess.TimeoutExpired:
            if os.name == 'posix':  # Studio launches a render worker.
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                child.kill()
            child.wait()
            raise ValueError(f'{args[0]} case timeout') from None
        err.seek(0)
        message = err.read(1024).decode('utf-8', 'replace')
        if external and code == 77:
            raise Unsupported(message or f'{args[0]} unsupported')
        require(code == 0 and not message, f'{args[0]} exit {code}, diagnostics: {message}')
        out.seek(0)
        return out.read(4096).strip()


def spans(plan):
    result = []
    at = 0
    while at < plan['frames']:
        size = min(plan['blocks'][len(result) % len(plan['blocks'])], plan['frames'] - at)
        result.append([at, size])
        at += size
    return result


def studio(binary, plan, root, deadline):
    # 0.25 bars = 960 ticks. The public CLI rounds to the nearest sample.
    bpm = plan['document']['project']['tempo_bpm']
    frames = (plan['rate'] * 60 + bpm // 2) // bpm
    project = root / SESSION
    wav = root / 'master.wav'
    require(invoke(binary, ['validate', project], root, deadline) == b'valid', 'validation response')
    require(not wav.exists(), 'unexpected validation output')
    args = ['render', project, wav, '--range', '0.25', '--rate', '48000', '--block', '512']
    invoke(binary, args, root, deadline)
    require(wav.is_file() and not wav.is_symlink() and wav.stat().st_size <= frames * 8 + 65536,
            'missing or oversized WAV')
    pcm = capture.unpack(wav, root / 'master.f32le', frames, plan['rate'])
    return dict(frames=frames, outputs={'master': pcm}, validated=True, block=512, bars=0.25)


def unique(pairs):
    obj = dict(pairs)
    require(len(obj) == len(pairs), 'duplicate receipt key')
    return obj


def producer(binary, mode, plan, root, deadline):
    invoke(binary, [mode, root / 'plan.json', root / SESSION, root], root, deadline, external=True)
    raw = bounded(root / 'receipt.json', 65536)
    receipt = json.loads(raw.decode('utf-8'), object_pairs_hook=unique)
    require(isinstance(receipt, dict), 'expected receipt object')
    if receipt.get('gaps'):
        raise Unsupported(f"coverage gaps: {receipt['gaps']}")
    names = ['master']
    if mode == 'static':
        names.extend('stem-' + s for s in plan['stems'])
        names.extend('post-' + s for s in sorted(set(plan['stems'] + plan['master_inputs'])))
    outputs = {}
    for name in names:
        size = plan['frames'] * 8
        data = bounded(root / (name + '.f32le'), size)
        require(len(data) == size, f'short {name}')
        outputs[name] = g.sha(data)
    expected = dict(schema='rizz-seed-capture/v1', mode=mode, plan_sha256=g.sha(g.canonical(plan)),
                    rate=plan['rate'], frames=plan['frames'], spans=spans(plan), outputs=outputs,
                    gaps=[], warnings=[])
    result = dict(frames=plan['frames'], outputs=outputs, receipt_sha256=g.sha(raw))
    if mode == 'live':
        state = receipt.get('state')
        require(isinstance(state, dict) and set(state) == {'position_ticks', 'playing', 'latency_frames'}
                and type(state['playing']) is bool and all(type(state[k]) is int and state[k] >= 0
                for k in ('position_ticks', 'latency_frames')), 'invalid live state')
        expected.update(applied=plan['events'], state=state)
        result.update(state=state)
    else:
        bounded(root / 'plan.sha256', 65)
        result['reconciliation'] = seeded.reconcile(plan, root)
    require(g.canonical(receipt) == g.canonical(expected), 'invalid coverage or output receipt')
    return result


def execute(plan, mode, binaries, folder, timeout):
    plan = g.replay(plan)
    raw = g.canonical(plan)
    (folder / 'plan.json').write_bytes(raw)
    start = time.monotonic()
    deadline = start + timeout
    result = dict(plan_sha256=g.sha(raw), seed=plan['seed'], failures=[], sides={}, comparison={})
    failures = result['failures']
    for side, binary in zip(SIDES, binaries):
        root = folder / side
        seeded.materialize(plan, root)
        (root / 'plan.json').write_bytes(raw)
        try:
            if mode == 'studio':
                row = studio(binary, plan, root, deadline)
            else:
                row = producer(binary, mode, plan, root, deadline)
            for name, data in [('plan.json', raw), (SESSION, g.canonical(plan['document'])),
                               (g.WAV, g.pulses())]:
                require(bounded(root / name, len(data)) == data, f'modified {name}')
        except (ValueError, OSError, struct.error, RecursionError) as e:
            error = Unsupported if isinstance(e, Unsupported) else ValueError
            raise error(f'{side}: {e}') from e
        result['sides'][side] = row
        for name in row.get('reconciliation', {}).get('failures', []):
            failures.append(f'{mode}:{side}:reconcile:{name}')
    left, right = result['sides'].values()
    for key, value in left.get('state', {}).items():
        if value != right['state'][key]:
            failures.append(f'{mode}:state:{key}')
    for name, stamp in left['outputs'].items():
        other = right['outputs'][name]
        if mode == 'static' and name != 'master':
            # Unused returns may legitimately be silent. reconcile validated every tap.
            diff = dict(exact=stamp == other)
        else:
            rel = name + '.f32le'
            with (folder / 'left' / rel).open('rb') as a, (folder / 'right' / rel).open('rb') as b:
                diff = stream(a, b, left['frames'], [stamp, other])
        result['comparison'][name] = diff
        if not diff['exact']:
            failures.append(f'{mode}:pcm:{name}')
    result['wall_seconds'] = time.monotonic() - start
    require(result['wall_seconds'] <= timeout, 'case timeout')
    return result


def reduce_case(plan, original, run, folder, budget):
    # Repeated plans must reproduce the evidence, not just some nonzero exit.
    observed = {original['plan_sha256']: original['sides']}

    def matches(row):
        previous = observed.setdefault(row['plan_sha256'], row['sides'])
        require(previous == row['sides'], 'unstable replay')
        return row['failures'] == original['failures']

    def fails(data):
        with tempfile.TemporaryDirectory(dir=folder) as temp:
            return matches(run(json.loads(data), Path(temp)))

    reduced, stats = seeded.minimize(plan, fails, budget)
    final = folder / 'reduced'
    final.mkdir()
    replay = run(reduced, final)
    require(matches(replay), 'reduced failure not stable')
    return dict(stats=stats, replay=replay)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--mode', choices=['studio', 'static', 'live'], default='studio')
    for side in SIDES:
        p.add_argument('--' + side, required=True, type=Path)
        p.add_argument('--' + side + '-revision', required=True)
    selection = p.add_mutually_exclusive_group(required=True)
    selection.add_argument('--seed', type=int, action='append')
    selection.add_argument('--replay', type=Path)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--timeout', type=float, default=30)
    p.add_argument('--reduce-budget', type=int)
    args = p.parse_args(argv)
    output = args.output.resolve()
    binaries = [getattr(args, s).resolve() for s in SIDES]
    report = dict(schema='rizz-seed-suite/v1', mode=args.mode, platform=platform.system(),
                  machine=platform.machine(), python=platform.python_version(), producers={}, cases=[],
                  timeout=args.timeout, reduce_budget=args.reduce_budget,
                  untested=sorted({'live', 'static', 'studio'} - {args.mode}))
    try:
        require(0 < args.timeout <= 600, 'timeout must be in (0,600]')
        require(args.reduce_budget is None or 2 <= args.reduce_budget <= 512, 'budget must be 2..512')
        seeds = args.seed or []
        require(len(set(seeds)) == len(seeds) <= 256, 'expected up to 256 unique seeds')
        plans = [g.build(s) for s in seeds] if seeds else [g.load(args.replay)]
        for side, binary in zip(SIDES, binaries):
            revision = getattr(args, side + '_revision')
            require(re.fullmatch('[0-9a-f]{40}', revision), 'full revision required')
            require(binary.is_file(), f'missing {side} executable')
            report['producers'][side] = dict(name=binary.name, revision=revision, sha256=digest(binary))
        report['tool_sha256'] = {name: digest(Path(__file__).with_name(name + '.py')) for name in
                                 ('seed_suite', 'seeded', 'seeded_graph', 'fixtures', 'capture', 'compare')}
        output.mkdir(mode=0o700, parents=True)
    except (OSError, ValueError, RecursionError) as error:
        p.error(str(error))

    def run(plan, folder):
        return execute(plan, args.mode, binaries, folder, args.timeout)

    code = 0
    for plan in plans:
        folder = output / str(plan['seed'])
        case = dict(seed=plan['seed'], plan_sha256=g.sha(g.canonical(plan)))
        report['cases'].append(case)
        try:
            folder.mkdir()
            case.update(run(plan, folder))
            case['status'] = 'fail' if case['failures'] else 'pass'
            if case['failures']:
                code = max(code, 1)
                if args.reduce_budget:
                    case['reduction'] = reduce_case(plan, case, run, folder, args.reduce_budget)
        except (ValueError, OSError, RecursionError, struct.error) as error:
            case.update(status='unsupported' if isinstance(error, Unsupported) else 'error', error=str(error))
            code = 2
    for side, binary in zip(SIDES, binaries):
        if digest(binary) != report['producers'][side]['sha256']:
            report['error'] = 'producer changed during run'
            code = 2
    report['exit'] = code
    (output / 'report.json').write_bytes(g.canonical(report))
    print(output / 'report.json')
    return code


if __name__ == '__main__':
    sys.exit(main())
