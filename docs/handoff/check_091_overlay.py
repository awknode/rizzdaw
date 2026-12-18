#!/usr/bin/env python3
"""Read-only source witness for the declared 0.9.1 composition. Run from repo root.

Usage: python3 docs/handoff/check_091_overlay.py FULL_COMMIT FULL_TREE
Requires the input objects locally. Any additional edits need explicit review.
This is independent of manifest validation, package receipt and native QA.
"""
import argparse
import itertools
import json
import re
import subprocess
import tempfile
from pathlib import Path

RC3 = 'ade891149c697030cdfde09803f814e01df3aea9'
NOTICES = '5d9d135c8208e25f34d82620c402f4c2a929adff'
R2 = '2b926ee5f8699d7d42e6daf141820161f1634162'
# The reviewed merge introduced welcome-hub instructions, but was based on
# packaging from before the checkout-local branch substitution was removed.
ONBOARDING = '29b921709f8781c780d25878848a27ad6da017f7'
OLD_PACKAGING = '14bd0849e756183c48ee9ff440d6354c15ef4d60'
FEATURES = {
    'usability-r3': '344b566b6339cfd0cbb62a1b6538f52cf0aca3e4',
    'audio-default': '3e601ccdd32655072dbadeec56d13bb061024ccd',
    'template-location': '7fa3a32ea377890267934d8a916f73958790ff7b',
    'ui-zoom': 'cd13478def4e20f13527809556d20b49c7e7984e',
}
R4_INPUTS = {
    'usability-r4': 'f92979da49343cd9c739439d4b2fa7e89d178b4a',
    'audio-default': '443e20fd214403cba4f31fed530755ca6edb4dae',
    'template-location': 'dbef78e2648715077db70e86d5e25525b2e9f67b',
    'ui-zoom': FEATURES['ui-zoom'],
}
REJECTED_LOCATION = 'a7659e787cf706374eff9dcd39f0be0d6216de79'
DEVICE_MEMORY = '8c81d2f61dd578a7e347b38b52664d3bb24aef40'
DEVICE_TREE = '41f681394f801e9611ebe3bd5e0b8f47f876b5d1'
MENU_HINTS = '4c64746d148d4c53938509aa19226f5394ba756c'
MENU_TREE = 'e442fe27362400b12a24d6fe49dea1a48f9453a9'


def git(*args, data=None):
    return subprocess.check_output(['git', '--no-replace-objects', *args], input=data)


def entries(commit):
    result = {}
    for row in git('ls-tree', '-rz', '--full-tree', commit).split(b'\0'):
        if row:
            meta, path = row.split(b'\t', 1)
            result[path.decode('utf8', 'surrogateescape')] = meta
    return result


def differences(left, right):
    return sorted(k for k in left.keys() | right.keys() if left.get(k) != right.get(k))


def merge(current, base, other):
    # No index, checkout, object writes or repository merge drivers.
    with tempfile.TemporaryDirectory() as directory:
        files = [Path(directory) / name for name in ('current', 'base', 'other')]
        for path, data in zip(files, (current, base, other)):
            path.write_bytes(data)
        return git('merge-file', '-p', *files)


def expected(features=FEATURES):
    base = entries(R2)
    result = entries(ONBOARDING)
    readme = 'scripts/package-readme.md'
    producer = 'scripts/package.ps1'
    if differences(base, result) != [readme, producer]:
        raise ValueError('unreviewed onboarding base')
    contributors = {}
    for name, revision in features.items():
        for path in differences(base, entries(revision)):
            contributors.setdefault(path, []).append((name, revision))
    for path, sources in contributors.items():
        if path in (readme, producer):
            raise ValueError('unexpected packaging overlap')
        if len(sources) == 1:
            result[path] = git('ls-tree', '--full-tree', sources[0][1], '--', path).split(b'\t')[0]
            if not result[path]:
                raise ValueError(f'unexpected deletion: {path}')
    contributors[readme] = [('onboarding', ONBOARDING), ('notices', NOTICES)]
    result[producer] = entries(NOTICES)[producer]
    for path, sources in contributors.items():
        if len(sources) < 2:
            continue
        ancestor = OLD_PACKAGING if path == readme else R2
        original = git('show', f'{ancestor}:{path}')
        versions = []
        for _, revision in sources:
            if not git('ls-tree', '--full-tree', revision, '--', path).startswith(b'100644 blob '):
                raise ValueError(f'unsupported mode for overlap: {path}')
            versions.append(git('show', f'{revision}:{path}'))
        outcomes = set()
        for order in itertools.permutations(versions):
            content = original
            for change in order:
                content = merge(content, original, change)
            outcomes.add(content)
        if len(outcomes) != 1:
            raise ValueError(f'order-dependent overlap: {path}')
        content = outcomes.pop()
        result[path] = b'100644 blob ' + git('hash-object', '--stdin', data=content).strip()
    return result, {k: [n for n, _ in v] for k, v in contributors.items()}


