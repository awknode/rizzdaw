"""Lantern Sound: voice Beacon around Arcwire's sustained pitches at fixed gain."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp

from forge_lab_build import EXE, digest
from forge_lab_prism import write


def run(worker, project, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import loudness, match
    from forge_lab_listen import build
    from forge_lab_phase import stats

    meta = json.loads((project/'Render.json').read_bytes())
    exe = worker.resolve()/EXE
    if (digest(exe) != meta['worker']['binary'] or
            digest(exe) != '38be626605c46b0778d699e9eae5455ebf5b37c55d21c45b2f1c0c6be89a4009'):
        raise ValueError('Expected original Lantern worker')
    def verified(path, key):
        if digest(path) != key:
            raise ValueError(path)
        return path
    def notes(name):
        path = project/'Score'/(name+'.score.json')
        return json.loads(verified(path,meta['tracks'][name]['score']).read_bytes())[1]
    def stem(name):
        path, = (project/'Stems').glob('??-'+name+'.wav')
        return wavfile.read(verified(path,meta['tracks'][name]['stem']),mmap=True)[1]
    out.mkdir(mode=0o700)
    for name in ('legacy','trial','matched'):
        (out/name).mkdir()
    info = meta['tracks']['Beacon']
    patch = verified(project/'Score/Beacon.patch.json',info['patch'])
    lead = notes('Arcwire')
    bell = notes('Beacon')
    # Chime onsets at most 60 ms before a lead or during it, within one semitone.
    selected = [(i,k) for i,(t,_,key,_,_) in enumerate(bell)
                for a,b,k,_,_ in lead if a-96 <= t < b and abs(key-k) <= 1]
    if len(set(i for i,_ in selected)) != 15 or len(selected)!=15:
        raise ValueError('Unexpected melody')
    trace = dict(worker=digest(exe),render=digest(project/'Render.json'),script=digest(Path(__file__)),
                 selected=selected,runs={},metrics={})
    original = stem('Beacon')
    air = stem('Arcwire')
    base = wavfile.read(verified(project/'Lantern Sound.wav',meta['mix']),mmap=True)[1]
    window = np.hanning(4800)
    def measure(x):
        rows = []
        for i,k in selected:
            onset = bell[i][0]*30
            sl = slice(onset,onset+4800)
            # Compare equal 100 ms windows around the lead fundamental, allowing
            # +/- one semitone. This is spectral overlap, not listening preference.
            hz = 440*2**((k-69)/12)
            band = slice(int(hz/10*.93),int(hz/10*1.07)+1)
            def power(samples):
                return np.sum(abs(np.fft.rfft(samples[sl].mean(axis=1)*window)[band])**2)
            rows.append(10*np.log10(power(x)/power(air)))
        return float(np.median(rows))
    def clip(name,x):
        excerpt = x[22*115200:26*115200].copy()
        excerpt[:480] *= np.linspace(0,1,480)[:,None]
        excerpt[-2400:] *= np.linspace(1,0,2400)[:,None]
        wavfile.write(out/name/'chime.wav',48000,excerpt)
    trace['metrics']['original'] = dict(band_db=measure(original))
    clip('legacy',base)
    pairs=[]
    for label in ('octave','touch'):
        events = notes('Beacon')
        for i,_ in selected:
            if label=='octave':
                events[i][2] += 12
            else:
                events[i][3] = round(events[i][3]*.68)
        seq = out/(label+'.score.json')
        path = out/(label+'.wav')
        write(seq,[126720,events])
        row = json.loads(sp.check_output([exe,patch,seq,'48000','511',path,'100']))
        rate,x = wavfile.read(path)
        if (rate!=48000 or x.shape!=original.shape or not np.isfinite(x).all()
                or x[-4800:].any() or row['allocations'] or row['pending']):
            raise ValueError(label)
        trace['runs'][label]=dict(row,sequence=digest(seq),raw=digest(path))
        pan=info['pan']
        x=(x.astype(float)*info['gain']*np.sqrt([1-pan,1+pan])).astype('float32')
        start=events[selected[0][0]][0]*30
        if not np.array_equal(x[:start],original[:start]):
            raise ValueError('Unedited opening changed')
        mix = np.zeros_like(base,dtype=float)
        for name in meta['tracks']:
            mix += x if name=='Beacon' else stem(name)
        song = out/(label+'-mix.wav')
        wavfile.write(song,48000,mix.astype('float32'))
        levels = loudness(song)
        if levels[1] > -1.5:
            raise ValueError('Inspect headroom')
        trace['metrics'][label] = dict(levels=levels,band_db=measure(x),mix=digest(song),**stats(mix))
        clip('trial',mix.astype('float32'))
        for sub in ('legacy','trial'):
            (out/sub/(label+'.wav')).write_bytes((out/sub/'chime.wav').read_bytes())
        metrics=match(out,label,9.6,'trial',refine=True)
        pairs.append(dict(study='Lantern Sound',name='Beacon '+label,metrics=metrics,
             a='legacy/'+label+'.wav',b='trial/'+label+'.wav',
             matched_a='matched/'+label+'-A.wav',matched_b='matched/'+label+'-B.wav'))
    write(out/'report.json',trace)
    write(out/'pairs.json',dict(pairs=pairs))
    build(out/'pairs.json',out/'Listen.html')
    print(trace['metrics'])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','project','out'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
