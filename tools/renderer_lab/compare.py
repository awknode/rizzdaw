"""Independent differential evidence checker; streaming stereo f32le, Python 3.10+."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import sys

from fixtures import canonical, plan, sha


def require(value, reason):
    if not value:
        raise ValueError(reason)


def stats(timings, case):
    # Durations are measured by the submitting host around process only.
    elapsed = timings['callback_ns']
    require(isinstance(elapsed, list) and elapsed, 'no callback samples')
    remaining = case['frames']
    misses = []
    worst_ratio = 0.
    for i, ns in enumerate(elapsed):
        require(type(ns) is int and ns > 0 and remaining > 0, 'callback duration or count')
        blocks = case['blocks']
        count = min(remaining, blocks[i % len(blocks)])
        if ns * case['rate'] >= count * 1_000_000_000:
            misses.append(case['frames'] - remaining)
        worst_ratio = max(worst_ratio, ns * case['rate'] / (count * 1e9))
        remaining -= count
    require(remaining == 0, 'incomplete callback coverage')
    for key in ('allocations', 'deallocations', 'cpu_ns', 'wall_ns', 'peak_rss_bytes'):
        require(type(timings[key]) is int and timings[key] >= 0, key)
    require(timings['wall_ns'] and timings['cpu_ns'] and timings['peak_rss_bytes'], 'missing counters')
    order = sorted(elapsed)
    return dict(count=len(order), max_ns=order[-1], p95_ns=order[math.ceil(len(order)*.95)-1],
                p99_ns=order[math.ceil(len(order)*.99)-1],
                deadline_misses=len(misses), first_miss=misses[0] if misses else None,
                worst_budget_ratio=worst_ratio, cpu_ns=timings['cpu_ns'], wall_ns=timings['wall_ns'],
                peak_rss_bytes=timings['peak_rss_bytes'], allocations=timings['allocations'],
                deallocations=timings['deallocations'])


def stream(a, b, frames, hashes, silence=False):
    digests = [hashlib.sha256(), hashlib.sha256()]
    error = power = peak = 0.
    first = None
    levels = [[0., 0.], [0., 0.]]
    for start in range(0, frames, 8192):
        n = min(8192, frames-start)
        raw = [file.read(n*8) for file in (a, b)]
        samples = []
        for side, data in enumerate(raw):
            require(len(data) == n*8, 'short PCM')
            digests[side].update(data)
            vals = struct.unpack(f'<{2*n}f', data)
            require(all(map(math.isfinite, vals)), 'nonfinite PCM')
            for channel in (0, 1):
                levels[side][channel] = max(levels[side][channel], max(map(abs, vals[channel::2])))
            samples.append(vals)
        x, y = samples
        power += math.fsum(s*s for s in x)
        if raw[0] != raw[1]:
            if first is None:
                byte = next(i for i, (l, r) in enumerate(zip(*raw)) if l != r)
                first = [start + byte//8, 'LR'[(byte//4) % 2]]
            delta = [s-t for s, t in zip(x, y)]
            error += math.fsum(s*s for s in delta)
            peak = max(peak, max(map(abs, delta)))
    require(not a.read(1) and not b.read(1), 'long PCM')
    require([d.hexdigest() for d in digests] == hashes, 'PCM receipt mismatch')
    if silence:
        require(not any(max(row) for row in levels), 'nonzero null fixture')
    else:
        require(all(max(row) for row in levels), 'silent fixture')
    return dict(exact=first is None, first_bit_difference=first, peak=peak,
                rms=math.sqrt(error/(frames*2)), relative_rms=math.sqrt(error/power) if power else None,
                channel_peaks=levels)


def compare(group, left, right):
    spec = plan(group)
    identity = sha(canonical(spec))
    expected = {case['id'] for case in spec['cases']}
    reports = []
    for directory in (left, right):
        r = json.loads((directory/'receipt.json').read_bytes())
        require(r['plan_sha256'] == identity and set(r['cases']) == expected, 'plan or case mismatch')
        require(re.fullmatch('[0-9a-f]{40}', r['revision']) and r['backend'], 'backend provenance')
        require(re.fullmatch('[0-9a-f]{64}', r['binary_sha256']), 'binary provenance')
        reports.append(r)
    result = dict(plan_sha256=identity, exact=True, rt_observed=group == 'live', cases={})
    if group == 'studio':
        reference = json.loads(Path(__file__).with_name('studio_linux_reference.json').read_bytes())
        require(reference['plan_sha256'] == identity and set(reference['cases']) == expected,
                'wrong Linux reference plan')
        # Preserve the distinction between pairwise repeatability and historical
        # identity. Other platforms may have valid numerical differences.
        result['linux_reference'] = [dict(
            same_binary=r['binary_sha256'] == reference['binary_sha256'],
            different_pcm=sorted(name for name in expected
                                 if r['cases'][name]['outputs'] != reference['cases'][name]['outputs']))
            for r in reports]
    for case in spec['cases']:
        name = case['id']
        receipts = [r['cases'][name] for r in reports]
        require(all(set(r['outputs']) == set(case['outputs']) for r in receipts), 'output mismatch')
        entry = result['cases'][name] = {'outputs': {}}
        if group == 'live':
            # Older v1 producers are still readable. Never treat absent evidence
            # or a declared partial mapping as full scenario coverage.
            entry['coverage_gaps'] = []
            traces = []
            for directory, receipt in zip((left, right), receipts):
                if 'evidence_sha256' not in receipt:
                    entry['coverage_gaps'].append(['missing extended evidence'])
                    continue
                data = (directory/f'{name}.evidence.json').read_bytes()
                require(sha(data) == receipt['evidence_sha256'], 'altered evidence')
                trace = json.loads(data)
                require(trace['state'] and type(trace['latency']) is int and trace['latency'] >= 0
                        and trace['latency'] == receipt['latency'] and isinstance(trace['gaps'], list)
                        and trace['gaps'] == receipt['gaps'], 'inconsistent evidence')
                at = 0
                for index, span in enumerate(trace['spans']):
                    n = min(case['blocks'][index % len(case['blocks'])], case['frames'] - at)
                    require(n > 0 and span == [at, n], 'partition drift')
                    at += n
                require(at == case['frames'], 'partition coverage')
                entry['coverage_gaps'].append(trace['gaps'])
                traces.append(trace)
            if len(traces) == 2:
                entry['latency'] = [t['latency'] for t in traces]
                entry['state_equal'] = canonical(traces[0]['state']) == canonical(traces[1]['state'])
                result['exact'] &= traces[0]['latency'] == traces[1]['latency']
                if reports[0]['backend'] == reports[1]['backend']:
                    result['exact'] &= entry['state_equal']
            entry['timing'] = [stats(r['timing'], case) for r in receipts]
            entry['rt_violations'] = any(t['allocations'] or t['deallocations'] or t['deadline_misses']
                                         for t in entry['timing'])
        for output in case['outputs']:
            rel = f'{name}.{output}.f32le'
            with (left/rel).open('rb') as a, (right/rel).open('rb') as b:
                row = stream(a, b, case['frames'], [r['outputs'][output] for r in receipts],
                             case.get('expected_silence') or output in case.get('silent_outputs', []))
            entry['outputs'][output] = row
            result['exact'] &= row['exact']
    result['rt_violations'] = any(row.get('rt_violations') for row in result['cases'].values())
    if group == 'live':
        result['partial_cases'] = [name for name, row in result['cases'].items() if any(row['coverage_gaps'])]
    return result


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('group', choices=['studio', 'live', 'production'])
    cli.add_argument('captures', nargs='*', type=Path)
    args = cli.parse_args()
    try:
        require(len(args.captures) in (0, 2), 'give two capture folders or none to emit the plan')
        if not args.captures:
            print(canonical(plan(args.group)).decode())
        else:
            result = compare(args.group, *args.captures)
            print(json.dumps(result, indent=2, allow_nan=False))
            sys.exit(int(not result['exact'] or result['rt_violations']))
    except (ValueError, KeyError, TypeError, OSError) as error:
        cli.error(str(error))
