"""Low Tide: change voicing density without muting ringing notes at bar lines."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import renderer, digest, write
from forge_lab_stems import REFERENCE, check_reference


def run(worker, reference, out, report_sha=REFERENCE):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from scipy.signal import butter, sosfiltfilt
    from forge_lab_phase import stats
    from forge_clock_match import match
    from forge_lab_listen import build

    doc, stems = check_reference(reference,report_sha)
    exe,trace = renderer(worker)
    if trace['binary'] != doc['worker']['binary']:
        raise ValueError('Use the phrase worker which rendered the reference')
    out = out.resolve()
    out.mkdir(mode=0o700)
    for folder in ('legacy','answer','matched'):
        (out/folder).mkdir()
    report = dict(reference=report_sha,worker=trace,script=digest(Path(__file__)),runs={},takes={})
    bass_filter = butter(4,(20,120),fs=48000,btype='bandpass',output='sos')

    def inspect(label, audio):
        if not np.isfinite(audio).all() or abs(audio).max()>=1 or audio[-4800:].any():
            raise ValueError(f'Invalid or truncated {label}')
        low = sosfiltfilt(bass_filter,audio,axis=0)
        bars=[]
        for start in range(0,6*115200,115200):
            attack=audio[start:start+4800]
            bars.append(dict(peak=float(abs(attack).max()),attack=stats(attack),
                             bass=stats(low[start:start+115200])))
        report['takes'][label]=dict(bars=bars,full=stats(audio),bass=stats(low),peak=float(abs(audio).max()))

    def stem(name):
        _,raw=wavfile.read(stems[name]['wav'])
        x=raw.astype(float)*doc['runs'][name+'-127']['gain']
        inspect(name,x)
        return x

    bass=stem('prism-legacy')
    pad=stem('breath-played')
    lead=stem('crosswind-played')
    original=bass+pad+lead
    inspect('trio',original)
    inspect('muted-bass',pad+lead)
    inspect('muted-pad',bass+lead)
    wavfile.write(out/'legacy/duet.wav',48000,original.astype('float32'))
    if digest(out/'legacy/duet.wav')!=doc['mix']['played']['sha256']:
        raise ValueError('Changed reference mix')
    paths=stems['breath-played']
    end,notes=json.loads(paths['sequence'].read_bytes())
    # Compare fixed thinning with a hand-arranged response. Retain the seed,
    # strike and off of each surviving note, including the bar-crossing tails.
    for label,lanes in [('root',['0']*6),('outer',['03']*6),('triple',['023']*6),
                         ('answer',['01','23','0','123','02','0123'])]:
        events=[n for n in notes if str(n[4]) in lanes[n[0]//3840]]
        seq=out/(label+'.json')
        write(seq,[end,events])
        take=out/(label+'.wav')
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for block,wav in [(127,take),(511,Path(tmp)/'repeat.wav')]:
                row=json.loads(sp.check_output([exe,paths['recipe'],seq,'48000',str(block),
                                               wav,'100',paths['pressure']]))
                if (digest(wav)!=digest(take) or row['pending'] or row['allocations']
                        or row['gates']!=[len(events),0,len(events)]):
                    raise ValueError(f'Lifetime, allocation or repeat failure: {label}')
                report['runs'][f'{label}-{block}']=dict(**row,sequence=digest(seq),wav=digest(wav))
        hz,raw=wavfile.read(take)
        if hz!=48000 or raw.shape!=pad.shape:
            raise ValueError('Wrong stem geometry')
        x=raw.astype(float)*doc['runs']['breath-played-127']['gain']
        inspect(label,x)
        mix=bass+x+lead
        inspect(label+'-mix',mix)
        if label=='answer':
            wavfile.write(out/'answer/duet.wav',48000,mix.astype('float32'))
    metrics=match(out,'duet',18,'answer',refine=True)
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=[dict(study='Low Tide',name='Call and response',metrics=metrics,
        a='legacy/duet.wav',b='answer/duet.wav',matched_a='matched/duet-A.wav',matched_b='matched/duet-B.wav')]))
    build(out/'pairs.json',out/'Listen.html')
    for name,t in report['takes'].items():
        print(name,round(t['peak'],4),round(t['bass']['mono_loss_db'],6),
              round(max(bar['peak'] for bar in t['bars']),4))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','reference','out'):
        parser.add_argument(name,type=Path)
    parser.add_argument('--report-sha',default=REFERENCE)
    run(**vars(parser.parse_args()))
