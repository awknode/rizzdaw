#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Neon Cathedral. Original music, patch designs and audio: CC0-1.0."""

import argparse
import json
import subprocess
import tempfile
import uuid
from pathlib import Path

import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfilt


TITLE = 'Neon Cathedral'
HERE = Path(__file__).resolve().parent
DATE = '2026-12-13T00:00:00Z'
BAR = 3840
RATE = 48000
PATTERN = 'org.rizzdaw.pattern'
MIX = 'org.rizzdaw.mix'


def uid(tag):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, TITLE + '/' + tag))


def fx(kind, **params):
    return dict(type='builtin.' + kind, params=params, enabled=True)


def rack(name, devices):
    return [dict(d, id=uid(f'{name}/fx/{i}')) for i, d in enumerate(devices)]


def hall(mix, decay=3200, delay=32):
    return fx('reverb', mode='hall', mix=mix, predelay_ms=delay, size=74,
              decay_ms=decay, damping=47, width=100)


def echo(mix, feedback=34, division='dotted_eighth'):
    return fx('delay', sync='on', division=division, feedback=feedback,
              ping_pong='on', filter_hz=4200, mix=mix)


def spread(mix, rate, depth):
    return fx('chorus', rate_hz=rate, depth=depth, delay_ms=17, stereo=92, mix=mix)


def image(width, bass=130):
    return fx('imager', width=width, mono_bass_hz=bass)


def project(tracks, media, master=()):
    song = dict(id=uid('project'), title=TITLE, created_utc=DATE, modified_utc=DATE,
                tempo_bpm=100, ppq=960, sample_rate_hint=RATE, extensions={},
                loop=dict(start_ticks=40*BAR, end_ticks=48*BAR, enabled=False),
                master=dict(devices=rack('Master', master), volume_db=0),
                media=media, tracks=tracks)
    return dict(app_version='0.1.0', project=song, rizz='project', schema_version=1)


def lane(points):
    return [dict(tick=round((bar-1)*BAR), value=value) for bar, value in points]


def track(name, color, level=0, balance=0, devices=(), vol=(), pan=(), lp=(), duck=0):
    t = dict(id=uid(name), kind='audio', name=name, color='#'+color, clips=[],
             devices=rack(name, devices), volume_db=level, pan=balance, mute=False, solo=False)
    if vol or pan or lp or duck:
        t[MIX] = dict(version=1, role='Track', output=None, send=None, send_db=-12,
                      duck_from=uid('Piston') if duck else None, duck_db=duck or 9,
                      volume=lane(vol), pan=lane(pan), cutoff=lane(lp), position=None)
    return t


def clip(t, name, file, start, length, gain=0, fade=0):
    c = dict(id=uid(f"{t['name']}/{start}"), name=name, media=uid(file), color=t['color'],
             source_offset_frames=0, start_ticks=start, length_ticks=length,
             gain_db=gain, fade_in_ticks=0, fade_out_ticks=fade, fade_shape='linear')
    t['clips'].append(c)
    return c


def tone(bank, a, b, blend, adsr, cutoff, movement, **params):
    attack, decay, sustain, release = adsr
    matrix = [dict(source=src, target=dst, depth=d) for src, dst, d in movement]
    p = dict(a=a, b=b, blend=blend, interval=0, unison=1, detune=0, sub=0, noise=0,
             filter='Low', cutoff=cutoff, resonance=16, attack=attack, decay=decay,
             sustain=sustain, release=release, rise=0, fall=240, lfo=7, matrix=matrix,
             arp='Off', division=4, gate=75, drive=0, ring=0, chorus=0,
             brightness=0, motion=0, body=0, space=0)
    p.update(params)
    return dict(preset=bank, patch=p)


NOVA = tone('Nova', 'Saw', 'Pulse', 32, (17, 610, 86, 205), 59,
            [('Envelope', 'Phase', 18), ('Lfo', 'Phase', 13), ('Velocity', 'Cutoff', 47),
             ('Envelope', 'Blend', -20)], unison=3, detune=9, lfo=53, drive=19,
            chorus=18, fall=94, sub=18)
