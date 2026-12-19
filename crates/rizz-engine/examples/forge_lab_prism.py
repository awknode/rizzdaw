"""A private 120 BPM articulation study, using the stock Forge score renderer."""
import copy
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_build import BASE, HERE, EXE, digest


def renderer(worker):
    trace = json.loads((worker/'build.json').read_bytes())
    exe = worker.resolve()/EXE
    if (trace['backend'] != 'phrase' or trace['source'] != BASE
            or trace['binary'] != digest(exe)
            or trace['harness'] != {'lab/phrase.rs':digest(HERE/'lab/phrase.rs')}):
        raise ValueError('Stale phrase worker')
    return exe, trace


def write(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False)+'\n')


def describe(audio, hz):
    import numpy as np
    from scipy.signal import butter, sosfilt
    mono = audio.mean(axis=1)
    side = (audio[:,0]-audio[:,1])/2
    def rms(x):
        return float(np.mean(x*x)**.5)
    def fold(x):
        return float(20*np.log10(rms(x.mean(axis=1))/rms(x)))
    def centroid(x):
        mag = abs(np.fft.rfft(x*np.hanning(len(x))))
        return float(np.average(np.fft.rfftfreq(len(x), 1/hz), weights=mag))
    bass = sosfilt(butter(4,120,fs=hz,output='sos'),audio,axis=0)
    return dict(rms=rms(audio),peak=float(np.max(abs(audio))),fold_db=fold(audio),
                bass_fold_db=fold(bass),side_rms=rms(side),
                correlation=float(np.corrcoef(audio.T)[0,1]),
                centroid_hz=centroid(mono),end_peak=float(abs(audio[-hz//10:]).max()),
                stages_hz=[centroid(mono[int(hz*t):int(hz*(t+.14))]) for t in (.06,.31,.56,.81)])


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS']=os.environ['OMP_NUM_THREADS']='1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    exe, trace=renderer(worker)
    out=out.resolve()
    out.mkdir(mode=0o700)
    patch=json.loads((HERE/'lab/prism.patch.json').read_bytes())
    trace['recipe']=digest(HERE/'lab/prism.patch.json')
    trace['analysis']=digest(Path(__file__))
    write(out/'inputs.json',trace)
    for d in ('legacy','prism','matched','variants'):
        (out/d).mkdir()
    # Same D, then an offbeat climbing answer over the Dm–Bb–C movement.
    phrase=[19200,[(0,1920,50,36,0),(2880,4800,50,115,0),
                   (5760,7440,38,93,0),(6240,7200,57,49,1),(6720,7680,65,108,2),
                   (7680,9600,34,90,0),(7920,8640,53,64,1),(8640,9600,60,112,1),
                   (9600,11400,36,88,0),(10080,10560,55,58,1),(10560,11520,64,103,1),
                   (11520,14880,38,97,0),(12000,13920,57,61,1),(12480,14640,65,108,2)]]
    tests={'phrase':phrase,'soft':[5760,[(0,1920,50,36,0)]],
           'accent':[5760,[(0,1920,50,115,0)]]}
    variants={'prism':patch,'legacy':dict(patch,route=[])}
    for i,r in enumerate(patch['route']):
        trial=copy.deepcopy(patch)
        trial['route'].pop(i)
        variants['omit-'+str(r['slot'])]=trial
    for label,recipe in variants.items():
        write(out/'variants'/(label+'.json'),recipe)
    def render(label,name,hz,block,path):
        row=json.loads(sp.check_output([exe,out/'variants'/(label+'.json'),out/(name+'.json'),
                                        str(hz),str(block),path]))
        rate,samples=wavfile.read(path)
        if rate!=hz or samples.shape!=(tests[name][0]*hz//1920,2) or not np.isfinite(samples).all():
            raise ValueError('Invalid phrase render')
        row.update(sha256=digest(path),block=block,hz=hz)
        return samples.astype(float),row
    report={}
    pairs=[]
    for name,sequence in tests.items():
        write(out/(name+'.json'),sequence)
        report[name]={}
        for label in ('prism','legacy'):
            audio,row=render(label,name,48000,127,out/label/(name+'.wav'))
            with tempfile.TemporaryDirectory(dir=out) as tmp:
                again,repeat=render(label,name,48000,511,Path(tmp)/'recall.wav')
            if not np.array_equal(again,audio) or row['sha256']!=repeat['sha256']:
                raise ValueError('Different partition/reload')
            metrics=describe(audio,48000)
            report[name][label]=dict(raw=metrics,runs=[row,repeat])
            if label=='prism':
                ref=audio
            else:
                report[name]['route_rms_ratio']=float(np.linalg.norm(audio-ref)/np.linalg.norm(audio))
        if name!='phrase':
            for key in ('omit-1','omit-2','omit-3'):
                with tempfile.TemporaryDirectory(dir=out) as tmp:
                    alt,rec=render(key,name,48000,127,Path(tmp)/'ablate.wav')
                delta=float(np.linalg.norm(alt-ref)/np.linalg.norm(ref))
                if delta==0:
                    raise ValueError(f'Inactive {key}')
                report[name][key]=dict(relative_change=delta,run=rec)
        level=match(out,name,sequence[0]/1920,'prism')
        report[name]['comparison']=level
        pairs.append(dict(study='Prism · velocity and motion',name=name,metrics=level,
                          a=f'legacy/{name}.wav',b=f'prism/{name}.wav',
                          matched_a=f'matched/{name}-A.wav',matched_b=f'matched/{name}-B.wav'))
    if report['accent']['route_rms_ratio'] <= report['soft']['route_rms_ratio']:
        raise ValueError('No accent response beyond velocity gain')
    rates={}
    for hz in (44100,88200,96000):
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            x,a=render('prism','phrase',hz,64,Path(tmp)/'a.wav')
            y,b=render('prism','phrase',hz,256,Path(tmp)/'b.wav')
        if not np.array_equal(x,y):
            raise ValueError('Rate/partition mismatch')
        rates[hz]=dict(runs=[a,b],raw=describe(x,hz))
    report['rate_controls']=rates
    write(out/'results.json',report)
    write(out/'pairs.json',dict(pairs=pairs))
    build(out/'pairs.json',out/'Listen.html')
    for key in tests:
        print(key,report[key]['route_rms_ratio'],report[key]['prism']['raw'])
