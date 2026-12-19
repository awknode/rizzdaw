"""Measure Haze's release overlap without changing the final chord or patch."""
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
    from forge_lab_phase import stats
    from forge_clock_match import loudness, match
    from forge_lab_listen import build

    manifest = project/'Render.json'
    doc = json.loads(manifest.read_bytes())
    part = doc['tracks']['Haze']
    exe = worker.resolve()/EXE
    patch = project/'Score/Haze.patch.json'
    seq = project/'Score/Haze.score.json'
    stem = project/'Stems/02-Haze.wav'
    song = project/'Lantern Sound.wav'
    if (digest(manifest) != '3cf0e6501940df2d65769cab4084ab20f115d33ee3bb01b3e26daf22ec51a2b7'
            or digest(exe)!=doc['worker']['binary'] or digest(seq)!=part['score']
            or digest(patch)!=part['patch'] or digest(stem)!=part['stem'] or digest(song)!=doc['mix']):
        raise ValueError('Expected original Lantern project and worker')
    out.mkdir(mode=0o700)
    end, notes = json.loads(seq.read_bytes())
    report = dict(worker=digest(exe),script=digest(Path(__file__)),project=digest(manifest),
                  changes=[],renders={})
    bar = 3840
    base = wavfile.read(stem,mmap=True)[1]
    pan = part['pan']
    def take(label, events):
        sequence, wave = out/(label+'.json'), out/(label+'.wav')
        write(sequence,[end,events])
        row = json.loads(sp.check_output([exe,patch,sequence,'48000','511',wave,'100']))
        rate,x = wavfile.read(wave)
        if (rate!=48000 or x.shape!=base.shape or row['allocations'] or row['pending']
                or not np.isfinite(x).all() or x[-4800:].any()):
            raise ValueError('Invalid stem '+label)
        report['renders'][label] = dict(row,score=digest(sequence),wav=digest(wave))
        return (x.astype(float)*part['gain']*np.sqrt([1-pan,1+pan])).astype('float32')

    # Shorten only chords preceding section entries; keep the ending intact.
    entries = (5,13,19,23,29)
    edited = [row.copy() for row in notes]
    for row in edited:
        if row[0]//bar+2 in entries:
            row[1] -= 240
    trial = take('Haze.score',edited)
    if not np.array_equal(base[:3*bar*30],trial[:3*bar*30]):
        raise ValueError('Opening changed')
    report['ending_exact'] = bool(np.array_equal(base[31*bar*30:],trial[31*bar*30:]))
    # The slot immediately before each new chord contains only the previous
    # release. Report the first 100 ms of the combined signal separately.
    def db(x):
        return float(10*np.log10(max(float(np.mean(x.astype(float)**2)),1e-16)))
    for num in entries:
        t=(num-1)*bar*30
        report['changes'].append(dict(bar=num, before_db=[db(x[t-4800:t]) for x in (base,trial)],
               after_db=[db(x[t:t+4800]) for x in (base,trial)],
               settled_exact=bool(np.array_equal(base[t+48000:t+96000],trial[t+48000:t+96000]))))
    mix = np.zeros_like(base,dtype=float)
    for name,info in doc['tracks'].items():
        path, = (project/'Stems').glob('??-'+name+'.wav')
        if digest(path)!=info['stem']:
            raise ValueError(name)
        mix += trial if name=='Haze' else wavfile.read(path,mmap=True)[1]
    full = out/'mix.wav'
    wavfile.write(full,48000,mix.astype('float32'))
    report.update(levels=loudness(full),stats=stats(mix),mix=digest(full))
    write(out/'report.json',report)
    if not report['ending_exact'] or report['levels'][1]>=-1.5:
        raise ValueError('Inspect ending or peak')
    for name in ('legacy','trial','matched'):
        (out/name).mkdir()
    for label,path in [('legacy',song),('trial',full)]:
        x=wavfile.read(path,mmap=True)[1][20*bar*30:24*bar*30].copy()
        x[:480]*=np.linspace(0,1,480)[:,None]
        x[-2400:]*=np.linspace(1,0,2400)[:,None]
        wavfile.write(out/label/'lift.wav',48000,x)
    metrics=match(out,'lift',9.6,'trial',refine=True)
    write(out/'pairs.json',dict(pairs=[dict(name='Lift',study='Lantern Sound',metrics=metrics,
                a='legacy/lift.wav',b='trial/lift.wav',matched_a='matched/lift-A.wav',matched_b='matched/lift-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    print(report['levels'],[(r['bar'],round(r['before_db'][1]-r['before_db'][0],2),r['settled_exact']) for r in report['changes']])


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','project','out'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
