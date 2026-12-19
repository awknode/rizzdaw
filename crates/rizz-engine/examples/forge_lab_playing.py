"""Prism tuning, Low Tide pickup placement and envelope overlap on the score node."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import renderer, HERE, write, digest
from forge_lab_stems import check_reference, REFERENCE


def fundamental(x, hz):
    """Composite mono phase; a unison lane's pitch cannot be inferred from it."""
    import numpy as np
    from scipy.signal import butter, sosfiltfilt
    from forge_lab_phase import stats
    mono=x.mean(axis=1)
    shifted=mono*np.exp(-2j*np.pi*hz*np.arange(len(mono))/48000)
    z=sosfiltfilt(butter(4,5,fs=48000,output='sos'),shifted)[24000:216000:48]
    phase=np.unwrap(np.angle(z))
    slope=np.polyfit(np.arange(len(z))/1000,phase,1)[0]
    lo,hi=np.percentile(abs(z),[5,95])
    return dict(fold=stats(x),beat_span_db=float(20*np.log10(hi/lo)),
                low_to_median_db=float(20*np.log10(lo/np.median(abs(z)))),
                composite_cents=float(1200*np.log2(1+slope/(2*np.pi*hz))))


def run(worker, reference, out, report_sha=REFERENCE, registers=False):
    os.environ['OPENBLAS_NUM_THREADS']=os.environ['OMP_NUM_THREADS']='1'
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, sosfiltfilt
    from forge_clock_match import match
    from forge_lab_listen import build

    exe,trace=renderer(worker)
    if not registers:
        doc,stems=check_reference(reference,report_sha)
    out=out.resolve()
    out.mkdir(mode=0o700)
    for name in ('legacy','trial','matched'):
        (out/name).mkdir()
    report=dict(worker=trace,reference=report_sha,script=digest(Path(__file__)),
                runs={},tuning={},curves={},pickup={})
    pairs=[]

    def play(name,patch,notes):
        recipe=out/(name+'.patch.json')
        seq=out/(name+'.score.json')
        write(recipe,patch)
        write(seq,[11520,notes])
        wav=out/(name+'.wav')
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for n,f in [(127,wav),(511,Path(tmp)/'repeat.wav')]:
                row=json.loads(sp.check_output([exe,recipe,seq,'48000',str(n),f]))
                if row['pending'] or row['allocations'] or digest(f)!=digest(wav):
                    raise ValueError('Invalid repeat: '+name)
                report['runs'][name+str(n)]=dict(**row,recipe=digest(recipe),score=digest(seq),pcm=digest(f))
        rate,x=wavfile.read(wav)
        if rate!=48000 or x.shape!=(288000,2) or not np.isfinite(x).all() or x[-4800:].any():
            raise ValueError('Invalid take: '+name)
        return x.astype(float)

    def pair(key,x,y):
        for arm,take in [('legacy',x),('trial',y)]:
            if abs(take).max()>=1:
                raise ValueError('Over-range listening pair')
            wavfile.write(out/arm/(key+'.wav'),48000,take.astype('float32'))
        metrics=match(out,key,len(x)/48000,'trial',refine=True)
        pairs.append(dict(name=key,study='Playing studies',metrics=metrics,
                          a=f'legacy/{key}.wav',b=f'trial/{key}.wav',
                          matched_a=f'matched/{key}-A.wav',matched_b=f'matched/{key}-B.wav'))

    prism=json.loads((HERE/'lab/prism.patch.json').read_bytes())
    pitched={}
    for name,stack,detune,scatter,spread in [('original',1,0.,0.,0.),('stack',3,0.,0.,0.),
            ('detune',3,.085,0.,0.),('wide',3,.085,0.,1.),('scatter',3,.085,.7,1.)]:
        patch=prism if name=='original' else dict(prism,set={**prism['set'],'osc1.unison':stack,
              'osc1.blend':.65,'osc1.spread':spread,'osc1.random':scatter,'osc1.detune':detune})
        if registers:
            for key,hz in [(45,110),(57,220)]:
                cell=f'{name}-{key}'
                x=play(cell,patch,[[0,9360,key,100,0]])
                report['tuning'][cell]=fundamental(x,hz)
                pitched[cell]=x
            continue
        x=play(name,patch,[[0,9360,33,100,0]])
        pitched[name]=x
        report['tuning'][name]=fundamental(x,55)
    if registers:
        report.pop('reference')
        for key in (45,57):
            pair(f'Prism {key}',pitched[f'original-{key}'],pitched[f'scatter-{key}'])
        write(out/'pairs.json',dict(pairs=pairs))
        write(out/'report.json',report)
        build(out/'pairs.json',out/'Listen.html')
        return
    pair('Prism spread',pitched['original'],pitched['scatter'])

    breath=json.loads((HERE/'lab/breath.patch.json').read_bytes())
    tail={}
    chord=[[0,3840,k,87,i] for i,k in enumerate([45,52,59,60])]
    answer=[[4320,7680,k,92,i+4] for i,k in enumerate([41,48,55,64])]
    for curve in (.25,.5,.75):
        patch=dict(breath,set={**breath['set'],'env1.release_curve':curve})
        solo=play(f'solo{curve}',patch,chord)
        both=play(f'overlap{curve}',patch,chord+answer)
        tail[curve]=both
        if not np.array_equal(solo[:108000],both[:108000]):
            raise ValueError('Changed before second strike')
        env=solo[96000:168000]
        energy=np.cumsum(np.mean(env**2,axis=1))
        sl=slice(108000,112800)
        report['curves'][curve]=dict(half_energy_ms=float(np.searchsorted(energy,energy[-1]*.5)/48),
                last=int(np.flatnonzero(env.any(axis=1))[-1]),
                tail_vs_new_db=float(20*np.log10(np.linalg.norm(solo[sl])/np.linalg.norm(both[sl]-solo[sl]))))
    pair('Release shape',tail[.25],tail[.75])

    def stem(name):
        return wavfile.read(stems[name]['wav'])[1].astype(float)*doc['runs'][name+'-127']['gain']

    bass=stem('prism-legacy')
    lead=stem('crosswind-played')
    # Original first note starts on sixteenth 6, second starts at 10.
    # Keep the first gesture intact through its off, taper just the detached
    # tail before note two. Move it relative to the bass attack on step 10.
    voice=lead[6*7200:10*7200].copy()
    voice[-480:]*=np.linspace(1,0,480)[:,None]
    focus=butter(4,(250,3000),btype='bandpass',fs=48000,output='sos')
    anchor=72000
    mixes={}
    for delta in (-45,0,45):
        start=anchor+48*delta
        moved=np.zeros_like(bass[:144000])
        moved[start:start+len(voice)]=voice
        base=bass[:len(moved)]
        sl=slice(start,start+3840)
        ratio=np.linalg.norm(sosfiltfilt(focus,moved,axis=0)[sl])/np.linalg.norm(sosfiltfilt(focus,base,axis=0)[sl])
        report['pickup'][delta]=dict(lead_to_bass_db=float(20*np.log10(ratio)),peak=float(abs((base+moved)[sl]).max()))
        mix=base+moved
        mix[-2400:]*=np.linspace(1,0,2400)[:,None]
        mixes[delta]=mix
    pair('Early and late',mixes[-45],mixes[45])
    write(out/'pairs.json',dict(pairs=pairs))
    write(out/'report.json',report)
    build(out/'pairs.json',out/'Listen.html')
    print([(key,v['beat_span_db'],v['composite_cents']) for key,v in report['tuning'].items()])
    print(report['curves'],report['pickup'])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','reference','out'):
        parser.add_argument(name,type=Path)
    parser.add_argument('--report-sha',default=REFERENCE)
    parser.add_argument('--registers',action='store_true',help='Only the A2 and A3 controls; reference unused')
    run(**vars(parser.parse_args()))
