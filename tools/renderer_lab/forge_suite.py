"""Pinned Forge score, producer and independent musical comparison. Python 3.10+."""

import argparse
import json
import math
from pathlib import Path
import re
import sys

import compare
from compare import require
import fixtures as f
import live

CATALOG = 'c27446ecad71f5f97380eb7aea00c69e22a1262c74fe42dbb336b2aaa22752aa'
SCHEMA = 'rizz-forge-musical/v1'
PIN = '5d00c61d1074daa7cd0e9f18a32c7abbf1d6bf3a9a1d2f0d7390727d42e8a594'


def catalog():
    data = f.original('crates/rizz-dsp/src/forge/presets/library.rs')
    require(f.sha(data) == CATALOG, 'catalog identity')
    names = re.findall(r'^\s+"([^"]+)",\s*"', data.decode(), re.MULTILINE)
    require(len(names) == len(set(names)) == 128, 'catalog completeness')
    return names


def schedule():
    # Same pitch and channel, distinct occurrences. The first ID is recycled
    # after key-up while its released lane is still held by the pedal.
    return [
        [1, 'on', 0, 48, 17, 0.8125],
        [511, 'on', 0, 48, 18, 0.53125],
        [1024, 'cc64', 0, 127],
        [1535, 'pitch14', 0, 10240],
        [1536, 'pressure', 0, 96],
        [2048, 'off', 0, 48, 17],
        [2048, 'on', 0, 55, 17, 0.6875],
        [3071, 'wheel', 0, 81],
        [4095, 'off', 0, 48, 18],
        [4095, 'control', 0, 0.375],
        [4095, 'control', 1, 0.625],
        [4096, 'control', 0, 0.75],
        [6143, 'pitch14', 0, 8192],
        [8192, 'cc64', 0, 0],
        [12288, 'off', 0, 55, 17],
    ]


def plan():
    names = catalog()
    cases = []
    for i, preset in enumerate(names):
        for variant, blocks in [('base', [256]), ('split', [127, 1, 31, 353]), ('transfer', [256])]:
            events = schedule()
            if variant == 'transfer':
                events += [[4096, 'swap', 'same-identity'], [16384, 'swap', 'same-identity']]
                events.sort(key=lambda e: (e[0], e[1] != 'swap'))
            cases.append(
                f.item(
                    f'music-{i:03}-{variant}',
                    24576,
                    blocks=blocks,
                    events=events,
                    factory_index=i,
                    preset=preset,
                )
            )
    steal = [[i * 16, 'on', 0, 36 + i, 100 + i, 0.75] for i in range(33)]
    steal += [[1024, 'off', 0, 36, 100], [2048, 'all_notes_off'], [4096, 'panic']]
    cases.append(f.item('music-steal', 8192, blocks=[256], preset=names[0], factory_index=0, events=steal))
    # Program adoption precedes both controls and the note at frame 4096.
    target = 96
    change = [
        [0, 'on', 0, 48, 11, 0.75],
        [4096, 'program', names[target]],
        [4096, 'control', 0, 0.25],
        [4096, 'control', 1, 0.75],
        [4096, 'on', 0, 60, 12, 0.875],
        [8192, 'off', 0, 60, 12],
    ]
    cases.append(
        f.item('music-program', 16384, blocks=[256], preset=names[0], factory_index=0, events=change)
    )
    for variant in ('base', 'transfer', 'no-key'):
        case = next(c for c in f.live() if c['id'] == 'nested-key')
        case.update(
            id=f'music-graph-{variant}',
            frames=24000,
            blocks=[256],
            preset=names[0],
            forge_notes=[
                dict(start=0, duration=480, key=48, velocity=108),
                dict(start=120, duration=240, key=55, velocity=97),
            ],
            inputs=dict(
                dry=[], key=[] if variant == 'no-key' else [[i, 0.875, 0.875] for i in range(3000, 9000, 64)]
            ),
        )
        if variant == 'transfer':
            case['recompile_at'] = 6144
        cases.append(case)
    spec = dict(schema=SCHEMA, baseline=f.STUDIO, catalog_sha256=CATALOG, cases=cases)
    require(f.sha(f.canonical(spec)) == PIN, 'musical plan drift')
    return spec


