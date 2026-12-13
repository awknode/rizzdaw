#!/usr/bin/env python3
"""Gravity. Code: MIT OR Apache-2.0. Score and generated audio: CC0-1.0."""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import uuid
import wave

import numpy as np
from blake3 import blake3
from scipy.io import wavfile
from scipy.signal import butter, sosfilt


HERE = Path(__file__).resolve().parent
BPM, RATE, BAR = 144, 48000, 3840
BEAT = 60 / BPM
STAMP = '2026-12-13T00:00:00Z'
MIX, PATTERN = 'org.rizzdaw.mix', 'org.rizzdaw.pattern'
tracks, pool, scores = [], {}, {}
noise = np.random.default_rng(0xF10A7)


def uid(key):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, 'org.rizzdaw.gravity/' + key))


def device(kind, **values):
    return dict(type='builtin.' + kind, enabled=True, params=values)


def rack(name, effects):
    return [dict(effect, id=uid(f'{name}/insert/{i}')) for i, effect in enumerate(effects)]


def track(name, color, volume, *effects, pan=0, duck=0, cutoff=(), gain=(), balance=()):
    def curve(points):
        return [dict(tick=round((bar-1)*BAR), value=value) for bar, value in points]
    t = dict(id=uid(name), name=name, color='#'+color, kind='audio', clips=[],
             mute=False, solo=False, pan=pan, volume_db=volume, devices=rack(name, effects))
    t[MIX] = dict(version=1, role='Track', output=None, send=None, send_db=-12,
                  duck_from=uid('Hull Kick') if duck else None, duck_db=duck, position=None,
                  volume=curve(gain), pan=curve(balance), cutoff=curve(cutoff))
    tracks.append(t)
    return t


def project(channels, media, *effects):
    p = dict(title='Gravity', id=uid('session'), created_utc=STAMP, modified_utc=STAMP,
             ppq=960, tempo_bpm=BPM, sample_rate_hint=RATE, extensions={},
             loop=dict(enabled=False, start_ticks=8*BAR, end_ticks=16*BAR),
             master=dict(volume_db=0, devices=rack('master', effects)),
             media=media, tracks=channels)
    return dict(app_version='0.1.0', rizz='project', schema_version=1, project=p)


def wav(directory, name, y, rate=RATE):
    path = directory / (name+'.wav')
    assert np.max(np.abs(y)) < 1
    with wave.open(str(path), 'wb') as f:
        f.setparams((1, 2, rate, 0, 'NONE', 'not compressed'))
        f.writeframes(np.rint(y*32767).astype('<i2').tobytes())
    return dict(id=uid(name), abs_path=path.name, rel_path=path.name, channels=1,
                rate=rate, frames=len(y), blake3=blake3(path.read_bytes()).hexdigest())


def clip(ch, slug, label, start, duration, db, fade=0):
    c = dict(id=uid(f'{ch["name"]}/{start}'), media=uid(slug), source_offset_frames=0,
             start_ticks=start, length_ticks=duration, name=label, color=ch['color'],
             gain_db=db, fade_shape='linear', fade_in_ticks=0, fade_out_ticks=fade)
    ch['clips'].append(c)
    return c


def play(ch, slug, label, bars, patch, notes, placements):
    # Sixteenth-note positions; fractional values are off-grid pushes, flams and tuplets.
    events = []
    for start, key, duration, velocity in sorted(notes):
        start = round(start*240)
        end = start + round(duration*240)
        assert 0 <= start < end <= bars*BAR and 0 < velocity <= 127
        events.append(dict(start=start, key=key, duration=end-start, velocity=velocity))
    midi = dict(version=1, bars=bars, root=6, step=240, scale='Minor', tone=patch, notes=events)
    for bar, gain in placements:
        c = clip(ch, slug, label, (bar-1)*BAR, bars*BAR, gain)
        c[PATTERN] = dict(version=1, instrument='synth', midi=midi)
    scores[slug] = c


