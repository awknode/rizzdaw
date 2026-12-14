"""Build and capture the native Rune views. Run from any working directory."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
OUTPUT = ROOT / 'docs/rune/screenshots'
MANIFEST = HERE.parent / 'Cargo.toml'


def main():
    env = dict(os.environ, RIZZ_AUDIO='0',
               RIZZ_PROJECT=str(ROOT / 'examples/night-market/Night Market.rizz.json'))
    subprocess.run(['cargo', 'build', '--locked', '--bins', '--manifest-path', MANIFEST],
                   cwd=ROOT, env=env, check=True)
    metadata = subprocess.check_output(['cargo', 'metadata', '--format-version', '1',
        '--no-deps', '--locked', '--manifest-path', MANIFEST], cwd=ROOT, env=env)
    binary = Path(json.loads(metadata)['target_directory']) / 'debug'
    (OUTPUT / 'components').mkdir(parents=True, exist_ok=True)
    (OUTPUT / 'sessions').mkdir(exist_ok=True)

    def snap(app, name, size, *args, project=None):
        exe = binary / (app + ('.exe' if os.name == 'nt' else ''))
        subprocess.run([exe, '--snap', OUTPUT / f'{name}.png', '--settle',
                        '--scale', '1', '--size', size, *args], cwd=ROOT,
                       env=dict(env, RIZZ_PROJECT=str(project)) if project else env,
                       check=True, timeout=300)

    with tempfile.TemporaryDirectory() as folder:
        trees = []
        for scene in ['precision', 'instrument', 'minimal']:
            for size in ['1280x720', '1920x1080', '2560x1440']:
                tree = Path(folder) / f'{scene}-{size}.json'
                snap('studio', tree.stem, size, '--scene', scene, '--tree', tree)
                trees.append(tree)
        fixtures = Path(folder) / 'fixtures'
        subprocess.run([sys.executable, HERE / 'stress.py', fixtures], check=True)
        sessions = {
            'afterglow': ROOT / 'examples/afterglow/Afterglow-Mix.rizz.json',
            'gravity': ROOT / 'examples/showcase/gravity/Gravity.rizz.json',
            'neon-cathedral': ROOT / 'examples/showcase/neon-cathedral/Neon Cathedral.rizz.json',
            'paper-lanterns': ROOT / 'examples/showcase/paper-lanterns/Paper Lanterns.rizz.json',
        }
        sessions.update((p.name.removesuffix('.rizz.json'), p) for p in sorted(fixtures.glob('*.rizz.json')))
        for name, path in sessions.items():
            tree = Path(folder) / f'{name}.json'
            snap('studio', f'sessions/{name}', '1280x720', '--tree', tree, project=path)
            trees.append(tree)
        subprocess.run([sys.executable, HERE / 'tree_check.py', *trees], check=True)
    for app in ['gallery', 'mixer', 'device', 'review']:
        snap(app, f'components/{app}', '1440x900')
    subprocess.run([sys.executable, HERE / 'gallery.py', '--components', '--sessions'], check=True)


if __name__ == '__main__':
    main()
