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


def check_keys(cli, song):
    """Check the saved arrangement before making any diagnostic edits."""
    view = json.loads(subprocess.check_output([cli, 'inspect', song]))
    tracks = {t['name']: t for t in view['tracks']}
    if len(tracks) != len(view['tracks']):
        raise ValueError('ambiguous Lo-fi track names')
    keys = tracks['Keys']
    if (keys['mix']['role'] != 'Group' or keys['clips'] or not tracks['chords']['clips']
            or keys['mix'].get('output') is not None
            or [t['name'] for t in view['tracks'] if t['mix'].get('output') == keys['id']] != ['chords']):
        raise ValueError('expected chords → empty Keys group → master')
    chain = keys['devices']
    types = ['builtin.crush', 'builtin.saturation']
    if ([d['type'] for d in chain] != types or chain[0]['params']['jitter'] != 0
            or not all(d['enabled'] and d['params']['mix'] > 0 for d in chain)):
        raise ValueError('expected active zero-jitter Crush then Saturation on Keys')
    for owner in [*view['tracks'], view['master']]:
        if owner is not keys and any(d['type'] in types for d in owner['devices']):
            raise ValueError('Lo-fi Keys inserts duplicated outside the group')

    def levels(path, name):
        # Bar 8 exposes the keys after the noise part has released.
        report = json.loads(subprocess.check_output(
            [cli, 'listen', path, '--range', '8:8', '--track', name]))
        # At 80 BPM each 4/4 bar spans exactly three seconds.
        rate = report['sample_rate_hz']
        if (report['tap'] != 'track_post_fader' or report['track'] != name or rate <= 0
                or (report['start_sample'], report['end_sample']) != (21 * rate, 24 * rate)
                or [bar['bar'] for bar in report['per_bar']] != [8]):
            raise ValueError(f'{name}: expected the post-fader tap at bar 8')
        values = tuple(report['summary'][key] for key in
                       ('integrated_lufs', 'true_peak_estimate_dbtp'))
        if not all(isinstance(v, (int, float)) and math.isfinite(v) for v in values):
            raise ValueError(f'{name}: missing finite bar 8 levels')
        return values

    feed, wet = levels(song, 'chords'), levels(song, 'Keys')
    for device in chain:
        # Independent copies, each bypassing exactly one existing group slot.
        copy = song.with_name(f"without-{device['type']}.rizz")
        action = dict(op='device', track=keys['id'], device=device['id'], enabled=False)
        recipe = dict(version=1, revision=view['revision'], actions=[action])
        subprocess.check_output([cli, 'apply', song, '-', copy], input=json.dumps(recipe).encode())
        bypassed = levels(copy, 'Keys')
        delta = max(abs(a - b) for a, b in zip(wet, bypassed, strict=True))
        if levels(copy, 'chords') != feed or delta < 0.01:
            raise ValueError(f"{device['type']}: expected only the downstream levels to change")
        print(f"{device['type']}: unchanged feed, group LUFS/dBTP {wet} → {bypassed}", flush=True)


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
            if name == 'lofi':
                check_keys(cli, song)
                if args.compare:
                    check_keys(cli, other / 'Song.rizz')
            output = subprocess.check_output([cli, 'listen', song, '--range', f'1:{bars}'])
            print(name, check_master(json.loads(output), bpm, bars, targets), flush=True)


if __name__ == '__main__':
    main()