BLOOM = tone('Bloom', 'Saw', 'Saw', 23, (435, 1200, 81, 720), 45,
             [('Envelope', 'Cutoff', 26), ('Lfo', 'Blend', 17), ('Key', 'Cutoff', -31),
              ('Lfo', 'Phase', 25)], interval=12, unison=3, detune=13, lfo=4,
             rise=735, fall=1550, drive=13, chorus=42)
SUB = tone('Subspace', 'Saw', 'Triangle', 43, (4, 220, 79, 63), 44,
           [('Envelope', 'Cutoff', 46), ('Envelope', 'Blend', -36),
            ('Velocity', 'Cutoff', 34), ('Key', 'Blend', -22)], drive=31,
           resonance=32, fall=157)
MOSAIC = tone('Mosaic', 'Wire', 'Saw', 53, (3, 127, 9, 40), 32,
              [('Envelope', 'Cutoff', 50), ('Lfo', 'Cutoff', 9), ('Velocity', 'Blend', -18),
               ('Key', 'Cutoff', -14)], arp='Octaves', gate=83, fall=102, drive=8)
GLASS = tone('Glass', 'Bell', 'Triangle', 45, (4, 680, 14, 490), 45,
             [('Envelope', 'Cutoff', 33), ('Envelope', 'Ring', 13),
              ('Velocity', 'Blend', -52), ('Lfo', 'Phase', 3)], fall=360,
             interval=12, detune=4, unison=2, chorus=20)
EMBER = tone('Ember', 'Reed', 'Saw', 55, (119, 880, 72, 382), 42,
             [('Envelope', 'Cutoff', 18), ('Lfo', 'Phase', 11), ('Velocity', 'Blend', -23),
              ('Key', 'Cutoff', -18)], unison=3, detune=7, lfo=47, drive=8, rise=160)

# Bass, pad voicing and three pivot notes for the changing octave ostinato.
CHORDS = {
    'F': (30, [49, 57, 64, 68], [54, 61, 57]),  # F#m9
    'D': (38, [50, 57, 61, 64, 66], [57, 62, 61]),
    'E': (40, [52, 59, 64, 68], [56, 59, 64]),
    'G': (32, [52, 59, 64, 66], [56, 59, 64]),  # Eadd9/G#
    'A': (33, [52, 57, 59, 64, 69], [57, 61, 64]),
    'C': (37, [52, 57, 61, 64], [57, 64, 61]),  # A/C#
    'B': (35, [54, 57, 62, 64, 71], [54, 59, 62]),
    'S': (40, [50, 57, 59, 66], [57, 62, 59]),  # D6/E
    'X': (37, [49, 56, 59, 65, 68], [56, 61, 65]),  # C#7
    'T': (30, [49, 54, 57, 61, 68], [54, 61, 57]),
}
SECTIONS = [
    (1, 'Threshold', 'FDSX'), (5, 'Night drive', 'FCDS'), (9, 'Overpass', 'FGAB'),
    (13, 'Lanterns', 'DCBE'), (17, 'The climb', 'DCBX'),
    (21, 'Cathedral', 'DEFC'), (25, 'North window', 'DBSX'),
    (29, 'Still water', 'FCDG'), (33, 'Vespers', 'BFCD'),
    (37, 'Ignition', 'BDSX'), (41, 'Return', 'DEFC'), (45, 'Rose window', 'DBEA'),
    (49, 'Crown', 'DCBX'), (53, 'Afterimage', 'T'),
]


def note(step, length, key, velocity):
    return dict(start=round(step*240), duration=round(length*240), key=key, velocity=velocity)


def phrase(t, bar, title, patch, notes):
    if not notes:
        return
    notes.sort(key=lambda n: (n['start'], n['key']))
    for n in notes:
        assert 0 <= n['start'] < n['start'] + n['duration'] <= 4*BAR, (title, n)
    file = f"{patch['preset']}-{bar:02}.wav"
    c = clip(t, title, file, (bar-1)*BAR, 4*BAR)
    midi = dict(version=1, bars=4, step=240, root=6, scale='Minor', tone=patch, notes=notes)
    c[PATTERN] = dict(version=1, instrument='synth', midi=midi)


