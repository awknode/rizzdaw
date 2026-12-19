"""Bass note-by-note resonance, recovery and clipping on the stock score node."""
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
    for sub in ('float-measurements','legacy','clipped','matched'):
        (out/sub).mkdir()
    original = HERE/'lab/prism.patch.json'
    patch = json.loads(original.read_bytes())
    patch['set'].update({'osc1.level':.6,'osc1.unison':3,'osc1.detune':.085,
                         'filter1.cutoff':math.log(220/20,1000),'env1.release':.50})
    patch['route']=[dict(slot=1,source='velocity',dest='osc1.pos',depth=.36)]
    # 500 ms apart; 150 ms between gate-off and next attack. The intended
    # amplitude release is ~141 ms, so tail windows contain no later notes.
    notes = [[960*i,960*i+672,k,v,0] for i,(k,v) in enumerate(
        [(33,110),(40,93),(45,120),(43,92),(38,111),(36,98),(40,82),(45,118)])]
    score = out/'score.json'
    lane = out/'neutral.json'
    write(score,[9600,notes])
    write(lane,[[0,0],[9600,0]])
    report = dict(worker=trace,script=digest(Path(__file__)),source=digest(original),
                  score=digest(score),pressure=digest(lane),cells=[])

    def rms(x):
        return float(np.mean(x*x)**.5)

    def cell(cascade,q,drive):
        tag=f'{int(cascade)}-{q}-{drive}'
        params = dict(patch,set={**patch['set'],'filter1.resonance':q,
                                'filter1.cascade':cascade,'filter1.drive':drive})
        recipe = out/'float-measurements'/(tag+'.patch.json')
        wav = recipe.with_suffix('.wav')
        write(recipe,params)
        timings=[]
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for block,path in [(127,wav),(511,Path(tmp)/'control.wav')]:
                row=json.loads(sp.check_output([exe,recipe,score,'48000',str(block),path,'120',lane]))
                if (row['allocations'] or row['pending'] or row['gates']!=[8,0,8]
                        or digest(wav)!=digest(path)):
                    raise ValueError(f'Gate, allocation, tail or partition failure: {tag}')
                timings.append(dict(**row,block=block))
        rate,raw = wavfile.read(wav)
        x = raw.astype(float)
        if rate!=48000 or x.shape!=(240000,2) or not np.isfinite(x).all() or x[-48000:].any():
            raise ValueError('Invalid audio or tail')
        details=[]
        for start,off,key,velocity,_ in notes:
            a,b=start*25,off*25
            span=x[a:a+24000]
            idx=int(abs(span).max(axis=1).argmax())
            details.append(dict(key=key,velocity=velocity,peak=float(abs(span).max()),
                        peak_frame=a+idx,after_off=bool(a+idx>=b),overs=int((abs(span)>1).sum()),
                        held=rms(x[b-2400:b]),release_start=rms(x[b:b+1200]),
                        release_end=rms(x[b+4800:b+6000]),last_5ms=rms(span[-240:])))
        return dict(tag=tag,recipe=digest(recipe),float_wav=digest(wav),cascade=cascade,
                    q=q,drive=drive,peak=float(abs(x).max()),rms=rms(x),overs=int((abs(x)>1).sum()),
                    notes=details,runs=timings)

    for cascade in (False,True):
        for q in (.35,.7,.9,.97):
            for drive in (0.,.16,.4):
                report['cells'].append(cell(cascade,q,drive))
    # One explicitly measured passage, not a gain recommendation for any
    # other score. Simulate delivery clipping before the same monitor gain.
    worst=max(report['cells'],key=lambda c:c['overs'])
    if not worst['overs']:
        raise ValueError('No clipping in test signal')
    _,x=wavfile.read(out/'float-measurements'/(worst['tag']+'.patch.wav'))
    x=x.astype(float)
    clipped=np.clip(x,-1.,1.)
    gain=.50/worst['peak']
    for label,take in [('legacy',x),('clipped',clipped)]:
        wavfile.write(out/label/'passage.wav',48000,(take*gain).astype('float32'))
    metrics=match(out,'passage',5,'clipped',refine=True)
    report['comparison']=dict(tag=worst['tag'],peak_note=max(worst['notes'],key=lambda n:n['peak']),
                       monitor_gain_db=20*math.log10(gain),relative_error=rms(x-clipped)/rms(x),
                       normalized_error=rms(x/rms(x)-clipped/rms(clipped)))
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=[dict(study='Bass · fixed headroom vs clipping',
          name='Rebound',metrics=metrics,a='legacy/passage.wav',b='clipped/passage.wav',
          matched_a='matched/passage-A.wav',matched_b='matched/passage-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    print(report['comparison'], digest(out/'report.json'))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
