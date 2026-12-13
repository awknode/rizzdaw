"""Run one fresh process per cell. A negotiated period is data, not a failure."""
import argparse
import csv
import itertools
import json
from pathlib import Path
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('project', type=Path)
    parser.add_argument('--app', default='rizzdaw')
    parser.add_argument('--minutes', type=float, default=10)
    parser.add_argument('--rates', nargs='+', type=int, default=[44100, 48000])
    parser.add_argument('--buffers', nargs='+', type=int, default=[128, 256, 512, 1024])
    parser.add_argument('--out', type=Path, required=True, help='New output directory')
    output = parser.add_mutually_exclusive_group()
    output.add_argument('--device', default='default')
    output.add_argument('--null-audio', action='store_true')
    args = parser.parse_args()
    if not 0.01 <= args.minutes <= 1440:
        parser.error('Use 0.01–1440 minutes per cell')
    args.out.mkdir(parents=True)
    device = ['--null-audio'] if args.null_audio else ['--device', args.device]
    failed = False
    with (args.out / 'summary.csv').open('x', encoding='utf-8', newline='') as summary:
        writer = csv.writer(summary)
        writer.writerow(['request_hz', 'request_frames', 'actual_hz', 'actual_frames',
                         'device', 'xruns', 'load_percent', 'p99_us', 'max_us', 'status'])
        for rate, frames in itertools.product(args.rates, args.buffers):
            report = args.out / f'{rate}-{frames}.json'
            cmd = [args.app, '--soak', args.project, '--report', report,
                   '--minutes', str(args.minutes), '--rate', str(rate), '--buffer', str(frames), *device]
            try:
                subprocess.run(cmd, check=True, timeout=args.minutes * 60 + 180)
                data = json.loads(report.read_text(encoding='utf-8'))
                actual, times = data['actual'], data['callback_us']
                row = [actual['rate'], actual['buffer'], actual['device'], data['xrun_count'],
                       data['engine_load_percent'], times['p99'], times['max'], 'measured']
            except (subprocess.SubprocessError, OSError, ValueError, KeyError) as error:
                failed = True
                print(error, file=sys.stderr)
                row = [''] * 7 + ['failed']
            writer.writerow([rate, frames, *row])
            summary.flush()
    return int(failed)


if __name__ == '__main__':
    sys.exit(main())