def foundations():
    pad = track('Vault', '947BF4', 4, -.08, [spread(48, .31, 31), hall(32, 3850), image(154)],
                vol=[(1,-6), (3,1), (5,0), (13,-2), (21,1), (29,0), (33,-3), (41,1), (53,0), (56,-12)],
                lp=[(1,690), (4,2600), (5,950), (13,1800), (21,6800), (28,4300),
                    (29,620), (37,1400), (41,10000), (53,5500), (56,860)], duck=8)
    bass = track('Vector', 'F869A6', 0, devices=[fx('saturation', mode='tape', drive_db=5,
                 tone=7, mix=48, output_db=-1)], lp=[(1,470), (5,3100), (17,2400), (21,7200),
                 (28,7000), (29,320), (37,850), (41,8400), (53,1800)], duck=10)
    arp = track('Lattice', '52DCCF', 5, devices=[echo(30, 42), hall(27, 1900)],
                pan=[(1,-.44), (5,.38), (13,-.5), (21,.47), (29,-.46), (37,.5), (45,-.47), (53,.38)],
                lp=[(1,600), (5,4900), (12,1800), (21,7200), (29,960), (41,8800), (52,6500)])
    for bar, title, changes in SECTIONS:
        pads, low, sparks = [], [], []
        for i, symbol in enumerate(changes):
            root, chord, pivots = CHORDS[symbol]
            s, b = 16*i, bar+i
            stop = 12 if b in (20, 40) else 16
            for j, key in enumerate(chord):
                length = 27 if b == 53 else stop - (1.8 if i == 3 else .85)
                pads.append(note(s+.075*j, length, key, 92-4*j))
            if b <= 4 or 29 <= b <= 36 or b == 53:
                if b not in (30, 31, 32):
                    low.append(note(s, 25 if b == 53 else 13, root, 90 if b == 53 else 72))
            else:
                for k in range(0, stop, 2):
                    high = k % 4 == 2
                    key = root + (12 if high else 0)
                    if k == 10 and i % 2:
                        key = root + 7
                    if b in (8, 12, 16, 24, 28, 44, 48, 52) and k == 14:
                        key = root+7
                    if (b in (28, 52) and k >= 12) or (b == 37 and k % 4):
                        continue
                    low.append(note(s+k, 1.4 if high else 1.76, key, 94 if high else 117))
                if i % 2 and stop == 16 and b not in (28, 52):
                    low[-1]['duration'] = 175
                    low.append(note(s+15, .77, root, 84))
            if b in (1, 2, 29, 30, 31, 32, 33, 34, 53):
                continue
            for j, pivot in enumerate((0, 1, 2, 1) if i % 2 == 0 else (0, 2, 1, 2)):
                if j*4 >= stop or (b in (28, 52) and j == 3):
                    continue
                if (b <= 4 or 35 <= b <= 36) and j % 2 == 0:
                    continue
                sparks.append(note(s+4*j, 3.94, pivots[pivot], (90, 76, 101, 78)[j]))
        phrase(pad, bar, title, BLOOM, pads)
        phrase(bass, bar, title, SUB, low)
        phrase(arp, bar, title, MOSAIC, sparks)
    return bass, pad, arp


# Lines in sixteenths: onset, pitch, held length, optional accent.
HOOK = [
    [(0,66,2.7), (3,73,2.7), (6,74,6.6,123), (13,69,2.5)],
    [(0,68,5), (6,66,1.6), (8,68,2.5), (11,71,3.2), (15,73,.8,88)],
    [(0,76,6,121), (6,73,2.6), (9,71,1.6), (11,69,4.3)],
    [(2,64,2), (5,66,1.6), (7,69,4.5), (12,68,1.5), (14,64,1.5)],
]


def lines(t, patch, music):
    for bar, title, rows in music:
        seq = []
        for i, row in enumerate(rows):
            for step, key, dur, *accent in row:
                seq.append(note(16*i+step, dur, key, accent[0] if accent else 111))
        phrase(t, bar, title, patch, seq)


