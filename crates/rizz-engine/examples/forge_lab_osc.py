"""Linux offline cost and sound checks for held-note pulse width quality paths."""
import csv
import io
import json
import os
import shutil
import subprocess as sp
import tarfile
import tempfile
from pathlib import Path
from statistics import median

from forge_lab_build import BASE, HERE, digest, git


def run(out, stress=False, quality=False):
    out = out.resolve()
    out.mkdir(mode=0o700)
    target = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        src = Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive', BASE))) as t:
            t.extractall(src,filter='data')
        folder = src/'crates/rizz-engine/examples'
        folder.mkdir(exist_ok=True)
        probe = HERE/('forge_lab_stress.rs' if stress else 'forge_lab_osc.rs')
        shutil.copyfile(probe,folder/probe.name)
        modules={}
        if stress:
            (folder/'lab').mkdir(exist_ok=True)
            for name in ('performance.rs','portable.rs'):
                shutil.copyfile(HERE/'lab'/name,folder/'lab'/name)
                modules[name]=digest(folder/'lab'/name)
        cmd=['cargo','build','--locked','--offline','-p','rizz-engine','--example',probe.stem,
             '--config','profile.dev.package.rizz-engine.opt-level=3',
             '--config','profile.dev.package.rizz-dsp.opt-level=3']
        with (out/'build.log').open('x') as log:
            p=sp.run(cmd,cwd=src,stdout=log,stderr=log)
        if p.returncode:
            print((out/'build.log').read_text()[-1200:])
            p.check_returncode()
        exe=target/'debug/examples'/probe.stem
        (out/'source.json').write_text(json.dumps(dict(source=BASE,probe=digest(probe),
            command=cmd,binary=digest(exe),modules=modules,blocks=None if stress else 371 if quality else 112),indent=2))
        if quality:
            with (out/'quality.csv').open('x') as log:
                sp.run([exe,'--quality',out],cwd=src,stdout=log,check=True)
            from forge_lab_tone import analyze
            analyze(out)
            return
        if stress:
            with (out/'stress.csv').open('x') as log:
                sp.run([exe],cwd=src,stdout=log,check=True)
            with (out/'stress.csv').open() as f:
                rows=list(csv.DictReader(f))
            if len(rows)!=240:
                raise ValueError('Incomplete stress matrix')
            for v in ['factory','velocity','steal','q85','q100']:
                subset=[t for t in rows if t['block']=='127' and t['variant']==v]
                print(v,len(subset),'max peak',max(float(t['peak']) for t in subset),
                      'overs',sum(int(t['overs'])>0 for t in subset))
            return
        with (out/'osc.csv').open('x') as log:
            sp.run([exe,'--blocks','112'],cwd=src,stdout=log,check=True)
    with (out/'osc.csv').open() as f:
        rows=list(csv.DictReader(f))
    groups={}
    for row in rows:
        key=tuple(row[k] for k in ('hz','voices','block'))
        mode=row['mode']+(row['factor'] if row['mode']=='fixed' else '')
        groups.setdefault(key,{})[mode]=row
    if len(groups)!=20 or any(not {'stock','adaptive','fixed2','fixed4'}<=g.keys() for g in groups.values()):
        raise ValueError('Incomplete oscillator matrix')
    for mode in ['stock','fixed2','fixed4','adaptive']:
        obs=[g[mode] for g in groups.values()]
        ratios=[int(g[mode]['cpu_p50_ns'])/int(g['stock']['cpu_p50_ns']) for g in groups.values()]
        print(mode,'p50 cost ratio median',round(median(ratios),3),'CPU / elapsed late',
              sum(int(x['late_cpu']) for x in obs),sum(int(x['late']) for x in obs),
              'peak',max(float(x['peak']) for x in obs))
