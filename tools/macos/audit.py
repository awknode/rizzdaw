"""Locked target closure audit. Run in the Forge checkout with --studio PATH."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
TARGETS = ('aarch64-apple-darwin', 'x86_64-apple-darwin', 'x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu')


def closure(manifest, package, target, offline):
    cmd = ['cargo', 'metadata', '--locked', '--format-version=1', '--filter-platform', target,
           '--manifest-path', manifest]
    if offline:
        cmd.append('--offline')
    m = json.loads(subprocess.check_output(cmd, cwd=manifest.parent))
    packages = {p['id']: p for p in m['packages']}
    nodes = {p['id']: p for p in m['resolve']['nodes']}
    start, = [i for i in m['workspace_members'] if packages[i]['name'] == package]

    def label(i):
        p = packages[i]
        return p['name'] + '@' + p['version'] + ('#' + p['source'].split('#')[-1] if (p['source'] or '').startswith('git+') else '')

    graph, names, pending = {}, set(), [start]
    while pending:
        i = pending.pop()
        if label(i) in graph:
            continue
        names.add(packages[i]['name'])
        deps = {d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] != 'dev' for k in d['dep_kinds'])}
        graph[label(i)] = {'dependencies': sorted(map(label, deps)), 'features': sorted(nodes[i]['features']),
                           'license': packages[i]['license'], 'links': packages[i]['links']}
        pending.extend(deps)
    if target.endswith('darwin'):
        prohibited = {'alsa', 'alsa-sys', 'x11-dl', 'x11rb', 'wayland-client', 'windows-sys'} & names
        if prohibited:
            raise ValueError(f'{package}: unexpected Darwin edges: {prohibited}')
        required = {'rizz-core', 'rizz-dsp', 'rizz-engine'}
        if package != 'rizzdaw-cli':
            required.add('rizz-vm')
        if package == 'rizzdaw-rune':
            required.update(('wgpu', 'objc2-metal', 'coreaudio-rs', 'coremidi', 'midir', 'rfd', 'winit'))
        if required - names:
            raise ValueError(f'{package}: missing {required - names}')
    return graph


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--studio', type=Path, required=True)
    parser.add_argument('--offline', action='store_true')
    parser.add_argument('--graphs', type=Path, help='write path-free JSON dependency edges, features and licenses')
    args = parser.parse_args()
    studio = args.studio.resolve()
    if args.graphs:
        args.graphs.mkdir(exist_ok=True, parents=True)
    summary = {}
    for name, manifest in [('forge-vst3', ROOT / 'plugins/forge-vst3/Cargo.toml'),
                           ('rizzdaw-rune', studio / 'experimental/rune/Cargo.toml'),
                           ('rizzdaw-cli', studio / 'Cargo.toml')]:
        summary[name] = {}
        for target in TARGETS:
            graph = closure(manifest, name, target, args.offline)
            raw = (json.dumps(graph, sort_keys=True, indent=2) + '\n').encode()
            summary[name][target] = {'packages': len(graph), 'sha256': hashlib.sha256(raw).hexdigest()}
            if args.graphs:
                (args.graphs / f'{name}-{target}.json').write_bytes(raw)
    print(json.dumps(summary, indent=2))


if __name__ == '__main__':
    main()
