"""Build an offline lab worker on a pinned stock tree, outside the checkout."""
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BASE = '6196e56ed10f8f8e0c94943e51b98c876b12ab3f'
EXE = 'forge_lab.exe' if os.name == 'nt' else 'forge_lab'
STUDIO = '7336051e0a9ec8ea336675f841c773e2e9dce5b5'


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def git(*args):
    return sp.check_output(['git', *args], cwd=ROOT)


def harness(backend):
    if backend == 'lantern-load':
        return {'lab/lantern_load.rs': digest(HERE/'lab/lantern_load.rs')}
    module = {'live': 'lab/performance.rs', 'score': 'lab/native_score.rs'}[backend]
    return {name: digest(HERE / name) for name in ['forge_lab.rs', 'lab/portable.rs', module]}


def build(dest, source=None, backend='live', *, phrase=False, song=False):
    # The dev binary is for correctness and relative timing triage. Do not
    # change workspace settings or present this as an optimized host benchmark.
    start = time.monotonic()
    source = source or (BASE if backend in ('live', 'lantern-load') else STUDIO)
    rev = git('rev-parse', '--verify', '--end-of-options', source + '^{commit}').decode().strip()
    target = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    dest = dest.resolve()
    dest.mkdir(mode=0o700)
    inputs = {'lab/phrase.rs': digest(HERE/'lab/phrase.rs')} if phrase else harness(backend)
    if song:
        if not phrase:
            raise ValueError('Song needs the stock phrase renderer')
        # Keep existing short-fixture worker identities intact.
        contents = (HERE/'lab/phrase.rs').read_bytes()
        if contents.count(b'1..=30000') != 1:
            raise ValueError('Unknown duration bound')
        contents = contents.replace(b'1..=30000', b'1..=126720')
        inputs['lab/phrase.rs'] = sha256(contents).hexdigest()
    trace = dict(source=rev, tree=git('rev-parse', rev + '^{tree}').decode().strip(),
                 backend='phrase' if phrase else backend, harness=inputs, rustc=sp.check_output(['rustc', '-vV'], text=True),
                 cargo=sp.check_output(['cargo', '-V'], text=True))
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        src = Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive', rev))) as archive:
            archive.extractall(src, filter='data')
        for name in trace['harness']:
            target_name = 'lab/performance.rs' if name == 'lab/native_score.rs' else name
            if phrase or backend == 'lantern-load':
                target_name = 'forge_lab.rs'
            path = src / HERE.relative_to(ROOT) / target_name
            path.parent.mkdir(parents=True, exist_ok=True)
            if song:
                path.write_bytes(contents)
            else:
                shutil.copyfile(HERE / name, path)
            if digest(path) != trace['harness'][name]:
                raise ValueError('harness changed during build')
        trace['lock'] = digest(src / 'Cargo.lock')
        cmd = ['cargo', 'build', '--locked', '--offline', '-p', 'rizz-engine', '--example',
               'forge_lab', '--config', 'profile.dev.package.rizz-engine.opt-level=2',
               '--config', 'profile.dev.package.rizz-dsp.opt-level=2']
        trace['cmd'] = cmd
        env = dict(os.environ, TMPDIR=tmp, CARGO_INCREMENTAL='0', CARGO_PROFILE_DEV_DEBUG='0')
        sp.run(cmd, cwd=src, env=env, check=True)
        shutil.copy2(target / 'debug/examples' / EXE, dest / EXE)
    trace.update(binary=digest(dest / EXE), build_seconds=time.monotonic()-start)
    (dest / 'build.json').write_text(json.dumps(trace, indent=2))
    print('Worker:', rev, trace['binary'])


def worker(directory):
    trace = json.loads((directory / 'build.json').read_bytes())
    path = directory.resolve() / EXE
    if digest(path) != trace['binary'] or harness(trace['backend']) != trace['harness']:
        raise ValueError('Worker or fixture changed. Rebuild in a fresh directory.')
    return path, trace


if __name__ == '__main__':
    import sys
    os.umask(0o077)
    build(Path(sys.argv[1]), *sys.argv[2:])
