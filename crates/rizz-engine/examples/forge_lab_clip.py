"""Extract bars 23–26 and compare cold start with stock playback and one-bar preroll."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp

from forge_lab_prism import renderer, digest, write


def run(worker, project, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    exe, trace = renderer(worker)
    manifest = project/'Render.json'
    if digest(manifest) != '3cf0e6501940df2d65769cab4084ab20f115d33ee3bb01b3e26daf22ec51a2b7':
        raise ValueError('Expected Lantern Sound 01 manifest')
    doc = json.loads(manifest.read_bytes())
    out.mkdir(mode=0o700)
    report = dict(script=digest(Path(__file__)),worker=trace,manifest=digest(manifest),runs={})
    bar = 3840
    start, stop = 22*bar, 26*bar
    length = (stop-start)*30
    for name, meta in doc['tracks'].items():
        patch = project/'Score'/(name+'.patch.json')
        seq = project/'Score'/(name+'.score.json')
        stem, = (project/'Stems').glob('??-'+name+'.wav')
        if (digest(seq)!=meta['score'] or digest(patch)!=meta['patch'] or digest(stem)!=meta['stem']):
            raise ValueError(name)
        _, notes = json.loads(seq.read_bytes())
        source = wavfile.read(stem,mmap=True)[1][start*30:stop*30]
        for pre in (0,1):
            origin = start-pre*bar
            if any(a<origin<b or a<stop<b for a,b,*_ in notes):
                raise ValueError('Clip would cut a held note')
            events = [[a-origin,b-origin,*rest] for a,b,*rest in notes if origin<=a<stop]
            label = f'{name}-{pre}'
            sequence = out/(label+'.json')
            wav = out/(label+'.wav')
            write(sequence,[stop-origin+bar,events])
            row = json.loads(sp.check_output([exe,patch,sequence,'48000','127',wav,'100']))
            rate,x = wavfile.read(wav)
            if (rate!=48000 or row['pending'] or row['allocations'] or x[-4800:].any()
                    or not np.isfinite(x).all() or len(x)!=(stop-origin+bar)*30):
                raise ValueError(label)
            y = x[pre*bar*30:pre*bar*30+length]
            pan = meta['pan']
            scaled = (y.astype(float)*meta['gain']*np.sqrt([1-pan,1+pan])).astype('float32')
            diff = np.flatnonzero(np.any(scaled!=source,axis=1))
            report['runs'][label] = dict(row,notes=len(events),sequence=digest(sequence),wav=digest(wav),
                changed=len(diff),first=int(diff[0]) if len(diff) else None,
                last=int(diff[-1]) if len(diff) else None,
                relative=float(np.linalg.norm(scaled-source)/np.linalg.norm(source)))
            print(label,len(diff),report['runs'][label]['last'])
    write(out/'report.json',report)


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','project','out'):
        parser.add_argument(name,type=Path)
    run(**vars(parser.parse_args()))
