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
    (OUTPUT / 'studio').mkdir(exist_ok=True)

    def snap(app, name, size, *args, project=None):
        exe = binary / (app + ('.exe' if os.name == 'nt' else ''))
        subprocess.run([exe, '--snap', OUTPUT / f'{name}.png', '--settle',
                        '--scale', '1', '--size', size, *args], cwd=ROOT,
                       env=dict(env, RIZZ_PROJECT=str(project)) if project else env,
                       check=True, timeout=300)

    with tempfile.TemporaryDirectory() as folder:
        # Captures must be deterministic across repeated runs: the app persists
        # layout state (dock open/closed, panel heights, window placement) under
        # the user profile, and toggle-driven scenes otherwise depend on
        # whatever a previous run or the user last left behind. A scratch
        # profile makes every capture start from the same defaults.
        profile = Path(folder) / 'profile'
        profile.mkdir()
        env['LOCALAPPDATA'] = str(profile)
        env['XDG_DATA_HOME'] = str(profile)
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
        panels = {'edit': 'edit-dock', 'mixer': 'mix-strip-master', 'devices': 'fx-add-filter',
                  'notes': 'notes-new', 'drums': 'drum-step-0-0', 'browser': 'browser-search',
                  'forge-browser': 'browser-apply-preset',
                  'routing': 'add-Group', 'sampler': 'sampler-print-bar', 'export': 'render',
                  'automation': 'automation-panel', 'bounce': 'bounce', 'stretch': 'stretch-editor',
                  'comp': 'comp-panel', 'relink': 'relink', 'record': 'record-panel',
                  'plugins': 'plugin-library', 'tracks': 'tracks-rename', 'settings': 'studio-settings',
                  'ideas': 'ideas-panel', 'link': 'agent-link', 'dock': 'bottom-slot',
                  'help': 'dock-dialog', 'styles': 'dock-dialog', 'diagnostics': 'dock-dialog',
                  'commands': 'command-search', 'welcome': 'welcome-enter', 'welcome-fresh': 'welcome-enter',
                  'tour': 'tour-next', 'unsaved-close': 'unsaved'}
        for scene, control in panels.items():
            tree = Path(folder) / f'{scene}.json'
            snap('studio', f'studio/{scene}', '1440x900', '--scene', scene, '--tree', tree)
            model = json.loads(tree.read_text(encoding='utf-8'))
            warnings = model['warnings']
            if warnings:
                raise RuntimeError(f'{scene}: {warnings}')
            if not any(node.get('key') == control for node in model['elements']):
                raise RuntimeError(f'{scene}: missing {control}')
    for app in ['gallery', 'mixer', 'device', 'review']:
        snap(app, f'components/{app}', '1440x900')
    subprocess.run([sys.executable, HERE / 'gallery.py', '--components', '--sessions', '--studio'], check=True)


if __name__ == '__main__':
    main()
