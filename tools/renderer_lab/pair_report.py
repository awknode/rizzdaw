"""Validate all paired benchmark rows and separate order effects from residuals."""
import argparse
import itertools
import json
import math
from pathlib import Path
import re
from statistics import median
import struct

from compare import require


WORKLOADS = ((1, 256, 2), (2, 256, 2), (4, 256, 2), (16, 256, 30), (16, 128, 30), (32, 256, 20))


def rounding_controls():
    """Model rounding points, not the exact platform implementation of sinf/cosf."""
    def f(x):
        return struct.unpack('<f', struct.pack('<f', x))[0]
    gains = {}
    for n in (16, 32):
        delta = []
        for i in range(n):
            p = f(f(-.8) + f((i/n)*f(1.6)))
            for op in (math.sin, math.cos):
                engine = f(op((p + 1)*math.pi/4))
                device = f(op(f(f(p + 1)*f(math.pi/4))))
                delta.append(abs(engine-device))
        gains[n] = dict(changed=sum(bool(d) for d in delta), total=len(delta), peak=max(delta))
    a, b, c, d = .5, 0., -.5, 2**-27
    return dict(modeled_pan=gains, left_fold=f(f(f(a+b)+c)+d), balanced=f(f(a+b)+f(c+d)))


def positive(value):
    return type(value) is int and value > 0


def validate(row):
    n, block, frames = row['tracks'], row['block'], row['frames']
    require(all(map(positive, (n, block, frames))) and row['rate'] == 48000, 'workload')
    require(type(row['spread']) is bool and type(row['limiter']) is bool, 'flags')
    pair = row['pair']
    require(type(pair) is int and 0 <= pair < 4 and row['order'] == ('AB', 'BA')[pair % 2], 'pair order')
    for side in 'ab':
        r = row[side]
        require(r['finite'] is True and re.fullmatch('[0-9a-f]{16}', r['fnv1a64']), 'PCM evidence')
        require(all(positive(r[k]) for k in ('wall_ns','p95_ns','p99_ns','max_ns','callbacks','deadline_ns')),
                'invalid timing')
        require(r['callbacks']*block == frames and r['deadline_ns'] == block*10**9//48000, 'partition')
        require(r['p95_ns'] <= r['p99_ns'] <= r['max_ns'] <= r['wall_ns'], 'timing order')
        require(type(r['misses']) is int and 0 <= r['misses'] <= r['callbacks'] and
                bool(r['misses']) == (r['max_ns'] > r['deadline_ns']), 'deadline evidence')
    res = row['residual']
    require(all(type(res[k]) in (int,float) and math.isfinite(res[k]) for k in ('peak','rms'))
            and 0 <= res['rms'] <= res['peak']*(1+1e-10), 'residual magnitude')
    first = res['first']
    if first is None:
        require(row['a']['fnv1a64'] == row['b']['fnv1a64'] and res['peak'] == 0, 'false parity')
    else:
        require(type(first['frame']) is int and 0 <= first['frame'] < frames and first['channel'] in ('L','R'),
                'bad first offset')
        bits = [first[k] for k in ('a_bits','b_bits')]
        require(bits[0] != bits[1] and all(type(x) is int and 0 <= x <= 0xffffffff for x in bits), 'sample bits')
        a, b = struct.unpack('<ff', struct.pack('<II', *bits))
        require(math.isfinite(a) and math.isfinite(b) and abs(a-b) <= res['peak'], 'first difference')
    return n, block, frames, row['spread'], row['limiter']


def analyze(rows):
    groups = {(n,b,seconds*48000,pan,lim): {} for (n,b,seconds),pan,lim in
              itertools.product(WORKLOADS,(False,True),(False,True))}
    for row in rows:
        key = validate(row)
        require(key in groups and row['pair'] not in groups[key], 'unknown or duplicate pair')
        groups[key][row['pair']] = row
    report = []
    for (n,b,frames,pan,lim), group in groups.items():
        require(len(group) == 4, f'incomplete pairs: {n}/{b}/{pan}/{lim}')
        runs = [group[i] for i in range(4)]
        summary = dict(tracks=n, block=b, frames=frames, spread=pan, limiter=lim)
        for side in 'ab':
            values = [row[side] for row in runs]
            require(len({v['fnv1a64'] for v in values}) == 1, f'unstable {side} PCM at {n}/{b}/{pan}/{lim}')
            summary[side] = dict(fnv1a64=values[0]['fnv1a64'],
                                 worst_p95_ns=max(v['p95_ns'] for v in values),
                                 worst_p99_ns=max(v['p99_ns'] for v in values),
                                 max_ns=max(v['max_ns'] for v in values),
                                 misses=sum(v['misses'] for v in values), callbacks=sum(v['callbacks'] for v in values))
        require(all(r['residual'] == runs[0]['residual'] for r in runs), 'inconsistent residual')
        ratios = [r['b']['wall_ns']/r['a']['wall_ns'] for r in runs]
        report.append(dict(**summary, residual=runs[0]['residual'],
                           wall_B_over_A=dict(AB=median(ratios[::2]), BA=median(ratios[1::2]), raw=ratios)))
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pairs', type=Path, nargs='?')
    args = parser.parse_args()
    result = dict(rounding_controls=rounding_controls())
    if args.pairs:
        with args.pairs.open() as stream:
            result['workloads'] = analyze(json.loads(line) for line in stream)
    print(json.dumps(result, indent=2, allow_nan=False))