def melodies():
    solo = track('Spire', 'FFBA53', 6, devices=[spread(23, .41, 16), echo(21), hall(23, 2600)],
                 vol=[(5,0), (17,1), (21,3), (28,3), (37,0), (41,3), (49,3), (53,0)],
                 lp=[(5,2300), (13,3600), (20,6200), (21,12000), (29,8200), (37,1700), (41,12000)])
    chime = track('Belfry', '47CFF7', 6, .18, [echo(34, 44), hall(40, 4500, 15)],
                  vol=[(1,4), (5,0), (20,-1), (29,5), (37,0), (53,3)])
    choir = track('Procession', 'ED8094', 2, .27, [spread(38, .27, 24), hall(30), image(138)], duck=5)
    lines(solo, NOVA, [
        (5, 'Underpass', [[], [(10,61,2), (13,64,2)],
                           [(0,66,5), (6,61,2), (9,64,5)], [(2,59,4), (8,57,2), (11,59,3)]]),
        (9, 'Open road', [[(0,61,7), (9,64,2), (12,66,3)], [(2,68,6), (9,64,4)],
                          [(0,69,5), (6,68,2), (8,64,3), (12,61,3)], [(0,62,7), (10,59,4)]]),
        (13, 'Beacon', [[(0,66,3), (4,69,2), (7,73,7)], [(2,71,3), (6,69,5), (12,64,3)],
                        [(0,66,4), (6,62,2), (8,66,3), (12,69,3)], [(0,68,8), (10,64,4)]]),
        (17, 'Ascent', [[(0,66,2), (3,69,2), (6,73,6), (13,74,2)], [(0,73,4), (6,71,2), (9,69,6)],
                        [(0,71,3), (4,69,2), (7,66,4), (12,62,3)], [(0,65,10), (14,61,1.5,90)]]),
        (21, 'Crown of light', HOOK),
        (25, 'Suspended', [HOOK[0], [(0,71,5), (6,69,2), (8,66,2), (11,71,4)],
                           [(0,74,3), (3,76,2), (6,78,6,120), (13,76,2)], [(0,77,6), (7,73,4)]]),
        (37, 'From the depths', [[(0,59,9)], [(2,62,8), (12,64,3)],
                                 [(0,66,6), (7,69,5), (13,71,2)], [(0,73,10), (14,61,1.5)]]),
        (41, 'All windows lit', HOOK),
        (45, 'Fire in the glass', [HOOK[0], [(0,71,5), (6,69,2), (8,71,2), (11,74,4)],
                                  [(0,76,3), (3,71,2), (6,76,5), (12,78,3)],
                                  [(0,81,6,115), (7,80,2), (9,76,3), (13,73,2)]]),
        (49, 'Summit', [[(0,78,3), (3,76,2), (6,74,6), (13,69,2)], [(0,73,6), (7,71,4), (12,69,3)],
                        [(0,71,4), (5,69,2), (8,66,5), (14,62,1.6)], [(0,65,7), (8,61,4)]]),
        (53, 'Home', [[(0,66,17,101)]]),
    ])
    lines(chime, GLASS, [
        (1, 'Signal', [[(0,66,2), (3,73,2), (6,74,5), (13,69,2)], [(6,64,3), (11,61,2)],
                       [(0,59,2), (3,66,2), (6,69,5)], [(0,68,3), (6,65,2), (10,61,3)]]),
        (5, 'Flicker', [[(0,78,4), (6,73,2)], [(0,76,3), (6,73,2)], [], [(13,71,2)]]),
        (13, 'Glints', [[(14,78,2)], [(0,76,3)], [(14,74,2)], [(0,71,3)]]),
        (21, 'Halo', [[], [(4,76,2)], [], [(0,73,2), (4,76,3)]]),
        (29, 'Submerged', [[(0,78,6), (8,73,3), (13,69,2)], [(0,64,5), (10,61,4)],
                          [(0,66,2), (3,73,2), (6,74,5), (13,69,2)], [(0,68,6), (8,64,3), (12,59,3)]]),
        (33, 'Ripples', [[(0,62,3), (3,66,2), (6,71,5), (12,69,3)], [(0,68,4), (6,66,5)],
                        [(0,64,3), (4,69,2), (7,73,6)], [(0,74,4), (6,69,2), (9,66,4)]]),
        (41, 'Flying sparks', [[(0,78,2), (3,85,2), (6,86,4)], [(4,76,2)], [], [(0,73,2), (4,76,3)]]),
        (53, 'Last light', [[(0,78,4), (6,73,3), (12,69,4)], [(2,68,3,82), (7,66,6,94)]]),
    ])
    lines(choir, EMBER, [
        (17, 'West gallery', [[(0,54,11)], [(0,57,11)], [(0,59,11)], [(0,56,10)]]),
        (21, 'Low arches', [[(0,57,10)], [(0,59,11)], [(0,61,8)], [(0,57,10)]]),
        (25, 'Sanctuary', [[(0,57,11)], [(0,62,11)], [(0,64,11)], [(0,65,10)]]),
        (33, 'Horizon', [[(6,54,8)], [(0,57,10)], [(3,59,7)], [(0,61,10)]]),
        (41, 'Twin spires', [[(0,57,3), (3,64,3), (6,66,8)], [(0,64,5), (6,62,2), (8,64,6)],
                            [(0,69,6), (6,66,3), (10,61,5)], [(0,57,5), (6,61,6)]]),
        (45, 'East gallery', [[(0,57,6), (6,66,7)], [(0,62,6), (6,66,7)],
                             [(0,68,6), (6,71,8)], [(0,73,6), (7,71,3), (10,69,4)]]),
        (49, 'Descending', [[(0,69,6), (6,66,7)], [(0,64,6), (7,61,7)], [(0,62,6), (8,57,7)], [(0,56,10)]]),
        (53, 'Amen', [[(0,54,20)]]),
    ])
    return solo, chime, choir


