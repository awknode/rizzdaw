"""Separate Prism's rhythmic filter and frame gestures at two registers."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp

from forge_lab_prism import HERE, digest, renderer, write


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS']=os.environ['OMP_NUM_THREADS']='1'
    import numpy as np
    from scipy.io import wavfile
    from forge_lab_phase import stats
    from forge_clock_match import loudness, match
    from forge_lab_listen import build

    exe,trace=renderer(worker)
    out=out.resolve()
    out.mkdir(mode=0o700)
    report=dict(worker=trace,script=digest(Path(__file__)),runs={},accents={},beats={})
    for name in ('legacy','trial','matched'):
        (out/name).mkdir()
    prism=json.loads((HERE/'lab/prism.patch.json').read_bytes())
    breath=json.loads((HERE/'lab/breath.patch.json').read_bytes())

    def take(name,patch,notes):
        recipe=out/(name+'.patch.json')
        seq=out/(name+'.score.json')
        write(recipe,patch)
        write(seq,[11520,notes])
        wav=out/(name+'.wav')
        row=json.loads(sp.check_output([exe,recipe,seq,'48000','127',wav]))
        rate,x=wavfile.read(wav)
        if (rate!=48000 or x.shape!=(288000,2) or not np.isfinite(x).all() or x[-4800:].any()
                or row['pending'] or row['allocations'] or abs(x).max()>=1):
            raise ValueError(name)
        report['runs'][name]=dict(**row,recipe=digest(recipe),sequence=digest(seq),
                                  wav=digest(wav),levels=loudness(wav))
        return x.astype(float)

    for key in (45,81):
        variants={}
        for name,slots in [('both',[1,2,3]),('level',[1]),('frame',[1,2]),('cutoff',[1,3])]:
            patch=dict(prism,route=[row for row in prism['route'] if row['slot'] in slots])
            x=take(f'{name}{key}',patch,[[0,8640,key,116,0]])
            # Sustained 3 s, integer cycles at 110 and 880 Hz. +/- 1 Hz
            # corresponds to one full stepped LFO cycle on this 120 BPM grid.
            segment=x[48000:192000].mean(axis=1)
            power=abs(np.fft.rfft(segment))**2
            bins=3*(110 if key==45 else 880)*np.arange(1,9)
            sideband=10*np.log10((power[bins-3]+power[bins+3]).sum()/power[bins].sum())
            variants[name]=x[12000:24000]
            report['accents'][name+str(key)]=dict(sideband_dbc=float(sideband),
                 second_step_rms=float(np.mean(variants[name]**2)**.5))
        for name,y in variants.items():
            report['accents'][name+str(key)]['relative_to_full']=float(
                np.linalg.norm(y-variants['both'])/np.linalg.norm(variants['both']))

    pad=take('pad',breath,[[0,7680,key,72,lane] for lane,key in enumerate((50,57,60,65))])
    for name,arm,delay in [('straight','legacy',480),('swung','trial',640)]:
        notes=[]
        for i,key in enumerate((38,45,41,36,38,33,36,38)):
            notes.extend([[i*960,i*960+300,key,106,0],
                          [i*960+delay,i*960+delay+210,key+12,69,0]])
        bass=take(name,prism,notes)
        mix=pad+bass
        if abs(mix).max()>=1:
            raise ValueError('Bus overload')
        pickups=[mix[a*25:a*25+1920] for a,_,_,_,_ in notes[1::2]]
        report['beats'][name]=dict(**stats(mix),attack_peak=float(np.max(np.abs(pickups))))
        wavfile.write(out/arm/'answer.wav',48000,mix.astype('float32'))
    metrics=match(out,'answer',6,'trial',refine=True)
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=[dict(study='Pickup',name='Straight and late',metrics=metrics,
              a='legacy/answer.wav',b='trial/answer.wav',matched_a='matched/answer-A.wav',
              matched_b='matched/answer-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    print(report['accents'],report['beats'])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
