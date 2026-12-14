"""Check the numeric R-PERF-04 conditions in an H1 report, independently of process exit."""
import argparse
import json
import math
from pathlib import Path


def number(value):
    if type(value) not in (int, float) or not math.isfinite(value) or value < 0:
        raise ValueError('expected finite nonnegative measurement')
    return value


def count(value):
    if type(value) is not int or value < 0:
        raise ValueError('expected nonnegative integer')
    return value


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    try:
        failures = check(json.loads(args.report.read_text(encoding='utf-8')))
    except (OSError, KeyError, TypeError, ValueError, OverflowError) as exc:
        parser.error(f'invalid H1 report: {exc}')
    print(json.dumps(dict(numeric_gate=not failures, reasons=failures)))
    return int(bool(failures))


if __name__ == '__main__':
    raise SystemExit(main())
