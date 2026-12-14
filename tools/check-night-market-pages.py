"""T-202: compare native Night Market exports using one prebuilt Linux CLI."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import time


HERE = Path(__file__).resolve().parent
EXAMPLE = HERE.parent / 'examples' / 'night-market'
PROJECT = 'Night Market.rizz.json'
# Same unedited inputs as T-202-musical-linux.md.
FIXTURE = 'bc5372218e947bf7aa85ce05aee0bed9caaa68e8f6e8b67e2af6e949c1e78427'
REVISION = '144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903'
PAGED = 'paged export: verified WAV (32 shared pages)'
FRAMES = 480000  # Five bars of 4/4 at 120 BPM, 48 kHz.
parity = runpy.run_path(str(HERE / 'render-parity.py'))


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def inputs(folder):
    files = [folder / PROJECT, *folder.glob('*.wav')]
    require(len(files) == 39 and all(p.is_file() and not p.is_symlink() for p in files)
            and sum(p.stat().st_size for p in files) < 32 * 2**20, 'unexpected input files')
    hashes = {p.name: digest(p) for p in files}
    require(hashlib.sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest() == FIXTURE,
            f'fixture changed in {folder}')
    return hashes


def call(root, *args, paged=False, code=0):
    # Do not inherit export switches, plugin paths or a user's profile.
    env = {'HOME': str(root), 'TMPDIR': str(root)}
    if paged:
        env['RIZZ_PAGED_EXPORT'] = '1'
    start = time.monotonic()
    result = subprocess.run([root / 'rizzdaw-cli', *args], cwd=root, env=env,
                            capture_output=True, text=True, timeout=120, stdin=subprocess.DEVNULL)
    print(args[0], args[1], 'paged' if paged else 'default', f'exit={result.returncode}',
          f'{time.monotonic() - start:.3f}s', result.stderr.strip(), flush=True)
    require(result.returncode == code, f'{args}: expected exit {code}: {result.stderr}')
    return result


def inspect(root, project):
    result = call(root, 'inspect', project)
    view = json.loads(result.stdout)
    require(not result.stderr and view['ok'] and not view['warnings'] and not view['read_only']
            and view['revision'] == REVISION, 'unexpected project revision or load warning')
    return view


def render(root, project, output, block, paged, refusal=None):
    result = call(root, 'render', project, output, '--range', '5', '--rate', '48000',
                  '--block', str(block), paged=paged, code=4 if refusal else 0)
    path = root / output
    if refusal:
        require(refusal in result.stderr and not result.stdout and not path.exists(),
                f'{output}: expected refusal without publication')
        return
    require(result.stderr.splitlines() == ([PAGED] if paged else []),
            f'{output}: wrong driver, fallback or unexpected diagnostics: {result.stderr!r}')
    require(result.stdout.strip() == f'rendered {FRAMES} frames at 48000 Hz to {output}',
            f'{output}: unexpected completion: {result.stdout!r}')
    wave = parity['parse'](path.read_bytes(), FRAMES)
    energy = math.fsum(x*x for x, in struct.iter_unpack('<f', wave.data))
    print(output, json.dumps(wave.stats, sort_keys=True),
          f'RMS={10 * math.log10(energy / (2 * FRAMES)):.6f} dBFS')
    return wave


def compare(reference, current, mode):
    # Use exact same-host comparison even across blocks, never the tolerance mode.
    null = parity['compare'](reference, current, mode)
    print(json.dumps(null, sort_keys=True))
    require(not null['failure'], f'export mismatch: {null}')


def journey(root, cli):
    binary = root / 'rizzdaw-cli'
    shutil.copyfile(cli, binary)
    binary.chmod(0o700)
    executable = digest(binary)
    require(executable == digest(cli), 'CLI copy differs')
    original = inputs(EXAMPLE)
    print('cli', executable, 'fixture', FIXTURE, 'project', original[PROJECT], 'revision', REVISION)
    reference = None
    for mode in ('resident', 'paged', 'control'):
        folder = root / mode
        folder.mkdir()
        for name in original:
            shutil.copyfile(EXAMPLE / name, folder / name)
        inputs(folder)
        project = Path(mode) / PROJECT
        initial = inspect(root, project)
        if mode == 'control':
            stale = call(root, 'review', project, '--revision', '0' * 64,
                         '--start', '0', '--end', '3840', code=2)
            require(not stale.stdout and json.loads(stale.stderr)['error']['code'] == 'stale_revision',
                    'wrong revision was not refused as stale')
            # Flip one PCM bit in the separate control copy, retaining the header and size.
            with (folder / 'glass-tide.wav').open('r+b') as f:
                f.seek(4096)
                value = f.read(1)[0]
                f.seek(4096)
                f.write(bytes([value ^ 1]))
            render(root, project, 'bad-resident.wav', 480, False, 'content hash differs')
            render(root, project, 'bad-paged.wav', 480, True,
                   'Paged export source verification failed: source changed or hash mismatch')
        else:
            for block in (480, 512):
                first = None
                for run in (1, 2):
                    wave = render(root, project, f'{mode}-{block}-{run}.wav', block, mode == 'paged')
                    inputs(folder)
                    if first is not None:
                        compare(first, wave, 'repeat')
                    elif reference is not None:
                        compare(reference, wave, 'same-host')
                    else:
                        reference = wave
                    first = wave
        require(inspect(root, project) == initial, f'{mode}: inspected state changed')
    inputs(EXAMPLE)
    require(digest(binary) == executable, 'CLI changed during journey')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', required=True, type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='night-market-pages-') as scratch:
        journey(Path(scratch).resolve(), args.cli)
    print('PASS exact resident/paged PCM and integrity controls; private copies removed')
