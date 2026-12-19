"""Test the checked-in score fingerprints through a temporary VST3 ABI host."""
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile

from forge_lab_build import HERE, ROOT, git, digest

PLUGIN = '630d955f0d999c67b92d5f5dedbbf86232911b1c'


def run(out):
    out = out.resolve()
    out.mkdir(mode=0o700)
    reference = ROOT/'docs/evidence/forge-lab-portable.json'
    probe = HERE/'lab/vst3_reference.rs'
    with tempfile.TemporaryDirectory(dir=os.environ['CARGO_TARGET_DIR']) as tmp:
        src = Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive',PLUGIN))) as archive:
            archive.extractall(src,filter='data')
        plugin = src/'plugins/forge-vst3'
        shutil.copyfile(reference,plugin/'src/lab_reference.json')
        with (plugin/'src/tests.rs').open('ab') as f:
            f.write(b'\n'+probe.read_bytes())
        cmd = ['cargo','test','--locked','--offline','--lib','lab_portable_vst3_reference',
               '--','--nocapture','--test-threads=1']
        (out/'inputs.json').write_text(json.dumps(dict(source=PLUGIN, probe=digest(probe),
            reference=digest(reference),lock=digest(plugin/'Cargo.lock'),cmd=cmd),indent=2))
        with (out/'host.log').open('w') as log:
            result = sp.run(cmd,cwd=plugin,stdout=log,stderr=sp.STDOUT,env=dict(os.environ,TMPDIR=tmp))
        text=(out/'host.log').read_text()
        rows=['portable,'+s.split('portable,',1)[1] for s in text.splitlines() if 'portable,' in s]
        (out/'hashes.csv').write_text('\n'.join(rows)+'\n')
        if result.returncode or len(rows)!=64 or '1 passed' not in text:
            print(text[-1400:])
            raise RuntimeError(f'Unexpected result; {len(rows)} observations')
        print('64/64 VST3 factory restore/process fingerprints match the Studio reference')
