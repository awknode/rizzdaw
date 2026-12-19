"""Compare a held performance with and without pressure on the same v1 patch."""
import argparse
import json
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
    from forge_lab_phase import stats
    exe, trace = renderer(worker)
    recipe = HERE/'lab/reedlight.patch.json'
    patch = json.loads(recipe.read_bytes())
    out = out.resolve()
    out.mkdir(mode=0o700)
    for sub in ('legacy', 'trial', 'matched'):
        (out/sub).mkdir()
    duration = 11520
    score = out/'phrase.json'
    chords = [(45,52,59,60), (41,52,57,60), (43,50,57,59)]
    notes = [(i*2880, i*2880+2640, k, 62+12*lane, lane)
             for i, keys in enumerate(chords) for lane,k in enumerate(keys)]
    write(score,[duration, notes])
    pressure = out/'pressure.json'
    write(pressure,[[0,0],[480,0],[1200,1],[1800,.95],[2460,0],[3360,0],
                    [3900,.65],[4450,.18],[4920,.9],[5400,0],[6240,0],
                    [6600,1],[7380,.85],[8280,0],[duration,0]])
    zero = out/'neutral.json'
    write(zero,[[0,0],[duration,0]])
    report = dict(worker=trace,source=digest(recipe),score=digest(score),pressure=digest(pressure),
                  analysis=digest(Path(__file__)),runs={})
    pairs=[]

    def play(tag, p, knots, block=127, keep=None, sequence=score):
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            path=Path(tmp)/'patch.json'
            write(path,p)
            wav = keep or Path(tmp)/'out.wav'
            cmd = [exe,path,sequence,'48000',str(block),wav,'120']
            if knots is not None:
                cmd.append(knots)
            row=json.loads(sp.check_output(cmd))
            hz,x=wavfile.read(wav)
            if hz!=48000 or x.shape!=(duration*25,2) or not np.isfinite(x).all() or row['pending']:
                raise ValueError(f'Invalid render or unfinished tail: {tag}')
            x=x.astype(float)
            row.update(stats(x),peak=float(abs(x).max()),pcm=digest(wav),block=block,
                       patch=digest(path),schedule=digest(sequence),lane=digest(knots) if knots else None)
            report['runs'][tag]=row
            return x

    def pair(name):
        metrics=match(out,name,6,'trial',refine=True)
        pairs.append(dict(study='Reedlight · pressure and vowel',name=name,metrics=metrics,
                          a=f'legacy/{name}.wav',b=f'trial/{name}.wav',
                          matched_a=f'matched/{name}-A.wav',matched_b=f'matched/{name}-B.wav'))

    dry=play('velocity',patch,zero,keep=out/'legacy/pressure.wav')
    wet=play('pressure',patch,pressure,keep=out/'trial/pressure.wav')
    for tag, reference, p, knots in [
            ('ordinary',dry,patch,None),('recall',wet,patch,pressure),
            ('unrouted',dry,dict(patch,route=patch['route'][:1]),pressure)]:
        if not np.array_equal(reference,play(tag,p,knots,511)):
            raise ValueError('Different control or partition: '+tag)
    if not np.array_equal(wet[:12000],dry[:12000]) or np.array_equal(wet,dry):
        raise ValueError('Unexpected pressure response')
    pair('pressure')
    def centroid(x):
        y=x[31800:41400].mean(axis=1)
        power=abs(np.fft.rfft(y*np.hanning(len(y))))**2
        return float(np.average(np.fft.rfftfreq(len(y),1/48000),weights=power))
    report['plateau_power_centroid_hz']=[centroid(x) for x in (dry,wet)]
    for slot in (2,3,4):
        variant=dict(patch,route=[r for r in patch['route'] if r['slot']!=slot])
        key=f'omit-{slot}'
        alt=play(key,variant,pressure)
        diff=float(np.linalg.norm(wet-alt)/np.linalg.norm(wet))
        if diff==0:
            raise ValueError('Ineffective route '+key)
        report['runs'][key]['relative_delta']=diff
    # Vowel is a static filter parameter, not one of the seven destinations.
    for sub,vowel in [('legacy',0.),('trial',1.)]:
        p=dict(patch,set={**patch['set'],'filter2.vowel':vowel})
        write(out/sub/'vowel.patch.json',p)
        v=play('vowel-'+sub,p,pressure,keep=out/sub/'vowel.wav')
        report['runs']['vowel-'+sub]['centroid_hz']=centroid(v)
    pair('vowel')
    for shift in (-5,0,5):
        for inversion in (0,1,2):
            schedule=out/f'chord-{shift}-{inversion}.json'
            write(schedule,[duration,[(t,u,key+shift+12*(lane<inversion),vel,lane)
                                       for t,u,key,vel,lane in notes]])
            a=play(schedule.stem,patch,pressure,sequence=schedule)
            b=play(schedule.stem+'-repeat',patch,pressure,511,sequence=schedule)
            if not np.array_equal(a,b):
                raise ValueError(f'Non-repeating stack: {schedule}')
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=pairs))
    build(out/'pairs.json',out/'Listen.html')
    print(report['plateau_power_centroid_hz'], len(report['runs']), digest(out/'report.json'))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
