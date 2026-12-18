"""Read-only Linux source preflight. Does not admit or assemble a candidate."""
import argparse
import json

from check_091_overlay import differences, entries, git, merge


BASE = 'c25af0a077c43aa63b4f1d87abb117c097a25ade'
PHASE = 'd8b9bcc2d6d29da8e794302097261e20929245c0'
SEQUENCER = '24733a96cb80b598ce30584dc07f8d8184f47a34'
PINS = {
    'T5': '5a7d55678d90ad37c88f8db819c4c38ff8fcd05e',
    'K4': '10b4ccf07f4a9dc520a2130b00d82976dec64b80',
    'K5': '314efdd534da37bb92917341c0c29fc3e0572bc3',
    'X10': '5021ff4eff0ad85e389ac3624e8d7abbc983e0ab',
    'A8': '95f6477afe7358d2a62b54913bd164331e031259',
}
EFFECTS = {
    'freq_shift': ('FreqShift', '93f9dd74745b754d8adecf116dc210062bf4ebed'),
    'transient': ('Transient', 'f228bc46e3d5a3a316fd0040053a9a8c071ec2c7'),
    'formant': ('Formant', '17c62211deef7c95928c93ea77149198c9abdaa2'),
}


def blob(pin, path):
    return git('show', pin + ':' + path)


def review():
    base = entries(BASE)
    claims = {}
    findings = {}
    for name, pin in PINS.items():
        ancestor = git('merge-base', BASE, pin).decode().strip()
        start, tip = entries(ancestor), entries(pin)
        overlap = {}
        changed = differences(start, tip)
        for path in changed:
            if path in claims:
                raise ValueError(f'joint review required: {claims[path]} and {name}: {path}')
            claims[path] = name
            if base.get(path) == start.get(path):
                continue
            if not all(tree.get(path, b'').startswith(b'100644 blob ') for tree in (start, base, tip)):
                raise ValueError(f'mode, deletion or add/add overlap: {path}')
            ours, original, theirs = (blob(r, path) for r in (BASE, ancestor, pin))
            result = merge(ours, original, theirs)
            if result != merge(theirs, original, ours):
                raise ValueError(f'order-dependent result: {path}')
            if name == 'T5' and path.endswith('/controller.rs'):
                if result.count(b'pub fn commit_timeline(') != 1:
                    raise ValueError('missing or duplicate timeline commit method')
            overlap[path] = git('hash-object', '--stdin', data=result).decode().strip()
        findings[name] = dict(commit=pin, common_base=ancestor, changed=len(changed), overlaps=overlap,
                              serialized=[p for p in changed if p.endswith(('/plan.rs', '/render.rs'))])
    effects = {}
    registry = blob(BASE, 'crates/rizz-dsp/src/lib.rs').decode().splitlines()
    for module, (kind, pin) in EFFECTS.items():
        path = f'crates/rizz-dsp/src/{module}.rs'
        if base[path] != entries(pin)[path]:
            raise ValueError(f'{module} implementation differs')
        for function in ('params', 'create'):
            arm = f'BuiltinKind::{kind} => {module}::{function}(),'
            matches = [i for i, line in enumerate(registry) if line.strip() == arm]
            if len(matches) != 1 or registry[matches[0]-1].strip() != '#[cfg(feature = "nl2-effects")]':
                raise ValueError(f'changed feature boundary for {kind} {function}')
        effects[module] = dict(source=pin, blob=base[path].decode(), feature='nl2-effects')
    return dict(scope='source-only', base=BASE, deltas=findings, guarded_effects=effects)


def verify_sequencer(commit, tree, *, intents=False):
    """Check all blobs and modes, including unchanged paths, without writing an index."""
    if any(len(pin) != 40 or any(c not in '0123456789abcdef' for c in pin) for pin in (commit, tree)):
        raise ValueError('full lowercase commit and tree IDs required')
    parent = SEQUENCER if intents else PHASE
    if git('show', '-s', '--format=%H %T %P', commit).decode().split() != [commit, tree, parent]:
        raise ValueError('wrong revision, tree or parent')
    expected = entries(PHASE)
    if differences(entries(BASE), expected) != ['crates/rizz-engine/tests/modulation_inserts.rs']:
        raise ValueError('unexpected phase delta')
    findings = review()['deltas']
    keys = ['T5', 'K4', 'K5']
    if intents:
        keys.append('A8')
    selected = {k: findings[k] for k in keys}
    for key, row in selected.items():
        if key == 'A8' and expected != entries(SEQUENCER):
            raise ValueError('unexpected sequencer parent contents')
        source = entries(row['commit'])
        for path in differences(entries(row['common_base']), source):
            if key == 'A8' and not (path.startswith('apps/rizzdaw-cli/') and path.endswith('.rs')):
                raise ValueError(f'unexpected intent scope: {path}')
            if path in row['overlaps']:
                expected[path] = b'100644 blob ' + row['overlaps'][path].encode()
            elif path in source:
                expected[path] = source[path]
            else:
                expected.pop(path)
    changed = differences(expected, entries(commit))
    if changed:
        raise ValueError(f'unexpected sequencer delta: {changed}')
    scope = 'sequencer-intents-source-only' if intents else 'sequencer-source-only'
    return dict(scope=scope, commit=commit, tree=tree, parent=parent,
                entries=len(expected), deltas=selected)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--sequencer', nargs=2, metavar=('COMMIT', 'TREE'))
    mode.add_argument('--intents', nargs=2, metavar=('COMMIT', 'TREE'))
    args = parser.parse_args()
    pins = args.intents or args.sequencer
    print(json.dumps(verify_sequencer(*pins, intents=bool(args.intents)) if pins else review(), indent=2))
