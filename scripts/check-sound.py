"""Exercise the compiled CLI and actual project writer for native effects."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave

ROOT = Path(__file__).resolve().parents[1]


def verify(cli, folder):
    def run(*args, recipe=None):
        result = subprocess.run([cli, *args], cwd=folder, check=True, timeout=120,
                                input=json.dumps(recipe) if recipe else None,
                                text=True, stdout=subprocess.PIPE)
        return json.loads(result.stdout)

    shutil.copytree(ROOT / 'examples' / 'afterglow', folder)
    source = folder / 'Afterglow-Mix.rizz.json'
    original = source.read_bytes()
    catalog = run('chains')['chains']
    if len(set(c['name'] for c in catalog)) < 30:
        raise RuntimeError('Incomplete factory catalog')
    stages = {}
    for item in catalog:
        recipe = run('chains', item['name'])
        run('plan', source, '-', recipe=recipe)
        for action in recipe['actions']:
            stages.setdefault(action['type'], action)
    if len(stages) < 14:
        raise RuntimeError(f'Expected new devices, got {list(stages)}')
    recipe = {'version': 1, 'actions': list(stages.values())}
    project = folder / 'Native chain.rizz'
    applied = run('apply', source, '-', project, recipe=recipe)
    state = run('inspect', project)
    if applied['state']['master'] != state['master'] or source.read_bytes() != original:
        raise RuntimeError('Native settings changed on reopen or source changed')

    def render(song, block, name):
        out = folder / (name + '.wav')
        subprocess.run([cli, 'render', song, out, '--pcm24', '--block', str(block),
                        '--range', '1'], cwd=folder, check=True, timeout=120,
                       stdout=subprocess.DEVNULL)
        with wave.open(str(out)) as wav:
            return wav.readframes(wav.getnframes())

    low = render(project, 64, 'small')
    if low != render(project, 4096, 'large') or low == render(source, 512, 'original'):
        raise RuntimeError('Non-deterministic chain or no audio change')
    if not any(low[2::3]):
        raise RuntimeError('Silent output')
    print(f'Sound: {len(catalog)} factory plans, {len(stages)} native devices, '
          'apply/reopen and PCM24 block invariance passed')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        verify(parser.parse_args().cli.resolve(strict=True), Path(tmp) / 'Space and colour')
