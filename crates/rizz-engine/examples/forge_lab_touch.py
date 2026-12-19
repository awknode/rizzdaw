"""A repeatable touch, tone, articulation and cost check with the phrase worker."""
import json
import math
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, digest, renderer, write


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    for folder in ('legacy','trial','matched'):
        (out/folder).mkdir()
    report = dict(build=trace, script=digest(Path(__file__)), renders={})
    pairs = []
    prism = json.loads((HERE/'lab/prism.patch.json').read_bytes())
    riff = [7680,[(t,t+gate,k,v,i%2) for i,(t,gate,k,v) in enumerate([
        (0,960,45,56),(720,960,52,110),(1440,720,57,78),(2400,480,55,103),
        (3120,300,52,72),(3600,300,48,64),(4080,1680,45,114)])]]
    # Level-only calibration on a sustained A. No filter, unison or other routes.
    flat = {'osc1.table':'Basic','osc1.level':.4,'osc1.pos':0.,'osc1.unison':1,
            'osc1.random':0.,'osc2.level':0.,'filter1.mode':'off','filter2.mode':'off',
            'env1.attack':.0002,'env1.decay':.2,'env1.sustain':1.,'env1.release':.35}
    hold = [5760,[(0,4800,69,105,0)]]

    def play(name, patch, score, path, block=127):
        spec, events = out/(name+'.patch.json'), out/(name+'.score.json')
        write(spec, patch)
        write(events, score)
        row = json.loads(sp.check_output([exe,spec,events,'48000',str(block),path]))
        hz,x = wavfile.read(path)
        if hz!=48000 or x.shape!=(score[0]*25,2) or not np.isfinite(x).all():
            raise ValueError('Invalid audio')
        x = x.astype(float)
        row.update(peak=float(abs(x).max()),rms=float(np.mean(x*x)**.5),
                   overs=int((abs(x)>1).sum()),step=float(abs(np.diff(x,axis=0)).max()),
                   block=block, wave=digest(path), patch=digest(spec), score=digest(events))
        if not row['rms']:
            raise ValueError(f'Silent {name}')
        report['renders'][name]=row
        return x,row

    def paired(name, base, changes):
        for lane,params in zip(('legacy','trial'),changes):
            p = dict(prism,set={**prism['set'],**base,**params})
            audio, row = play(name+'-'+lane,p,riff,out/lane/(name+'.wav'))
            row['overlap_step'] = float(abs(np.diff(audio[17999:18240],axis=0)).max())
        metrics=match(out,name,4,'trial',refine=True)
        if metrics['changed_frames']==0:
            raise ValueError('Ineffective treatment: '+name)
        pairs.append(dict(study='Touch · A minor',name=name,metrics=metrics,
                          a=f'legacy/{name}.wav',b=f'trial/{name}.wav',
                          matched_a=f'matched/{name}-A.wav',matched_b=f'matched/{name}-B.wav'))

    paired('swell',{'env1.attack':.017,'env1.decay':.53,'env1.sustain':.35},
           [{'env1.attack_curve':.5,'env1.decay_curve':.5},
            {'env1.attack_curve':.73,'env1.decay_curve':.69}])
    # Mono requests a retrigger at retarget; legato deliberately skips it.
    paired('retrigger',{'mode':'mono','env1.attack':.011},
           [{'env1.retrigger':'reset-to-zero'},{'env1.retrigger':'legato'}])
    paired('glide',{'mode':'legato','glide.trigger':'legato'},
           [{'glide.time':0.},{'glide.time':.052}])
    paired('drive',{'filter1.mode':'ladder','filter1.resonance':.48},
           [{'filter1.drive':0.},{'filter1.drive':.40}])
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        def probe(name, settings, score=hold, routes=(), block=127):
            return play(name,dict(version=1,set={**flat,**settings},route=routes),
                        score,Path(tmp)/(name+'.wav'),block)
        for curve in (.27,.5,.73):
            audio,row=probe(f'curve-{curve}',{'env1.attack':.02,'env1.attack_curve':curve})
            # 5 complete cycles per bin. Avoid single-sample zero crossings.
            rms=np.mean(audio[:24000,0].reshape(-1,1200)**2,axis=1)**.5
            times=[int(np.argmax(rms>=level*rms[-1]))*25 for level in (.1,.9)]
            row['rise_ms_25ms_bins']=times[1]-times[0]
            row['level_100ms']=float(rms[3]/rms[-1])
        for filt in ('low','ladder'):
            for resonance in (.15,.80):
                for drive in (0.,.4):
                    probe(f'{filt}-{resonance}-{drive}',{'filter1.mode':filt,'filter1.cutoff':.66,
                          'filter1.resonance':resonance,'filter1.drive':drive})
        for rate in (0,4,32,80):
            settings={'lfo1.shape':'sine','lfo1.origin':'note','lfo1.bipolar':True,
                      'lfo1.sync':'free','lfo1.rate':math.log(max(rate,1)/(.02 if rate==80 else .01),4000),
                      'lfo1.fine':1. if rate==80 else .5}
            routes=[dict(slot=1,source='lfo1',dest='osc1.level',depth=.12)] if rate else []
            audio,row=probe(f'motion-{rate}',settings,routes=routes)
            bins=abs(np.fft.rfft(audio[24000:120000,0]))
            row['sidebands_dbc']=[20*math.log10(bins[2*f]/bins[880])
                                   for f in (440-rate,440+rate)] if rate else []
            region=bins[720:880]
            row['lower_offset_hz']=(len(region)-int(region.argmax()))/2
            if rate and row['lower_offset_hz']!=rate:
                raise ValueError(f'Unexpected sideband at {rate}: {row}')
        for voices in (1,4,8,16,32):
            chord=[1440,[(0,1439,36+i,76,i) for i in range(voices)]]
            for lanes in (1,3):
                params={'polyphony':32,'osc1.level':.06,'osc1.unison':lanes,
                        'osc1.detune':.05,'osc1.spread':.7}
                tag=f'v{voices}-u{lanes}'
                x,row=probe(tag,params,chord,block=64)
                y,other=probe(tag+'-256',params,chord,block=256)
                if not np.array_equal(x,y):
                    raise ValueError(f'Stack partition mismatch: {tag}')
                row['correlation']=float(np.corrcoef(x.T)[0,1])
    write(out/'report.json',report)
    write(out/'pairs.json',dict(pairs=pairs))
    build(out/'pairs.json',out/'Listen.html')
    print('Touch renders:',len(report['renders']),digest(out/'report.json'))
