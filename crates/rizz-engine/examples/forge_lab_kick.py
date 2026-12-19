"""Lantern Sound: keep the click on the beat, vary only the coincident G1 body."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp

from forge_lab_build import digest, EXE
from forge_lab_prism import write


def rates(worker, project, out, trial):
    """Hold the 48 kHz score edit fixed, then render natively at two other rates."""
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, sosfilt

    manifest = project/'Render.json'
    if digest(manifest) != '3cf0e6501940df2d65769cab4084ab20f115d33ee3bb01b3e26daf22ec51a2b7':
        raise ValueError('Expected Lantern Sound 01')
    meta = json.loads(manifest.read_bytes())
    exe = worker.resolve()/EXE
    revised = trial/'Thump.score.json'
    if (digest(exe)!=meta['worker']['binary'] or
            digest(revised)!='896f59679f52c13dad22214b6884f1ca4806cb6e9407263fbc898e582fd34031'):
        raise ValueError('Changed renderer or four-tick edit')
    out.mkdir(mode=0o700)
    times = (30720,61440,76800,99840,101760)
    report = dict(script=digest(Path(__file__)),worker=digest(exe),manifest=digest(manifest),
                  trial=digest(revised),times=times,runs={},checks={})
    for hz in (48000,44100,96000):
        sos = butter(4,140,fs=hz,output='sos')
        def window(tick):
            start = tick*hz//1600
            return slice(start,start+hz//10)
        bands = {}
        for label in ('Keel','Thump','edited'):
            part = 'Thump' if label=='edited' else label
            info = meta['tracks'][part]
            patch = project/'Score'/(part+'.patch.json')
            seq = project/'Score'/(part+'.score.json')
            if digest(patch)!=info['patch'] or digest(seq)!=info['score'] or info['pan']!=0:
                raise ValueError(part)
            if label=='edited':
                seq = revised
            key = f'{label}-{hz}'
            if hz==48000:
                if label=='edited':
                    path = trial/'Thump.score.wav'
                    if digest(path)!='226d45ed4e4bd65a6749eeb6a6dfa2599f1f5440d65db85f08373b9a65258d0e':
                        raise ValueError('Substituted trial')
                else:
                    path, = (project/'Stems').glob('??-'+part+'.wav')
                    if digest(path)!=info['stem']:
                        raise ValueError('Substituted stem')
            else:
                path = out/(key+'.wav')
                row = json.loads(sp.check_output([exe,patch,seq,str(hz),'511',path,'100']))
                if row['allocations'] or row['pending']:
                    raise ValueError(key)
                report['runs'][key]=dict(row,wav=digest(path),score=digest(seq))
            rate,x = wavfile.read(path,mmap=True)
            if rate!=hz or x.shape!=(hz*396//5,2) or x[-hz//10:].any() or not np.isfinite(x).all():
                raise ValueError(key)
            # The reference used continuous bass filtering and a fresh kick
            # filter on each hit. One second of lead-in suffices for the IIR;
            # require reproduction of all original measurements below.
            bands[label]=[]
            for t in times:
                sl=window(t)
                pre=hz if part=='Keel' else 0
                take=x[sl.start-pre:sl.stop]
                if hz!=48000 or label=='edited':
                    take=(take.astype(float)*info['gain']).astype('float32')
                bands[label].append(sosfilt(sos,take.mean(axis=1))[pre:])
        findings=[]
        for i,a in enumerate(bands['Keel']):
            def delta(b):
                return float(10*np.log10(np.sum((a+b)**2)/(np.sum(a*a)+np.sum(b*b))))
            findings.append([delta(bands[k][i]) for k in ('Thump','edited')])
        if hz==48000 and not np.allclose(findings,json.loads((trial/'report.json').read_bytes())['checks'],
                                          atol=1e-8,rtol=0):
            raise ValueError('48 kHz comparison did not reconstruct')
        report['checks'][hz]=findings
        print(hz, np.round(findings,3).tolist(), flush=True)
    write(out/'report.json',report)


def run(worker, project, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, sosfilt
    from forge_clock_match import loudness, match
    from forge_lab_listen import build
    from forge_lab_phase import stats

    meta = json.loads((project/'Render.json').read_bytes())
    exe = worker.resolve()/EXE
    if (digest(exe) != meta['worker']['binary'] or
            digest(exe) != '38be626605c46b0778d699e9eae5455ebf5b37c55d21c45b2f1c0c6be89a4009'):
        raise ValueError('Use the archived Lantern worker for this trial')
    def read(path, key):
        if digest(path) != key:
            raise ValueError(f'Unexpected input {path}')
        return path
    def notes(part):
        return json.loads(read(project/'Score'/(part+'.score.json'),meta['tracks'][part]['score']).read_bytes())[1]
    def stem(name):
        path, = (project/'Stems').glob('??-'+name+'.wav')
        return wavfile.read(read(path,meta['tracks'][name]['stem']),mmap=True)[1]
    out.mkdir(mode=0o700)
    for folder in ('legacy','trial','matched'):
        (out/folder).mkdir()
    patch = read(project/'Score/Thump.patch.json',meta['tracks']['Thump']['patch'])
    clicks = {a for a,_,_,_,lane in notes('Thump') if lane==1}
    times = sorted({a for a,_,k,_,_ in notes('Keel') if k==31} & clicks)
    if len(times) != 5:
        raise ValueError('Expected five G1 collisions')
    gain = meta['tracks']['Thump']['gain']
    bass = stem('Keel')
    original = stem('Thump')
    baseline = wavfile.read(read(project/'Lantern Sound.wav',meta['mix']),mmap=True)[1]
    sos = butter(4,140,fs=48000,output='sos')
    filtered = sosfilt(sos,bass.mean(axis=1))
    trace = dict(script=digest(Path(__file__)),worker=digest(exe),render=digest(project/'Render.json'),
                 times=times,runs={},sweep={})

    def render(label,events,end,block):
        seq = out/(label+'.json')
        wav = out/(label+'.wav')
        write(seq,[end,sorted(events)])
        row = json.loads(sp.check_output([exe,patch,seq,'48000',str(block),wav,'100']))
        rate, x = wavfile.read(wav)
        if (rate != 48000 or x.shape != (end*30,2) or row['pending'] or row['allocations']
                or not np.isfinite(x).all() or x[-4800:].any()):
            raise ValueError(label)
        trace['runs'][label] = dict(row,wav=digest(wav),score=digest(seq))
        return (x.astype(float)*gain).astype('float32')

    # Sweep one downbeat at its original velocity. Fix the body duration,
    # pitch, velocity, patch and gain. Reserve the other four for validation.
    def interference(a,b):
        return float(10*np.log10(np.sum((a+b)**2)/(np.sum(a*a)+np.sum(b*b))))
    train = times[0]*30
    probe = []
    for i,d in enumerate(range(0,29,2)):
        t = i*960
        probe.extend([[t,t+24,55,113,1],[t+d,t+d+420,31,113,0]])
    shots = render('offsets',probe,15*960,127)
    for i,d in enumerate(range(0,29,2)):
        hit = shots[i*28800:(i+1)*28800]
        if d==12 and not np.array_equal(hit,original[train:train+28800]):
            raise ValueError('Isolated hit does not reconstruct the song')
        ratio = interference(filtered[train:train+4800],sosfilt(sos,hit.mean(axis=1))[:4800])
        trace['sweep'][d] = ratio
    # First small edit that gets within 1 dB of incoherent addition. Avoid
    # optimizing for maximum correlated level, which over-accentuates G1.
    selected = min((d for d,x in trace['sweep'].items() if abs(x)<1),key=lambda d:(abs(d-12),d))
    trace['body_ticks'] = selected
    events = notes('Thump')
    for note in events:
        if note[4]==0 and note[0]-12 in times:
            note[0] += selected-12
            note[1] += selected-12
    revised = render('Thump.score',events,126720,511)
    changed = np.any(original!=revised,axis=1)
    trace['checks'] = []
    for tick in times:
        start = tick*30
        sl = slice(start,start+4800)
        changed[start:start+14400] = False
        row = [interference(filtered[sl],sosfilt(sos,take[sl].mean(axis=1))) for take in (original,revised)]
        if abs(row[1]) >= abs(row[0]):
            raise ValueError(f'No improvement at {tick}')
        trace['checks'].append(row)
    if changed.any():
        raise ValueError('Changes outside the five hits')
    trial = np.zeros_like(baseline,dtype=float)
    for part in meta['tracks']:
        trial += revised if part=='Thump' else stem(part)
    trial = trial.astype('float32')
    path = out/'trial'/'full.wav'
    wavfile.write(path,48000,trial)
    trace.update(levels=loudness(path),mix=digest(path),**stats(trial.astype(float)))
    if trace['levels'][1] >= -1.5 or trial[-4800:].any():
        raise ValueError('Inspect headroom or tail')
    for arm,x in [('legacy',baseline),('trial',trial)]:
        clip = x[25*115200:29*115200].copy()
        clip[:480] *= np.linspace(0,1,480)[:,None]
        clip[-2400:] *= np.linspace(1,0,2400)[:,None]
        wavfile.write(out/arm/'body.wav',48000,clip)
    metrics = match(out,'body',9.6,'trial',refine=True)
    write(out/'pairs.json',dict(pairs=[dict(study='Lantern Sound',name='G1 kick placement',metrics=metrics,
          a='legacy/body.wav',b='trial/body.wav',matched_a='matched/body-A.wav',matched_b='matched/body-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    write(out/'report.json',trace)
    print(selected,trace['checks'],trace['levels'],trace['mono_loss_db'])


if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('worker','project','out'):
        parser.add_argument(name,type=Path)
    parser.add_argument('--trial',type=Path,help='Check 44.1/96 kHz using the completed 48 kHz comparison')
    args = vars(parser.parse_args())
    if args['trial'] is None:
        del args['trial']
        run(**args)
    else:
        rates(**args)
