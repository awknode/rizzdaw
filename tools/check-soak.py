"""Check the numeric R-PERF-04 conditions in an H1 report, independently of process exit."""
import argparse
import json
import math
from pathlib import Path

MB = 1024 * 1024
SAMPLE_INTERVAL_MS = 10000
MAX_SAMPLE_GAP_MS = 11000


def number(value):
    if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
        raise ValueError('expected finite nonnegative measurement')
    return value


def count(value):
    if type(value) is not int or value < 0:
        raise ValueError('expected nonnegative integer')
    return value


def parse_samples(data):
    metrics = data['process_metrics']
    samples = metrics['samples']
    if type(samples) is not list:
        raise ValueError('expected process sample list')
    parsed = []
    for sample in samples:
        parsed.append((number(sample['elapsed_ms']), number(sample['memory_bytes']),
                       number(sample['handles'])))
    return parsed


def check_metrics(data, failures):
    metrics = data['process_metrics']
    platform = metrics['platform']
    memory_kind, handle_kind = metrics['memory_metric'], metrics['handle_metric']
    if platform == 'linux':
        valid = memory_kind == 'rss' and handle_kind == 'open_fds'
    elif platform == 'windows':
        valid = memory_kind in ('PrivateUsage', 'PagefileUsage') and handle_kind == 'process_handles'
    else:
        valid = False
    if not valid:
        failures.append('process metric fields do not match platform')
    if count(metrics['interval_ms']) != SAMPLE_INTERVAL_MS:
        failures.append('process samples must be taken every 10 seconds')
    samples = parse_samples(data)
    if not samples:
        failures.append('missing process samples')
        return
    elapsed_ms = number(data['elapsed_s']) * 1000
    previous = None
    for index, (elapsed, _, _) in enumerate(samples):
        if previous is None:
            if elapsed > 1000:
                failures.append('first process sample not at start')
        else:
            gap = elapsed - previous
            if gap <= 0:
                failures.append('process sample times not increasing')
            elif gap > MAX_SAMPLE_GAP_MS:
                failures.append('process sample cadence exceeds 10 seconds')
            elif gap < SAMPLE_INTERVAL_MS - 1000:
                final_sample = index == len(samples) - 1 and elapsed >= elapsed_ms - 1000
                if not final_sample:
                    failures.append('process sample cadence not 10 seconds')
        previous = elapsed
    if samples[-1][0] < elapsed_ms - 1000 or samples[-1][0] > elapsed_ms + 1000:
        failures.append('process samples do not cover the run')


def memory_slope_mb_per_hour(data):
    samples = parse_samples(data)
    if len(samples) < 2:
        return 0.0
    xs = [elapsed / 3_600_000.0 for elapsed, _, _ in samples]
    ys = [memory / MB for _, memory, _ in samples]
    mean_x, mean_y = sum(xs) / len(xs), sum(ys) / len(ys)
    variance = sum((x - mean_x) ** 2 for x in xs)
    if variance == 0:
        return 0.0
    return sum((x - mean_x) * (y - mean_y) for x, y in zip(xs, ys)) / variance


def check(data):
    actual, hist, delta = data['actual'], data['callback_frames'], data['counter_deltas']
    failures = []
    if actual['null'] is not False or not actual['device'] or actual['device'] == 'null':
        failures.append('physical device required')
    if count(actual['rate']) != 48000 or count(actual['channels']) != 2:
        failures.append('expected 48000 Hz stereo')
    calls = count(hist['count'])
    frames = count(data['frames'])
    if (not calls or frames != 256 * calls or hist['bins'] != [[256, calls]]
            or count(hist['overflow']) or count(hist['skipped'])
            or count(hist['min']) != 256 or count(hist['max']) != 256
            or actual['fixed_buffer'] != 256 or actual['buffer'] != 256):
        failures.append('incomplete or variable 256-frame period')
    if number(data['elapsed_s']) < 600 or frames < 600 * 48000:
        failures.append('less than 600 seconds of measured playback')
    check_metrics(data, failures)
    for name in ('backend_xruns', 'engine_xruns', 'bridge_deadline_misses', 'missed_plans'):
        if count(delta[name]):
            failures.append(name)
    if count(data['xrun_count']):
        failures.append('nonzero aggregate xrun counter')
    if frames:
        service = count(data['service_ns'])
        rate = count(actual['rate'])
        if service * rate > 400_000_000 * frames:
            failures.append('load exceeds 40%')
        if not math.isclose(number(data['engine_load_percent']), service * rate / (frames * 1e7), rel_tol=1e-12):
            failures.append('load inconsistent with measured service time')
    return failures


def evaluate(data):
    failures = check(data)
    return dict(numeric_gate=not failures, reasons=failures,
                null_audio=data['actual']['null'] is not False,
                memory_slope_mb_per_hour=memory_slope_mb_per_hour(data))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    try:
        result = evaluate(json.loads(args.report.read_text(encoding='utf-8')))
    except (OSError, KeyError, TypeError, ValueError, OverflowError) as exc:
        parser.error(f'invalid H1 report: {exc}')
    print(json.dumps(result))
    return int(not result['numeric_gate'])


if __name__ == '__main__':
    raise SystemExit(main())
