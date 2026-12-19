"""Under build_slot.py --quick: compare the exact Plugin parent with just the legato experiment."""
import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

BASE = '6196e56ed10f8f8e0c94943e51b98c876b12ab3f'
RAMP = '2c23f901f5256b56e0bfcff29480a10e59adcaf7'
VOICE = 'crates/rizz-dsp/src/forge/voice.rs'


def git(*args):
    return subprocess.check_output(['git', *args])


def main(out):
    os.umask(0o077)
    out.mkdir()
    src = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'legato'
    src.mkdir()
    os.environ['TMPDIR'] = str(src)
    with tarfile.open(fileobj=io.BytesIO(git('archive', BASE))) as tree:
        tree.extractall(src, filter='data')
    for name in ('forge_legato_listen', 'forge_legato_probe'):
        path = Path(f'crates/rizz-engine/examples/{name}.rs')
        (src / path).parent.mkdir(exist_ok=True)
        shutil.copyfile(path, src / path)
        shutil.copyfile(path, out / path.name)
    if git('diff', '--name-only', RAMP + '^', RAMP).decode().splitlines() != [VOICE]:
        raise ValueError('Expected isolated voice delta')
    delta = git('diff', RAMP + '^', RAMP)
    (out / 'inputs.txt').write_text(
        f'Plugin {BASE}\nLab {RAMP}\nDelta SHA-256 {hashlib.sha256(delta).hexdigest()}\n')

    def cargo(command, package, *args):
        return subprocess.check_output(['cargo', command, '--locked', '--offline', '-p', package,
                                        *args], cwd=src)

    for variant in ['legacy', 'ramp']:
        dest = out / variant
        dest.mkdir()
        if variant == 'ramp':
            subprocess.run(['git', 'apply', '-'], input=delta, cwd=src, check=True)
            tests = cargo('test', 'rizz-dsp', '--lib', 'forge::voice::', '--', '--test-threads=1')
            if b'legato_gain_tracks_priority_without_resetting_attack_or_glide ... ok' not in tests:
                raise ValueError('Missing legato test')
            (out / 'voice-tests.txt').write_bytes(tests)
            print(tests.decode(), flush=True)
        (dest / 'steps.csv').write_bytes(cargo('run', 'rizz-engine', '--example', 'forge_legato_probe'))
        cargo('run', 'rizz-engine', '--example', 'forge_legato_listen', '--', dest)
    for name in ['events.csv', 'equal.wav', 'legato.wav']:
        same = (out / 'legacy' / name).read_bytes() == (out / 'ramp' / name).read_bytes()
        if same != (name != 'legato.wav'):
            raise ValueError(f'Unexpected comparison for {name}')
        print(name, 'identical:', same)


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())
