#!/usr/bin/env python3
"""Read-only source witness for the declared 0.9.1 composition. Run from repo root.

See 091-convergence.md. Requires the input objects locally and a separately
reviewed Welcome successor commit, tree and blob. Never infer them from HEAD.
The recovery-only Space capture exception is pinned here independently.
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
LOCATION = '8cd1af7040e671a802582be50a733aaf2be85d4e'
LOCATION_TREE = '8cd9f861c55ae9e2667fac20f4e3eba49dfaa607'
DEVICE_MEMORY = '36107ba33b7e951001ed7ed9beaadc98f4b5d6d3'
DEVICE_TREE = 'b2fc5196e8254eb93bf22278658a84febe1ee598'
MENU_HINTS = '4c64746d148d4c53938509aa19226f5394ba756c'
MENU_TREE = 'e442fe27362400b12a24d6fe49dea1a48f9453a9'
UNION = '25c230bdce77abcbd24075c0dbd7a4d0121b1986'
REJECTED = ('7d8cb2f991aa178436334d2e64a0b902f4e5b7e7',
            '0419f27bed343144aa083aaf69d6e5cfc160cbae',
            '0b602facfc7cc86e0bc7fb0724dc89d666761d3b')
STUDIO = 'experimental/rune/src/studio/'
WELCOME = STUDIO + 'welcome.rs'
CAPTURE = 'experimental/rune/src/bin/studio.rs'
KEYBOARD_PARENT = 'd016680dbc27507b2fc535183ab2cf9ff8db0713'
KEYBOARD_WELCOME = 'a0ab6b3b1ecb77cdc818f4c6d2e0a299f0ef58ef'
CAPTURE_BASE = '6be89bb23f6ffe66b69d5728f6874e2ec80bf61f'
CAPTURE_BLOB = 'cea568419f8a4470cc833ae913b558ad2909cefb'
# Independently reviewed conflict unions at 25c230bd. The first two retain
# both test suites; Welcome is a starting point only, never an admissible tip.
MANUAL = {STUDIO + 'session.rs': '33135c51fe44d3428e5e1342a29f9624640d07b6',
          STUDIO + 'settings.rs': '2e24304409997178966ca64508143e97de52c83f',
          WELCOME: 'd918f64cd31cd44cf4359a2b6672e642506cf0a2'}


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


def expected(features=FEATURES, manual=None):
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
    # 29b92170 was a probe, not an approved README source. The real combined
    # merge retains the exact 5d9d135c template AND producer; verify both.
    if manual:
        contributors[readme] = [('notices', NOTICES)]
        result[readme] = entries(NOTICES)[readme]
    else:
        contributors[readme] = [('onboarding', ONBOARDING), ('notices', NOTICES)]
    result[producer] = entries(NOTICES)[producer]
    for path, sources in contributors.items():
        if len(sources) < 2:
            continue
        if manual and path in manual:
            result[path] = b'100644 blob ' + manual[path].encode()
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
    if (commit, tree) != (LOCATION, LOCATION_TREE):
        raise ValueError('unreviewed location identity')
    required = {WELCOME, STUDIO + 'art.rs', STUDIO + 'session.rs', 'experimental/rune/src/bin/studio.rs'}
    prior, tip = entries(REJECTED_LOCATION), entries(commit)
    if set(differences(prior, tip)) != required:
        raise ValueError('unexpected location footprint')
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


def reviewed_union(features):
    reference, contributors = expected(features, MANUAL)
    unexpected = differences(reference, entries(UNION))
    if unexpected:
        raise ValueError(f'combined input union mismatch: {unexpected}')
    return reference, contributors


def reviewed_welcome(commit, tree, blob):
    if not all(re.fullmatch('[0-9a-f]{40}', s) for s in (commit, tree, blob)):
        raise ValueError('full reviewed Welcome commit, tree and blob required')
    if commit in REJECTED or git('cat-file', '-t', commit) != b'commit\n':
        raise ValueError('rejected or invalid Welcome revision')
    if git('rev-parse', commit + '^{tree}').decode().strip() != tree:
        raise ValueError('Welcome tree mismatch')
    last = REJECTED[-1]
    if git('merge-base', last, commit).decode().strip() != last:
        raise ValueError('Welcome successor must retain the reviewed chain')
    if git('merge-base', KEYBOARD_PARENT, commit).decode().strip() != KEYBOARD_PARENT:
        raise ValueError('missing reviewed keyboard activation parent')
    base, parent, tip = entries(last), entries(KEYBOARD_PARENT), entries(commit)
    if differences(base, parent) != [WELCOME] or differences(parent, tip) != [CAPTURE]:
        raise ValueError('expected only Welcome then the reviewed Space capture exception')
    if blob != KEYBOARD_WELCOME or tip.get(WELCOME) != b'100644 blob ' + blob.encode():
        raise ValueError('unexpected Welcome blob or mode')
    if (parent.get(CAPTURE) != b'100644 blob ' + CAPTURE_BASE.encode() or
            tip.get(CAPTURE) != b'100644 blob ' + CAPTURE_BLOB.encode()):
        raise ValueError('unexpected Space capture blob or mode')
    def product(pin):
        return git('show', f'{pin}:{WELCOME}').partition(b'#[cfg(test)]')[0].strip()
    if product(commit) in {product(pin) for pin in (UNION, *REJECTED)}:
        raise ValueError('rejected layout or test-only change')
    return tip[WELCOME]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('commit')
    parser.add_argument('tree')
    parser.add_argument('--r4-inputs', action='store_true', required=True,
                        help='compare against corrected R4 input set (source witness only)')
    parser.add_argument('--location-successor', required=True, nargs=2, metavar=('PIN', 'TREE'),
                        help='compare a separately reviewed New-dialog successor over dbef78e2')
    parser.add_argument('--device-memory', required=True, nargs=2, metavar=('PIN', 'TREE'),
                        help='accepted remembered output successor over audio-default')
    parser.add_argument('--menu-hints', required=True, nargs=2, metavar=('PIN', 'TREE'),
                        help='explicit source comparison of 4c64746d over zoom')
    parser.add_argument('--welcome-successor', required=True, nargs=3, metavar=('PIN','TREE','BLOB'),
                        help='independent Linux review pins, never auto-fill from candidate')
    args = parser.parse_args()
    if not all(re.fullmatch('[0-9a-f]{40}', x) for x in (args.commit, args.tree)):
        parser.error('full lowercase object IDs required')
    if (git('cat-file', '-t', args.commit) != b'commit\n' or
            git('rev-parse', args.commit + '^{tree}').decode().strip() != args.tree):
        parser.error('commit/tree mismatch')
    try:
        features = location_inputs(*args.location_successor)
        features = with_device_memory(features, *args.device_memory)
        features = with_menu_hints(features, *args.menu_hints)
        welcome = reviewed_welcome(*args.welcome_successor)
        reference, contributors = reviewed_union(features)
        if reference.get(CAPTURE) != b'100644 blob ' + CAPTURE_BASE.encode():
            raise ValueError('unreviewed pre-guard Studio union')
    except (ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
    inputs = {'rc3': RC3, 'notices': NOTICES, **R4_INPUTS, 'location-successor': LOCATION,
              'device-memory': DEVICE_MEMORY, 'menu-hints': MENU_HINTS,
              'welcome-successor': args.welcome_successor[0]}
    ancestry = {}
    for name, pin in inputs.items():
        ancestry[name] = git('merge-base', pin, args.commit).decode().strip() == pin
    reference[WELCOME] = welcome
    contributors[WELCOME].append('welcome-successor')
    reference[CAPTURE] = b'100644 blob ' + CAPTURE_BLOB.encode()
    contributors[CAPTURE].append('welcome-successor')
    delta = differences(reference, entries(args.commit))
    rejected = [args.commit] if args.commit in REJECTED else []
    ok = all(ancestry.values()) and not delta and not rejected
    print(json.dumps(dict(commit=args.commit, tree=args.tree, ancestors=ancestry, inputs=inputs,
                          scope='source-only', reference_entries=len(reference),
                          location_successor=args.location_successor,
                          welcome_successor=args.welcome_successor, manual_union=MANUAL,
                          recovery_capture=dict(path=CAPTURE, parent=KEYBOARD_PARENT,
                                                before=CAPTURE_BASE, after=CAPTURE_BLOB),
                          device_memory=args.device_memory,
                          menu_hints=args.menu_hints, rejected_inputs=rejected,
                          overlap_blobs={k: reference[k].decode() for k, v in contributors.items() if len(v) > 1},
                          contributors=contributors, mismatches=delta, passed=ok), indent=2))
    return 0 if ok else 1


if __name__ == '__main__':
    raise SystemExit(main())
