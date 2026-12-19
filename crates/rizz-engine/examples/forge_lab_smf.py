"""Run Lantern's split MIDI against the note editor's unmodified file codec."""
import argparse
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile
import tomllib

from forge_lab_build import HERE, digest, git
from forge_lab_prism import write

SOURCE = 'e0045cf365cb2fd4ed608a96919b8f95aba7fe9c'


def run(score, files, out):
    target = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    out.mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        root = Path(tmp)
        repo = root/'snapshot'
        with tarfile.open(fileobj=io.BytesIO(git('archive',SOURCE))) as archive:
            archive.extractall(repo,filter='data')
        source = repo/'apps/rizzdaw/src/midi/smf.rs'
        text = source.read_text()
        # Keep the production byte cap along with the codec, without GUI entry points.
        codec = text[text.index('use midly::'):text.index('use rizz_core::PPQ;')]
        codec += text[text.index('const MAX_BYTES:'):text.index('fn dialog(')]
        codec += text[text.index('fn decode('):text.index('#[cfg(test)]')]
        (root/'src').mkdir()
        (root/'src/codec.rs').write_text(codec)
        shutil.copyfile(HERE/'lab/lantern_smf.rs',root/'src/main.rs')
        (root/'Cargo.toml').write_text('''[package]
name = "lantern-smf"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
rizz-engine = {path = "snapshot/crates/rizz-engine"}
rizz-core = {path = "snapshot/crates/rizz-core"}
midly = {version = "=0.5.3", default-features = false, features = ["std"]}
serde_json = "1"
''')
        # Reuse the archived version selections. Cargo may prune unreachable
        # GUI packages but may not select any other registry source or version.
        lock = repo/'Cargo.lock'
        shutil.copyfile(lock,root/'Cargo.lock')
        env = dict(os.environ,CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',TMPDIR=tmp)
        sp.run(['cargo','metadata','--offline','--format-version','1','--filter-platform',
                'x86_64-unknown-linux-gnu'],cwd=root,env=env,stdout=sp.DEVNULL,check=True)
        def dependencies(path):
            return {(p['name'],p['version'],p['source'],p.get('checksum'))
                    for p in tomllib.loads(path.read_text())['package'] if 'source' in p}
        if dependencies(root/'Cargo.lock')-dependencies(lock):
            raise ValueError('Unexpected dependency in isolated codec check')
        cmd = ['cargo','run','--offline','--locked','--quiet','--',score.resolve(),files.resolve()]
        result = sp.check_output(cmd,cwd=root,env=env,text=True)
        write(out/'report.json', dict(source=SOURCE,original=digest(source),codec=digest(root/'src/codec.rs'),
            rustc=sp.check_output(['rustc','-Vv'],cwd=root,env=env,text=True),
            example=digest(root/'src/main.rs'),lock=digest(root/'Cargo.lock'),
            binary=digest(target/'debug/lantern-smf'),result=result.splitlines(),
            scores={p.name:digest(p) for p in sorted(score.glob('*.score.json'))},
            midi={str(p.relative_to(files)):digest(p) for p in sorted(files.rglob('*.mid'))}))
        print(result)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('score','files','out'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