def save(path, doc):
    path.write_text(json.dumps(doc, indent=2)+'\n', encoding='utf-8')


def probe(cli, folder):
    """Ask Inspire to measure the files and supply its own BLAKE3 hashes."""
    empty = folder/'blank.rizz.json'
    imported = folder/'files.rizz.json'
    save(empty, project([], []))
    actions = [dict(op='audio', file=p.name, name=p.stem) for p in sorted(folder.glob('*.wav'))]
    media = []
    for i in range(0, len(actions), 20):
        subprocess.run([cli, 'apply', empty, '-', imported], check=True, stdout=subprocess.DEVNULL,
                       input=json.dumps(dict(version=1, actions=actions[i:i+20])), text=True)
        for m in json.loads(imported.read_bytes())['project']['media']:
            file = m['rel_path']
            media.append(dict(m, id=uid(file), abs_path=file))
        imported.unlink()
    empty.unlink()
    return sorted(media, key=lambda m: m['rel_path'])


def backings(cli, folder, tracks):
    # Render all four-bar patterns consecutively through the live synth with
    # no inserts. A silent guide makes an unsupported pattern a hard error.
    rate = 12000
    frames = rate*96//10
    guide = 'guide.wav'
    wavfile.write(folder/guide, rate, np.zeros(frames, np.int16))
    dry = track('Dry', 'FFFFFF')
    files = []
    for t in tracks:
        for c in t['clips']:
            midi = c[PATTERN]['midi']
            file = f"{midi['tone']['preset']}-{1+c['start_ticks']//BAR:02}.wav"
            d = clip(dry, file, guide, len(files)*BAR*4, BAR*4)
            d[PATTERN] = c[PATTERN]
            files.append(file)
    score, audio = folder/'dry.rizz.json', folder/'dry.wav'
    save(score, project([dry], probe(cli, folder)))
    subprocess.run([cli, 'render', score, audio, '--rate', str(rate)], check=True)
    fs, data = wavfile.read(audio)
    assert fs == rate and len(data) == frames*len(files)
    for file, samples in zip(files, data[:, 0].reshape(-1, frames)):
        assert 0.001 < np.max(np.abs(samples)) < 1, file
        wavfile.write(folder/file, rate, np.rint(samples*32767).astype(np.int16))
    for p in [score, audio, folder/guide]:
        p.unlink()


