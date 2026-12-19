"""Replay Low Tide in the archived Studio and Plugin engines, using score hooks."""
import argparse
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import subprocess as sp
import shutil
import tarfile
import tempfile

from forge_lab_build import BASE, EXE, HERE, digest, git
from forge_lab_prism import write

PINS = {'studio': 'ac6dc72d36d6b96960cb0f28da7011120b21aae7',
        'plugin': '21e6bbcc2468f09e5c55914d6c53e2a0c56e676f'}
REFERENCE = 'ef85cdb6f00a7d795d87f5301eb02bc2ab9cc5117775758d923ca1e98edb8343'


def studio_sources():
    """Keep the stock observer and opt-in engine change separately identifiable."""
    original=git('show',PINS['studio']+':crates/rizz-engine/src/forge_node.rs').decode()
    harness=(HERE/'lab/phrase.rs').read_text()
    start=harness.index('    fn performance(')
    stop=harness.index('\n    }',start)+6
    observer=harness[:start]+'''    fn controls(&mut self, _: &mut [rizz_dsp::forge::matrix::TrackInput; 7]) {
        self.next += 1;
    }'''+harness[stop:]
    observer=observer.replace('    let mut hook = Pressure {',
                              '    assert!(pressure.iter().all(|&x| x == 0.));\n    let mut hook = Pressure {')
    modified=original
    for old,new in [
        ('pub trait Hooks {', '''pub trait Hooks {
    /// Normalized wheel, pitch bend and channel pressure, once per frame.
    fn performance(&mut self) -> [f32; 3] {
        [0.; 3]
    }'''),
        ('    shared: [f32; 4],','    shared: [f32; 4],\n    pressure: f32,'),
        ('        self.sources.lfo = frame.shared;',
         '        self.sources.lfo = frame.shared;\n        self.sources.pressure = frame.pressure;'),
        ('            inputs,\n            shared,',
         '            inputs,\n            shared,\n            pressure: hooks.performance()[2],')]:
        if modified.count(old)!=1:
            raise ValueError('Unexpected Studio hook layout')
        modified=modified.replace(old,new)
    return {'studio':(original,observer),'trial':(modified,harness)}


