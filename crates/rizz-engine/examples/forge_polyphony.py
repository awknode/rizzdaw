"""Run in build_slot.py --quick: forge_polyphony.py OUTPUT_DIR [plugin|studio ...].

Each consumer is compared to its own baseline in both execution orders.
"""
import csv
import hashlib
import io
import itertools
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

TAIL = '13571c6b9c706aad78ac80aa008b446c4233a173'
PRODUCTION_SHA256 = '1c221ae1fdce9940d0b2407af2d22518226dc8052b210a106d34a65011e6c8b6'
PINS = {
    'plugin': '0bb50dd105526f8c89eff846ee4f64fd8363d4d5',
    'studio': '7336051e0a9ec8ea336675f841c773e2e9dce5b5',
}


def git(*args):
    return subprocess.check_output(['git', *args])


def measure(exe, src, report):
    trace = report.with_suffix('.trace')
    data = subprocess.check_output([exe, trace], cwd=src)
    with report.open('xb') as f:
        f.write(data)
    rows = list(csv.DictReader(io.StringIO(data.decode())))
    expected = set(itertools.product(
        (44100, 48000, 88200, 96000), (1, 4, 8, 16, 32),
        [(2048, 'false')] + [(b, 'true') for b in (32, 64, 127, 256, 511, 1024, 2048)]))
    result = {(int(r['hz']), int(r['voices']), (int(r['block']), r['transfer'])):
              r['pcm'] for r in rows}
    if len(rows) != len(expected) or result.keys() != expected:
        raise RuntimeError(f'{report}: unexpected or missing measurements')
    print(report.name, 'late full blocks', sum(int(r['late_full_blocks']) for r in rows),
          flush=True)
    with trace.open() as f:
        phrases = [f.readline().strip() for _ in range(2)]
    if not all(line.startswith(f'#phrase,{hz},') for hz, line in zip((48000, 96000), phrases)):
        raise RuntimeError('Missing phrase fingerprints')
    return result, phrases


def compare(name, pin, target, output, example):
    src = target / name
    src.mkdir()
    paths = ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', 'apps', 'crates',
             'vendor', 'test-support', 'benches', 'tools', 'experimental', 'README.md']
    if name == 'plugin':
        paths.append('plugins')
    archive = git('archive', pin, *paths)
    with tarfile.open(fileobj=io.BytesIO(archive)) as tree:
        tree.extractall(src, filter='data')
    del archive
    dest = src / 'crates/rizz-engine/examples' / example.name
    dest.parent.mkdir(exist_ok=True)
    shutil.copyfile(example, dest)
    # Compare production hunks only; the final hunk changes unit tests.
    patch = git('diff', '--no-ext-diff', '--no-color', '-U3', '--abbrev=8', TAIL + '^', TAIL)
    production = patch.partition(b'@@ -1952,')[0]
    if hashlib.sha256(production).hexdigest() != PRODUCTION_SHA256:
        raise RuntimeError('Expected only the reviewed voice and ForgeNode production hunks')
    print(name, pin, 'production patch SHA256', PRODUCTION_SHA256, flush=True)
    binaries = {}
    for variant in ['base', 'tail']:
        if variant == 'tail':
            subprocess.run(['git', 'apply', '-'], input=production, cwd=src, check=True)
        for path in ['crates/rizz-engine/src/forge_node.rs', 'crates/rizz-dsp/src/forge/voice.rs']:
            print(variant, path, hashlib.sha256((src / path).read_bytes()).hexdigest(), flush=True)
        subprocess.run(['cargo', 'build', '--release', '--locked', '--offline', '-p',
                        'rizz-engine', '--example', example.stem], cwd=src, check=True)
        binaries[variant] = shutil.copy2(target / 'release/examples' / example.stem,
                                         target / f'{name}-{variant}')
    reference = None
    for run in range(4):
        for variant in (reversed(binaries) if run % 2 else binaries):
            result = measure(binaries[variant], src, output / f'{name}-{variant}-{run}.csv')
            if reference is None:
                reference = result
            elif result != reference:
                raise RuntimeError(f'{name}: PCM mismatch; do not adopt')
    print(name, '160/160 full stereo PCM digests matched in four pairs', flush=True)


if __name__ == '__main__':
    os.umask(0o077)
    work = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    out = Path(sys.argv[1]).resolve()
    out.mkdir()
    os.environ.update(TMPDIR=str(work), CARGO_PROFILE_RELEASE_DEBUG='0')
    for consumer in sys.argv[2:] or PINS:
        compare(consumer, PINS[consumer], work, out, Path(__file__).with_suffix('.rs'))
