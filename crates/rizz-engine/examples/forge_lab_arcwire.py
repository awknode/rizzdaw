"""An articulated swell played entirely by score notes, including on Studio."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, EXE, digest, renderer, write
from forge_lab_stems import check_build, PINS


def run(worker, studio, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_lab_phase import stats
    from forge_clock_match import match
    from forge_lab_listen import build

    exe, trace = renderer(worker)
    other = studio.resolve()/EXE
    archive = json.loads((studio/'build.json').read_bytes())
    check_build(archive, PINS['studio'], 'studio')
    if digest(other) != archive['binary']:
        raise ValueError('Changed Studio binary')
    out = out.resolve()
    out.mkdir(mode=0o700)
    for name in ('legacy','bow','matched'):
        (out/name).mkdir()
    patch = HERE/'lab/arcwire.patch.json'
    source = json.loads(patch.read_bytes())
    plain = out/'legacy/direct.patch.json'
    write(plain,dict(source,route=source['route'][:2]))
    zero = out/'flat.json'
    write(zero,[[0,0],[11520,0]])
    report = dict(worker=trace,studio=archive,script=digest(Path(__file__)),
                  pressure=digest(zero),runs={},gestures={})
    pairs = []

    def play(label, recipe, seq, notes):
        key = seq.stem
        path = out/label/(key+'.wav')
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for host, binary, block in [('lab',exe,127),('lab',exe,511),('studio',other,127)]:
                wav = path if (host,block)==('lab',127) else Path(tmp)/f'{host}.wav'
                row = json.loads(sp.check_output([binary,recipe,seq,'48000',str(block),wav,'120',zero]))
                if (row['gates'] != [len(notes),0,len(notes)] or row['allocations'] or row['pending']
                        or digest(path)!=digest(wav)):
                    raise ValueError(f'Gate, tail, allocation or PCM mismatch: {label} {key} {host}')
                report['runs'][f'{label}-{key}-{host}-{block}'] = dict(**row,patch=digest(recipe),
                                                        score=digest(seq),wav=digest(wav))
        hz,x = wavfile.read(path)
        if hz!=48000 or x.shape!=(288000,2) or not np.isfinite(x).all() or x[-4800:].any() or abs(x).max()>=1:
            raise ValueError('Bad phrase, peak or release')
        return x.astype(float)

    # Isolated strike, bloom and lift; then a rising answer over the root.
    for key,shift in [('lower',0),('upper',12)]:
        notes = [[a,b,k+shift,v,l] for a,b,k,v,l in [
            (0,1560,45,44,0),(2400,3960,45,113,0),(4800,6740,38,84,0),
            (5290,6100,53,64,1),(6210,7120,57,83,2),(7200,9220,41,77,0),
            (7450,8710,52,68,1),(7710,9150,60,108,2)]]
        seq = out/(key+'.json')
        write(seq,[11520,notes])
        a = play('legacy',plain,seq,notes)
        b = play('bow',patch,seq,notes)
        gestures = []
        for on,off,_,v,_ in notes[:2]:
            start,stop = on*25,off*25
            if b[stop+20000:start+60000].any():
                raise ValueError('Previous release reaches the pickup')
            def delta(i,j):
                sl = slice(start+i*48,start+j*48)
                return float(np.linalg.norm(b[sl]-a[sl])/np.linalg.norm(a[sl]))
            gestures.append(dict(velocity=v,attack=delta(0,40),bloom=delta(320,400),
                                 tail_frames=int(np.flatnonzero(np.any(b[stop:start+60000],axis=1))[-1])+1))
        report['gestures'][key] = dict(stages=gestures,stereo=stats(b))
        metrics = match(out,key,6,'bow',refine=True)
        pairs.append(dict(name=key,study='Arcwire · velocity swell',metrics=metrics,
                          a=f'legacy/{key}.wav',b=f'bow/{key}.wav',
                          matched_a=f'matched/{key}-A.wav',matched_b=f'matched/{key}-B.wav'))
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=pairs))
    build(out/'pairs.json',out/'Listen.html')
    print(report['gestures'],digest(out/'report.json'))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','studio','out'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