def percussion(folder):
    rng = np.random.default_rng(1138)
    tau = 2*np.pi

    def time(steps):
        return np.arange(steps*7200)/RATE

    def noise(t, low, high):
        x = sosfilt(butter(2, [low, high], 'bandpass', fs=RATE, output='sos'),
                    rng.standard_normal(len(t)))
        return x/np.std(x)

    def write(name, x):
        x *= np.minimum(1, np.arange(len(x))[::-1]/600)
        wavfile.write(folder/(name+'.wav'), RATE, np.rint(30000*x/np.max(np.abs(x))).astype(np.int16))

    # Three cooperating pitch dives: rounded fundamental, hard sync tick,
    # and a shorter midrange knock that survives on small speakers.
    t = time(3)
    phase = tau*(46.25*t+2.2*(1-np.exp(-t/.026))+.36*(1-np.exp(-t/.002)))
    thud = np.sin(phase) + .22*np.sin(2*phase)*np.exp(-t/.08)
    thud += .32*noise(t, 1800, 5300)*np.exp(-t/.006)
    write('Kick', np.tanh(1.75*thud*np.exp(-t/.129)))

    t = time(4)
    body = np.sin(tau*(185*t+1.75*(1-np.exp(-t/.014)))) * np.exp(-t/.098)
    body += .42*np.sin(tau*344*t)*np.exp(-t/.06)
    # A loose flam and rising wash of short room reflections under the wires.
    wires = np.zeros_like(t)
    for lag in (0, .012, .021, .035):
        wires += noise(t, 1900, 10600)*np.where(t >= lag, np.exp(-(t-lag)/.029), 0)
    room = noise(t, 620, 6900)*np.minimum(1, t/.05)*np.exp(-t/.35)
    write('Snare', np.tanh(body + .41*wires + .29*room)*np.clip((.32-t)/.054, 0, 1))

    for name, hz in [('Tom-H', 146.83), ('Tom-M', 110), ('Tom-L', 73.42)]:
        t = time(3)
        dive = tau*(hz*t+2*(1-np.exp(-t/.043)))
        skin = np.sin(dive)+.4*np.sin(1.55*dive)+.15*noise(t, 1200, 4400)*np.exp(-t/.018)
        write(name, np.tanh(1.7*skin*np.exp(-t/.112)))

    # One-bar hats. The bright open accents can be replaced independently
    # by swapping the strip for the closed or half-time take.
    for name, beats in [('Tick', range(2,16,4)), ('Silver', range(0,16,2)), ('Flare', range(16))]:
        x = np.zeros_like(time(16))
        for step in beats:
            start = step*7200 + int(rng.integers(0, 220)) + (265 if step%2 else 0)
            t = time(2)[:len(x)-start]
            decay = .083 if step%4 == 2 and name != 'Tick' else .028
            hit = noise(t, 6600, 14500) + .25*noise(t, 3100, 5300)
            hit += .23*sum(np.sin(tau*f*t) for f in (7109, 8963, 11271))
            amp = (.61, .32, .89, .44)[step%4] * rng.uniform(.88, 1.12)
            x[start:start+len(t)] += amp*hit*np.exp(-t/decay)
        write(name, x)
    t = time(14)
    metal = .11*sum(np.sin(tau*rng.uniform(4200, 12400)*t) for _ in range(23))
    air = noise(t, 3400, 14600)
    write('Mist', (air + metal)*np.exp(-t/.51))
    t = time(16)
    sweep = noise(t, 700, 6200)*np.exp((t-2.4)/.66) + noise(t, 4100, 13300)*np.exp((t-2.4)/.26)
    write('Updraft', sweep)


