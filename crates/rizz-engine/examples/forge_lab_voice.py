"""Private comparison of the isolated velocity ramp with six factory articulations."""
import csv
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import resource
import shutil
import subprocess as sp
import tarfile
import tempfile

from forge_lab_build import BASE, HERE, ROOT, digest, git, harness
from forge_legato_listen import RAMP, VOICE


def project(src):
    for name in harness('live'):
        path = src / HERE.relative_to(ROOT) / name
        path.parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(HERE/name, path)
    folder = src / HERE.relative_to(ROOT)
    # Extra challenges are local to this comparison; keep the published score intact.
    edits = [
        (folder/'lab/performance.rs', '        "legato" => {', '''        "interrupt" => {
            note(0, 21, 38, 0.28);
            note(5, 16, 36, 0.95);
            note(10, 14, 45, 0.51);
            // A short correction during the 1 ms ramp, then return to held notes.
            notes[2].on = notes[1].on + 19;
            notes[2].off = notes[2].on + 17;
            32
        }
        "legato" => {'''),
        (folder/'forge_lab.rs', '    let patch = RecipeBanks::default().bind(&raw)?;', '''    let mut patch = RecipeBanks::default().bind(&raw)?;
    if fixture == "interrupt" {
        use rizz_dsp::forge::{matrix::{Route,Source},params::V1};
        *patch.routes.iter_mut().find(|r|r.is_none()).unwrap()=Some(Route{
            source:Source::Velocity, via:None, dest:V1::destination("osc1.pos").unwrap(),depth:0.45,
        });
    }''')]
    for path,old,new in edits:
        text=path.read_text()
        if text.count(old)!=1:
            raise ValueError('Fixture projection mismatch')
        path.write_text(text.replace(old,new))
    return {name:digest(folder/name) for name in harness('live')}


def run(out):
    out=out.resolve()
    out.mkdir(mode=0o700)
    os.environ['OPENBLAS_NUM_THREADS']=os.environ['OMP_NUM_THREADS']='1'
    with (ROOT/'docs/evidence/forge-lab-survey-6196.csv').open() as f:
        catalog=list(csv.DictReader(f))
    ids=[int(r['program']) for r in catalog if r['mode']=='legato']
    if ids!=[32,33,34,35,52,56]:
        raise ValueError('Factory identity mismatch')
    cases=[(i,'legato') for i in ids]+[(32,'interrupt'),(0,'legato')]
    target=Path(os.environ['CARGO_TARGET_DIR']).resolve()
    if git('diff','--name-only',RAMP+'^',RAMP).decode().splitlines()!=[VOICE]:
        raise ValueError('Unexpected ramp scope')
    delta=git('diff',RAMP+'^',RAMP)
    cmd=['cargo','build','--locked','--offline','-p','rizz-engine','--example','forge_lab',
         '--config','profile.dev.package.rizz-engine.opt-level=2',
         '--config','profile.dev.package.rizz-dsp.opt-level=2']
    inputs=dict(source=BASE,trial=RAMP,delta=sha256(delta).hexdigest(),cmd=cmd,binaries={})
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        src=Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive',BASE))) as archive:
            archive.extractall(src,filter='data')
        inputs.update(harness=project(src),lock=digest(src/'Cargo.lock'))
        for label in ('legacy','ramp'):
            if label=='ramp':
                sp.run(['git','apply','-'],input=delta,cwd=src,check=True)
            with (out/(label+'.log')).open('x') as log:
                sp.run(cmd,cwd=src,env=dict(os.environ,CARGO_PROFILE_DEV_DEBUG='0',CARGO_INCREMENTAL='0'),
                       stdout=log,stderr=log,check=True)
            exe=target/'debug/examples/forge_lab'
            inputs['binaries'][label]=digest(exe)
            dest=out/label
            dest.mkdir()
            for i,fixture in cases:
                stem=f'{i}-{fixture}'
                raw=dest/(stem+'.wav')
                start=child_cpu()
                observation=json.loads(sp.check_output([exe,str(i),fixture,'48000','127',raw]))
                observation.update(process_cpu_s=child_cpu()-start,sha256=digest(raw))
                if observation['recipe_blake3']!=catalog[i]['recipe_blake3']:
                    raise ValueError('Stale recipe')
                with tempfile.TemporaryDirectory(dir=src) as check:
                    other=Path(check)/'other.wav'
                    sp.check_output([exe,str(i),fixture,'48000','511',other])
                    if digest(other)!=observation['sha256']:
                        raise ValueError(f'Partition difference {stem} {label}')
                (dest/(stem+'.json')).write_text(json.dumps(observation,indent=2))
    (out/'inputs.json').write_text(json.dumps(inputs,indent=2))
    compare(out,cases)


def child_cpu():
    r=resource.getrusage(resource.RUSAGE_CHILDREN)
    return r.ru_utime+r.ru_stime


def compare(out,cases):
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    (out/'matched').mkdir()
    pairs=[]
    for i,fixture in cases:
        stem=f'{i}-{fixture}'
        dirs=[out/k for k in ('legacy','ramp')]
        a,b=[json.loads((d/(stem+'.json')).read_bytes()) for d in dirs]
        if a['schedule']!=b['schedule'] or a['pending_tail']!=b['pending_tail']:
            raise ValueError('Event or tail mismatch')
        hits=[v['on'] for v in a['schedule']['notes'][1:]]
        if fixture=='interrupt':
            hits.extend(n['off'] for n in a['schedule']['notes'][1:])
        x,y=[wavfile.read(d/(stem+'.wav'))[1] for d in dirs]
        allowed=np.zeros(len(x),dtype=bool)
        for at in hits:
            allowed[at:at+48]=True
        changed=np.any(x!=y,axis=1)
        if np.any(changed & ~allowed) or bool(changed.any())!=(i!=0):
            raise ValueError(f'Unexpected divergence {stem}: {changed.sum()} frames')
        def steps(signal):
            return [float(np.abs(signal[n]-signal[n-1]).max()) for n in hits]
        metrics=match(out,stem,4.,'ramp')
        metrics.update(events=hits,before_steps=steps(x),after_steps=steps(y))
        title=a['name']+(' · velocity route and interrupted gain' if fixture=='interrupt' else '')
        pairs.append(dict(study='Factory legato',name=title,metrics=metrics,
                          a=f'legacy/{stem}.wav',b=f'ramp/{stem}.wav',
                          matched_a=f'matched/{stem}-A.wav',matched_b=f'matched/{stem}-B.wav'))
        print(stem,changed.sum(),max(steps(x)),max(steps(y)))
    path=out/'pairs.json'
    path.write_text(json.dumps(dict(pairs=pairs),indent=2))
    build(path,out/'review.html')
