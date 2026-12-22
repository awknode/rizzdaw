"""G7: cross-run two prebuilt scratch examples against each other's generated sessions."""

import argparse
from dataclasses import replace
from pathlib import Path
import subprocess

from device_layout import present
from device_reopen import LocalReview, encode, inspect, parse, require, sha

PIN = '306875991be96255cd02378c7827227794b719aa'
SOURCE = '720222eedae02fad9d693580671eeb28c8d71f999abb2d8bab77e868681862aa'
VM = 'psychoscript@0.9.0#a0390eaad789d26a173d9673157970daf350fd1145d3ab36ac06ed1b86d6d2a9'
FEATURES = ('all_packs,default,scripting', 'scripting')
BUILD_FIELDS = ('build', 'version', 'revision', 'features', 'source', 'vm', 'rustc', 'profile', 'target')


def check_panel(catalog):
    doc = parse(catalog)
    require(type(doc['schemaVersion']) is int and doc['schemaVersion'] == 1, 'catalog version')
    nodes = doc['nodes']
    by_type = {node['typeId']: node for node in nodes}
    require(len(by_type) == len(nodes) and 'modulated-gain' in by_type, 'missing or ambiguous catalog entry')
    node = by_type['modulated-gain']
    rows = [dict(key=key, widget='knob') for key in ('param_1', 'param_0')]
    layout = dict(pages=[dict(label='Main', sections=[dict(label='Level', rows=rows)])])
    for fallback, data in [(False, layout), (True, layout | {'script': 'ignored'})]:
        panel = present(node, data)
        require(
            panel['fallback'] is fallback
            and [c['id'] for c in panel['controls']] == ([0, 1] if fallback else [1, 0]),
            'layout binding or fallback',
        )
        for control in panel['controls']:
            require(
                control['readOnly'] and control['automatable'] is None and control['unit'] is None,
                'unsupported metadata inference',
            )
    return node['typeId']


def exercise(wire, catalog, build):
    """Exercise the approval boundary on native-emitted data using test-only policy facts."""
    package_id = sha(wire)
    facts = LocalReview(build, sha(catalog))
    ref = dict(
        schema='rizz-device-inspection/v1',
        instance='114d153f-396f-4f86-9027-2a16382fe296',
        publisher='lab',
        packageId='lab.synthetic',
        version='1.0',
        engine=facts.engine,
        catalog=facts.catalog,
        package_sha256=package_id,
        storage='referenced',
        capabilities=['event', 'parameter'],
        dependencies=[],
        approved=True,
    )
    packages = {package_id: wire}
    statuses = {}

    def check(name, expected, local, available=packages, **edits):
        raw = encode(ref | edits) + b'\n'
        result = inspect(raw, available, local)
        require(result.status == expected and result.save_copy() == raw, f'failed {name}: {result.status}')
        statuses[name] = result.status
        return result.review_key

    key = check('first-open', 'review-required', facts)
    reviewed = replace(facts, approved=frozenset([key]))
    check('reopen', 'review-matched', reviewed)
    check('embedded', 'review-matched', reviewed, {}, storage='embedded', embedded=wire.decode())
    check('missing', 'missing-package', reviewed, {})
    check('dependency', 'missing-dependency', reviewed, dependencies=['f' * 64])
    check('expanded', 'review-required', reviewed, capabilities=ref['capabilities'] + ['route'])
    check('revoked', 'revoked', replace(reviewed, revoked=frozenset([package_id])))
    check('changed', 'content-changed', reviewed, {package_id: wire + b' '})
    return statuses


def invoke(binary, mode, folder):
    result = subprocess.run(
        [binary, mode, folder], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, check=True, timeout=60
    )
    return parse(result.stdout)


def run(a, b, out):
    paths = [p.resolve(strict=True) for p in (a, b)]
    hashes = [sha(p.read_bytes()) for p in paths]
    require(hashes[0] != hashes[1], 'need distinct binaries')
    out.mkdir(mode=0o700)
    folders = [out / 'default', out / 'scripting']
    rows = []
    for index, (binary, folder) in enumerate(zip(paths, folders)):
        row = invoke(binary, 'write', folder)
        require(
            row['mode'] == 'write' and row['revision'] == 'git:' + PIN and row['source'] == SOURCE,
            'unverified build revision',
        )
        require(
            row['vm'] == VM and row['profile'] == 'release' and row['rustc'].startswith('rustc 1.99.1 '),
            'unverified runtime',
        )
        require(row['features'] == FEATURES[index], 'wrong feature selection')
        require(
            len(row['build']) == 32 and all(type(i) is int and 0 <= i < 256 for i in row['build']), 'build'
        )
        saved = (folder / 'session.bin').read_bytes()
        require(
            saved[:8] == b'MFJSSES2'
            and len(saved) > 72
            and saved[40:72] == bytes(row['build'])
            and sha(saved) == row['session_sha256'],
            'session evidence',
        )
        wire = (folder / 'package.json').read_bytes()
        require(saved[8:40].hex() == parse(wire)['control']['sha256'], 'wrong saved bundle')
        catalog = (folder / 'catalog.json').read_bytes()
        row['layout_checked'] = check_panel(catalog)
        row['binary_sha256'] = hashes[index]
        row['package_sha256'] = sha(wire)
        row['catalog_sha256'] = sha(catalog)
        row['inspections'] = exercise(wire, catalog, bytes(row['build']).hex())
        rows.append(row)
    require(
        all(rows[0][k] == rows[1][k] for k in ('version', 'rustc', 'target', 'catalog_sha256'))
        and rows[0]['build'] != rows[1]['build'],
        'build pair',
    )
    require(rows[0]['package_sha256'] == rows[1]['package_sha256'], 'different project fixtures')
    checks = []
    for reader, source in [(0, 0), (1, 1), (1, 0), (0, 1)]:
        mode = 'resume' if reader == source else 'refuse'
        row = invoke(paths[reader], mode, folders[source])
        require(
            row['mode'] == mode
            and all(row[k] == rows[reader][k] for k in BUILD_FIELDS)
            and row['session_sha256'] == rows[source]['session_sha256'],
            'wrong build or session',
        )
        checks.append(dict(reader=reader, source=source, result=mode))
    for binary, folder, row in zip(paths, folders, rows):
        for name, file in [
            ('binary', binary),
            ('session', folder / 'session.bin'),
            ('catalog', folder / 'catalog.json'),
            ('package', folder / 'package.json'),
        ]:
            require(sha(file.read_bytes()) == row[name + '_sha256'], 'changed evidence')
    report = dict(schema='g7-session-exchange/v1', upstream=PIN, producers=rows, checks=checks)
    (out / 'report.json').write_bytes(encode(report))
    return report


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('default', type=Path)
    cli.add_argument('scripting', type=Path)
    cli.add_argument('out', type=Path)
    args = cli.parse_args()
    print(run(args.default, args.scripting, args.out)['checks'])
