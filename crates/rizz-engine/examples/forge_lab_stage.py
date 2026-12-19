"""Compare the original Lantern seating to a wider, static balance using only its stems."""
import argparse
import json
import os
from pathlib import Path

from forge_lab_build import digest
from forge_lab_prism import write


def run(project, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, sosfilt
    from forge_lab_phase import stats
    from forge_lab_listen import build
    from forge_clock_match import match, loudness

    bar = 115200
    report = json.loads((project/'Render.json').read_bytes())
    if report['mix'] != '4815612e94db6901f08e9cc9a0168173f03664c8056c8b050c673978b7169c0b':
        raise ValueError('Expected original Lantern Sound')
    out.mkdir(mode=0o700)
    for folder in ('legacy', 'trial', 'matched'):
        (out/folder).mkdir()
    trace = dict(script=digest(Path(__file__)), render=digest(project/'Render.json'),
                 tails={}, kicks=[], mix={})
    # Seat chimes opposite the brush, away from the lead. Kick and bass stay put.
    pans = dict(Haze=-.36, Arcwire=.09, Beacon=.71, Brush=-.54, Fleck=.63)
    trace['trial_pan'] = pans
    original = np.zeros((33*bar, 2))
    wide = np.zeros_like(original)
    low = butter(4, 140, fs=48000, output='sos')
    high = butter(4, 600, btype='highpass', fs=48000, output='sos')
    low_parts = {}
    scores = {}
    for name, info in report['tracks'].items():
        path, = (project/'Stems').glob(f'??-{name}.wav')
        score = project/'Score'/(name+'.score.json')
        if digest(path) != info['stem'] or digest(score) != info['score']:
            raise ValueError('Substituted input: '+name)
        rate, x = wavfile.read(path, mmap=True)
        if rate != 48000 or x.shape != original.shape:
            raise ValueError(path)
        scores[name] = json.loads(score.read_bytes())[1]
        off = max(note[1] for note in scores[name])*30
        last = int(np.flatnonzero(x.any(axis=1))[-1])+1
        trace['tails'][name] = dict(off=off, last_exclusive=last, after_off_ms=(last-off)/48,
                                     silence_ms=(len(x)-last)/48)
        if name in ('Keel', 'Thump'):
            low_parts[name] = sosfilt(low, x.mean(axis=1))
        original += x
        before, after = info['pan'], pans.get(name, info['pan'])
        wide += x*np.sqrt([(1-after)/(1-before), (1+after)/(1+before)])
    raw = project/'Lantern Sound.wav'
    if digest(raw) != report['mix'] or not np.array_equal(wavfile.read(raw)[1], original.astype('float32')):
        raise ValueError('Stem reconstruction differs')
    # Interference relative to incoherent addition, not a loudness estimate.
    for on, _, _, _, lane in scores['Thump']:
        if lane != 1:
            continue
        start = on*30
        a, b = (low_parts[k][start:start+4800] for k in ('Keel', 'Thump'))
        root = next((k for t, end, k, _, _ in scores['Keel'] if t <= on < end), None)
        ratio = np.sum((a+b)**2)/(np.sum(a*a)+np.sum(b*b))
        trace['kicks'].append(dict(tick=on, key=root, interference_db=float(10*np.log10(ratio))))
    for label, mix in [('legacy',original), ('trial',wide)]:
        y = mix.astype('float32')
        wav = out/label/'stage.wav'
        wavfile.write(wav, 48000, y)
        lu, tp = loudness(wav)
        bass = sosfilt(low, mix, axis=0)
        air = sosfilt(high, mix, axis=0)
        def examine(a, b):
            s = slice(a*bar, b*bar)
            side = (air[s,0]-air[s,1])/2
            return dict(**stats(mix[s]), bass_loss=stats(bass[s])['mono_loss_db'],
                        high_side_ratio=float(np.sqrt(np.mean(side**2)/np.mean(air[s]**2))))
        trace['mix'][label] = dict(lufs=lu, dbtp=tp, wav=digest(wav), whole=examine(0,33),
                                   climax=examine(22,28), bars=[examine(i,i+1) for i in range(32)])
        if tp >= -1 or y[-4800:].any():
            raise ValueError('Inspect peak and release')
        # Listen from just before the high A to its resolution, without
        # embedding two full multichannel takes in a browser tab.
        clip = y[21*bar:29*bar].copy()
        clip[:480] *= np.linspace(0,1,480)[:,None]
        clip[-2400:] *= np.linspace(1,0,2400)[:,None]
        wavfile.write(out/label/'climax.wav',48000,clip)
    metrics = match(out,'climax',19.2,'trial',refine=True)
    write(out/'pairs.json',dict(pairs=[dict(study='Lantern Sound',name='Stereo seating',metrics=metrics,
          a='legacy/climax.wav', b='trial/climax.wav', matched_a='matched/climax-A.wav',
          matched_b='matched/climax-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    write(out/'report.json',trace)
    print('Kicks',len(trace['kicks']),min(trace['kicks'],key=lambda row:row['interference_db']))
    for name,row in trace['mix'].items():
        print(name,row['lufs'],row['dbtp'],row['climax'])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('project',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