def location_inputs(commit, tree):
    """Isolate New-dialog corrections; external review still decides admission."""
    if not all(re.fullmatch('[0-9a-f]{40}', x) for x in (commit, tree)):
        raise ValueError('full location commit and tree required')
    original = R4_INPUTS['template-location']
    if commit == original or git('cat-file', '-t', commit) != b'commit\n':
        raise ValueError('distinct location successor required')
    if git('rev-parse', commit + '^{tree}').decode().strip() != tree:
        raise ValueError('location successor tree mismatch')
    if git('merge-base', original, commit).decode().strip() != original:
        raise ValueError('location successor must include dbef78e2')
    if git('merge-base', REJECTED_LOCATION, commit).decode().strip() != REJECTED_LOCATION:
        raise ValueError('afternoon successor must descend from the Windows location implementation')
    # Retain the reviewed direct directories dependency, lock entry and
    # delegated session behavior byte-for-byte. Verify both failed surfaces
    # changed; actual Linux compilation and native layout proof remain external.
    prefix = 'experimental/rune/'
    required = {prefix + p for p in ('src/bin/studio.rs', 'src/studio/welcome.rs')}
    prior, tip = entries(REJECTED_LOCATION), entries(commit)
    if set(differences(prior, tip)) != required:
        raise ValueError('expected only the portable entrypoint and Welcome notice fixes')
    for path in required:
        if not tip.get(path, b'').startswith(b'100644 blob ') or tip[path] == entries(original).get(path):
            raise ValueError(f'missing or reverted location effect: {path}')
    return {**R4_INPUTS, 'template-location': commit}


def with_device_memory(features, commit, tree):
    if (commit, tree) != (DEVICE_MEMORY, DEVICE_TREE) or git('rev-parse', commit + '^{tree}').decode().strip() != tree:
        raise ValueError('unreviewed audio memory identity')
    base = R4_INPUTS['audio-default']
    if git('merge-base', base, commit).decode().strip() != base:
        raise ValueError('device memory must retain audio default')
    return {**features, 'audio-default': commit}


def with_menu_hints(features, commit, tree):
    if (commit, tree) != (MENU_HINTS, MENU_TREE):
        raise ValueError('unreviewed menu alignment identity')
    if git('show', '-s', '--format=%T %P', commit).decode().split() != [tree, R4_INPUTS['ui-zoom']]:
        raise ValueError('menu alignment must retain zoom as its sole parent')
    return {**features, 'ui-zoom': commit}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('commit')
    parser.add_argument('tree')
    parser.add_argument('--r4-inputs', action='store_true',
                        help='compare against corrected R4 input set (source witness only)')
    parser.add_argument('--location-successor', nargs=2, metavar=('PIN', 'TREE'),
                        help='compare a separately reviewed New-dialog successor over dbef78e2')
    parser.add_argument('--device-memory', nargs=2, metavar=('PIN', 'TREE'),
                        help='historical comparison only; rejected device pin always fails admission')
    parser.add_argument('--menu-hints', nargs=2, metavar=('PIN', 'TREE'),
                        help='explicit source comparison of 4c64746d over zoom')
    args = parser.parse_args()
    if not all(re.fullmatch('[0-9a-f]{40}', x) for x in (args.commit, args.tree)):
        parser.error('full lowercase object IDs required')
    if (git('cat-file', '-t', args.commit) != b'commit\n' or
            git('rev-parse', args.commit + '^{tree}').decode().strip() != args.tree):
        parser.error('commit/tree mismatch')
    features = R4_INPUTS if args.r4_inputs else FEATURES
    if args.device_memory and not args.location_successor:
        parser.error('--device-memory requires --location-successor')
    if args.menu_hints and not args.location_successor:
        parser.error('--menu-hints requires --location-successor')
    if args.location_successor:
        if not args.r4_inputs:
            parser.error('--location-successor requires --r4-inputs')
        try:
            features = location_inputs(*args.location_successor)
            if args.device_memory:
                features = with_device_memory(features, *args.device_memory)
            if args.menu_hints:
                features = with_menu_hints(features, *args.menu_hints)
        except ValueError as error:
            parser.error(str(error))
    inputs = {'rc3': RC3, 'notices': NOTICES, **features}
    ancestry = {}
    for name, pin in inputs.items():
        ancestry[name] = git('merge-base', pin, args.commit).decode().strip() == pin
    reference, contributors = expected(features)
    delta = differences(reference, entries(args.commit))
    rejected = [pin for pin in (REJECTED_LOCATION, DEVICE_MEMORY) if pin in features.values()]
    ok = all(ancestry.values()) and not delta and not rejected
    print(json.dumps(dict(commit=args.commit, tree=args.tree, ancestors=ancestry, inputs=inputs,
                          scope='source-only', reference_entries=len(reference),
                          location_successor=args.location_successor,
                          device_memory=args.device_memory,
                          menu_hints=args.menu_hints, rejected_inputs=rejected,
                          overlap_blobs={k: reference[k].decode() for k, v in contributors.items() if len(v) > 1},
                          contributors=contributors, mismatches=delta, passed=ok), indent=2))
    return 0 if ok else 1


if __name__ == '__main__':
    raise SystemExit(main())
