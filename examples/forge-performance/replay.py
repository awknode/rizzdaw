"""Replay the signed-off Forge recipe inputs, preserving each editable generation."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
SONGS = ROOT / 'song-sketch'


def require(value, message):
    if not value:
        raise ValueError(message)


def verify_inputs():
    checked = set()
    for packet in ('265-276', '277-288', '289-300'):
        evidence = json.loads((SONGS / f'fw{packet}-evidence.json').read_bytes())
        for name, digest in evidence['fileSha256'].items():
            path = ((ROOT if '/' in name else SONGS) / name).resolve()
            require(path.is_relative_to(ROOT), name)
            require(hashlib.sha256(path.read_bytes()).hexdigest() == digest, name)
            checked.add(path)
    require(len(checked) == 56, 'incomplete contributor evidence')
    index = json.loads((SONGS / 'fw289-300-companion-index.json').read_bytes())
    require(len(index['pairs']) == 6, 'missing companion pair')
    return index


def replay(cli, out):
    index = verify_inputs()
    out.mkdir(mode=0o700, exist_ok=False)

    def call(*args):
        return subprocess.run([cli, *args], check=True, stdout=subprocess.PIPE).stdout

    def blank(name):
        path = out / (name + '-0.rizz')
        call('blank', path)
        return path

    def apply(source, name):
        recipe = SONGS / name
        target = out / (recipe.stem.removesuffix('-recipe') + '.rizz')
        result = json.loads(call('apply', source, recipe, target))
        saved = json.loads(call('inspect', target))
        require(not saved['read_only'] and not saved['warnings'], name)
        require(saved['revision'] == result['revision'] and result['changed'], name)
        for key in ('tracks', 'media', 'master', 'tempo_bpm'):
            require(saved[key] == result['state'][key], f'{name}: {key} changed on reopen')
        call('validate', target)
        return target, saved

    bank = blank('bank')
    for i in range(1, 7):
        bank, _ = apply(bank, f'fw265-foundation-soundbank-{i}-recipe.json')
    demos, saved = apply(bank, 'fw265-276-playable-demos-recipe.json')
    require(saved['overview']['note_count'] == 86, 'incomplete bank demo')
    for variation in ('276-identity-variations', 'chord-inversion-feature', 'swung-grid-feature'):
        apply(demos, f'fw265-{variation}-recipe.json')

    project = blank('arrangement')
    # Return targets must exist before the sends can refer to them.
    for step in ('277-foundation-cell-1', '277-foundation-cell-2', '277-foundation-cell-3',
                 '278-reusable-harmonic-cell', '279-rhythm-cell', '277-editable-duplicate',
                 '280-pattern-variation', '281-point-automation', '282-matrix-modulation',
                 '284-returns', '283-sends', '285-gain-staging'):
        project, _ = apply(project, f'fw{step}-recipe.json')
    apply(project, 'fw286-alternate-arrangement-recipe.json')
    for case in ('incomplete-chord', 'overlap-duplicate', 'unknown-key'):
        target = out / f'rejected-{case}.rizz'
        recipe = SONGS / f'fw287-blocker-{case}-recipe.json'
        result = subprocess.run([cli, 'apply', project, recipe, target], capture_output=True)
        require(result.returncode == 64 and not target.exists(), case)
        require(json.loads(result.stderr)['error']['code'] == 'invalid_action', case)

    pairs = {}
    for row in index['pairs']:
        name = row['id']
        foundation, duet = row['recipes']
        base, _ = apply(blank(name), foundation)
        pairs[name], saved = apply(base, duet)
        require(saved['tempo_bpm'] == 108 and saved['ppq'] == 960, name)
        require(saved['overview']['note_count'] == sum(row['noteCounts'].values()), name)
    for pair, variant in [('pad-keys', 'single-hand-voicing'), ('low-end', 'sparse-accompaniment'),
                          ('leads', 'softer-register'), ('gate-transition', 'simplified-gate')]:
        apply(pairs[pair], f'fw289-{variant}-fallback-recipe.json')
    print('39 editable generations reopened and validated; 3 invalid actions rejected')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('output', type=Path, help='New private directory; must not exist')
    args = parser.parse_args()
    replay(args.cli.resolve(strict=True), args.output.resolve())