def build_studio(dest):
    pin=PINS['studio']
    target=Path(os.environ['CARGO_TARGET_DIR']).resolve()
    dest.mkdir(mode=0o700)
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        root=Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive',pin))) as archive:
            archive.extractall(root,filter='data')
        src=root/'crates/rizz-engine'
        exe=src/'examples/forge_lab.rs'
        exe.parent.mkdir(exist_ok=True)
        node=src/'src/forge_node.rs'
        for label,(engine,harness) in studio_sources().items():
            folder=dest/label
            folder.mkdir()
            if label=='trial':
                node.write_text(engine)
            elif node.read_text()!=engine:
                raise ValueError('Studio source mismatch')
            exe.write_text(harness)
            cmd=['cargo','build','--locked','--offline','-p','rizz-engine','--example','forge_lab',
                 '--config','profile.dev.package.rizz-engine.opt-level=2',
                 '--config','profile.dev.package.rizz-dsp.opt-level=2']
            env=dict(os.environ,TMPDIR=tmp,CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0')
            sp.run(cmd,cwd=root,env=env,check=True)
            shutil.copy2(target/'debug/examples'/EXE,folder/EXE)
            write(folder/'build.json',dict(source=pin,tree=git('rev-parse',pin+'^{tree}').decode().strip(),
                  backend='phrase',node=digest(node),harness={'lab/phrase.rs':digest(exe)},
                  cmd=cmd,lock=digest(root/'Cargo.lock'),binary=digest(folder/EXE),
                  rustc=sp.check_output(['rustc','-vV'],text=True),cargo=sp.check_output(['cargo','-V'],text=True)))


def check_build(trace, pin, label=None):
    expected=digest(HERE/'lab/phrase.rs')
    if label in ('studio','trial'):
        node,harness=studio_sources()[label]
        if trace.get('node')!=sha256(node.encode()).hexdigest():
            raise ValueError('Changed Studio engine')
        expected=sha256(harness.encode()).hexdigest()
    if (trace['backend'] != 'phrase' or trace['source'] != pin
            or trace['tree'] != git('rev-parse', pin+'^{tree}').decode().strip()
            or trace['lock'] != sha256(git('show', pin+':Cargo.lock')).hexdigest()
            or trace['harness'] != {'lab/phrase.rs': expected}):
        raise ValueError('Wrong archive, lockfile or phrase harness: '+pin)


def check_reference(root, report_sha):
    path = root/'report.json'
    if digest(path) != report_sha:
        raise ValueError('Reference report changed')
    doc = json.loads(path.read_bytes())
    check_build(doc['worker'], BASE)
    if (doc['script'] != digest(HERE/'forge_lab_tide.py') or doc['bpm'] != 100
            or doc['ppq'] != 960 or len(doc['runs']) != 10):
        raise ValueError('Wrong Low Tide fixture')
    stems = {}
    for stem in ('prism-legacy','breath-legacy','breath-played','crosswind-legacy','crosswind-played'):
        name, mode = stem.split('-')
        paths = dict(recipe=root/(name+'.patch.json'),sequence=root/(name+'.score.json'),
                     pressure=root/('flat.json' if mode=='legacy' else name+'.pressure.json'),
                     wav=root/'stems'/(stem+'.wav'))
        for block in (127,511):
            row = doc['runs'][f'{stem}-{block}']
            for key, file in paths.items():
                if digest(file) != row[key]:
                    raise ValueError('Input mismatch: '+str(file))
            if row['pending'] or row['allocations']:
                raise ValueError('Unresolved reference lifetime or allocation')
        stems[stem] = paths
    return doc,stems


def run(reference,studio,plugin,out,report_sha=REFERENCE):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    doc,stems = check_reference(reference,report_sha)
    result = dict(reference=report_sha,analysis=digest(Path(__file__)),workers={},runs={})
    workers = {}
    for label,root in [('studio',studio/'studio'),('trial',studio/'trial'),('plugin',plugin)]:
        trace=json.loads((root/'build.json').read_bytes())
        check_build(trace,PINS['studio' if label=='trial' else label],label)
        exe=root.resolve()/EXE
        if digest(exe)!=trace['binary'] or any(trace[k]!=doc['worker'][k] for k in ('cmd','rustc','cargo')):
            raise ValueError('Changed toolchain, command or binary: '+label)
        result['workers'][label]=trace
        workers[label]=exe
    out.mkdir(mode=0o700)
    failed=[]
    for stem,paths in stems.items():
        rate,ref=wavfile.read(paths['wav'])
        if rate!=48000 or ref.shape!=(864000,2) or ref.dtype!=np.float32 or not np.isfinite(ref).all():
            raise ValueError('Wrong reference format')
        for label,exe in workers.items():
            if label=='studio' and stem.endswith('-played'):
                continue  # This stock score engine has no performance hook.
            for block in (127,511):
                tag=f'{label}-{stem}-{block}'
                dest=out/(tag+'.wav')
                cmd=[exe,paths['recipe'],paths['sequence'],'48000',str(block),dest,'100',paths['pressure']]
                row=json.loads(sp.check_output(cmd))
                hz,x=wavfile.read(dest)
                if hz!=rate or x.shape!=ref.shape or x.dtype!=ref.dtype or not np.isfinite(x).all():
                    raise ValueError('Invalid candidate: '+tag)
                source=doc['runs'][f'{stem}-{block}']
                changed=np.flatnonzero(np.any(x.view(np.uint32)!=ref.view(np.uint32),axis=1))
                row.update(first_frame=int(changed[0]) if len(changed) else None,
                           changed_frames=len(changed),max_error=float(abs(x.astype(float)-ref).max()),
                           wav=digest(dest))
                result['runs'][tag]=row
                if len(changed) or any(row[k]!=source[k] for k in ('allocations','gates','pending','callbacks')):
                    failed.append(tag)
    result['failed']=failed
    write(out/'parity.json',result)
    print(len(result['runs'])-len(failed),'of',len(result['runs']),'exact;',digest(out/'parity.json'))
    if failed:
        raise ValueError('First differing take: '+failed[0])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for arg in ('reference','studio','plugin','out'):
        parser.add_argument(arg,type=Path)
    parser.add_argument('--report-sha',default=REFERENCE,help='Independent SHA256 of a fresh reference report')
    run(**vars(parser.parse_args()))
