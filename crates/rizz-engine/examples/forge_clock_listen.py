"""Run under build_slot.py --quick with one fresh private output directory."""
import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

BASE = '0bb50dd105526f8c89eff846ee4f64fd8363d4d5'
CLOCK = 'deafaa25b51d6c51a5ed996eab7f62e14d090b65'


def git(*args):
    return subprocess.check_output(['git', *args])


def main(out):
    os.umask(0o077)
    out.mkdir()
    dest = Path(os.environ['CARGO_TARGET_DIR']).resolve() / 'listen'
    dest.mkdir()
    os.environ.update(TMPDIR=str(dest), CARGO_PROFILE_RELEASE_DEBUG='0')
    with tarfile.open(fileobj=io.BytesIO(git('archive', BASE))) as tree:
        tree.extractall(dest, filter='data')
    for package, example in [('dsp', 'forge_filter_probe'), ('engine', 'forge_legato_probe'),
                             ('engine', 'forge_clock_listen')]:
        path = Path(f'crates/rizz-{package}/examples/{example}.rs')
        (dest / path).parent.mkdir(exist_ok=True)
        shutil.copyfile(path, dest / path)
        shutil.copyfile(path, out / path.name)

    def run(package, example, *args):
        cmd = ['cargo', 'run', '--release', '--offline', '--locked', '-p', 'rizz-' + package,
               '--example', example, '--', *args]
        return subprocess.check_output(cmd, cwd=dest)

    (out / 'filters.csv').write_bytes(run('dsp', 'forge_filter_probe'))
    (out / 'legato.csv').write_bytes(run('engine', 'forge_legato_probe'))
    run('engine', 'forge_clock_listen', out / 'legacy')
    delta = git('diff', CLOCK + '^', CLOCK)
    subprocess.run(['git', 'apply', '-'], cwd=dest, input=delta, check=True)
    (out / 'inputs.txt').write_text(f'base {BASE}\nclock {CLOCK}\npatch-sha256 {hashlib.sha256(delta).hexdigest()}\n')
    run('engine', 'forge_clock_listen', out / 'anchored')
    for name in ('clock_120', 'clock_120_60_120'):
        for suffix in ('csv', 'wav'):
            files = [(out / v / f'{name}.{suffix}').read_bytes() for v in ('legacy', 'anchored')]
            identical = files[0] == files[1]
            print(name, suffix, 'identical', identical)
            if suffix == 'csv' and not identical:
                raise ValueError('different input schedules')


if __name__ == '__main__':
    main(Path(sys.argv[1]).resolve())
