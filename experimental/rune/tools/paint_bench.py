"""Profile the same 28-tick 10k navigation workload without motion-gate sampling."""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess

from navigation_bench import INPUTS, SCRIPT, sha


def summarize(path):
    rows = [json.loads(line) for line in path.read_bytes().splitlines()]
    frames = [r for r in rows if 'k' in r]
    if [r['k'] for r in frames] != list(range(28)):
        raise ValueError(f'{path}: incomplete profile')
    if [r['k'] for r in frames if r['events']] != INPUTS:
        raise ValueError(f'{path}: unexpected input sequence')
    for row in frames:
        if not all(math.isfinite(row[key]) and row[key] >= 0
                   for key in ('paint_cpu', 'ms', 'encode_ms')):
            raise ValueError(f'{path}: invalid timing')
    return {
        'input_ms': statistics.median(frames[i]['ms'] for i in INPUTS),
        'held_paint_cpu_ms': statistics.median(frames[i]['paint_cpu'] for i in (10, 11, 12, 13)),
        'mean_paint_cpu_ms': statistics.mean(r['paint_cpu'] for r in frames[1:]),
        'mean_encode_ms': statistics.mean(r['encode_ms'] for r in frames[1:]),
        'missed_60hz': sum(r['ms'] > 1000 / 60 for r in frames[1:]),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('before', type=Path)
    parser.add_argument('after', type=Path)
    parser.add_argument('project', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('--pairs', type=int, default=6)
    args = parser.parse_args()
    if args.pairs < 1:
        parser.error('need at least one pair')
    programs = [p.resolve(strict=True) for p in (args.before, args.after)]
    project = args.project.resolve(strict=True)
    root = args.output.resolve()
    root.mkdir()
    meta = dict(binaries=list(map(sha, programs)), script=sha(SCRIPT), project=sha(project))
    (root / 'meta.json').write_text(json.dumps(meta, indent=2), encoding='utf-8')
    env = dict(os.environ, RIZZ_AUDIO='0', RIZZ_PROJECT=str(project))
    env.pop('RUNE_MOTION_GATE', None)
    samples = [[], []]
    for pair in range(args.pairs):
        for i in (pair % 2, 1 - pair % 2):
            name = f'{pair+1:02}-{"before" if i == 0 else "after"}'
            path = root / f'{name}.jsonl'
            with (root / f'{name}.log').open('xb') as log:
                subprocess.run([programs[i], '--scale', '1', '--size', '1280x720',
                                '--fps', '60', '--frames', '28', '--script', SCRIPT],
                               env=dict(env, RUNE_FRAME_LOG=str(path)), stdout=log,
                               stderr=log, check=True, timeout=300)
            samples[i].append(summarize(path))
    (root / 'samples.json').write_text(json.dumps(samples, indent=2), encoding='utf-8')
    for key in samples[0][0]:
        before, after = [[r[key] for r in runs] for runs in samples]
        print(key, 'medians', statistics.median(before), statistics.median(after),
              'paired change', statistics.median(b-a for a, b in zip(before, after)))


if __name__ == '__main__':
    main()
