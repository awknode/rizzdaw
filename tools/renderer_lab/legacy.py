"""Read existing Forge Lab receipts without modifying either renderer."""
import argparse
import csv
import itertools
import json
import math
from pathlib import Path
import re
import struct

from fixtures import FORGE, original, sha
from compare import require


def forge(directory):
    blob = original('plugins/forge-vst3/fixtures/portable-linux-reference.json', FORGE)
    require(sha(blob) == '40226af7ed8d16b9fb4b92a8e7e41d59bdac58cff467d6d91bd342c4651f3cfa', 'reference')
    ref = json.loads(blob)
    data = (directory/'plan.json').read_bytes()
    require(sha(data) == ref['plan_sha256'], 'different plan')
    spec = json.loads(data)
    report = json.loads((directory/'report.json').read_bytes())
    require(report['passed'] == spec['required'] and len(report['pcm_sha256']) == 129, 'missing evidence')
    different = []
    for i, case in enumerate(spec['cases']):
        pcm = (directory/f'{i:03}.f32le').read_bytes()
        digest = sha(pcm)
        require(case['index'] == i and len(pcm) == case['frames']*8 and digest == report['pcm_sha256'][i],
                f'corrupt local PCM {i}')
        require(all(math.isfinite(s) for s, in struct.iter_unpack('<f', pcm)), f'nonfinite {i}')
        if digest != ref['pcm_sha256'][i]:
            different.append(i)
    return dict(compared=129, different=different, arch=report['arch'], system=report['system'])


def tail(path):
    expected = set(itertools.product((44100, 48000, 88200, 96000), (1, 4, 8, 16, 32),
                                     (32, 64, 127, 256, 511, 1024, 2048)))
    rows = {}
    with path.open(newline='') as f:
        for row in csv.DictReader(f):
            key = tuple(int(row[k]) for k in ('hz', 'voices', 'block'))
            require(key in expected and key not in rows and row['frames'] == '16384'
                    and row['hold_one'] == 'false', 'unexpected tail configuration')
            require(re.fullmatch('[a-f0-9]{64}', row['pcm_blake3']), 'invalid fingerprint')
            rows[key] = row
    require(rows.keys() == expected, 'missing tail configuration')
    for hz, voices, block in rows:
        require(rows[hz, voices, block]['pcm_blake3'] == rows[hz, voices, 2048]['pcm_blake3'],
                'partition-dependent PCM')
    return rows


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('kind', choices=['forge', 'tail'])
    parser.add_argument('reference', type=Path)
    parser.add_argument('candidate', nargs='?', type=Path)
    args = parser.parse_args()
    try:
        if args.kind == 'forge':
            require(args.candidate is None, 'give one portable capture')
            result = forge(args.reference)
        else:
            require(args.candidate is not None, 'give two matrix CSV files')
            a, b = tail(args.reference), tail(args.candidate)
            result = dict(compared=len(a), different=[k for k in sorted(a) if a[k]['pcm_blake3'] != b[k]['pcm_blake3']])
        print(json.dumps(result))
        raise SystemExit(int(bool(result['different'])))
    except (OSError, ValueError, TypeError, KeyError) as error:
        parser.error(str(error))
