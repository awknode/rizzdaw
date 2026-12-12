"""Black-box routing checks against Afterglow Mix, using a real CLI and only stdlib."""
import argparse
from array import array
from copy import deepcopy
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave


ROOT = Path(__file__).resolve().parents[1]
KEY = 'org.rizzdaw.mix'


def require(ok, reason):
    if not ok:
        raise SystemExit(reason)


def audio(file):
    with wave.open(str(file), 'rb') as f:
        require(f.getparams()[:4] == (2, 3, 48000, 384000), 'Wrong WAV format or length')
        raw = f.readframes(f.getnframes())
    return array('f', (int.from_bytes(raw[i:i+3], 'little', signed=True) / 8388608
                       for i in range(0, len(raw), 3)))


def rms(samples):
    return math.sqrt(sum(x*x for x in samples) / len(samples))


def check(cli, tmp):
    folder = tmp / 'Routed project'
    shutil.copytree(ROOT / 'examples' / 'afterglow', folder)
    original = json.loads((folder / 'Afterglow-Mix.rizz.json').read_text(encoding='utf8'))

    def render(label, edit=None, block=512):
        song = deepcopy(original)
        tracks = {t['name']: t for t in song['project']['tracks']}
        if edit:
            edit(tracks)
        project = folder / f'{label}.rizz.json'
        project.write_text(json.dumps(song), encoding='utf8')
        out = tmp / f'{label}.wav'
        subprocess.run([cli, 'render', project, out, '--pcm24', '--rate', '48000',
                        '--block', str(block)], cwd=tmp, check=True, timeout=90,
                       stdout=subprocess.DEVNULL)
        return out

    ref = render('routed')
    for n in (64, 4096):
        require(render(str(n), block=n).read_bytes() == ref.read_bytes(),
                f'Mix changed at block size {n}')
    x = audio(ref)
    require(rms(x) > .005 and max(map(abs, x)) < .999, 'Silent or clipped reference mix')

    def test(label, change):
        other = audio(render(label, change))
        peak = max(abs(l-r) for l, r in zip(x, other))
        require(peak > .0001, f'{label}: expected an audible change')
        print(f'{label}: peak difference {peak:.5f}')

    test('group mute', lambda t: t['Rhythm'].update(mute=True))
    test('echo send', lambda t: t['Lead'][KEY].update(send=None))
    test('room send', lambda t: t['Chords'][KEY].update(send=None))
    test('sidechain', lambda t: t['Bass'][KEY].update(duck_from=None))
    test('level automation', lambda t: t['Chords'][KEY].update(volume=[]))
    test('pan automation', lambda t: t['Lead'][KEY].update(pan=[]))

    def silence(t):
        for name in ('Rhythm', 'Chords', 'Lead'):
            t[name]['mute'] = True

    quiet = audio(render('mute all paths', silence))
    require(max(map(abs, quiet)) < 1.e-6, 'Muted group or post-fader send still audible')
    require(render('layout only', lambda t: t['Lead'][KEY].update(position=[55, 77])).read_bytes()
            == ref.read_bytes(), 'Card position changed the sound')
    # Connecting one track to a new group should not change its level.
    def dry(t, grouped):
        for name, track in t.items():
            track['mute'] = name not in ('Rhythm', 'Drums')
        t['Rhythm']['volume_db'] = 0.
        if not grouped:
            t['Drums'][KEY]['output'] = None

    grouped = render('through group', lambda t: dry(t, True))
    direct = render('direct path', lambda t: dry(t, False))
    require(grouped.read_bytes() == direct.read_bytes(), 'Centered group changed the level')
    print('Mix Map: all paths, mute isolation, layout neutrality and block invariance passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        check(parser.parse_args().cli.resolve(strict=True), Path(tmp))
