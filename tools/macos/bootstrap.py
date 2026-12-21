#!/usr/bin/env python3
"""Private macOS engineering builds. Never installs tools or publishes anything."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import tomllib

import macho

ROOT = Path(__file__).resolve().parents[2]
PLUGIN = ROOT / 'plugins/forge-vst3'
TRIPLES = {'arm64': 'aarch64-apple-darwin', 'x86_64': 'x86_64-apple-darwin'}


def run(*command, cwd=ROOT, capture=False):
    print('+', *command, flush=True)
    return subprocess.run(command, cwd=cwd, check=True, text=True,
                          stdout=subprocess.PIPE if capture else None).stdout


def notices(root, destination, arches):
    # Both workspaces have independent license policies. In particular the
    # shipped Rune about.toml selects Windows and must NOT be used verbatim.
    for folder, template, name in [(root, 'scripts/notices.hbs', 'THIRD_PARTY_LICENSES.md'),
                                  (root / 'experimental/rune', 'docs/handoff/rune-notices.hbs', 'THIRD_PARTY_LICENSES_RUNE.md')]:
        config = (folder / 'about.toml').read_text(encoding='utf-8')
        targets = [TRIPLES[a] for a in arches]
        key = 'targets = ["x86_64-pc-windows-msvc"]'
        updated = 'targets = ' + json.dumps(targets)
        config = config.replace(key, updated) if key in config else updated + '\n' + config
        if tomllib.loads(config)['targets'] != targets:
            raise ValueError('unexpected cargo-about target list')
        with tempfile.TemporaryDirectory() as temp:
            settings = Path(temp) / 'about.toml'
            settings.write_text(config, encoding='utf-8')
            run('cargo', 'about', 'generate', '--locked', '--fail', '--workspace', '--config', settings,
                '--output-file', destination / name, root / template, cwd=folder)
    text = (destination / 'THIRD_PARTY_LICENSES_RUNE.md').read_text(encoding='utf-8')
    for marker in ['midir 0.11.2', 'coremidi ', 'coreaudio-rs ', 'Anomaly']:
        if marker not in text:
            raise ValueError(f'missing Rune notice: {marker}')


def binary(path, plugin, arch):
    info = macho.inspect(path, plugin=plugin)
    if info['architecture'] != arch:
        raise ValueError(f'wrong architecture in {path}')
    run('xcrun', 'lipo', path, '-verify_arch', arch)
    run('xcrun', 'vtool', '-show-build', path)
    deps = run('xcrun', 'otool', '-L', path, capture=True)
    print(deps)
    for index, line in enumerate(deps.splitlines()[1:]):
        lib = line.strip().split(' (compatibility version')[0]
        # LC_ID_DYLIB is the module itself. Reject local/Homebrew linkage.
        if plugin and info['file_type'] == 'MH_DYLIB' and index == 0 and Path(lib).name == path.name:
            continue
        if not lib.startswith(('/usr/lib/', '/System/Library/')):
            raise ValueError(f'unbundled runtime dependency: {lib}')
    return info


def build(product, studio, arch, target_dir):
    target = TRIPLES[arch]
    release = target_dir / target / 'release'
    flags = ['--locked', '--release', '--target', target, '--target-dir', target_dir]
    if product == 'forge':
        run('cargo', 'build', *flags, '--lib', cwd=PLUGIN)
        files = [release / 'libforge_vst3.dylib']
    else:
        run('cargo', 'build', *flags, '--bin', 'studio', cwd=studio / 'experimental/rune')
        run('cargo', 'build', *flags, '-p', 'rizzdaw-cli', '--bin', 'rizzdaw-cli', cwd=studio)
        files = [release / 'studio', release / 'rizzdaw-cli']
    for file in files:
        binary(file, product == 'forge', arch)
    return files


def stage(product, studio, arches, outputs, out):
    files = outputs[0]
    arch = arches[0]
    if len(arches) == 2:
        arch = 'universal2'
        files = []
        for arm, intel in zip(*outputs, strict=True):
            destination = out / arm.name
            macho.universal(arm, intel, destination, plugin=product == 'forge')
            run('xcrun', 'lipo', destination, '-verify_arch', 'arm64', 'x86_64')
            files.append(destination)
    if product == 'forge':
        run(sys.executable, '-B', PLUGIN / 'package.py', '--macos', files[0], '--macos-arch', arch,
            '--output', out / 'unsigned')
        bundle = out / 'unsigned/staging/Forge.vst3'
    else:
        bundle = out / 'unsigned/RizzDAW Studio.app'
        run(sys.executable, '-B', studio / 'tools/studio_macos.py', '--studio', files[0], '--cli', files[1],
            '--output', bundle, '--minimum', os.environ['MACOSX_DEPLOYMENT_TARGET'], cwd=studio)
        notices(studio, bundle / 'Contents/Resources', arches)
    run('plutil', '-lint', bundle / 'Contents/Info.plist')
    hashes = {p.relative_to(bundle).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in sorted(bundle.rglob('*')) if p.is_file()}
    (out / 'unsigned.json').write_text(json.dumps(hashes, indent=2) + '\n', encoding='utf-8')
    run(sys.executable, '-B', ROOT / 'tools/macos/distribute.py', bundle, '--adhoc', '--output', out / 'local')
    return out / 'local' / bundle.name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['doctor', 'build', 'stage', 'smoke'])
    parser.add_argument('--product', choices=['forge', 'studio'], default='forge')
    parser.add_argument('--studio', type=Path, help='separate Studio checkout')
    parser.add_argument('--arch', choices=['native', 'arm64', 'x86_64', 'universal2'], default='native')
    parser.add_argument('--out', type=Path, default=ROOT / 'target/mac-bootstrap')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        parser.error('native macOS required; use audit.py for Linux analysis')
    if args.product == 'studio' and not args.studio:
        parser.error('--studio PATH required for Studio')
    native = platform.machine()
    arch = native if args.arch == 'native' else args.arch
    arches = list(TRIPLES) if arch == 'universal2' else [arch]
    if args.action == 'smoke' and native not in arches:
        parser.error('use a matching process architecture for execution')
    studio = args.studio.resolve() if args.studio else None
    os.environ.setdefault('MACOSX_DEPLOYMENT_TARGET', '13.0')
    os.environ.setdefault('CARGO_BUILD_JOBS', '2')
    out = args.out.resolve() / args.product
    for cmd in [('sw_vers',), ('uname', '-m'), ('xcode-select', '-p'), ('xcrun', '--sdk', 'macosx', '--show-sdk-version'),
                ('xcrun', 'clang', '--version'), ('rustc', '-vV'), ('cargo', '-V'), ('rustup', 'target', 'list', '--installed')]:
        run(*cmd)
    for path in [ROOT] + ([studio] if studio else []):
        run('git', 'show', '-s', '--format=%H %T', cwd=path)
        run('git', 'status', '--short', cwd=path)
    if args.action == 'doctor':
        return
    if os.getenv('FORGE_DARWIN_RUST_CHECK'):
        parser.error('unset FORGE_DARWIN_RUST_CHECK for native work')
    target_dir = out / 'cargo'
    outputs = [build(args.product, studio, a, target_dir) for a in arches]
    if args.action == 'build':
        return
    # Each staging attempt has independent evidence. Reuse compiled objects.
    attempt = Path(tempfile.mkdtemp(prefix=arch + '-', dir=out))
    print('Evidence:', attempt, flush=True)
    bundle = stage(args.product, studio, arches, outputs, attempt)
    print('Local bundle:', bundle, flush=True)
    if args.action != 'smoke':
        return
    if args.product == 'studio':
        run(bundle / 'Contents/MacOS/studio', '--version', cwd=attempt)
        run(bundle / 'Contents/MacOS/rizzdaw-cli', '--version', cwd=attempt)
        run('open', '-n', bundle)
        print('Manual confirmation required: window, demos, audio and dirty Quit.')
    else:
        helper = attempt / 'host-windows.dylib'
        run('xcrun', 'clang', '-arch', native, '-dynamiclib', '-fobjc-arc', '-framework', 'AppKit',
            '-framework', 'CoreFoundation', PLUGIN / 'examples/host_windows.m', '-o', helper)
        run('cargo', 'run', '--locked', '--release', '--example', 'mac_host', '--target', TRIPLES[native],
            '--target-dir', target_dir, '--', helper, bundle, cwd=PLUGIN)


if __name__ == '__main__':
    main()
