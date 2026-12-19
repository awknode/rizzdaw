"""Channel pressure across chord releases, with and without a voice-local mask."""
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

    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    for name in ('legacy', 'local', 'matched'):
        (out/name).mkdir()

    patch = json.loads((HERE/'lab/reedlight.patch.json').read_bytes())
    # A longer release is intentional. Compare the same long amplitude
    # envelope; ENV3 closes only the pressure routes just after note-off.
    patch['set'].update({'env1.release':.72, 'env3.attack':0., 'env3.sustain':1.,
                         'env3.release':.20})
    # Do not replace velocity via on the frame route in just one arm. Use
    # equal fixed frame motion on held notes and isolate the release mask.
    del patch['route'][3]['via']
    local = dict(patch,route=[dict(r,via='env3') if r['source']=='pressure' else r
                              for r in patch['route']])
    write(out/'legacy/breath.patch.json',patch)
    write(out/'local/breath.patch.json',local)
    chords = [(45,52,59,60),(41,48,55,64),(43,50,57,59)]
    notes = [(i*2400,i*2400+2160,key,88,j)
             for i,keys in enumerate(chords) for j,key in enumerate(keys)]
    write(out/'solo.json',[11520,notes[:4]])
    write(out/'song.json',[11520,notes])
    write(out/'flat.json',[ [0,0],[11520,0] ])
    write(out/'lift.json',[[0,0],[2520,0],[2760,1],[3360,1],[3810,0],
                           [4920,0],[5100,1],[6000,.85],[6690,0],[11520,0]])
    results={}

    def play(variant, seq, lane, hz=48000, block=127, keep=None):
        folder = out/variant
        recipe, score, pressure = folder/'breath.patch.json',out/(seq+'.json'),out/(lane+'.json')
        tag = f'{variant}-{seq}-{lane}-{hz}-{block}'
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            wav = folder/(keep+'.wav') if keep else Path(tmp)/'scratch.wav'
            row=json.loads(sp.check_output([exe,recipe,score,str(hz),str(block),wav,'120',pressure]))
            rate, x=wavfile.read(wav)
            count=len(json.loads(score.read_bytes())[1])
            if (rate!=hz or x.shape!=(6*hz,2) or row['pending'] or row['gates']!=[count,0,count]
                    or row['allocations'] or not np.isfinite(x).all()):
                raise ValueError(f'Invalid {tag}: {row}')
            results[tag]=dict(**row,patch=digest(recipe),score=digest(score),lane=digest(pressure),
                              pcm=digest(wav),peak=float(abs(x).max()))
            return x.astype(float)

    pairs=[]
    measurements=[]
    for seq in ('solo','song'):
        takes = [play(v,seq,'lift',keep=seq) for v in ('legacy','local')]
        if not np.array_equal(takes[0][:63000],takes[1][:63000]):
            raise ValueError('Unexpected pre-accent change')
        if seq=='solo':
            flat=play('legacy',seq,'flat')
            window=slice(63000,94500)
            relative=[float(np.linalg.norm(x[window]-flat[window])/np.linalg.norm(flat[window]))
                      for x in takes]
            if not relative[0] or not np.array_equal(takes[1],flat) or not abs(flat[window]).max():
                raise ValueError('No independent pressure rejection on the ringing tail')
        metrics=match(out,seq,6,'local',refine=True)
        pairs.append(dict(study='Breath · old chord under new pressure',name=seq,metrics=metrics,
                          a=f'legacy/{seq}.wav',b=f'local/{seq}.wav',
                          matched_a=f'matched/{seq}-A.wav',matched_b=f'matched/{seq}-B.wav'))
    # A held-only control must preserve the new pressure accent in both arms.
    write(out/'held.json',[11520,notes[4:8]])
    held=play('local','held','lift')[:4560*25]
    if (not np.array_equal(held,play('legacy','held','lift')[:len(held)])
            or np.array_equal(held,play('local','held','flat')[:len(held)])):
        raise ValueError('Changed or ineffective held-note accent')
    for key in (45,57,69):
        for velocity in (36,112):
            tag=f'n{key}-v{velocity}'
            write(out/(tag+'.json'),[11520,[[480,4680,key,velocity,0]]])
            for hz in (44100,48000,88200,96000):
                x=play('local',tag,'lift',hz)
                if not np.array_equal(x,play('local',tag,'lift',hz,511)):
                    raise ValueError('Attack partition mismatch')
                onset=round(hz/4)
                if x[:onset].any():
                    raise ValueError('Audio before attack')
                region=x[onset:onset+hz//10]
                energy=np.cumsum(np.mean(region*region,axis=1))
                if not energy[-1]:
                    raise ValueError('Missing attack')
                p10,p90=np.searchsorted(energy,[.1*energy[-1],.9*energy[-1]])
                measurements.append(dict(key=key,velocity=velocity,hz=hz,
                    first_nonzero=int(np.flatnonzero(np.any(region,axis=1))[0]),
                    energy_width_ms=float((p90-p10)*1000/hz),rms=float(np.mean(region**2)**.5)))
    write(out/'report.json',dict(build=trace,script=digest(Path(__file__)),runs=results,
                                relative_tail_change=relative,attacks=measurements))
    write(out/'pairs.json',dict(pairs=pairs))
    print('Tail change',relative,'renders',len(results),digest(out/'report.json'))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
