"""A capability probe, separate from the global-control Studio reference."""

import argparse
import json
from pathlib import Path
import re
import sys

import compare
from compare import require
import fixtures as f

# Adjacent occurrences that collide if transported as f32. Same channel and pitch.
IDS = (16777216, 16777217)
EDGE = 1023
FRAMES = 8192
TAPS = ('a', 'b', 'master')


def plan():
    common = [
        [0, 'on', 0, 48, IDS[0], 0.75],
        [127, 'on', 0, 48, IDS[1], 0.625],
        [2048, 'swap', 'same-identity'],
        [4096, 'off', 0, 48, IDS[0]],
        [4800, 'off', 0, 48, IDS[1]],
    ]
    cases = {'neutral': common}
    for kind, value in [('pressure', 96), ('pitch14', 11264)]:
        for label, identity in zip(TAPS, IDS):
            cases[f'{kind}-{label}'] = (
                common[:2] + [[EDGE, 'note_' + kind, 0, 48, identity, value]] + common[2:]
            )
    return dict(
        schema='forge-note-isolation/v1',
        rate=48000,
        blocks=[256],
        frames=FRAMES,
        preset='Wobble 1/8T',
        add_route=dict(slot=16, source='pressure', dest='filter1.cutoff', depth=0.375),
        taps=dict(a=IDS[0], b=IDS[1], master='sum'),
        cases=cases,
    )


def verify(folder):
    spec = plan()
    receipt = json.loads((folder / 'receipt.json').read_bytes())
    require(
        receipt['plan_sha256'] == f.sha(f.canonical(spec))
        and re.fullmatch('[0-9a-f]{40}', receipt['revision'])
        and re.fullmatch('[0-9a-f]{64}', receipt['binary_sha256']),
        'provenance',
    )
    if receipt['status'] == 'unsupported':
        require(receipt['cases'] == {} and receipt['reason'] == 'global-only', 'invalid capability refusal')
        return {'supported': False, 'passed': False}
    require(receipt['status'] == 'captured' and set(receipt['cases']) == set(spec['cases']), 'case coverage')

    def pcm(name, tap):
        return (folder / f'{name}.{tap}.f32le').open('rb')

    results = {}
    for name, events in spec['cases'].items():
        row = receipt['cases'][name]
        require(
            f.canonical(row['observed']) == f.canonical(events) and set(row['outputs']) == set(TAPS),
            'occurrence or timing drift',
        )
        for tap in TAPS:
            with pcm('neutral', tap) as a, pcm(name, tap) as b:
                result = compare.stream(
                    a, b, FRAMES, [receipt['cases']['neutral']['outputs'][tap], row['outputs'][tap]]
                )
                if name == 'neutral':
                    continue
                if tap != 'master' and not name.endswith('-' + tap):
                    require(result['exact'], 'broadcast or sibling corruption')
                else:
                    require(
                        result['peak'] > 0 and EDGE <= result['first_bit_difference'][0] < 2048,
                        'ignored or early expression',
                    )
                    a.seek(2048 * 8)
                    b.seek(2048 * 8)
                    require(a.read(2048 * 8) != b.read(2048 * 8), 'lost effect after transfer')
                results[f'{name}:{tap}'] = result
    return {'supported': True, 'passed': True, 'sensitivity': results}


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('folder', type=Path, nargs='?')
    args = cli.parse_args()
    if args.folder is None:
        sys.stdout.buffer.write(f.canonical(plan()))
    else:
        report = verify(args.folder)
        print(json.dumps(report, allow_nan=False))
        sys.exit(0 if report['passed'] else 77)
