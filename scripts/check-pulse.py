"""Render a rack through the actual CLI, measure timing and check WAV analysis."""
import argparse
import json
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import wave

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / 'examples' / 'afterglow' / 'side-street.rack.json'


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def left(path):
    # Both float and integer WAVs: honor the chunk sizes instead of assuming
    # an offset for the data or relying on a particular Python wave version.
    data = path.read_bytes()
    pos = 12
    while pos + 8 <= len(data):
        tag, length = struct.unpack_from('<4sI', data, pos)
        chunk = data[pos+8:pos+8+length]
        pos += 8 + length + (length & 1)
        if tag == b'fmt ':
            fmt, channels, rate, _, stride, bits = struct.unpack_from('<HHIIHH', chunk)
            if fmt == 65534:
                fmt = struct.unpack_from('<H', chunk, 24)[0]
            require(channels == 2 and rate == 48000, 'Expected stereo at 48 kHz')
        if tag == b'data':
            if fmt == 3 and bits == 32:
                return [l for l, _ in struct.iter_unpack('<ff', chunk)]
            require(fmt == 1, 'Unsupported PCM format')
            return [int.from_bytes(chunk[i:i+bits//8], 'little', signed=True) / 2**(bits-1)
                    for i in range(0, len(chunk), stride)]
    raise SystemExit('Missing WAV samples')


def check(cli, root):
    def run(*args, data=None, fail=False):
        p = subprocess.run([cli, *args], cwd=root, timeout=40, capture_output=True,
                           input=json.dumps(data).encode() if data else None)
        require((p.returncode != 0) == fail, f'{args}: {p.stdout[:250]} {p.stderr[:250]}')
        if not fail:
            return json.loads(p.stdout)

    first = root / 'Side Street.wav'
    run('beat', FIXTURE, first, '--bpm', '120')
    before = first.read_bytes()
    run('beat', 'pulse', first, fail=True)
    require(before == first.read_bytes(), 'Changed an existing WAV')
    rack = json.loads(FIXTURE.read_text(encoding='utf8'))
    copy = root / 'from stdin.wav'
    run('beat', '-', copy, '--bpm', '120', data=rack)
    require(before == copy.read_bytes(), 'File and stdin rendered different samples')
    x = left(first)
    require(len(x) == 96000 and all(map(math.isfinite, x)) and max(map(abs, x)) > .01,
            'Incorrect or silent four-beat cycle')
    print('Side Street: 96,000 stereo frames, repeatable render and overwrite guard')

    for pad in rack['pads']:
        pad['steps'] = [0] * 16
    rack['pads'][0]['steps'][1] = 100
    for swing, expected in [(0, 6000), (25, 7500)]:
        rack['swing'] = swing
        path = root / f'swing-{swing}.wav'
        run('beat', '-', path, '--bpm', '120', data=rack)
        start = next(i for i, sample in enumerate(left(path)) if abs(sample) > .001)
        require(expected <= start < expected + 48, f'Swing {swing}: onset at {start}')
    print('Swing: second step at 125 ms straight and 156.25 ms with 25% swing')

    # Only slice 2 contains sound. The other 15 sections are silent.
    source = root / 'source.wav'
    with wave.open(str(source), 'wb') as f:
        f.setparams((1, 2, 48000, 48000, 'NONE', 'not compressed'))
        f.writeframes(b''.join(struct.pack('<h', round(14000 * math.sin(2*math.pi*i/48))
                                            if 3000 <= i < 6000 else 0) for i in range(48000)))
    rack['pads'][0]['sound'] = 'slice:2'
    path = root / 'chop.wav'
    run('beat', '-', path, data=rack, fail=True)
    require(not path.exists(), 'Missing sample left an output file')
    run('beat', '-', path, '--bpm', '120', '--sample', source, data=rack)
    x = left(path)
    require(max(map(abs, x[7500:10500])) > .01 and max(map(abs, x[:7500])) < .001,
            'Wrong sample slice or trigger')
    print('Slices: isolated second sixteenth with explicit source')
    report = run('analyze', first)
    require(report['frames'] == len(left(first)) and report['clipped_samples'] == 0
            and math.isfinite(report['integrated_lufs']), f'Unexpected analysis: {report}')
    print(f"Analysis: {report['integrated_lufs']:.2f} LUFS, {report['sample_peak_dbfs']:.2f} dBFS")
    # Known signal independent of the drum synthesizer and WAV writer.
    tone = root / 'phase check.wav'
    with wave.open(str(tone), 'wb') as f:
        f.setparams((2, 2, 48000, 48000, 'NONE', 'not compressed'))
        f.writeframes(b''.join(struct.pack('<hh', s, -s) for s in
                               (round(3276.7 * math.sin(2*math.pi*i/48)) for i in range(48000))))
    report = run('analyze', tone)
    require(abs(report['sample_peak_dbfs'] + 20) < .01 and abs(report['rms_dbfs'] + 23.01) < .01
            and abs(report['integrated_lufs'] + 20) < .1 and report['stereo_correlation'] < -.999,
            'Tone or phase analysis failed')

    # A person can open the exact song an agent just created. Require the
    # copies to line up on the beat even at a non-integer frame duration.
    folder = root / 'Beat and bass'
    starter = run('new-song', folder, '--bpm', '107', '--bars', '4')
    song = folder / 'Song.rizz'
    wav = folder / 'One bar.wav'
    run('beat', FIXTURE, wav, '--bpm', '107')
    recipe = {'version': 1, 'revision': starter['revision'], 'actions': [
        {'op': 'audio', 'file': wav.name, 'name': 'Side Street', 'repeat': 4},
        {'op': 'mix', 'track': 'Side Street', 'volume_db': -7},
        {'op': 'route', 'track': 'Bass', 'duck_from': 'Side Street', 'duck_db': 5}
    ]}
    take = folder / 'With drums.rizz'
    run('plan', song, '-', data=recipe)
    run('apply', song, '-', take, data=recipe)
    info = run('inspect', take)
    drums = next(t for t in info['tracks'] if t['name'] == 'Side Street')
    require([c['start_ticks'] for c in drums['clips']] == [0, 3840, 7680, 11520],
            'Repeated groove drifted off the bar grid')
    require(run('inspect', song)['revision'] == starter['revision'], 'Changed source song')
    out = folder / 'Mix.wav'
    subprocess.run([cli, 'render', take, out, '--pcm24'], timeout=60, check=True,
                   stdout=subprocess.DEVNULL)
    require(len(left(out)) == round(16 * 60 * 48000 / 107), 'Incorrect final mix length')
    print('Song: four exact bars of drums, bass ducking and full export at 107 BPM')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        check(parser.parse_args().cli.resolve(strict=True), Path(tmp))
