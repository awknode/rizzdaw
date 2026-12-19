"""Fixed-rate sine motion: compensate the measured level modulation in a new patch."""
import argparse
import cmath
import json
import math
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import renderer, write, digest


def design(freq, hz, depth=.12):
    # A continuously changing target restarts the 5 ms ramp at its first step.
    # Invert only this one frequency. Flat portions and arbitrary gestures do
    # not satisfy the recurrence and must not be treated this way.
    n = (hz+100)//200
    inverse = n - (n-1)*cmath.exp(-2j*math.pi*freq/hz)
    amount = depth*abs(inverse)
    if amount > .4:
        raise ValueError('No available headroom about the fixed 0.4 level')
    return amount,cmath.phase(inverse)/(2*math.pi)


def run(worker, out):
    os.environ['OMP_NUM_THREADS']=os.environ['OPENBLAS_NUM_THREADS']='1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    out=out.resolve()
    out.mkdir(mode=0o700)
    for folder in ('legacy','trial','matched'):
        (out/folder).mkdir()
    exe, trace = renderer(worker)
    hold = out/'hold.json'
    write(hold,[5760,[[0,4800,69,102,0]]])
    riff = out/'riff.json'
    write(riff,[7680,[[i*480,i*480+gate,key,velocity,i%2] for i,(gate,key,velocity) in enumerate([
        (900,45,90),(300,57,73),(420,55,81),(240,48,59),(750,52,97),(340,60,89),
        (440,57,108),(390,52,82),(720,43,84),(240,55,65),(460,59,110),(900,45,101)])]])
    rows=[]
    for rate in (4,32,80):
        amount,lead=design(rate,48000)
        for name,depth,phase in [('legacy',.12,0.),('trial',amount,lead)]:
            patch=out/name/f'{rate}.patch.json'
            write(patch,dict(version=1,set={
                'osc1.table':'Basic','osc1.pos':0.,'osc1.level':.4,'osc1.unison':1,
                'osc1.random':0.,'osc2.level':0.,'filter1.mode':'off','filter2.mode':'off',
                'env1.attack':.0002,'env1.decay':.2,'env1.sustain':1.,'env1.release':.35,
                'lfo1.sync':'free','lfo1.bipolar':True,'lfo1.shape':'sine','lfo1.origin':'note',
                'lfo1.rate':math.log(rate/(.02 if rate==80 else .01),4000),
                'lfo1.fine':1. if rate==80 else .5,'lfo1.phase':phase},
                route=[dict(slot=1,source='lfo1',dest='osc1.level',depth=depth)]))
            # The same saved recipe is reopened across all rates.
            for hz in (44100,48000,88200,96000):
                with tempfile.TemporaryDirectory(dir=out) as tmp:
                    wav=Path(tmp)/'tone.wav'
                    timing=json.loads(sp.check_output([exe,patch,hold,str(hz),'127',wav]))
                    actual,x=wavfile.read(wav)
                    if actual!=hz or not np.array_equal(x[:,0],x[:,1]):
                        raise ValueError('Invalid mono calibration')
                    bins=np.fft.rfft(x[hz//2:5*hz//2,0].astype(float))
                    side=bins[2*(440+rate)]/bins[880]
                    gain=20*math.log10(abs(side)/.15)
                    lag=math.degrees(cmath.phase(side*1j))
                    rows.append(dict(rate=rate,variant=name,hz=hz,depth=depth,lead=phase,
                                     gain_error_db=gain,phase_deg=lag,sha256=digest(wav),timing=timing))
            if rate==80:
                path=out/name/'focus.wav'
                sp.run([exe,patch,riff,'48000','127',path],check=True,stdout=sp.PIPE)
    write(out/'report.json',dict(worker=trace,rows=rows,script=digest(Path(__file__))))
    if any(not math.isfinite(row['gain_error_db']) or not math.isfinite(row['phase_deg']) or
           abs(row['gain_error_db']) > .05 or abs(row['phase_deg']) > .5
           for row in rows if row['variant']=='trial'):
        raise ValueError('Fixed-rate motion outside calibration tolerance')
    for row in rows:
        if row['hz']==48000:
            print(row['rate'],row['variant'],round(row['gain_error_db'],4),round(row['phase_deg'],3))
    metrics=match(out,'focus',4,'trial',refine=True)
    write(out/'pairs.json',dict(pairs=[dict(study='Focus · 80 Hz',name='A minor pulse',
          metrics=metrics,a='legacy/focus.wav',b='trial/focus.wav',
          matched_a='matched/focus-A.wav',matched_b='matched/focus-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