def print_scores(cli):
    # Ask Inspire for actual mono dry backing audio, not a second implementation
    # of its synth. One temporary timeline; no FX, no gain, hard left = unity.
    rate = 24000
    with tempfile.TemporaryDirectory(dir=HERE) as folder:
        directory = Path(folder)
        longest = max(c['length_ticks'] for c in scores.values())
        blank = wav(directory, 'guide', np.zeros(longest*rate//2304), rate)
        lane = dict(tracks[0], volume_db=0, pan=-1, devices=[], clips=[])
        del lane[MIX]
        at = 0
        for source in scores.values():
            lane['clips'].append(dict(source, media=blank['id'], gain_db=0, start_ticks=at))
            at += source['length_ticks']
        sheet = directory / 'dry.rizz.json'
        sheet.write_text(json.dumps(project([lane], [blank])))
        out = directory / 'dry.wav'
        subprocess.run([cli, 'render', sheet, out, '--rate', str(rate)], check=True)
        hz, data = wavfile.read(out)
        assert hz == rate and len(data) == at*rate//2304
        for slug, source in zip(scores, lane['clips']):
            first = source['start_ticks']*rate//2304
            end = first + source['length_ticks']*rate//2304
            audio = data[first:end, 0]
            assert np.max(np.abs(audio)) > .01, slug
            pool[slug] = wav(HERE, slug, audio, rate)


def voice(preset, a, b, interval, blend, cutoff, adsr, routes, **edit):
    attack, decay, sustain, release = adsr
    matrix = [dict(source=s, target=t, depth=d) for s, t, d in routes]
    p = dict(a=a, b=b, interval=interval, blend=blend, unison=1, detune=0, sub=0,
             noise=0, filter='Low', cutoff=cutoff, resonance=0, attack=attack,
             decay=decay, sustain=sustain, release=release, rise=0, fall=200,
             lfo=12, matrix=matrix, arp='Off', division=4, gate=80, drive=0,
             ring=0, chorus=0, brightness=0, motion=0, body=0, space=0)
    return dict(preset=preset, patch=dict(p, **edit))


def melodic():
    bell = voice('Glass Drop', 'Bell', 'Triangle', 12, 27, 31, (3, 620, 13, 460), [
        ('Envelope', 'Cutoff', 49), ('Envelope', 'Phase', -21),
        ('Velocity', 'Blend', -27), ('Lfo', 'Phase', 6)],
        lfo=53, fall=149, unison=2, detune=5, drive=4, ring=13, sub=17, chorus=15)
    hook = track('Cold Glass', '83DEEE', 6,
                 device('delay', division='dotted_eighth', ping_pong='on',
                        feedback=29, mix=23, filter_hz=3400),
                 device('reverb', mode='plate', mix=27, decay_ms=2660, predelay_ms=33),
                 cutoff=[(1, 1800), (4, 7300), (5, 4800), (8.35, 950), (9, 17500),
                         (19, 15200), (21, 1130), (27, 2600), (29, 7900), (36, 900),
                         (37, 12800), (44, 1700), (45, 18900), (60, 10400),
                         (61, 2100), (65, 5900), (68, 820)],
                 gain=[(1, 4), (8.5, 2), (9, 1), (20, 1), (21, -1), (36, 0),
                       (37, 4), (44.5, 2), (45, 1), (61, 2), (67, 0), (69, -45)])
    # C# / F#-G-F# is the call. Its answer lands a ninth lower, on E#.
    call = [(0,73,2,114), (3.04,78,1.7,102), (5.5,79,.46,71), (6,78,3.1,116),
            (12.06,69,1.1,91), (14,65,1.7,81), (16,66,5,108), (25.1,61,1,75),
            (27,69,1.6,89), (30,73,1.2,77)]
    reply = [(32,74,4,110), (38,73,1.8,103), (41,69,1.5,84), (44.5,66,.45,69),
             (45,69,2,88), (48,68,2.3,109), (52.04,65,3.2,85), (58,61,2.4,99)]
    high = [(32,79,2.8,107), (35.06,78,1.1,84), (38,74,3,99), (44,71,1,78),
            (45.5,73,.4,64), (46,74,.8,77), (48,73,4.8,116), (55,68,2,72)]
    play(hook, 'orbit', 'Orbit', 4, bell, call+reply, [(1,-1),(9,0),(17,0),(45,0)])
    play(hook, 'tilt', 'Tilt', 4, bell, call[:7]+[(26,78,1.4,82),(29,81,2,93)]+high,
         [(5,-1),(13,0),(49,0),(57,0)])
    play(hook, 'shadow', 'Long shadow', 4, bell,
         [(s,k-12,d,v) for s,k,d,v in call[:4]+reply[:3]] + [(50,61,4,106)],
         [(25,2),(33,1),(61,2)])
    play(hook, 'double', 'Double exposure', 4, bell,
         call + reply + [(s,k-12,d,v-34) for s,k,d,v in call[:4]+reply[:3]], [(53,-1)])
    play(hook, 'thaw', 'Thaw', 4, bell, [
        (0,69,5,91),(6,73,3,85),(13,74,2,81),(19,78,4,101),(28,73,2,79),
        (32,74,6,89),(40,71,2,81),(43,69,2,72),(48,66,8,95)], [(37,0)])
    play(hook, 'zero', 'Zero g', 4, bell, [(0,61,6,80),(4,66,5,78),
         (9,67,.7,57),(10,66,9,101),(16,78,7,59)], [(65,0)])

    cloud = voice('Bloom Ash', 'Saw', 'Triangle', 0, 54, 38, (312,1100,59,924), [
        ('Lfo','Blend',22), ('Lfo','Phase',12), ('Envelope','Cutoff',26),
        ('Key','Cutoff',-19)], rise=445, fall=905, lfo=7, unison=3, detune=17, chorus=39)
    tide = track('Redshift', 'B698FD', -1,
                 device('filter', mode='high_pass', freq_hz=141),
                 device('chorus', rate_hz=.31, depth=53, stereo=95, mix=46),
                 device('reverb', mode='hall', decay_ms=3980, size=82, mix=48), duck=5,
                 gain=[(1,0),(7.8,1),(8.7,-15),(13,-1),(18,-2),(37,1),
                       (44,3),(44.8,-12),(49,-1),(57,0),(65,-1),(67,-3),(69,-42)])

    def spread(events):
        return [(s+i*.095,n,d-i*.13,v-i*4) for s,d,v,keys in events for i,n in enumerate(keys)]
    play(tide, 'eclipse', 'Eclipse', 4, cloud, spread([
        (0,21,81,[42,49,57,61]), (26,4,67,[52,57]), (32,10,85,[38,54,57,61]),
        (47,10,77,[49,56,62,65])]), [(1,0),(17,-2),(53,-1)])
    play(tide, 'halo', 'Halo', 4, cloud, spread([
        (2,14,74,[49,54,57]), (22,6,67,[45,54,61]), (32,11,81,[43,54,59,62]),
        (48,5,84,[49,56,65])]), [(5,0),(13,-1),(49,-1),(57,0)])
    play(tide, 'parallax', 'Parallax', 4, cloud, spread([
        (0,25,96,[38,45,54,61]), (16,9,60,[57,64]), (32,23,87,[35,50,57,61]),
        (53,6,61,[54,59])]), [(37,0)])
    play(tide, 'bluehour', 'Blue hour', 4, cloud, spread([
        (0,12,91,[43,50,54,59]), (15,11,81,[42,49,57,61]),
        (32,12,92,[38,50,57,61]), (47,9,88,[37,53,59,62])]), [(41,0)])
    play(tide, 'landing', 'Landing', 4, cloud, spread([(0,20,79,[42,49,57,61,66])]), [(65,0)])

    reed = voice('Ember Smoke', 'Pulse', 'Wire', 12, 13, 31, (52,510,47,186), [
        ('Lfo','Phase',21), ('Envelope','Phase',34), ('Envelope','Cutoff',31),
        ('Velocity','Blend',29)], lfo=51, rise=5, fall=193, drive=8, chorus=37, noise=2)
    cry = track('Distress Call', 'E487C1', 3,
                device('phaser', rate_hz=.39, depth=71, mix=28, feedback=19),
                device('delay', division='quarter_triplet', feedback=37, ping_pong='on', mix=27),
                device('reverb', mode='hall', decay_ms=2260, mix=32), pan=.13,
                balance=[(21,-.37),(25,.33),(30,-.28),(37,-.1),(44,.4),(46,0),(61,-.33)])
    play(cry, 'mayday', 'Mayday', 4, reed, [
        (2,57,4,97),(6.1,56,1.2,75),(10,54,6,111),(22,61,2,92),(25,64,2,81),
        (28,66,3,92),(32,62,9,108),(45,61,2,81),(48,59,2,78),(51,56,4,101),
        (57,53,3,86)], [(21,1),(29,1)])
    play(cry, 'flares', 'Flares', 4, reed, [
        (10,61,4,87),(20,64,2,74),(22,66,5,94),(37,66,2,73),
        (39,67,1,76),(40,66,4,95),(52,65,7,98)], [(41,2),(49,-2),(57,-1)])
    play(cry, 'flare-up', 'Overtone', 2, reed,
         [(6,73,2,71),(9,74,.7,66),(10,73,4,79),(20,68,2,74),(23,65,4,83)],
         [(15,-2),(55,-1)])


def subspace():
    sub = voice('Subspace Floor', 'Sine', 'Triangle', 12, 14, 36, (5,1350,46,51), [
        ('Envelope','Phase',-68), ('Envelope','Blend',20),
        ('Velocity','Cutoff',29), ('Envelope','Cutoff',39)], fall=48, drive=23)
    bass = track('Subspace 808', 'FF7061', 4,
                 device('saturation', mode='tube', drive_db=9, output_db=-4, mix=47),
                 device('filter', mode='high_pass', freq_hz=23), duck=6)
    # The holes are part of the score: some are rests and some accept bend clips.
    def line(name, tag, bars, events, starts):
        play(bass, name, tag, bars, sub, [(s,k,d,v) for s,k,d,v in events],
             [(bar,4) for bar in starts])
    line('mass', 'Mass', 4, [(0,30,9,126),(10,30,1.35,113),(16,30,3,123),
         (22,30,5,117),(29.5,33,1.8,112),(32,26,7.5,125),(43,38,1.3,103),
         (45,26,2.1,118),(48,25,6,126),(54,25,1.6,110)], [9,17,45,53])
    line('tether', 'Tether', 4, [(0,30,5,124),(6,30,7,117),(18,30,2.5,121),
         (21,30,4,116),(32,31,9,123),(42,31,4,119),(48,25,6,125),
         (54.5,37,1.25,99)], [13,49,57])
    line('vacuum', 'Vacuum', 4, [(0,30,13,126),(19,30,5,118),
         (32,26,5.4,126),(38,26,7,118),(51,25,4,123)], [21,29])
    line('meteor', 'Meteor', 4, [(0,30,3,125),(5,30,1.4,110),(7,30,7,119),
         (16,30,6,121),(27,33,1,99),(28.5,33,1.4,103),(32,26,11,126),
         (46,26,1,105),(48,25,4,120)], [25,33])
    line('foothold', 'Foothold', 2, [(0,30,10,116),(21,30,2,107)], [7,61])
    line('home', 'Home', 2, [(0,30,18,121)], [65])

    rim = voice('Impact Wood', 'Comb', 'Bell', 19, 26, 52, (1,133,0,50), [
        ('Envelope','Phase',-91), ('Envelope','Cutoff',42),
        ('Envelope','Ring',33), ('Velocity','Blend',40)], noise=17, fall=13,
        drive=12, resonance=33, ring=17)
    pins = track('Impact Pins', 'EBC56C', 2,
                 device('delay', division='eighth_triplet', feedback=26,
                        mix=23, filter_hz=5300, ping_pong='on'), pan=-.25)
    play(pins, 'lock', 'Lock', 2, rim, [(5.09,66,1,87),(11,61,1,108),(14.5,66,1,75),
         (23,54,1,91),(26,61,1,110),(27.333,61,1,61),(28.667,54,1,88)],
         [(5,1),(11,0),(17,0),(25,0),(33,0),(47,0),(51,0),(57,0),(63,-2)])
    play(pins, 'chain', 'Chain', 2, rim, [(3,54,1,107),(7,61,1,67),(10,66,1,99),
         (19.08,54,1,110),(20.5,66,1,87),(29,54,1,105)],
         [(13,1),(21,1),(29,1),(41,-2),(45,1),(53,1)])


def clock(steps):
    return np.arange(round(steps*RATE*BEAT/4))/RATE


def sine(cycles):
    return np.sin(2*np.pi*cycles)


def sweep(t, base, amount, tau):
    return base*t + tau*amount*(1-np.exp(-t/tau))


def band(y, lo, hi):
    return sosfilt(butter(3, [lo,hi], 'bandpass', fs=RATE, output='sos'), y)


def wind(t, lo, hi):
    z = band(noise.normal(size=len(t)), lo, hi)
    return z/np.std(z)


def sample(name, sound, attack=.00035, release=.007):
    t = np.arange(len(sound))/RATE
    sound *= np.minimum(t/attack,1)*np.minimum(t[::-1]/release,1)
    pool[name] = wav(HERE, name, sound*(.93/np.max(abs(sound))))


def hit(ch, slug, bar, step, db=0, label=None, stop=None):
    ticks = round(pool[slug]['frames']*2304/RATE)
    if stop is not None:
        ticks = min(ticks, round(stop*240)-round(step*240))
    clip(ch, slug, label or slug.capitalize(), (bar-1)*BAR+round(step*240), ticks,
         round(db, 2), min(11,ticks//5))


def slides():
    # Smooth the slopes at the ends of every leg. Integrating frequency, rather
    # than crossfading notes, keeps one continuous cycle even over an octave.
    slip = track('808 Bends', 'FA906A', -9,
                 device('saturation', mode='tube', drive_db=5, output_db=-3, mix=42),
                 device('filter', mode='high_pass', freq_hz=23), duck=5)

    def curve(name, title, points, hits):
        t = clock(points[-1][0])
        step = t*4/BEAT
        pitch = np.full_like(t, points[0][1])
        for (x,a),(y,b) in zip(points,points[1:]):
            u = np.clip((step-x)/(y-x),0,1)
            pitch += (b-a)*u*u*(3-2*u)
        freq = 440*2**((pitch-69)/12) + 35*np.exp(-t/.016)
        phase = np.cumsum(freq)/RATE
        motor = sine(phase)+.115*sine(2*phase)+.071*sine(3*phase)
        hard = np.tanh(1.7*motor + .18*sine(4*phase)*np.exp(-t/.32))
        sample(name, hard*(.61+.39*np.exp(-t/.41)), .005, .039)
        for bar, start, gain in hits:
            hit(slip,name,bar,start,gain,title)

    curve('lift', 'F#1 up 8ve', [(0,30),(1,30),(2.7,42),(3.8,42)],
          [(9,12,0),(17,12,-1),(45,12,0),(53,12,0),(62,8,-2)])
    curve('sling', 'F#1 - A2 - F#1', [(0,30),(1.5,30),(2.8,45),(3.45,45),(5,30),(5.8,30)],
          [(14,10,-1),(22,9,-1),(50,10,0),(58,10,0)])
    curve('dive', 'C#2 down 8ve', [(0,37),(1.7,37),(3,25),(5.6,25)],
          [(12,9,0),(20,9,-1),(24,9,0),(30,9,0),(48,9,0),(56,9,0)])
    curve('fall', 'C#2 - F#1 - C#1', [(0,37),(1,37),(2.7,30),(4,30),(6.8,25),(7.7,25)],
          [(16,8,0),(32,8,0),(60,8,0)])
    curve('skip', 'C#1 slingshot', [(0,25),(1.1,25),(1.88,37),(2.65,37),(3.7,30),(4.5,30)],
          [(8,8,-2),(44,8,-1),(52,8,0)])


def forge():
    # The kick dives rapidly through the mids but vacates the sub within ~100 ms.
    t = clock(2)
    phase = sweep(t, 57, 138, .019) + sweep(t,0,1280,.0022)
    head = sine(phase) + .24*sine(2*phase)*np.exp(-t/.041)
    head += .26*wind(t,1800,7400)*np.exp(-t/.002)
    sample('hull', np.tanh(1.92*head*np.exp(-t/.061))*np.exp(-(t/.135)**3))

    # A compact falling shell and rim. Three correlated clap tails start a few
    # ms apart; the last opens into a band of wire hiss instead of a long room.
    t = clock(2.5)
    shell = .97*sine(sweep(t,218,147,.013))*np.exp(-t/.041)
    shell += .44*sine(sweep(t,337,209,.01))*np.exp(-t/.024)
    shell += .29*sine(1350*t)*np.exp(-t/.006)
    claps = sum(np.where(t>d,np.exp(-(t-d)/tau),0) for d,tau in
                [(0,.006),(.009,.004),(.016,.036)])
    crack = .41*wind(t,910,3600)*claps + .23*wind(t,5300,12800)*np.exp(-t/.052)
    sample('snap', np.tanh(1.45*(shell+crack)), attack=.00021)
    t = clock(1)
    sample('flick', np.tanh(.88*wind(t,830,6100)*np.exp(-t/.021) +
                            .58*sine(422*t)*np.exp(-t/.023)))
    for name, ratio, time in [('mica',1,.016), ('mica-low',.72,.02),
                             ('mica-high',1.22,.011), ('spray',.94,.086)]:
        t = clock(3 if name=='spray' else 1)
        # Inharmonic grains with a noisy moving edge; no repeating sample cycle.
        metal = sum(sine(f*ratio*t+.19*sine(t*(2307+i*71)))
                    for i,f in enumerate([6141,7190,7708,8652,9221,10449]))
        edge = wind(t,5400*ratio,15400*ratio) + .28*metal
        sheen = .37*wind(t,9100,18300)*np.exp(-t/.006)
        sample(name, np.tanh(.72*edge)*np.exp(-t/time)+sheen, attack=.00052)


def groove():
    forge()
    boot = track('Hull Kick','FF535A',-4,
                 device('filter', mode='peak', freq_hz=288, gain_db=-2.1, q=1.15))
    snare = track('Wire Snap','FF9F56',-6,
                  device('reverb',mode='ambience',decay_ms=390,mix=13,predelay_ms=7))
    ghosts = track('Flicks','F9C65D',-11,pan=.24)
    hats = track('Mica Hats','75D9AA',-14,
                 device('filter', mode='high_shelf', freq_hz=10100, gain_db=-1.4), pan=-.075,
                 balance=[(1,0),(12.72,0),(13,-.52),(13.5,0),(18.5,0),(19,.56),(20,0),
                          (28.3,0),(28.48,-.69),(29,0),(36,.27),(42,0),(44,-.5),
                          (45,0),(48.45,0),(48.98,.51),(49,0),(57,0),(59,-.26),(61,0)])
    openhat = track('Open Air','56C9C4',-16,
                    device('flanger',rate_hz=.17,depth=68,mix=22,feedback=21),pan=.24)
    # Kick subscores. Backbeats sit 5 ms late, rims are pushed; the hat swing
    # stays independent of both. Bar 28 cuts out before the backbeat.
    boots = {
        7:[0],8:[5],9:[0,6,10],10:[0,6,13.5],11:[0,4.5,11,13],12:[0,6,12],
        13:[0,6,13],14:[2,5,10],15:[0,7,10],16:[0],
        17:[0,10,12],18:[0,3,6,13.5],19:[0,11,13],20:[0,6],
        21:[0,7],22:[3,11],23:[0,6],24:[3,10],25:[0,5,7],26:[0,11],27:[0,6,14],28:[0],
        29:[0,6,10],30:[3,9],31:[0,6,11],32:[3],33:[0,5,7],34:[0,11,12.5],35:[0,14],36:[0],
        45:[0,6,10,12],46:[0,6,13.5],47:[0,11,13],48:[0,6,9],49:[0,6],50:[2,5,10],
        51:[0,6,10,14],52:[0,6],53:[0,10],54:[0,3,6,13.5],55:[0,5,11,13],56:[0,9],
        57:[0,6,13],58:[2,5,10],59:[0,7,10],60:[0,6],61:[0],62:[5],65:[0]}
    for bar, kicks in boots.items():
        for i,s in enumerate(kicks):
            trim = 0 if not i else (-3.1 if s-kicks[i-1]<3 else -.95)
            hit(boot,'hull',bar,s,trim,stop=kicks[i+1] if i+1<len(kicks) else 16)
    for bar in [6,7,*range(9,28),*range(29,36),40,42,43,*range(45,63)]:
        hit(snare,'snap',bar,8.05,-3 if bar in [6,7,40,42,43,62] else 0)
    for bar, times in {4:[13],8:[6,7,7.5],10:[15],12:[5,11.5],15:[7],16:[12,13,13.5],
                       19:[14],20:[4,5.5],22:[6.5],26:[13],28:[4,4.67,5.33],31:[7],
                       32:[12,14],34:[14],36:[4,5,6,6.5,7],40:[6],43:[14,15],
                       44:[0,2,4,5,6,6.67,7.33],46:[11],47:[14],48:[5,10],51:[6.5],
                       52:[4,5,6,7],54:[11],56:[6,12],59:[14,15],60:[4,5.5,7],64:[7]}.items():
        for i,s in enumerate(times):
            hit(ghosts,'flick',bar,s-.026 if s else 0, -5+5*(i+1)/len(times),
                stop=times[i+1]-.026 if i+1<len(times) else 16)

    # Each roll replaces the pulse in that span. Counts 3 and 6 give real
    # triplets; changes of metal and velocity turn them into falling ratchets.
    rolls = {6:(12,3,4),8:(4,6,4),9:(14,4,2),10:(4,3,2),12:(12,6,4),
             13:(5,3,1),14:(11,4,2),16:(4,6,4),17:(10,3,2),18:(13,6,3),
             19:(5,4,2),20:(10,3,2),23:(13,3,3),25:(11,4,2),27:(6,3,2),
             28:(4,6,4),29:(14,3,2),30:(6,4,2),31:(11,3,2),32:(12,8,4),
             33:(4,3,2),34:(13,6,3),35:(10,3,2),36:(4,8,4),42:(12,3,4),
             43:(13,6,3),44:(4,8,4),45:(4,3,2),46:(13,6,3),47:(6,4,2),
             48:(10,9,6),49:(12,3,2),50:(4,4,2),51:(7,3,1),52:(4,6,4),
             54:(10,3,2),55:(11,6,3),56:(12,8,4),57:(6,3,2),58:(10,4,2),
             59:(12,6,4),60:(4,6,4),62:(4,3,2)}
    groove_rng = np.random.default_rng(614)
    for bar in [*range(5,37),42,43,44,*range(45,63)]:
        pattern = [0,2,4,6,8,10,12,14]
        if bar in [5,7,21,22,24,53,61,62]:
            pattern = [2,6,10,14]
        elif bar%4==2:
            pattern += [3,11,15]
        elif bar%4==3:
            pattern += [5,13]
        end = {8:8,16:12,20:12,28:8,36:8,44:8,52:8,60:10}.get(bar,16)
        a,n,span = rolls.get(bar,(16,0,0))
        taps = []
        for s in pattern:
            if a<=s<a+span or s>=end:
                continue
            level = (-5.5 if s%2 else -2.3 if s%4 else 0)+groove_rng.uniform(-1,.7)
            offset = .067 if s%2 else .024 if s%4 else 0
            taps.append((s+offset,'mica' if not s%2 else 'mica-low',level))
        for i in range(n):
            j = i if bar%3 else n-i-1
            metal = ['mica-high','mica','mica-low'][j*3//n]
            taps.append((a+i*span/n,metal,-1-4*j/n-(i%2)*1.4))
        taps.sort()
        for i,(s,metal,level) in enumerate(taps):
            stop = taps[i+1][0] if i+1<len(taps) else end
            hit(hats,metal,bar,s,level,stop=stop)
    for bar,step in [(7,10),(9,6),(10,2),(11,14),(13,2),(14,6),(15,10),(17,0),
                     (18,10),(19,6),(22,6),(23,10),(26,2),(29,6),(30,10),(32,2),
                     (33,0),(34,6),(35,10),(43,2),(45,0),(46,10),(47,6),(49,2),
                     (50,6),(51,10),(54,2),(55,6),(57,0),(58,10),(59,6),(61,10)]:
        hit(openhat,'spray',bar,step,stop=16)


def transitions():
    air = track('Airlock', '679FEB', -17,
                device('reverb', mode='hall', decay_ms=2130, mix=37, size=83),
                balance=[(1,-.4),(8.5,.46),(10,0),(16,-.26),(29,.48),(36,0),
                         (42,-.47),(44.5,.5),(45,0),(61,-.3),(65,.33),(68,0)])
    t = clock(24)
    x = t/t[-1]
    # A rising formant built by sweeping through a cluster of narrow noise bands.
    hiss = sum(wind(t,f*.73,f*1.4)*np.exp(-((x-i/5)/.17)**2)
               for i,f in enumerate([390,740,1270,2560,4600,8700]))
    alarm = sine(np.cumsum(138.59*2**(x*3))/RATE)*(.5+.35*sine(2.4*t))
    sample('pressure', (hiss+.82*alarm)*x**1.6, release=.1)
    for bar in [7,35,43]:
        hit(air,'pressure',bar,0,1 if bar==43 else -1)
    t = clock(8)
    note = sum(sine(t*277.18*k+.13*sine(t*4.7))*np.exp(-k*t*1.6)
               for k in [1,2.008,3.02,4.11,7.2])
    sample('return', (note+.22*wind(t,1700,6200)*np.exp(-t*3))[::-1], .12, .018)
    for bar in [4,12,20,28,32,40,48,56,64]:
        hit(air,'return',bar,8,-1,'Reverse C#')
    t = clock(14)
    particle = wind(t,4100,14800)*np.exp(-t*4)
    particle += .48*sine(sweep(t,185,2900,.077))*np.exp(-t*6)
    sample('breach', particle)
    for bar in [9,17,21,29,37,45,53,61,65]:
        hit(air,'breach',bar,0,2 if bar in [9,45] else -2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path, help='Inspire rizzdaw-cli executable')
    args = parser.parse_args()
    melodic()
    subspace()
    slides()
    groove()
    transitions()
    print_scores(args.cli.resolve())
    for ch in tracks:
        ch['clips'].sort(key=lambda c: c['start_ticks'])
        end = 0
        for c in ch['clips']:
            assert c['start_ticks'] >= end, (ch['name'],c['name'],end)
            end = c['start_ticks']+c['length_ticks']
    master = [device('compressor', threshold_db=-13, ratio=1.65, knee_db=5,
                     attack_ms=29, release_ms=106),
              device('imager', width=127, mono_bass_hz=120),
              device('limiter', drive_db=3, ceiling_db=-1.6, release_ms=83)]
    song = project(tracks, list(pool.values()), *master)
    path = HERE / 'Gravity.rizz.json'
    path.write_text(json.dumps(song, indent=2)+'\n', encoding='utf-8', newline='\n')


if __name__ == '__main__':
    main()