def drums():
    kick = track('Piston', 'FF625F', -9)
    snare = track('Thunder', 'FC885D', -4, devices=[
        fx('reverb', mode='plate', size=63, predelay_ms=14, decay_ms=1580, damping=31, mix=39),
        fx('gate', threshold_db=-11, attack_ms=.25, hold_ms=93, release_ms=14, hysteresis_db=1)])
    hat = track('Filament', 'FFDC75', -12, -.1, [spread(22, .57, 24)])
    tom = track('Arc', 'F4A977', -10, devices=[hall(26, 1740, 12)])
    wash = track('Air', '90D5C1', -12, devices=[spread(38, .32, 40), hall(38, 3720)],
                 pan=[(1,-.55), (5,.35), (13,-.5), (21,.47), (29,-.48), (41,.45), (53,-.33)])

    def hit(t, b, step, name, length, gain=0):
        start = (b-1)*BAR + round(240*step)
        clip(t, name, name+'.wav', start, round(240*length), gain, 32)

    for b in [1, 29, 33, 35, 36, 53]:
        hit(kick, b, 0, 'Kick', 3, -5 if b != 53 else 0)
    for b in [*range(5,29), *range(37,53)]:
        chorus = 21 <= b <= 28 or b >= 41
        stop = 12 if b in (20, 28, 40, 52) else 16
        pattern = [0, 4, 8, 12]
        if b <= 12:
            pattern = [0, 6, 8, 14] if b%2 else [0, 6, 10]
        if b in (37, 38):
            pattern = [0, 8]
        if b in (16, 24, 44, 48):
            pattern = [0, 4, 8, 11, 14]
        for j, k in enumerate(pattern):
            if k < stop:
                length = min(3, (pattern+[16])[j+1]-k)
                hit(kick, b, k, 'Kick', length, -2 if k%4 else 0)
        hits = [4, 12]
        if b in (37, 38):
            hits = [8]
        if b in (20, 40):
            hits = [4, 8, 10, 11]
        if b in (8, 16, 24, 44, 48):
            hits += [14]
        for j, k in enumerate(hits):
            if k < stop:
                gap = (hits+[16])[j+1]-k
                hit(snare, b, k+.031, 'Snare', min(4, gap-.04), -4 if k in (10,11,14) else 0)
        name = 'Flare' if chorus else 'Tick' if b in (5, 6, 37, 38) else 'Silver'
        hit(hat, b, 0, name, stop, 1 if chorus else -1)
    for b, steps in [(4,[10,12,14]), (12,[12,14]), (19,[10,13,14]), (20,[8,10,11]),
                     (27,[10,13,14]), (28,[10,12,13,14]), (36,[12,14]), (39,[10,13,14]),
                     (40,[6,8,10,11]), (48,[10,12,14]), (52,[8,10,11])]:
        for j, k in enumerate(steps):
            n = min(3, (steps+[16])[j+1]-k)
            hit(tom, b, k, ['Tom-H', 'Tom-M', 'Tom-L'][min(j,2)], n, -1 if j == 0 else 0)
    for b in (4, 12, 20, 28, 36, 40, 48, 52):
        hit(wash, b, 0, 'Updraft', 16, 2 if b in (20,40) else -3)
    for b in (5, 13, 21, 25, 29, 37, 41, 45, 49, 53):
        hit(wash, b, 0, 'Mist', 14, 3 if b in (21,41,53) else 0)
    for t in (kick, wash):
        t['clips'].sort(key=lambda c: c['start_ticks'])
    return kick, snare, hat, tom, wash


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    args = parser.parse_args()
    cli = args.cli.resolve()
    bass, pad, arp = foundations()
    lead, bell, choir = melodies()
    synths = [lead, pad, bass, arp, bell, choir]
    master = [fx('saturation', mode='tape', drive_db=3, tone=2, mix=35, output_db=-1),
              image(114, 117), fx('limiter', drive_db=.8, ceiling_db=-1.6, release_ms=96)]
    with tempfile.TemporaryDirectory(dir=HERE) as tmp:
        folder = Path(tmp)
        backings(cli, folder, synths)
        percussion(folder)
        doc = project([*synths, *drums()], probe(cli, folder), master)
        path = folder/(TITLE+'.rizz.json')
        save(path, doc)
        subprocess.run([cli, 'validate', path], check=True)
        for file in folder.glob('*.wav'):
            file.replace(HERE/file.name)
        path.replace(HERE/path.name)


if __name__ == '__main__':
    main()
