"""Verify a native CLI actually synthesizes a timeline pattern instead of reading its proxy."""

import argparse
import array
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave


ROOT = Path(__file__).resolve().parents[1]
KEY = 'org.rizzdaw.pattern'


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def piano_roll(key):
    # Start at beat 2, release at beat 3. The backing file plays very different notes.
    return dict(version=1, instrument='synth', midi=dict(
        version=1, bars=1, tone='Silk', root=0, scale='Chromatic', step=240,
        notes=[dict(start=960, duration=960, key=key, velocity=100)]))


def fixture(folder):
    song = ROOT / 'examples' / 'afterglow'
    data = json.loads((song / 'Afterglow.rizz.json').read_text(encoding='utf8'))
    p = data['project']
    p['tracks'] = [next(t for t in p['tracks'] if t['name'] == 'Glass keys')]
    t = p['tracks'][0]
    t.update(pan=0, volume_db=-3)
    clip = t['clips'][0]
    p['media'] = [m for m in p['media'] if m['id'] == clip['media']]
    shutil.copy(song / 'glass.wav', folder / 'glass.wav')
    clip['length_ticks'] = 3840
    p['loop'].update(start_ticks=0, end_ticks=3840)
    return data, clip


def channel(path, rate):
    with wave.open(str(path), 'rb') as audio:
        require(audio.getparams()[:3] == (2, 3, rate), 'Expected stereo PCM24')
        raw = audio.readframes(audio.getnframes())
    return array.array('f', (int.from_bytes(raw[i:i+3], 'little', signed=True) / 8388608
                             for i in range(0, len(raw), 6)))


def check_phrase(x, rate, bpm, hz):
    beat = 60 * rate / bpm
    require(len(x) == round(beat * 4), f'Wrong bar duration: {len(x)}')
    require(max(map(abs, x[:round(beat)])) < 1e-6, 'Note sounded before beat 2')
    require(max(map(abs, x[round(beat * 3):])) < 1e-6, 'Release crossed beat 4')
    # Count complete periods well inside the held gate; tolerate one boundary crossing.
    held = x[round(beat * 1.1):round(beat * 1.9)]
    rms = math.sqrt(sum(v * v for v in held) / len(held))
    require(.005 < rms < .95, f'Unexpected gate RMS {rms}')
    periods = sum(a < 0 <= b for a, b in zip(held, held[1:]))
    require(abs(periods - hz * len(held) / rate) <= 1, f'Expected {hz} Hz, got {periods} cycles')


def run(cli, cwd):
    data, clip = fixture(cwd)
    path = cwd / 'MIDI test.rizz.json'

    def render(name, rate=48000, block=512):
        path.write_text(json.dumps(data), encoding='utf8')
        out = cwd / (name + '.wav')
        subprocess.run([cli, 'render', path, out, '--pcm24', '--rate', str(rate),
                        '--block', str(block)], cwd=cwd, check=True, timeout=60,
                       stdout=subprocess.DEVNULL)
        return out

    original = render('original').read_bytes()
    clip[KEY] = dict(piano_roll(69), version=999)
    require(render('future').read_bytes() == original, 'Future data must preserve proxy playback')
    clip[KEY] = piano_roll(69)
    clip[KEY]['midi']['notes'][0]['key'] = 255
    require(render('invalid').read_bytes() == original, 'Invalid notes must use proxy playback')
    for bpm, rate, key, hz in [(120, 48000, 69, 440), (93, 44100, 57, 220)]:
        data['project']['tempo_bpm'] = bpm
        clip[KEY] = piano_roll(key)
        files = [render(f'{key}-{n}', rate, n) for n in (64, 512, 4096)]
        reference = files[0].read_bytes()
        require(reference != original, 'Rendered the backing WAV instead of the editable notes')
        require(all(f.read_bytes() == reference for f in files[1:]), 'Block size changed the mix')
        check_phrase(channel(files[0], rate), rate, bpm, hz)
        print(f'{hz} Hz at {bpm} BPM / {rate} Hz: timing, pitch and block invariance passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as folder:
        run(parser.parse_args().cli.resolve(strict=True), Path(folder))
