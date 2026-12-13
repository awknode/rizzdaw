"""Regenerate the featured player assets from an actual RizzDAW export."""
import argparse
from array import array
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parent


def prepare(cli, project, name, slug):
    output = ROOT/f'media/audio/{slug}.mp3'
    with TemporaryDirectory() as tmp:
        wav = Path(tmp)/'session.wav'
        subprocess.run([cli, 'render', project, wav, '--rate', '48000', '--block', '512', '--pcm24'], check=True)
        subprocess.run([cli, 'analyze', wav], check=True)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-i', wav, '-map_metadata', '-1',
                        '-c:a', 'libmp3lame', '-b:a', '224k', '-metadata', f'title={name}',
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
    print(f'{name}: {n} frames, {n/48000:g} seconds; decoded peak {peak:.4f}')
    return n/48000


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', default='rizzdaw-cli')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--factory', action='store_true')
    mode.add_argument('--showcase', action='store_true')
    args = parser.parse_args()
    if args.showcase:
        songs = []
        for name in ['Gravity', 'Neon Cathedral', 'Paper Lanterns']:
            slug = name.lower().replace(' ', '-')
            project = ROOT.parent/f'examples/showcase/{slug}/{name}.rizz.json'
            data = json.loads(project.read_text(encoding='utf8'))['project']
            subprocess.run([args.cli, 'validate', project], check=True)
            seconds = prepare(args.cli, project, name, slug)
            songs.append(dict(slug=slug, name=name, seconds=round(seconds, 4),
                              bpm=data['tempo_bpm'], tracks=len(data['tracks'])))
        (ROOT/'content/masters.json').write_text(json.dumps(songs, indent=2)+'\n', encoding='utf8')
    elif args.factory:
        folder = ROOT.parent/'examples/factory'
        songs = []
        for entry in json.loads((folder/'catalog.json').read_text(encoding='utf8')):
            if entry['category'] == 'Songs':
                name = entry['name'].removesuffix(' Full Mix')
                slug = name.lower().replace(' ', '-')
                seconds = prepare(args.cli, folder/entry['path'], name, slug)
                songs.append(dict(slug=slug, name=name, seconds=round(seconds, 4), bpm=entry['bpm'], key=entry['key']))
        (ROOT/'content/songs.json').write_text(json.dumps(songs, indent=2)+'\n', encoding='utf8')
    else:
        folder = ROOT.parent/'examples/night-market'
        projects = [*folder.glob('*.rizz'), *folder.glob('*.rizz.json')]
        if len(projects) != 1:
            raise ValueError(f'Expected one project, got {projects}')
        prepare(args.cli, projects[0], 'Night Market', 'night-market')
