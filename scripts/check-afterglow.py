"""Exercise the packaged CLI and the four-bar demo, without plugins or devices."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave


ROOT = Path(__file__).resolve().parents[1]


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def check_pcm(path):
    with wave.open(str(path), 'rb') as audio:
        require(audio.getparams()[:4] == (2, 3, 48000, 384000), 'Wrong stereo PCM24 format or length')
        for bar in range(4):
            pcm = audio.readframes(96000)
            require(len(pcm) == 576000, f'Truncated bar {bar + 1}')
            # Decode signed, little-endian 24-bit samples one channel at a time.
            for channel in (0, 1):
                samples = [int.from_bytes(pcm[i:i+3], 'little', signed=True) / 2**23
                           for i in range(channel * 3, len(pcm), 6)]
                rms = math.sqrt(sum(x * x for x in samples) / 96000)
                require(rms > .01 and max(map(abs, samples)) < .99,
                        f'Unexpected level at bar {bar + 1}, channel {channel + 1}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    cli = parser.parse_args().cli.resolve(strict=True)
    with tempfile.TemporaryDirectory() as temp:
        # No reliance on the checkout's working directory or absolute media paths.
        cwd = Path(temp)
        song = cwd / 'test song'
        shutil.copytree(ROOT / 'examples' / 'afterglow', song)
        project = song / 'Afterglow.rizz.json'

        def run(*args):
            return subprocess.check_output([cli, *args], cwd=cwd, timeout=90)

        run('validate', project)
        info = json.loads(run('info', project))
        require((info['tempo_bpm'], info['track_count'], info['clip_count']) == (120, 4, 5),
                'Demo should have four tracks, five clips and a tempo of 120 BPM')
        hashes = set()
        for block in (64, 512, 4096):
            output = cwd / f'{block}.wav'
            run('render', project, output, '--rate', '48000', '--block', str(block), '--pcm24')
            hashes.add(hashlib.sha256(output.read_bytes()).hexdigest())
        require(len(hashes) == 1, 'Block size changed exported bytes')
        check_pcm(output)
        print('Afterglow: 384000 stereo frames at 48 kHz, PCM24, identical at 64/512/4096:', hashes.pop())


if __name__ == '__main__':
    main()