def verify_state(case, state, latency):
    name = case['id']
    if name.startswith('music-graph-'):
        live.witnesses(dict(case, id='nested-key', silent_key=name == 'music-graph-no-key'), state, latency)
        require(
            [r['installed_recompile'] for r in state if r.get('retired_original')]
            == ([6144] if 'recompile_at' in case else []),
            'graph transfer evidence',
        )
        return
    require(
        latency == state[0]['node_latency'] == 0 and re.fullmatch('[0-9a-f]{64}', state[0]['patch_blake3']),
        'patch/latency',
    )
    require(
        len(state[0]['params']) == 14 and math.isclose(state[0]['params'][13], case['factory_index'] / 127),
        'factory program',
    )
    rows = state[1:]
    spans = live.partitions(case)
    require([r['end'] for r in rows] == [s + n for s, n in spans], 'state partition drift')
    require(
        [s for (s, _), r in zip(spans, rows) if r['transfer']]
        == [e[0] for e in case['events'] if e[1] == 'swap'],
        'transfer offsets',
    )
    gates = [g for r in rows for g in r['gates']]
    require(
        [[g[0], *g[3:]] for g in gates if g[1] == 'on']
        == [[e[0], e[3], e[5]] for e in case['events'] if e[1] == 'on'],
        'lost onset/velocity',
    )
    require(rows[-1]['keys'] == [65535] * 32 and rows[-1]['lanes'] == [-1] * 32, 'stuck lane')
    if name == 'music-steal':
        require(
            [g for g in gates if g[0] == 512] == [[512, 'off', 0], [512, 'on', 0, 68, 0.75]], 'steal order'
        )
        require(not any(g[0] == 1024 for g in gates) and gates[-1] == [4096, 'panic'], 'stale release/panic')
        require([g[2] for g in gates if g[0] == 2048 and g[1] == 'off'] == list(range(32)), 'all notes off')
        return
    if name == 'music-program':
        row = next(r for r in rows if r['program'] is not None)
        require(
            row['end'] == 4352
            and row['program'] == case['events'][1][2]
            and row['controls'][:2] == [0.25, 0.75]
            and math.isclose(row['controls'][13], 96 / 127)
            and 11 not in row['lanes']
            and 12 in row['lanes'],
            'preset/control ordering',
        )
        return
    require(
        [g for g in gates if g[1] == 'off'] == [[8192, 'off', 0], [8192, 'off', 1], [12288, 'off', 2]],
        'pedal ownership or same-frame release',
    )
    for row in rows:
        t = row['end'] - 1
        if 4096 <= t < 8192:
            require(
                row['lanes'][:3] == [17, 18, 17] and row['sustained'][:3] == [True, True, False], 'ID reuse'
            )
        require(row['bend'] == (0.625 if 1535 <= t < 6143 else 0.5), 'pitch bend')
        require(math.isclose(row['pressure'], 96 / 127 if t >= 1536 else 0, abs_tol=1e-7), 'pressure')
        require(math.isclose(row['controls'][7], 81 / 127 if t >= 3071 else 0, abs_tol=1e-7), 'wheel')
    edges = {(at, i): v for r in rows for at, i, v in r['automation_edges']}
    for pos, index, expected in [
        (4094, 0, state[0]['params'][0]),
        (4094, 1, state[0]['params'][1]),
        (4095, 0, 0.375),
        (4095, 1, 0.625),
        (4096, 0, 0.75),
    ]:
        require(math.isclose(edges[pos, index], expected, abs_tol=1e-7), 'anticipation or control drift')


def capture(binary, revision, directory, backend):
    spec = plan()
    require(re.fullmatch('[a-f0-9]{40}', revision), 'revision')
    binary = binary.resolve(strict=True)
    digest = f.sha(binary.read_bytes())
    directory.mkdir(mode=0o700)
    rows = {}
    for case in spec['cases']:
        name = case['id']
        print(name, file=sys.stderr, flush=True)
        rows[name] = live.record(case, binary, directory, validate=verify_state)
    require(f.sha(binary.read_bytes()) == digest, 'binary changed')
    receipt = dict(
        backend=backend,
        revision=revision,
        binary_sha256=digest,
        plan_sha256=f.sha(f.canonical(spec)),
        cases=rows,
    )
    (directory / 'receipt.json').write_bytes(f.canonical(receipt))


def read_case(directory, case, row):
    name = case['id']
    trace = (directory / f'{name}.evidence.json').read_bytes()
    require(f.sha(trace) == row['evidence_sha256'], 'trace digest')
    meta = json.loads(trace)
    require(
        meta['spans'] == live.partitions(case)
        and meta['latency'] == row['latency']
        and meta['gaps'] == row['gaps']
        and isinstance(row['gaps'], list),
        'trace metadata',
    )
    verify_state(case, meta['state'], row['latency'])
    require(set(row['outputs']) == set(case['outputs']), 'tap coverage')
    timing = compare.stats(row['timing'], case)
    traffic = meta['heap_events']
    require(
        all(
            at in {p[0] for p in meta['spans']} and type(a) is type(d) is int and a >= 0 and d >= 0
            for at, a, d in traffic
        )
        and sum(r[1] for r in traffic) == timing['allocations']
        and sum(r[2] for r in traffic) == timing['deallocations'],
        'heap counters',
    )
    return meta['state'], timing


