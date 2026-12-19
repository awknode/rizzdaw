"""Validate paired polyphony traces, then report CPU and wall percentiles by workload."""
import csv
import hashlib
import json
import math
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys

MATRIX = 'a9b9d81f3a0054639dc03cb854302e2aaf173ac7e41c1a4625dbc674332aa8a9'
CELLS = {(hz, v, b): 16384 // b for hz in (44100, 48000, 88200, 96000)
         for v in (1, 4, 8, 16, 32) for b in (32, 64, 127, 256, 511, 1024, 2048)}
CELLS.update({(hz, 0, b): 5 * hz // b for hz in (48000, 96000) for b in (127, 512)})


def quantiles(seq):
    ordered = sorted(seq)
    return [round(ordered[math.ceil(len(seq) * p / 100) - 1], 4) for p in (50, 95, 99, 100)]


def summarize(data):
    # Keep deadlines per callback: pooling raw microseconds alone mixes unlike budgets.
    wall, cpu, block, rate = zip(*data)
    deadlines = [n * 1e9 / hz for n, hz in zip(block, rate)]
    return {
        'n': len(data),
        'wall_us': quantiles([x / 1000 for x in wall]),
        'cpu_us': quantiles([x / 1000 for x in cpu]),
        'cpu_budget_pct': quantiles([100 * x / t for x, t in zip(cpu, deadlines)]),
        'wall_miss': sum(x >= t for x, t in zip(wall, deadlines)),
        'cpu_miss': sum(x >= t for x, t in zip(cpu, deadlines)),
        'wall_only': sum(w >= t > c for w, c, t in zip(wall, cpu, deadlines)),
        'cpu_ns_frame': round(sum(cpu) / sum(block), 4),
    }


def load(path):
    with path.with_suffix('.csv').open() as f:
        rows = list(csv.DictReader(f))
    fields = ('hz', 'voices', 'block', 'transfer', 'pcm')
    raw = ''.join(','.join(r[k] for k in fields) + '\n' for r in rows).encode()
    if hashlib.sha256(raw).hexdigest() != MATRIX:
        raise ValueError(f'{path}: score PCM or schedule mismatch')
    groups = defaultdict(list)
    counts = defaultdict(int)
    with path.open() as f:
        headers = [f.readline().strip() for _ in range(2)]
        for line, hz in zip(headers, [48000, 96000]):
            if not line.startswith(f'#phrase,{hz},') or len(bytes.fromhex(line.split(',')[2])) != 32:
                raise ValueError('missing phrase hash')
        for line in f:
            hz, v, b, start, wall, cpu = map(int, line.split(','))
            key = (hz, v, b)
            if min(wall, cpu) <= 0 or start != counts[key] * b:
                raise ValueError(f'{path}: invalid sample or duplicate callback')
            counts[key] += 1
            sample = wall, cpu, b, hz
            groups[f'{hz}/{v}/{b}'].append(sample)
            groups['matrix' if v else 'phrase'].append(sample)
            stop = start + b
            if v and (stop <= 4096 or (start >= 10243 and stop <= 13819)):
                groups[f'active-{v}'].append(sample)
            if v and start >= 6144 and stop <= 10240:
                groups[f'idle-{v}'].append(sample)
    if counts != CELLS:
        raise ValueError(f'{path}: incomplete trace')
    return headers, groups


def report(root, consumer):
    reference = None
    results = {'matrix_sha256': MATRIX, 'order': ['AB', 'BA', 'AB', 'BA'],
               'quantiles': ['p50', 'p95', 'p99', 'worst'], 'traces': {}, 'groups': {}}
    for variant in ('base', 'tail'):
        groups = defaultdict(list)
        for run in range(4):
            path = root / f'{consumer}-{variant}-{run}.trace'
            headers, current = load(path)
            if reference is None:
                reference = headers
                results['phrase_hashes'] = headers
            if headers != reference:
                raise ValueError('phrase audio mismatch')
            results['traces'][path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
            for label, samples in current.items():
                groups[label].extend(samples)
                row = results['groups'].setdefault(label, {})
                row.setdefault(variant + '_by_run', []).append(summarize(samples)['cpu_ns_frame'])
        for label, samples in groups.items():
            results['groups'][label][variant] = summarize(samples)
    for row in results['groups'].values():
        savings = [100 * (1 - t / b) for b, t in zip(row['base_by_run'], row['tail_by_run'])]
        row['paired_cpu_saving_pct'] = round(median(savings), 3)
        row['pairs_faster'] = sum(x > 0 for x in savings)
    return results


if __name__ == '__main__':
    print(json.dumps(report(Path(sys.argv[1]), sys.argv[2]), indent=2))
