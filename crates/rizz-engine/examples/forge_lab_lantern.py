"""Lantern Sound — editable, original 32-bar score for stock Forge at 100 BPM."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess as sp

from forge_lab_build import BASE, EXE, HERE, digest
from forge_lab_prism import write

BAR = 3840
END = 33*BAR
RATE = 48000
SECTIONS = [(1,'Embers'),(5,'Crossing'),(13,'Undertow'),(19,'Lift'),(23,'Lanterns'),(29,'Shore')]
# Bass, and the upper hand. Common tones remain in place across changes.
HARMONY = {
    'D': (38,[53,57,60,64]), 'B': (34,[53,57,62,65]), 'G': (31,[53,58,62,69]),
    'C': (36,[52,55,62,67]), 'F': (29,[52,57,60,67]), 'A': (33,[52,55,61,64]),
    's': (33,[52,55,62,64]), 'm': (33,[52,55,60,64]), 'E': (40,[53,57,62,67]),
    'R': (38,[53,57,62,64])}
CHANGES = 'DBCs' 'DBFC' 'GDBA' 'FEmB' 'Gs' 'DBGA' 'DBFC' 'GA' 'BDsR'


def patches():
    def instrument(name):
        return json.loads((HERE/'lab'/(name+'.patch.json')).read_bytes())

    def hit(table,cutoff,attack,decay,release,mode,stack=1):
        return {'version':1,'set':{'osc1.table':table,'osc1.pos':.36,'osc1.level':.55,
                'osc1.unison':stack,'osc1.random':.72 if stack>1 else 0.,'osc1.detune':.94,
                'osc1.spread':.47,'osc1.blend':.82,'osc2.level':0.,'filter1.mode':mode,
                'filter1.cutoff':cutoff,'filter1.resonance':.1,'env1.attack':attack,
                'env1.decay':decay,'env1.sustain':0.,'env1.release':release,
                'env2.attack':0.,'env2.decay':.30,'env2.sustain':0.,'env2.release':.22},
                'route':[dict(slot=1,source='env2',via='velocity',dest='filter1.cutoff',depth=.24),
                         dict(slot=2,source='velocity',dest='osc1.pos',depth=.48)]}
    bass=instrument('prism')
    bass['set'].update({'env1.release':.42,'filter1.cutoff':.41,'osc2.spread':.25})
    pad=instrument('breath')
    pad['set'].update({'env1.attack':.009,'env1.release':.69,'env2.attack':.072,
                       'env2.decay':.63,'env2.sustain':.35,'env2.release':.48})
    for route in pad['route'][1:]:
        route.update(source='env2',via='velocity')
    light=instrument('prism')
    light['set'].update({'osc1.table':'Wire Chime','env1.decay':.51,'env1.sustain':.12,
                         'env1.release':.54,'filter1.cutoff':.62,'lfo1.sync':'1/8'})
    return {'Keel':bass, 'Haze':pad, 'Arcwire':instrument('arcwire'), 'Beacon':light,
            'Thump':hit('Quiet Nave',.29,.00014,.54,.37,'low'),
            'Brush':hit('Night Gravel',.44,.00009,.495,.36,'high',7),
            'Fleck':hit('White Rapids',.69,.00005,.39,.30,'high',9)}


# Each row is (sixteenth offset, duration in sixteenths, MIDI key, velocity).
# The opening A–C–D–E call returns displaced, inverted and finally slowed down.
MELODY = {
    3: [(10,1.6,67,54),(12,3.5,72,68)], 4:[(3,4,69,66),(13,2,64,55)],
    5: [(1,2.6,69,82),(4,1.6,72,72),(6,5,74,99),(12,2,76,81),(15,.76,72,58)],
    6: [(0,6,69,88),(8,2,65,64),(11,4,62,73)],
    7: [(2,1.5,65,66),(4,4.5,69,90),(10,2,72,84),(13,2,76,73)],
    8: [(0,7,74,94),(9,2,67,64),(12,3,64,60)],
    9: [(1,2,67,80),(4,2,70,77),(6,6.5,74,99),(14,1,72,56)],
    10:[(0,3,69,83),(5,2,65,65),(8,6,64,82)],
    11:[(2,1.6,62,63),(4,3,65,76),(8,2,69,92),(11,4.5,70,79)],
    12:[(0,3,69,88),(4,4,67,73),(9,5,61,77)],
    13:[(0,9,60,63),(12,2,57,46)],14:[(2,7,62,64)],
    15:[(5,1.8,64,55),(8,5,60,57)],16:[(3,10,58,63)],
    17:[(2,3,62,60),(7,5,65,71)],18:[(0,6,64,69),(9,2,67,63),(12,3,69,82)],
    19:[(0,3,74,93),(4,2,72,78),(7,5,69,86),(14,1.5,65,62)],
    20:[(1,5,70,83),(8,3,69,74),(12,3,65,75)],
    21:[(0,1.6,67,82),(3,1.6,69,76),(6,3,70,94),(10,5,74,97)],
    22:[(0,5,73,97),(7,2,69,71),(10,1.5,73,83),(12,3,76,98)],
    23:[(0,6,81,110),(7,2,76,86),(10,3,77,94),(14,1.7,76,81)],
    24:[(0,4,74,102),(5,2,72,85),(8,5,69,91),(14,1,65,62)],
    25:[(0,2,69,83),(3,2,72,86),(6,5,77,106),(12,3,81,103)],
    26:[(0,7,79,105),(8,3,76,83),(12,3,74,78)],
    27:[(0,4,70,89),(5,1.5,72,77),(7,4,74,96),(12,3,77,105)],
    28:[(0,4,76,91),(5,2,73,78),(8,5,69,91)],
    29:[(1,4,69,74),(6,3,72,76),(10,5,74,81)],30:[(0,7,76,74),(10,5,72,62)],
    31:[(0,6,69,67),(8,3,64,58),(12,2,61,54)],32:[(0,12,62,65)]}


def score():
    sounds=patches()
    tracks={name:[] for name in sounds}
    def add(name,t,d,k,v,lane=0,late=0):
        start=(bar-1)*BAR+round(t*240)+late
        tracks[name].append([start,start+round(d*240),k,v,lane])
    for bar,symbol in enumerate(CHANGES,1):
        root,keys=HARMONY[symbol]
        peak=23<=bar<=28
        sparse=bar<5 or 13<=bar<=18 or bar>=29
        for t,d,k,v in MELODY.get(bar,[]):
            add('Arcwire',t,d,k,v,late=0 if t==0 else (16 if t%2 else -9))
        for lane,k in enumerate(keys):
            if (bar in (1,14,17) and lane==1) or (bar==31 and lane==2):
                continue
            lift=(14 if bar==32 else 11 if bar in (4,12,22,28,31) else 13.4)
            add('Haze',0,lift-.12*lane,k,42+lane*5+(20 if peak else 0 if sparse else 12),
                lane,late=(0,13,26,54)[lane if bar%2 else 3-lane])
        if bar>1:
            if sparse:
                line=[(0,12,root,85)] if bar in (2,3,13,16,29,30,32) else [(0,6,root,79),(10,3,root+7,61)]
            else:
                line=[(0,4.8,root,106),(6,1.55,root+12,73),(8,2.6,root,92),
                      (11.5,1.3,root+7,77),(14,1.65,root+12,83)]
                if bar%2==0:
                    line=[(0,6.2,root,105),(7,1,root+7,62),(10,2.6,root,97),(14,1.6,root+7,74)]
                if bar in (8,12,18,22,28):
                    line[-1]=(14,1.5,HARMONY[CHANGES[bar]][0]-1,84)
            for t,d,k,v in line:
                add('Keel',t,d,k,v+6*peak)
        # A pitched chime answers in the spaces left by the lead. Double the
        # echo as quieter *notes*, so each attack remains editable.
        slots=(0,3,6,10,14) if bar<4 or peak else (2,6,9,14) if sparse else (3,10,14)
        if bar==32:slots=(0,3,6)
        for j,t in enumerate(slots):
            k=keys[(j*3+bar)%4]+12
            add('Beacon',t,1.3,k,(71,43,61,47,54)[j]+peak*10,late=18 if t%2 else 0)
            if j==1 and bar in (1,3,13,15,17,29):
                add('Beacon',t+2.5,.8,k,30,1)
        if bar in (1,2,13,14,16,31,32):
            continue
        kicks=[0,6,8,11,14] if peak else [0,6,10] if bar%2 else [0,8,11.5]
        if sparse:kicks=[0] if bar!=18 else [0,8,14]
        if bar in (12,28):kicks=[0,6,8]
        for j,t in enumerate(kicks):
            v=113 if not j else 85 if t%4 else 102
            add('Thump',t,.10,55,v,1)
            add('Thump',t+.05,1.75,31,v)
        if not sparse or bar in (4,18,29):
            for t in ([4,12] if bar not in (12,28) else [4,10,11.5,12]):
                add('Brush',t,.38 if t==11.5 else 1.2,59 if t%4==0 else 62,99 if t%4==0 else 57,late=22)
        ticks=range(2,16,4) if sparse else range(0,16,2)
        for i in ticks:
            if bar in (12,28) and i>=12:continue
            add('Fleck',i,.78,81+i%3,42+(i%4)*12+peak*9,late=24 if i%4 else 0)
            if (peak or bar in (4,18,22)) and i in (6,14):
                add('Fleck',i+1,.46,86,37,late=38)
    return sounds,tracks


def prepare(dest):
    dest.mkdir(mode=0o700)
    sounds,tracks=score()
    for name,notes in tracks.items():
        write(dest/(name+'.patch.json'),sounds[name])
        write(dest/(name+'.score.json'),[END,sorted(notes)])
    write(dest/'mix.json',dict(bpm=100,ppq=960,sections=SECTIONS,
        # Active 200 ms RMS targets (dBFS), balance, safety sample peak.
        tracks={'Keel':[-22,0,.29],'Haze':[-25,-.12,.22],'Arcwire':[-21,.07,.29],
                'Beacon':[-30,.34,.13],'Thump':[-23,0,.32],
                'Brush':[-28,-.19,.16],'Fleck':[-34,.24,.09]}))


def render(worker,source,dest):
    os.environ['OPENBLAS_NUM_THREADS']=os.environ['OMP_NUM_THREADS']='1'
    import numpy as np
    from scipy.io import wavfile
    from forge_lab_phase import stats
    from forge_clock_match import loudness
    exe=worker.resolve()/EXE
    trace=json.loads((worker/'build.json').read_bytes())
    harness=(HERE/'lab/phrase.rs').read_bytes().replace(b'1..=30000',b'1..=126720')
    if (trace['binary']!=digest(exe) or trace['source']!=BASE or trace['backend']!='phrase'
            or trace['harness']!={'lab/phrase.rs':sha256(harness).hexdigest()}):
        raise ValueError('Unexpected worker')
    mix=json.loads((source/'mix.json').read_bytes())
    if (mix['bpm'],mix['ppq'])!=(100,960):
        raise ValueError('Use the 100 BPM, 960 PPQ grid')
    dest.mkdir(mode=0o700)
    report=dict(worker=trace,script=digest(Path(__file__)),settings=digest(source/'mix.json'),tracks={})
    total=np.zeros((END*30,2))
    for folder in ('raw','Stems'):(dest/folder).mkdir()
    for i,(name,(level,pan,ceiling)) in enumerate(mix['tracks'].items(),1):
        patch,seq=source/(name+'.patch.json'),source/(name+'.score.json')
        end,events=json.loads(seq.read_bytes())
        last={}
        for a,b,k,v,lane in events:
            if not (last.get(lane,0)<=a<b<=end==END and 0<=k<=127 and 1<=v<=127 and 0<=lane<32):
                raise ValueError(f'{name}: invalid or overlapping note at {a}')
            last[lane]=b
        path=dest/'raw'/(name+'.wav')
        row=json.loads(sp.check_output([exe,patch,seq,'48000','511',path,'100']))
        rate,x=wavfile.read(path)
        if (rate!=RATE or x.shape!=total.shape or not np.isfinite(x).all() or x[-4800:].any()
                or row['pending'] or row['allocations'] or not x.any()):
            raise ValueError(f'{name}: incomplete audio')
        x=x.astype(float)
        energy=np.sqrt(np.mean(x.reshape(-1,9600,2)**2,axis=(1,2)))
        active=np.percentile(energy[energy>.005*energy.max()],85)
        gain=min(10**(level/20)/active,ceiling/abs(x).max())
        x=(x*gain*np.sqrt([1-pan,1+pan])).astype('float32')
        stem=dest/'Stems'/f'{i:02}-{name}.wav'
        wavfile.write(stem,RATE,x)
        total+=x
        report['tracks'][name]=dict(row,notes=len(events),gain=float(gain),pan=pan,
            patch=digest(patch),score=digest(seq),raw=digest(path),stem=digest(stem),
            peak=float(abs(x).max()),level=loudness(stem))
        print(name,len(events),report['tracks'][name]['level'],flush=True)
    result=dest/'Lantern Sound.wav'
    wavfile.write(result,RATE,total.astype('float32'))
    level,peak=loudness(result)
    bars=[]
    for i in range(32):
        bar=total[i*BAR*30:(i+1)*BAR*30]
        bars.append(dict(bar=i+1,peak=float(abs(bar).max()),**stats(bar)))
    report.update(mix=digest(result),lufs=level,dbtp=peak,bars=bars,
                  last=int(np.flatnonzero(total.any(axis=1))[-1]),**stats(total))
    write(dest/'report.json',report)
    print('Mix',level,peak,'mono loss',report['mono_loss_db'],'last frame',report['last'])
    if peak>-1.5 or max(b['mono_loss_db'] for b in bars)>.8:
        raise ValueError('Review headroom / fold before delivery')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('worker','source','dest'):
        parser.add_argument(name,type=Path)
    args=parser.parse_args()
    if not args.source.exists():prepare(args.source)
    render(**vars(args))
