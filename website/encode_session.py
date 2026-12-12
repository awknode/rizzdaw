"""Regenerate the featured player assets from an actual RizzDAW export."""
import argparse
from array import array
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent


def prepare(cli):
    folder = ROOT.parent/'examples/night-market'
    projects = [*folder.glob('*.rizz'), *folder.glob('*.rizz.json')]
    if len(projects) != 1:
        raise ValueError(f'Expected one project, got {projects}')
    output = ROOT/'media/audio/night-market.mp3'
    with TemporaryDirectory() as tmp:
        wav = Path(tmp)/'session.wav'
        subprocess.run([cli, 'render', projects[0], wav, '--rate', '48000', '--block', '512', '--pcm24'], check=True)
        subprocess.run([cli, 'analyze', wav], check=True)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', wav, '-map_metadata', '-1',
                        '-c:a', 'libmp3lame', '-b:a', '224k', '-metadata', 'title=Night Market',
                        '-metadata', 'artist=RizzDAW', output], check=True)
    frames = array('f', subprocess.check_output([
        'ffmpeg', '-v', 'error', '-xerror', '-i', output, '-ac', '2', '-ar', '48000', '-f', 'f32le', '-']))
    if sys.byteorder != 'little':
        frames.byteswap()
    n = len(frames)//2
    peaks = [max(map(abs, frames[2*(i*n//304):2*((i+1)*n//304)])) for i in range(304)]
    peak = max(peaks)
    if not 0 < peak < 1:
        raise ValueError(f'Bad decoded peak: {peak}')
    output.with_suffix('.json').write_text(json.dumps([round(p/peak,4) for p in peaks],
                                           separators=(',', ':'))+'\n',encoding='ascii')
    print(f'Player: {n} frames, {n/48000:g} seconds; decoded peak {peak:.4f}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', default='rizzdaw-cli')
    prepare(parser.parse_args().cli)
