"""Controlled voice/unison/expression service-time contrasts on the lab example."""

import argparse
import json
import math
from pathlib import Path
import re
import statistics

import compare
from compare import require
import fixtures as f
import live

N = 128
PHASES = {'held': (48, 112), 'pedal': (113, 192), 'release': (193, 320)}


def matrix():
    for voices in (1, 4, 8):
        for copies in (1, 3, 7, 16):
            for mode in ('static', 'pressure', 'bend'):
                events = [[0, 'on', 0, 48 + i, i, 0.75] for i in range(voices)]
                events += [[111 * N, 'cc64', 0, 127], [192 * N, 'cc64', 0, 0]]
                events += [[112 * N, 'off', 0, 48 + i, i] for i in range(voices)]
                if mode != 'static':
                    for block in range(320):
                        code, values = (
                            ('ramp14', (9216, 7168)) if mode == 'bend' else ('ramp_pressure', (96, 32))
                        )
                        events.append([(block + 1) * N - 1, code, 0, values[block % 2]])
                yield f.item(
                    f'music-cost-{voices}-{copies}-{mode}',
                    320 * N,
                    blocks=[N],
                    preset='Pine Resin',
                    probe_unison=copies,
                    events=sorted(events, key=lambda e: e[0]),
                    voices=voices,
                    mode=mode,
                )


def check(case, state, latency):
    rows = state[1:]
    require(latency == 0 and [r['end'] for r in rows] == list(range(N, 321 * N, N)), 'block coverage')
    count = case['voices']
    gates = [g for r in rows for g in r['gates']]
    require(
        gates
        == [[0, 'on', i, 48 + i, 0.75] for i in range(count)] + [[192 * N, 'off', i] for i in range(count)],
        'voice schedule',
    )
    for i, row in enumerate(rows):
        require(sum(row['sustained']) == (count if 112 <= i < 192 else 0), 'pedal')
        require(row['bend'] == ((9216, 7168)[i % 2] / 16384 if case['mode'] == 'bend' else 0.5), 'bend')
        require(
            math.isclose(row['pressure'], (96, 32)[i % 2] / 127 if case['mode'] == 'pressure' else 0),
            'pressure',
        )
    require(rows[193]['tail'], 'missing release')


def summarize(times):
    values = sorted(times)
    return dict(
        n=len(times),
        mean_ns=statistics.mean(times),
        max_ns=max(times),
        p95_ns=values[math.ceil(0.95 * len(times)) - 1],
        p99_ns=values[math.ceil(0.99 * len(times)) - 1],
        misses=sum(t * 48000 >= N * 10**9 for t in times),
    )


def run(binary, revision, out, repeats):
    require(re.fullmatch('[0-9a-f]{40}', revision), 'revision')
    digest = f.sha(binary.read_bytes())
    cases = list(matrix())
    results = {c['id']: [] for c in cases}
    pcm = {}
    out.mkdir(mode=0o700)
    for trial in range(repeats):
        folder = out / str(trial)
        folder.mkdir()
        for case in cases[:: (-1 if trial % 2 else 1)]:
            name = case['id']
            row = live.record(case, binary, folder, validate=check)
            (folder / f'{name}.json').write_bytes(f.canonical(row))
            t = row['timing']
            require(not (row['gaps'] or t['allocations'] or t['deallocations']), 'guard or coverage')
            audio = folder / f'{name}.master.f32le'
            with audio.open('rb') as a, (out / '0' / audio.name).open('rb') as b:
                fingerprint = row['outputs']['master']
                require(
                    compare.stream(a, b, case['frames'], [fingerprint, pcm.setdefault(name, fingerprint)])[
                        'exact'
                    ],
                    'unstable PCM',
                )
            results[name].append(
                {k: summarize(t['callback_ns'][start:end]) for k, (start, end) in PHASES.items()}
                | {'all': summarize(t['callback_ns'])}
            )
    require(f.sha(binary.read_bytes()) == digest, 'binary changed')
    contrasts = {}
    for case in cases:
        name = case['id']
        if case['mode'] == 'static':
            continue
        base = name.rsplit('-', 1)[0] + '-static'
        if case['mode'] == 'bend':
            require(pcm[name] != pcm[base], 'inaudible bend')
        contrasts[name] = {
            phase: statistics.median(
                x[phase]['mean_ns'] / y[phase]['mean_ns'] for x, y in zip(results[name], results[base])
            )
            for phase in PHASES
        }
    report = dict(
        revision=revision,
        binary_sha256=digest,
        plan_sha256=f.sha(f.canonical(cases)),
        callbacks=results,
        median_mean_ratio_to_static=contrasts,
    )
    (out / 'report.json').write_bytes(f.canonical(report))
    print(json.dumps(contrasts))


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('binary', type=Path)
    cli.add_argument('revision')
    cli.add_argument('out', type=Path)
    cli.add_argument('--repeats', type=int, choices=(2, 4, 8), default=4)
    args = cli.parse_args()
    run(args.binary.resolve(strict=True), args.revision, args.out, args.repeats)
