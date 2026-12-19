"""Low Tide, six bars for three independent Forge score instances."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, renderer, write, digest


def score():
    # Sixteenth-note units, 4/4 at 100 BPM. Let the last chord ring.
    chords = [(50,57,60,65), (46,53,57,62), (48,55,62,64),
              (45,52,55,60), (46,53,60,65), (50,57,62,64)]
    keys = [(16*i, 16*i+length, k, 58+7*lane, lane)
            for i, voicing in enumerate(chords)
            for lane,k in enumerate(voicing) for length in [(13,15,11,14,12,15)[i]]]
    bass = [(at,at+gate,key,velocity,0) for at,gate,key,velocity in [
        (0,7,38,95),(10,2,45,60),(14,2,41,72),(16,10,34,86),(28,3,41,68),
        (32,5,36,90),(39,2,43,56),(42,4,40,77),(48,8,33,97),(59,2,40,65),
        (62,1,36,70),(64,9,34,88),(75,2,36,77),(78,1,37,64),(80,13,38,103)]]
    lead = [(at,at+gate,key,velocity,0) for at,gate,key,velocity in [
        (6,3,69,54),(10,4,72,72),(15,7,74,105),(24,2,69,72),(27,4,65,68),
        (34,2,67,61),(37,4,72,89),(42,6,76,97),(50,2,72,78),(53,7,69,72),
        (63,4,65,64),(68,3,69,76),(72,7,72,93),(80,3,76,69),(84,10,74,86)]]
    return {
        'prism': (bass,[],.74),
        'breath': (keys,[(3,0),(9,.50),(13,0),(18,.89),(24,.12),(29,0),
                        (36,0),(41,.76),(45,0),(50,.43),(57,0),(69,0),
                        (74,.95),(78,0),(83,.53),(92,0)],.69),
        'crosswind': (lead,[(16,0),(19,.95),(22,0),(38,0),(44,1),(48,0),
                            (56,.72),(60,0),(69,0),(76,.91),(79,0),
                            (85,0),(89,1),(93,0)],1.)}


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_phase import stats
    from forge_lab_listen import build

    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    for sub in ('legacy', 'played', 'matched', 'stems'):
        (out/sub).mkdir()
    report = dict(worker=trace,script=digest(Path(__file__)),bpm=100,ppq=960,runs={},mix={})
    end = 120*240
    flat = out/'flat.json'
    write(flat, [[0,0],[end,0]])
    mix = {tag:np.zeros((18*48000,2)) for tag in ('legacy','played')}
    for name,(notes,points,gain) in score().items():
        patch = out/(name+'.patch.json')
        shutil.copyfile(HERE/'lab'/patch.name,patch)
        seq = out/(name+'.score.json')
        write(seq,[end,[(t*240,u*240,k,v,l) for t,u,k,v,l in notes]])
        knots = out/(name+'.pressure.json')
        write(knots,[(0,0)]+[(t*240,value) for t,value in points]+[(end,0)])
        for tag in ('legacy','played') if points else ('legacy',):
            lane = flat if tag=='legacy' else knots
            stem = out/'stems'/f'{name}-{tag}.wav'
            with tempfile.TemporaryDirectory(dir=out) as tmp:
                for block,path in [(127,stem),(511,Path(tmp)/'repeat.wav')]:
                    row = json.loads(sp.check_output([exe,patch,seq,'48000',str(block),path,'100',lane]))
                    if row['pending'] or row['gates']!=[len(notes),0,len(notes)] or row['allocations']:
                        raise ValueError(f'{name}: gate/lifetime discrepancy: {row}')
                    if digest(stem)!=digest(path):
                        raise ValueError(f'{name}: partition mismatch')
                    report['runs'][f'{name}-{tag}-{block}']=dict(**row,gain=gain,wav=digest(path),
                              recipe=digest(patch),sequence=digest(seq),pressure=digest(lane))
            hz,x = wavfile.read(stem)
            if hz!=48000 or x.shape!=mix[tag].shape or not np.isfinite(x).all() or not x.any():
                raise ValueError(f'{stem}: invalid stem')
            mix[tag]+=gain*x.astype(float)
            if not points:
                mix['played']+=gain*x.astype(float)
    for tag,x in mix.items():
        if abs(x).max()>=1 or x[-4800:].any():
            raise ValueError('Mix overload or truncated release')
        path=out/tag/'low-tide.wav'
        wavfile.write(path,48000,x.astype('float32'))
        report['mix'][tag]=dict(stats(x),peak=float(abs(x).max()),sha256=digest(path))
    metrics=match(out,'low-tide',18,'played',refine=True)
    if metrics['first_changed'] is None or not 21600<=metrics['first_changed']<21616:
        raise ValueError('Expected pressure pickup after three sixteenths')
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=[dict(name='Low Tide',study='Trio · 100 BPM',metrics=metrics,
          a='legacy/low-tide.wav',b='played/low-tide.wav',matched_a='matched/low-tide-A.wav',
          matched_b='matched/low-tide-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    print(report['mix'],metrics)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker',type=Path)
    parser.add_argument('out',type=Path)
    run(**vars(parser.parse_args()))
