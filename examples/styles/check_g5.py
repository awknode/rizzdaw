"""Check the G5 full-song masters against the packs' authored mix targets."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import subprocess
import tempfile

from generate import build


HERE = Path(__file__).resolve().parent
STUDIES = [('ambient', 'F', 72, 10), ('lofi', 'Dm', 80, 12), ('synthwave', 'Em', 100, 8)]


def check_master(report, bpm, bars, targets):
    if (report['tap'] != 'master' or report['track'] is not None
            or report['grid_bpm'] != bpm or report['sample_rate_hz'] != 48000
            or report['start_sample'] != 0 or report['end_sample'] * bpm != 48000 * 240 * bars
            or [row['bar'] for row in report['per_bar']] != list(range(1, bars + 1))):
        raise ValueError('expected the entire 48 kHz master on the authored grid')
    summary = report['summary']
    # Match critique's fixed 20–120 Hz approximation for these 90/100 Hz targets.
    limits = {
        'integrated_lufs': targets['integrated_lufs'],
        'tilt_db_per_octave': targets['tilt_db_per_octave'],
        'true_peak_estimate_dbtp': (-math.inf, targets['true_peak_estimate_dbtp']),
        'clipped_samples': (0, 0),
        'sub_correlation_ratio': (0.95, 1.0),
    }
    for key, (low, high) in limits.items():
        value = summary[key]
        if type(value) not in (float, int) or not math.isfinite(value) or not low <= value <= high:
            raise ValueError(f'{key}: {value!r} outside [{low}, {high}]')
    # A drumless song has no kick clock. Report detected dips separately from
    # the master level checks; a mixed drum rack can also trigger the detector.
    return {key: summary[key] for key in (*limits, 'sidechain_dip_db')}


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            sha.update(block)
    return sha.hexdigest()


def compare(cli, native, directory, bars):
    # File names include UUIDs. Compare all backing bytes, including repeats.
    def inventory(folder):
        return sorted(digest(path) for path in folder.rglob('*.wav'))

    expected = inventory(native)
    if not expected or expected != inventory(directory):
        raise ValueError('native and directory backing WAVs differ')
    renders = []
    for folder in (native, directory):
        master = folder.with_suffix('.wav')
        subprocess.check_output([cli, 'render', folder / 'Song.rizz', master, '--range', str(bars)])
        renders.append(digest(master))
    if renders[0] != renders[1]:
        raise ValueError('native and directory master WAVs differ')
    print(f'{native.name}: {len(expected)} matching backings; master SHA-256 {renders[0]}', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    paths = parser.add_mutually_exclusive_group()
    paths.add_argument('--directory', action='store_true', help='use the external style files')
    paths.add_argument('--compare', action='store_true',
                       help='compare native songs with unity-backed directory songs')
    parser.add_argument('--seed', type=int, default=7)
    args = parser.parse_args()
    cli = args.cli.resolve(strict=True)
    for name, key, bpm, bars in STUDIES:
        pack = HERE / name
        targets = json.loads((pack / 'style.json').read_bytes())['mix']['targets']
        with tempfile.TemporaryDirectory(prefix='g5-') as scratch:
            folder = Path(scratch) / name
            song = folder / 'Song.rizz'
            if args.directory:
                # listen dispatches on the extension; preserve the JSON bytes.
                shutil.copyfile(build(cli, pack, args.seed, folder), song)
            else:
                subprocess.check_output([cli, 'new-song', '--style', name, '--key', key,
                                         '--bars', str(bars), '--seed', str(args.seed), '--out', folder])
            if args.compare:
                other = Path(scratch) / 'directory'
                shutil.copyfile(build(cli, pack, args.seed, other, unity_backing=True), other / 'Song.rizz')
                compare(cli, folder, other, bars)
            output = subprocess.check_output([cli, 'listen', song, '--range', f'1:{bars}'])
            print(name, check_master(json.loads(output), bpm, bars, targets), flush=True)


if __name__ == '__main__':
    main()
