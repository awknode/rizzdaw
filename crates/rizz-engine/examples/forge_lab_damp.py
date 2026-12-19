"""Audition a short filter sweep instead of lingering on a resonant chord."""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, renderer, write, digest


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    for folder in ('legacy','trial','matched'):
        (out/folder).mkdir()
    patch = json.loads((HERE/'lab/prism.patch.json').read_bytes())
    patch['set'].update({'osc1.level':.44,'osc1.unison':4,'osc1.detune':.15,
                         'filter1.cutoff':math.log(440/20,1000),'filter1.resonance':.97,
                         'filter1.cascade':True,'filter1.drive':.16,
                         'env2.attack':0.,'env2.sustain':0.,'env2.release':.45})
    patch['route']=[dict(slot=1,source='velocity',dest='osc1.pos',depth=.45)]
    score=out/'score.json'
    rows=[]

    def sequence(shift):
        write(score,[7680,[(t,t+gate,k+shift,velocity,i)
              for t,gate,velocity,keys in [(0,1600,114,(45,52,57,60,64,69)),
                                           (1920,830,84,(38,45,50,53,60,65)),
                                           (2880,790,98,(43,50,55,59,62,67)),
                                           (3840,2100,119,(45,52,57,60,64,69))]
              for i,k in enumerate(keys)]])

    def render(depth, decay, block=127, save=None, resonance=.97):
        # Center the onset on the original cutoff. As ENV2 decays, move
        # away from that pitch. The oscillator levels and resonance stay put.
        p = dict(patch,set={**patch['set'],'env2.decay':decay,'filter1.resonance':resonance,
                            'filter1.cutoff':patch['set']['filter1.cutoff']-depth})
        if depth:
            p['route']=patch['route']+[dict(slot=2,source='env2',dest='filter1.cutoff',depth=depth)]
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            folder = out/save if save else Path(tmp)
            path,wav = folder/'damp.patch.json',folder/'damp.wav'
            write(path,p)
            timing=json.loads(sp.check_output([exe,path,score,'48000',str(block),wav]))
            hz,x=wavfile.read(wav)
            if hz!=48000 or x.shape!=(192000,2) or not np.isfinite(x).all():
                raise ValueError('Invalid render')
            x=x.astype(float)
            return dict(depth=depth,decay=decay,resonance=resonance,peak=float(abs(x).max()),
                        overs=int((abs(x)>1).sum()),rms=float(np.mean(x*x)**.5),
                        attack=float(np.mean(x[:480]**2)**.5),timing=timing,pcm=digest(wav))

    sequence(0)
    control=render(0.,.5,save='legacy')
    for depth in (.04,.08,.12,.16,.20,-.08,-.16):
        for decay in (.38,.49):
            row=render(depth,decay)
            row['attack_db']=20*math.log10(row['attack']/control['attack'])
            rows.append(row)
    write(out/'sweep.json',dict(worker=trace,script=digest(Path(__file__)),control=control,rows=rows))
    eligible=[r for r in rows if abs(r['attack_db'])<=1.5 and r['peak']<control['peak']]
    if not eligible:
        raise ValueError('No attack-preserving improvement')
    best=min(eligible,key=lambda r:(r['overs'],r['peak']))
    chosen=render(best['depth'],best['decay'],511,'trial')
    if chosen['pcm']!=best['pcm']:
        raise ValueError('Partition mismatch')
    checks={}
    for shift in (-5,3,7):
        sequence(shift)
        checks[shift]=[render(0.,.5),render(best['depth'],best['decay'])]
    sequence(0)
    write(out/'holdouts.json',checks)
    # The constant-Q sweep failed on transposition. Try explicitly less
    # feedback, retaining the gain, drive and envelope. Select only on root.
    options=[]
    for q in (.2,.3,.4,.5,.6,.7,.75,.8):
        for depth in (0.,-.08,.08):
            row=render(depth,.38,resonance=q)
            row['attack_db']=20*math.log10(row['attack']/control['attack'])
            options.append(row)
    write(out/'feedback.json',options)
    bounded=[row for row in options if row['peak']<=.8 and not row['timing']['pending']]
    if bounded:
        choice=min(bounded,key=lambda row:abs(row['attack_db']))
        (out/'bounded').mkdir()
        results={}
        for shift in (0,-12,5,10):
            sequence(shift)
            results[shift]=render(choice['depth'],choice['decay'],511,
                                  'bounded' if not shift else None,choice['resonance'])
        if results[0]['pcm']!=choice['pcm']:
            raise ValueError('Bounded variant partition mismatch')
        sequence(0)
        write(out/'transpositions.json',results)
        print('Reduced feedback',choice['resonance'],choice['depth'],choice['attack_db'],
              [round(x['peak'],3) for x in results.values()])
    print([(round(r['peak'],3),r['overs']) for r in [control,best]],best['depth'],best['decay'],best['attack_db'])
    print('Held-out peaks:', [[round(r['peak'],3) for r in pair] for pair in checks.values()])
    metrics=match(out,'damp',4,'trial',refine=True)
    write(out/'pairs.json',dict(pairs=[dict(name='Sweep',study='Filter envelope',metrics=metrics,
              a='legacy/damp.wav',b='trial/damp.wav',matched_a='matched/damp-A.wav',matched_b='matched/damp-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