def check_pair(case, left, right, a, b):
    result = {}
    for tap in case['outputs']:
        with (left / f'{a[0]}.{tap}.f32le').open('rb') as x, (right / f'{b[0]}.{tap}.f32le').open('rb') as y:
            result[tap] = compare.stream(x, y, case['frames'], [a[1]['outputs'][tap], b[1]['outputs'][tap]])
    return result


def analyze(left, right):
    require(not left.samefile(right), 'supply two independent captures')
    spec = plan()
    digest = f.sha(f.canonical(spec))
    ids = {case['id'] for case in spec['cases']}
    receipts = [json.loads((d / 'receipt.json').read_bytes()) for d in (left, right)]
    for r in receipts:
        require(
            r['plan_sha256'] == digest
            and set(r['cases']) == ids
            and r['backend']
            and re.fullmatch('[a-f0-9]{40}', r['revision'])
            and re.fullmatch('[a-f0-9]{64}', r['binary_sha256']),
            'invalid suite identity or case coverage',
        )
    failures, rt, gaps = {}, {}, {}
    patches = [{}, {}]
    for case in spec['cases']:
        name = case['id']
        a, b = [r['cases'][name] for r in receipts]
        states = []
        for side, (d, r, row) in enumerate(zip((left, right), receipts, (a, b))):
            state, timing = read_case(d, case, row)
            states.append(state)
            if 'factory_index' in case:
                index = case['factory_index']
                patch = state[0]['patch_blake3']
                require(patches[side].setdefault(index, patch) == patch, 'inconsistent factory patch')
            if timing['allocations'] or timing['deallocations'] or timing['deadline_misses']:
                rt[f'{side}:{name}'] = timing
            if row['gaps']:
                gaps[f'{side}:{name}'] = row['gaps']
            if name.endswith(('-split', '-transfer', '-no-key')):
                base = (
                    name.removesuffix('-no-key') + '-base'
                    if name.endswith('-no-key')
                    else name.rsplit('-', 1)[0] + '-base'
                )
                expected = r['cases'][base]['outputs']
                changed = sorted(k for k, v in expected.items() if row['outputs'][k] != v)
                if name.endswith('-no-key'):
                    if changed != ['master', 'stem-outer']:
                        failures[f'{side}:{name}'] = dict(changed=changed, reason='key sensitivity')
                elif changed:
                    failures[f'{side}:{name}'] = check_pair(case, d, d, (base, r['cases'][base]), (name, row))
        pcm = check_pair(case, left, right, (name, a), (name, b))
        state_equal = f.canonical(states[0]) == f.canonical(states[1])
        if not state_equal or a['latency'] != b['latency'] or not all(v['exact'] for v in pcm.values()):
            failures[name] = dict(pcm=pcm, state_equal=state_equal, latency=[a['latency'], b['latency']])
    require(all(len(set(p.values())) == 128 for p in patches), 'factory patch substitution')
    return dict(
        plan_sha256=digest,
        compared=len(ids),
        failures=failures,
        rt=rt,
        gaps=gaps,
        producers=[{k: r[k] for k in ('backend', 'revision', 'binary_sha256')} for r in receipts],
        repeatability_only=receipts[0]['binary_sha256'] == receipts[1]['binary_sha256'],
    )


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    sub = cli.add_subparsers(dest='action', required=True)
    sub.add_parser('plan')
    cap = sub.add_parser('capture')
    cap.add_argument('binary', type=Path)
    cap.add_argument('revision')
    cap.add_argument('directory', type=Path)
    cap.add_argument('--backend', default='reference')
    diff = sub.add_parser('compare')
    diff.add_argument('left', type=Path)
    diff.add_argument('right', type=Path)
    args = cli.parse_args()
    if args.action == 'plan':
        sys.stdout.buffer.write(f.canonical(plan()))
    elif args.action == 'capture':
        capture(args.binary, args.revision, args.directory, args.backend)
    else:
        result = analyze(args.left, args.right)
        print(json.dumps(result, allow_nan=False))
        sys.exit(int(bool(result['failures'] or result['rt'] or result['gaps'])))
