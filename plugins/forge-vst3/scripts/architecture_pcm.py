"""Offline cross-architecture diagnostics. Copy next to verify_portable.py.

compare LINUX MAC [--repeat MAC_B] writes JSON. Exit 0 means valid evidence,
not equivalence. Exit 2 means missing, modified or inconsistent evidence.
pack LINUX facts.json NEW.zip creates an allowlisted private exchange only.
"""
import argparse
import cmath
import json
import math
from pathlib import Path
import re
import statistics
import sys
import zipfile

import verify_portable as v


REFERENCE = v.ROOT / 'fixtures/portable-linux-reference.json'
REFERENCE_SHA = '40226af7ed8d16b9fb4b92a8e7e41d59bdac58cff467d6d91bd342c4651f3cfa'
N = 512
WINDOW = [0.5 - 0.5 * math.cos(2 * math.pi * i / N) for i in range(N)]
TWIDDLE = [cmath.exp(-2j * math.pi * i / N) for i in range(N // 2)]
ORDER = [int(f'{i:09b}'[::-1], 2) for i in range(N)]


def magnitude(samples):
    a = [samples[i] * WINDOW[i] for i in ORDER]
    half = 1
    while half < N:
        for base in range(0, N, 2 * half):
            for j in range(half):
                i = base + j
                odd = a[i + half] * TWIDDLE[j * N // (2 * half)]
                a[i], a[i + half] = a[i] + odd, a[i] - odd
        half *= 2
    return [abs(z) for z in a[:N // 2 + 1]]


def relative(error, signal):
    return math.sqrt(error / signal) if signal else None


def energy(x):
    return math.fsum(i*i for i in x)


def db(x):
    return 20 * math.log10(x) if x else None


def spectrum(x, y, rate):
    # Centered, 50% overlapping Hann windows including both boundaries.
    pad = (0.,) * (N // 2)
    a, b = pad + tuple(x) + pad, pad + tuple(y) + pad
    power = [0.] * (N // 2 + 1)
    ref = 0.
    for start in range(0, len(x) + 1, N // 2):
        p, q = magnitude(a[start:start+N]), magnitude(b[start:start+N])
        ref += energy(p)
        for i, (u, w) in enumerate(zip(p, q)):
            power[i] += (u - w)**2
    worst = max(range(len(power)), key=power.__getitem__)
    return dict(magnitude_l2_ratio=relative(sum(power), ref),
                worst_magnitude_bin_hz=worst * rate / N if power[worst] else None)


def channel(x, y, rate):
    v.require(len(x) == len(y) and len(x) > 16, 'invalid channel lengths')
    d = [b-a for a, b in zip(x, y)]
    ref, err = energy(x), energy(d)
    peak = max(range(len(x)), key=lambda i: abs(d[i]))
    # Same reference interval for every lag; report only, never align the null.
    lags = sorted(range(-8, 9), key=abs)
    scores = {k: math.fsum((x[i] - y[i+k])**2 for i in range(8, len(x)-8)) for k in lags}
    lag = min(lags, key=scores.get)
    threshold = max(map(abs, x)) * 1e-4
    def onset(z):
        return next((i for i, s in enumerate(z) if abs(s) >= threshold), None)
    windows = []
    for i in range(0, len(x), 256):
        block = d[i:i+256]
        windows.append(dict(frame=i, rms=math.sqrt(energy(block)/len(block)),
                            peak=max(map(abs, block)), reference_rms=math.sqrt(energy(x[i:i+256])/len(block))))
    rms = math.sqrt(err/len(x))
    ratio = relative(err, ref)
    return dict(rms=rms, rms_dbfs=db(rms), relative_rms=ratio, relative_db=db(ratio),
                peak=abs(d[peak]), peak_frame=peak if err else None,
                first_numeric_frame=next((i for i, z in enumerate(d) if z), None),
                onset_frames=[onset(x), onset(y)], best_lag_frames=lag,
                lag_error_reduction=1-scores[lag]/scores[0] if scores[0] else 0.,
                changed_samples=sum(bool(z) for z in d), dc_error=math.fsum(d)/len(x),
                windows=windows, **spectrum(x, y, rate))


def validate(folder, spec, linux=False):
    v.require(v.sha(REFERENCE.read_bytes()) == REFERENCE_SHA, 'unrecognized Linux fixture')
    expected = json.loads(REFERENCE.read_bytes())
    v.require(v.sha((folder / 'plan.json').read_bytes()) == expected['plan_sha256'], 'plan bytes')
    comparison = v.compare_hashes(REFERENCE, folder, spec)
    report = json.loads((folder / 'report.json').read_bytes())
    if linux:
        v.require(comparison['exact'] and report['system'] == 'Linux' and report['arch'] == 'x86_64',
                  'not the exact Linux x86-64 reference')
    return report


def analyze(left, right, repeat, spec):
    a, b = validate(left, spec, True), validate(right, spec)
    if repeat:
        v.require(validate(repeat, spec) == b, 'repeat changed: investigate local nondeterminism first')
    cases = []
    for c in spec['cases']:
        raw, x = v.read_pcm(left, c)
        new, y = v.read_pcm(right, c)
        first = next((i//8 for i, (u, w) in enumerate(zip(raw, new)) if u != w), None)
        channels = {label: channel(x[k::2], y[k::2], c['rate']) for k, label in enumerate('LR')}
        flags = []
        for label, data in channels.items():
            if data['best_lag_frames'] and data['lag_error_reduction'] > .5:
                flags.append(label + ':alignment')
            if len(set(data['onset_frames'])) > 1:
                flags.append(label + ':onset')
        cases.append(dict(index=c['index'], name=c['name'], rate=c['rate'], channels=channels,
                          first_bit_frame=first, timing_review=flags, exact=raw == new,
                          **{key: max(row[key] for row in channels.values()) for key in
                             ('peak', 'rms', 'relative_rms', 'magnitude_l2_ratio')}))
    summary = {}
    for key in ('peak', 'rms', 'relative_rms', 'magnitude_l2_ratio'):
        ranked = sorted(cases, key=lambda case: case[key], reverse=True)
        values = [case[key] for case in ranked]
        summary[key] = dict(median=statistics.median(values), p95=values[len(values)//20],
                            maximum=values[0], worst_indices=[r['index'] for r in ranked[:10] if r[key]])
    return dict(schema='forge-architecture-analysis/v1', system=b['system'], arch=b['arch'],
                reference_sha256=REFERENCE_SHA, repeat_verified=bool(repeat), compared=len(cases),
                exact=sum(c['exact'] for c in cases), timing_review=[c['index'] for c in cases if c['timing_review']],
                summary=summary, cases=cases)


def pack(folder, facts_path, output, spec):
    report = validate(folder, spec, True)
    facts = json.loads(facts_path.read_bytes())
    fields = {'commit', 'tree', 'rustc', 'cargo', 'cpu', 'rustflags', 'capture_kind'}
    v.require(set(facts) == fields and all(isinstance(x, str) and x.strip() for x in facts.values()), 'facts fields')
    v.require(all(re.fullmatch('[0-9a-f]{40}', facts[k]) for k in ('commit', 'tree')), 'source identity')
    v.require(facts['capture_kind'] in ('original', 'regenerated'), 'capture_kind')
    # Recreate the report from allowlisted fields. Never include logs, env, or unlisted files.
    report = {k: report[k] for k in ('system', 'arch', 'passed', 'pcm_sha256')}
    files = {'plan.json': (json.dumps(spec, indent=2)+'\n').encode(),
             'report.json': (json.dumps(report, indent=2)+'\n').encode()}
    for i, case in enumerate(spec['cases']):
        data = v.read_pcm(folder, case)[0]
        v.require(v.sha(data) == json.loads(REFERENCE.read_bytes())['pcm_sha256'][i], 'capture changed')
        files[f'{i:03}.f32le'] = data
    config = dict(profile='cargo test --locked --release', renderer='tests/portable_pcm.rs: capture_portable_pcm',
                  format=spec['format'], block='one block per case, frame zero', rates=list(v.RATES),
                  events='000-127 note-on at frame 1, reset after index 0; 128 six-note D minor hook, 124 bpm + beat tail')
    manifest = dict(source=facts, renderer=config, reference_sha256=REFERENCE_SHA,
                    files={name: dict(bytes=len(data), sha256=v.sha(data)) for name, data in files.items()})
    with output.open('xb') as handle, zipfile.ZipFile(handle, 'w', zipfile.ZIP_DEFLATED) as archive:
        for name, data in files.items():
            archive.writestr(name, data)
        archive.writestr('manifest.json', json.dumps(manifest, indent=2)+'\n')
    return dict(bytes=output.stat().st_size, sha256=v.sha(output.read_bytes()), pcm_files=len(files)-2)


def compare_state(left, right, spec):
    def load(path):
        rows = json.loads(path.read_bytes())
        seen = {}
        for row in rows:
            key = row['index'], row['end']
            v.require(key not in seen and 0 <= key[0] < len(spec['cases']), 'duplicate or invalid state')
            v.require(0 < key[1] <= spec['cases'][key[0]]['frames'] and row['frame'] == key[1], 'clock')
            for k, n in [('cutoff_hz', 32), ('parameters', 14), ('keys', 32), ('notes', 32)]:
                v.require(len(row[k]) == n and all(map(math.isfinite, row[k])), 'invalid ' + k)
            for field in ('events', 'tail', 'sustain', 'serial'):
                v.require(field in row, 'missing ' + field)
            seen[key] = row
        for case in spec['cases']:
            for end in (1, 2, 256, 1024, case['frames']):
                v.require((case['index'], end) in seen, 'incomplete trace')
        v.require(len(seen) > 5 * len(spec['cases']), 'missing hook transitions')
        return seen

    a, b = load(left), load(right)
    changed = []
    maximum = 0.
    for key in sorted(a.keys() & b.keys()):
        fields = [field for field in ('events', 'tail', 'sustain', 'keys', 'notes', 'serial', 'parameters')
                  if a[key][field] != b[key][field]]
        delta = max(abs(x-y) for x, y in zip(a[key]['cutoff_hz'], b[key]['cutoff_hz']))
        maximum = max(maximum, delta)
        if fields or delta:
            changed.append(dict(index=key[0], end=key[1], changed_fields=fields, max_cutoff_error_hz=delta))
    return dict(compared=len(a.keys() & b.keys()), unmatched_checkpoints=sorted(a.keys() ^ b.keys()),
                maximum_cutoff_error_hz=maximum, changes=changed)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    sub = cli.add_subparsers(dest='action', required=True)
    send, diff = sub.add_parser('pack'), sub.add_parser('compare')
    for cmd in (send, diff):
        cmd.add_argument('linux', type=Path)
    send.add_argument('facts', type=Path)
    send.add_argument('output', type=Path)
    diff.add_argument('candidate', type=Path)
    diff.add_argument('--repeat', type=Path)
    state = sub.add_parser('state')
    state.add_argument('linux_trace', type=Path)
    state.add_argument('candidate_trace', type=Path)
    args = cli.parse_args()
    try:
        spec = v.plan()
        if args.action == 'state':
            result = compare_state(args.linux_trace, args.candidate_trace, spec)
        elif args.action == 'pack':
            result = pack(args.linux, args.facts, args.output, spec)
        else:
            result = analyze(args.linux, args.candidate, args.repeat, spec)
        print(json.dumps(result, allow_nan=False, indent=2))
    except (OSError, ValueError, KeyError, IndexError, TypeError) as exc:
        print(f'Invalid evidence: {exc}', file=sys.stderr)
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
