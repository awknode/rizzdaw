"""Generate, replay and shrink renderer-lab projects, or check static tap captures."""
import argparse
import math
from pathlib import Path
import struct
import subprocess
import sys

if __package__:
    from . import seeded_graph as graph
else:
    import seeded_graph as graph


def minimize(plan, fails, budget=128):
    """Delta-debug feature sets. Predicate receives immutable canonical plan bytes."""
    if type(budget) is not int or not 2 <= budget <= 512:
        raise ValueError('budget must be 2..512')
    best = graph.replay(plan)
    if fails(graph.canonical(best)) is not True:
        raise ValueError('initial failure did not reproduce')
    calls = 1
    seen = set()
    parts = 2
    complete = False
    while calls < budget - 1:
        keys = best['keep']
        width = math.ceil(len(keys) / parts)
        for i in range(0, len(keys), width):
            keep = set(keys) - set(keys[i:i + width])
            candidate = graph.build(best['seed'], keep)
            if not candidate or tuple(candidate['keep']) in seen:
                continue
            seen.add(tuple(candidate['keep']))
            calls += 1
            result = fails(graph.canonical(candidate))
            if result is True:
                best = candidate
                parts = max(2, parts - 1)
                break
            if result is not False:
                raise ValueError('expected boolean failure verdict')
            if calls == budget - 1:
                break
        else:
            if width == 1:
                complete = True
                break
            parts = min(len(keys), parts * 2)
    if fails(graph.canonical(best)) is not True:
        raise ValueError('final failure did not reproduce')
    return best, dict(calls=calls + 1, one_minimal=complete, original=len(plan['keep']),
                      retained=len(best['keep']), sha256=graph.sha(graph.canonical(best)))


def external(command):
    if not command:
        raise ValueError('supply an external predicate after --')

    def fails(data):
        proc = subprocess.run(command, input=data, stdout=subprocess.DEVNULL, timeout=10)
        # Ordinary driver errors, including an uncaught Python exception (1),
        # must never get mistaken for a smaller reproducer.
        if proc.returncode not in (0, 42):
            raise ValueError(f'predicate exited {proc.returncode}; expected 0 or 42')
        return proc.returncode == 42

    return fails


def materialize(plan, directory):
    plan = graph.replay(plan)
    wav = graph.pulses()
    directory.mkdir()
    (directory / graph.WAV).write_bytes(wav)
    (directory / 'session.rizz.json').write_bytes(graph.canonical(plan['document']))


def reconcile(plan, directory):
    """Check static linear playback against raw post-fader taps from the same graph."""
    plan = graph.replay(plan)
    size = plan['frames'] * 8
    digest = graph.sha(graph.canonical(plan))
    with (directory / 'plan.sha256').open('rb') as f:
        if f.read(66) not in (digest.encode(), digest.encode() + b'\n'):
            raise ValueError('capture is for a different plan')

    def read(name):
        with (directory / (name + '.f32le')).open('rb') as f:
            data = f.read(size + 1)
        if len(data) != size or not all(math.isfinite(x) for x, in struct.iter_unpack('<f', data)):
            raise ValueError(f'invalid size or nonfinite samples: {name}')
        return data

    failures = []
    master = read('master')
    summed = [0.] * (size // 4)
    for name in dict.fromkeys(plan['stems'] + plan['master_inputs']):
        delay = 8 * plan['remaining_frames'][name]
        aligned = bytes(delay) + read('post-' + name)[:size - delay]
        if name in plan['stems']:
            stem = read('stem-' + name)
            if stem != aligned or not any(x for x, in struct.iter_unpack('<f', stem)):
                failures.append('stem-' + name)
        if name in plan['master_inputs']:
            for i, (sample,) in enumerate(struct.iter_unpack('<f', aligned)):
                summed[i] += sample
    worst = max(abs(x - min(1., max(-1., y)))
                for (x,), y in zip(struct.iter_unpack('<f', master), summed))
    if worst > 1e-6 or not any(x for x, in struct.iter_unpack('<f', master)):
        failures.append('master')
    return dict(plan_sha256=digest, max_master_error=worst, failures=failures)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest='action', required=True)
    actions.add_parser('generate').add_argument('seed', type=int)
    for action in ('replay', 'materialize', 'reduce', 'reconcile'):
        sub = actions.add_parser(action)
        sub.add_argument('plan', type=Path)
        if action in ('materialize', 'reconcile'):
            sub.add_argument('directory', type=Path)
        if action == 'reduce':
            sub.add_argument('--budget', type=int, default=128)
            sub.add_argument('command', nargs=argparse.REMAINDER)
    args = parser.parse_args()
    try:
        plan = graph.build(args.seed) if args.action == 'generate' else graph.load(args.plan)
        if args.action == 'materialize':
            materialize(plan, args.directory)
            return 0
        if args.action == 'reduce':
            plan, report = minimize(plan, external(args.command), args.budget)
            print(graph.canonical(report).decode(), file=sys.stderr)
        if args.action == 'reconcile':
            report = reconcile(plan, args.directory)
            print(graph.canonical(report).decode())
            return int(bool(report['failures']))
        sys.stdout.buffer.write(graph.canonical(plan) + b'\n')
        return 0
    except (OSError, ValueError, RecursionError, subprocess.TimeoutExpired) as error:
        parser.error(str(error))


if __name__ == '__main__':
    sys.exit(main())
