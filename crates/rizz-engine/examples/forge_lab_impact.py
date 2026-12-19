"""Conservative development routing. This never signs off a release or rewrites a cache key."""
import json
import posixpath
import tomllib

from forge_lab_build import git


def packages(rev):
    # Include optional and platform-specific local edges. Dependency versions
    # and changes to the workspace resolver are covered by root inputs below.
    def manifest(folder):
        path = posixpath.join(folder, 'Cargo.toml')
        return tomllib.loads(git('show', rev + ':' + path).decode())
    workspace = manifest('')['workspace']['dependencies']
    found = set()
    pending = ['crates/rizz-engine']
    while pending:
        folder = pending.pop()
        if folder in found:
            continue
        found.add(folder)
        cargo = manifest(folder)
        for scope in [cargo, *cargo.get('target', {}).values()]:
            for kind in ['dependencies', 'build-dependencies', 'dev-dependencies']:
                if kind == 'dev-dependencies' and folder != 'crates/rizz-engine':
                    continue
                for key, spec in scope.get(kind, {}).items():
                    if not isinstance(spec, dict):
                        continue
                    base = folder
                    if spec.get('workspace'):
                        spec, base = workspace[key], ''
                    if isinstance(spec, dict) and 'path' in spec:
                        path = posixpath.normpath(posixpath.join(base, spec['path']))
                        if path.startswith(('/', '../')) or path == '..':
                            raise ValueError('External path; inspect full matrix')
                        pending.append(path)
    return found


def impact(before, after):
    def pin(value):
        return git('rev-parse', '--verify', '--end-of-options', value+'^{commit}').decode().strip()
    a, b = pin(before), pin(after)
    paths = git('diff', '--no-renames', '--name-only', '-z', a, b).decode().split('\0')[:-1]
    deps = sorted(packages(a) | packages(b))
    groups = set()
    reasons = []
    for path in paths:
        if path.startswith(('plugins/forge-vst3/', 'experimental/rune/', 'crates/rizz-ui/', 'crates/rizz-vm/')):
            groups.add('host:portable+adapter')
        elif path.startswith('crates/rizz-engine/examples/forge_lab_listen'):
            groups.add('private-player')
        elif path.startswith('crates/rizz-engine/examples/forge_lab_metrics'):
            groups.add('remeasure')
        elif path.startswith('crates/rizz-dsp/examples/forge_pulse'):
            groups.add('motion')
        elif path.startswith('docs/') and path.endswith('.md'):
            continue
        elif any(path.startswith(pkg + '/') for pkg in deps):
            if path == 'crates/rizz-engine/src/forge_live.rs':
                groups.add('live:pedal+bend+automation+arrangement+portable')
            else:
                groups.add('full:factory+corpus+portable')
                reasons.append(path)
        else:
            groups.add('full:factory+corpus+portable')
            reasons.append(path)
    return dict(before=a, after=b, local_packages=deps, changed=len(paths),
                suggested=sorted(groups), full_reasons=reasons, development_only=True)


def show(before, after):
    print(json.dumps(impact(before, after), indent=2))
