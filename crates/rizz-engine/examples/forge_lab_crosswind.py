"""Crosswind: a centered strike and a pressure-played wide answer."""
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
    from scipy.signal import butter, sosfiltfilt
    from forge_clock_match import match
    from forge_lab_phase import stats, summarize

    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    original = json.loads((HERE/'lab/reedlight.patch.json').read_bytes())
    # Close the second stack on unpressed keys, then let pressure bring in
    # the detuned layer. The centered first oscillator carries the foundation.
    wind = dict(original, set={**original['set'], 'osc2.level':0.,
                'osc2.spread':1., 'osc2.blend':.78, 'osc2.detune':.083})
    for sub in ('legacy', 'crosswind', 'matched'):
        (out/sub).mkdir()
    patches = {'legacy':original, 'crosswind':wind}
    for name, patch in patches.items():
        write(out/name/'instrument.patch.json',patch)
    end = 11520
    chords = [(45,52,59,60), (41,52,57,60), (43,50,57,59)]
    # First pickup at tick 720, pressure lifted in 12 ticks before release.
    gesture = [[0,0],[720,0],[1080,1],[1890,1],[1902,0],[3600,0],
               [4080,.7],[4440,.25],[4830,.95],[5290,0],[6480,0],
               [6840,1],[7560,.88],[8230,0],[end,0]]
    write(out/'press.json',gesture)
    write(out/'flat.json',[[0,0],[end,0]])
    for inversion in range(3):
        for strike in (40,108):
            notes = [(i*2880, i*2880+2640, k+12*(j<inversion),strike,j)
                     for i, keys in enumerate(chords) for j,k in enumerate(keys)]
            write(out/f'{inversion}-{strike}.json',[end,notes])
    rows = {}
    tests = []
    bass = butter(4,(20,120),btype='bandpass',fs=48000,output='sos')
    upper = butter(4,600,btype='highpass',fs=48000,output='sos')

    def play(name, bpm, strike, inversion, lane, block=127, keep=None):
        patch = out/name/'instrument.patch.json'
        seq = out/f'{inversion}-{strike}.json'
        knots = out/f'{lane}.json'
        tag = f'{name}-{bpm}-{strike}-{inversion}-{lane}-{block}'
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            path = out/name/f'{keep}.wav' if keep else Path(tmp)/'take.wav'
            row = json.loads(sp.check_output([exe,patch,seq,'48000',str(block),path,str(bpm),knots]))
            hz,a = wavfile.read(path)
            if (hz!=48000 or a.shape!=(round(end*3000/bpm),2) or not np.isfinite(a).all()
                    or row['gates']!=[12,0,12] or row['pending'] or row['allocations']):
                raise ValueError(f'Invalid voice or audio trace: {tag} {row}')
            row.update(wave=digest(path),sequence=digest(seq),lane=digest(knots),block=block,
                       patch=digest(patch),peak=float(abs(a).max()))
            rows[tag] = row
            return a.astype(float)

    for bpm in (75,120,160):
        frame = lambda t: round(t*3000/bpm)
        grid = [dict(start_frame=frame(t),end_frame=frame(t+480))
                for t in range(0,8280,120)]
        for inversion in range(3):
            for strike in (40,108):
                if inversion and (bpm!=120 or strike!=108):
                    continue
                keep = f'strike-{strike}' if bpm==120 and not inversion else None
                for name in patches:
                    dry = play(name,bpm,strike,inversion,'flat')
                    wet = play(name,bpm,strike,inversion,'press',keep=keep)
                    if not np.array_equal(wet,play(name,bpm,strike,inversion,'press',511)):
                        raise ValueError('Partition mismatch')
                    delta = np.flatnonzero(np.any(wet!=dry,axis=1))
                    delay = int(delta[0])-frame(720)
                    if not 0 <= delay < 16:
                        raise ValueError(f'Pressure pickup: {delay} frames')
                    # Gate timing is independent of the pressure sweep. Compare
                    # the tail of the held note after the fast fall to the
                    # same-velocity dry control, not to silence.
                    back = slice(frame(1902)+4800, frame(2640))
                    recovery = np.linalg.norm(wet[back]-dry[back])/np.linalg.norm(dry[back])
                    plateau = slice(frame(1200),frame(1800))
                    top = stats(sosfiltfilt(upper,wet,axis=0)[plateau])
                    full,gate = summarize(wet,grid)
                    low,_ = summarize(sosfiltfilt(bass,wet,axis=0),grid,gate)
                    tests.append(dict(name=name,bpm=bpm,strike=strike,inversion=inversion,
                                 delay=delay,post_fall_relative=float(recovery),
                                 attack=stats(wet[:4800]),high_width=top['side_rms']/top['stereo_rms'],
                                 full=full,bass=low))
    write(out/'report.json',dict(build=trace,script=digest(Path(__file__)),runs=rows,tests=tests))
    pairs=[]
    for strike in (40,108):
        key=f'strike-{strike}'
        metrics=match(out,key,6,'crosswind',refine=True)
        pairs.append(dict(study='Reedlight and Crosswind',name=key,metrics=metrics,
                          a=f'legacy/{key}.wav',b=f'crosswind/{key}.wav',
                          matched_a=f'matched/{key}-A.wav',matched_b=f'matched/{key}-B.wav'))
    write(out/'pairs.json',dict(pairs=pairs))
    for name in patches:
        batch = [t for t in tests if t['name']==name]
        print(name,'median high width',np.median([t['high_width'] for t in batch]),
              'worst bass loss',max(t['bass']['worst_loss']['mono_loss_db'] for t in batch
                                    if t['bass']['worst_loss']),
              'post fall',max(t['post_fall_relative'] for t in batch))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
