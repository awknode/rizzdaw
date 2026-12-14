"""Build and capture the native Rune views. Run from any working directory."""
import json
import os
from pathlib import Path
import subprocess
import sys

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

    def snap(app, name, size, *args):
        exe = binary / (app + ('.exe' if os.name == 'nt' else ''))
        subprocess.run([exe, '--snap', OUTPUT / f'{name}.png', '--settle',
                        '--scale', '1', '--size', size, *args], cwd=ROOT,
                       env=env, check=True, timeout=120)

    for scene in ['precision', 'instrument', 'minimal']:
        for size in ['1280x720', '1920x1080', '2560x1440']:
            snap('studio', f'{scene}-{size}', size, '--scene', scene)
    for app in ['gallery', 'mixer', 'device', 'review']:
        snap(app, f'components/{app}', '1440x900')
    subprocess.run([sys.executable, HERE / 'gallery.py', '--components'], check=True)


if __name__ == '__main__':
    main()
