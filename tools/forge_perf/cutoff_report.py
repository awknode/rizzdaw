"""Validate eight Forge local-cutoff libtest logs and print a Markdown report."""

import argparse
from itertools import product
from math import ceil
from pathlib import Path
import re
from statistics import median


CASES = ('Stock', 'Cohort', 'Keyed')
DENSITIES = ('false', 'true')
TEST = 'test forge_live::control_probe::local_cutoff_service_time ...'
RESULT = re.compile(
    r'test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; '
    r'[0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s'
)
ROW = re.compile(
    r'trial=LocalCutoff\((Stock|Cohort|Keyed)\) parts=8 dense=(false|true) '
    r'cached=(false|true) n=1125 '
    + ''.join(rf'{name}=([0-9]+\.[0-9]{{2}}) ' for name in ('mean_us', 'p50', 'p95', 'p99', 'max'))
    + r'misses=([0-9]+) longest=([0-9]+)'
)


def stats(fields):
    mean, p50, p95, p99, peak = map(float, fields[:5])
    misses, burst = map(int, fields[5:])
    n = 1125
    if not (0 < mean <= peak and 0 < p50 <= p95 <= p99 <= peak < float('inf')):
        raise ValueError('invalid service times')
    if not (0 <= burst <= misses <= n and misses <= burst * (n - misses + 1)):
        raise ValueError('impossible misses or burst')

    # Bound the sample sum between successive nearest ranks. Both the mean
    # and the order statistics were rounded to 0.01 us by the probe.
    low = high = prev = rank = 0
    for pct, value in zip((50, 95, 99, 100), (p50, p95, p99, peak)):
        end = ceil(n * pct / 100)
        # 5333.33 us can round from either side of the strict deadline.
        if value != 5333.33 and (value > 5333.33) != (end > n - misses):
            raise ValueError('miss count contradicts percentiles')
        # In a sorted interval only the last `misses` samples can be late.
        on_time = max(0, min(end, n - misses) - rank)
        late = end - rank - on_time
        low += on_time * prev + late * max(prev, 5333.33)
        low += value - (max(prev, 5333.33) if late else prev)
        high += on_time * min(value, 5333.33) + late * value
        rank, prev = end, value
    if not low / n - 0.01 <= mean <= high / n + 0.01:
        raise ValueError('mean contradicts percentiles')
    return mean, p95, p99, misses, burst, p50, peak


def parse(text):
    rows = {}
    started = selected = passed = False
    for number, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if re.match(r'running \d+ tests?', line):
            if started or line != 'running 1 test':
                raise ValueError('expected one libtest invocation with one test')
            started = True
            continue
        elif line.startswith('test result:'):
            if passed or len(rows) != 12 or not RESULT.fullmatch(line):
                raise ValueError(f'line {number}: expected 12 rows then one passing result')
            passed = True
            continue
        elif line.startswith('test '):
            if not started or selected or not line.startswith(TEST):
                raise ValueError(f'line {number}: unexpected test')
            selected = True
            line = line[len(TEST):].strip()  # libtest may prefix the first row
            if not line:
                continue
        elif line.startswith('error:') or line == 'FAILED':
            raise ValueError(f'line {number}: failed run')
        elif 'trial=' not in line and 'LocalCutoff(' not in line:
            continue

        match = ROW.fullmatch(line)
        if not selected or passed or not match:
            raise ValueError(f'line {number}: malformed or misplaced timing row')
        key = match.groups()[:3]
        if key in rows:
            raise ValueError(f'line {number}: duplicate row {key}')
        try:
            rows[key] = stats(match.groups()[3:])
        except ValueError as exc:
            raise ValueError(f'line {number}: {exc}') from exc
    if not passed:
        raise ValueError('missing successful libtest summary')
    return rows


def report(runs):
    print('Forge local cutoff: 8 runs, 96 rows. B/A median [min, max]; <1 favors B.')
    print('Misses/longest burst: A→B in file order (A=baseline, B=cached).\n')
    print('|Case|Dense|Mean|p95|p99|Misses/burst|')
    print('|---|---|---|---|---|---|')
    for case, dense in product(CASES, DENSITIES):
        pairs = [(r[case, dense, 'false'], r[case, dense, 'true']) for r in runs]
        cells = [case, dense]
        for index in range(3):
            ratios = [b[index] / a[index] for a, b in pairs]
            cells.append(f'{median(ratios):.4f} [{min(ratios):.4f}, {max(ratios):.4f}]')
        cells.append(' '.join(f'{a[3]}/{a[4]}→{b[3]}/{b[4]}' for a, b in pairs))
        print('|' + '|'.join(cells) + '|')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('logs', metavar='LOG', nargs=8, type=Path)
    runs = []
    for path in parser.parse_args().logs:
        try:
            run = parse(path.read_text(encoding='utf-8-sig'))
        except (OSError, ValueError) as exc:
            parser.error(f'{path}: {exc}')
        if run in runs:
            parser.error(f'{path}: duplicate timing data from run {runs.index(run) + 1}')
        runs.append(run)
    report(runs)


if __name__ == '__main__':
    main()
