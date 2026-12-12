"""Night Market — score and deterministic sound design. See README for usage."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import uuid
import wave

import numpy as np
from scipy.io import wavfile
from scipy import signal


BPM = 120
BAR = 3840
RATE = 48000
TITLE = 'Night Market'
PROJECT = TITLE + '.rizz.json'
DATE = '2026-12-12T00:00:00Z'
TAU = 2 * np.pi
PATTERN = 'org.rizzdaw.pattern'
RACK = 'org.rizzdaw.rack'
MIX = 'org.rizzdaw.mix'


def identity(name):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, 'org.rizzdaw/night-market/' + name))


def write(path, obj):
    path.write_text(json.dumps(obj, indent=2, ensure_ascii=False) + '\n', encoding='utf8')


def pcm(path, x, rate=RATE):
    assert np.max(abs(x)) < 1
    with wave.open(str(path), 'wb') as f:
        f.setparams((1 if x.ndim == 1 else x.shape[1], 2, rate, 0, 'NONE', ''))
        f.writeframes(np.rint(x * 32767).astype('<i2').tobytes())


def lane(points):
    return [dict(tick=round(b * BAR), value=v) for b, v in points]


def track(name, color, volume=0, pan=0, *, send=None, level=-12, duck=None, depth=4,
          role='Track', movement=(), cutoff=(), ride=()):
    patch = dict(version=1, role=role, output=None, send=identity(send) if send else None,
                 send_db=level, duck_from=identity(duck) if duck else None, duck_db=depth,
                 volume=lane(ride), pan=lane(movement), cutoff=lane(cutoff), position=None)
    return dict(name=name, id=identity(name), kind='audio', clips=[], color='#' + color,
                devices=[], mute=False, solo=False, pan=pan, volume_db=volume, **{MIX: patch})


def session():
    data = dict(id=identity(TITLE), title=TITLE, created_utc=DATE, modified_utc=DATE,
                tempo_bpm=BPM, ppq=960, sample_rate_hint=48000, extensions={},
                loop=dict(start_ticks=4*BAR, end_ticks=12*BAR, enabled=False),
                master=dict(devices=[], volume_db=3.5), media=[], tracks=[])
    return dict(app_version='0.1.0', project=data, rizz='project', schema_version=1)


class Song:
    def __init__(self, cli, folder):
        self.cli = cli
        self.folder = folder
        self.doc = session()
        self.data = self.doc['project']
        self.sources = {}

    def run(self, *args, obj=None):
        subprocess.run([self.cli, *args], input=json.dumps(obj), text=True,
                       check=True, stdout=subprocess.DEVNULL)

    def put(self, channel, bar, name, bars, gain=0, **metadata):
        file = name.lower().replace(' ', '-') + '.wav'
        assert not channel['clips'] or channel['clips'][-1]['start_ticks'] < bar * BAR
        clip = dict(id=identity(f"{channel['name']}/{bar}"), name=name, color=channel['color'],
                    media=identity(file), source_offset_frames=0, start_ticks=bar*BAR,
                    length_ticks=bars*BAR, gain_db=gain, fade_in_ticks=0, fade_out_ticks=0,
                    fade_shape='linear', **metadata)
        channel['clips'].append(clip)
        if file in self.sources:
            first = self.sources[file]
            assert first['length_ticks'] == bars*BAR
            assert all(first[k] == v for k, v in metadata.items())
        else:
            self.sources[file] = clip
        return self.folder / file

    def midi(self, channel, bar, name, tone, phrases, gain=0):
        while not phrases[0]:
            bar += 1
            phrases = phrases[1:]
        while not phrases[-1]:
            phrases = phrases[:-1]
        notes = []
        for b, events in enumerate(phrases):
            for step, length, key, vel in events:
                on = round((step + b*16)*240)
                dur = round(length*240)
                assert 0 <= on < on + dur <= BAR*len(phrases)
                notes.append(dict(start=on, duration=dur, key=key, velocity=vel))
        midi = dict(version=1, bars=len(phrases), step=240, root=6, scale='Minor', tone=tone,
                    notes=sorted(notes, key=lambda n: (n['start'], n['key'])))
        pattern = dict(version=1, instrument='synth', midi=midi)
        path = self.put(channel, bar, name, len(phrases), gain, **{PATTERN: pattern})
        if not path.exists():
            # Dry, portable mono backing print. The live engine reads the notes instead.
            x = np.zeros(len(phrases)*2*RATE)
            h2, h3 = {'Prism': (.5, .24), 'Silk': (.12, .04), 'Hollow': (0, .42)}[tone]
            for n in notes:
                i = round(n['start']*RATE/1920)
                off = round((n['start']+n['duration'])*RATE/1920)
                part = x[i:off+RATE//10]
                t = np.arange(len(part))/RATE
                a = TAU*hz(n['key'])*t
                release = min(.1, t[-1] - (off-i)/RATE) if off < len(x) else .005
                env = np.minimum(1, t/.006)*np.minimum(1, (t[-1]-t)/max(.005, release))**2
                part += (np.sin(a)+h2*np.sin(2*a)+h3*np.sin(3*a))*env*.16*n['velocity']/127
            pcm(path, x)

    def beat(self, channel, bar, name, pads, gain=0):
        rack = dict(version=1, swing=11, pads=pads)
        path = self.put(channel, bar, name, 1, gain, **{RACK: rack})
        if not path.exists():
            raw = self.folder / 'take.wav'
            self.run('beat', '-', raw, '--bpm', str(BPM), obj=rack)
            rate, pair = wavfile.read(raw)
            raw.unlink()
            assert np.all(pair[:, 0] == pair[:, 1])
            mono = pair[:, 0].astype(float)
            if pair.dtype.kind == 'i':
                mono /= 2**(8*pair.dtype.itemsize-1)
            pcm(path, mono, rate)

    def save(self, out):
        # Let the native importer inspect and hash the exact bytes, then substitute
        # stable IDs and portable paths for the temporary import's session IDs.
        blank = self.folder / 'empty.rizz.json'
        write(blank, session())
        files = list(self.sources)
        for i in range(0, len(files), 12):
            actions = [dict(op='audio', file=f, name=f[:-4]) for f in files[i:i+12]]
            result = self.folder / f'index-{i}.rizz.json'
            self.run('apply', blank, '-', result, obj=dict(version=1, actions=actions))
            for m in json.loads(result.read_text(encoding='utf8'))['project']['media']:
                f = m['rel_path']
                assert m['frames'] * BAR == self.sources[f]['length_ticks'] * 2*m['rate']
                self.data['media'].append(dict(m, id=identity(f), abs_path=f))
        self.data['media'].sort(key=lambda m: m['rel_path'])
        write(self.folder / PROJECT, self.doc)
        self.run('validate', self.folder / PROJECT)
        out.mkdir()
        for f in files + [PROJECT]:
            (out / f).write_bytes((self.folder / f).read_bytes())


def hz(key):
    return 440*2**((key-69)/12)


# Sixteenths from the downbeat, gate, MIDI key, velocity. The hinge of the
# tune is that quick E–F# leap up to C#, answered by the falling B–A–F#.
CALL = [(1, 1.5, 64, 87), (3, .81, 66, 96), (4, 2.75, 73, 107),
        (7.09, .7, 71, 82), (8, 1.44, 69, 99), (10, 3.25, 66, 90)]
HANG = [(0, 1.6, 68, 96), (3.06, .72, 69, 71), (4, 3.9, 71, 97)]
RISE = [(1, 1.5, 64, 87), (3, .83, 66, 96), (4, 2.76, 73, 104),
        (7.1, .7, 76, 84), (8, 1.6, 73, 98), (10, 1.55, 71, 83), (12, 2.7, 69, 94)]
FALL = [(0, 2.4, 68, 93), (3.06, .76, 66, 73), (4, 3.3, 64, 87)]
ANSWER = [(8.15, 1.4, 59, 79), (10, .9, 61, 91), (11.13, 1.5, 64, 88), (14, 1.24, 68, 76)]
TURN = [(8.1, 1.38, 64, 82), (10, 1.66, 61, 91), (13.06, .76, 59, 70), (14, 1.44, 56, 86)]


def melody(s, lead, reply):
    s.midi(lead, 0, 'First light', 'Hollow', [CALL[:3], [], FALL, [(10, 1, 61, 86),
           (11.2, .65, 64, 79), (12, 2.75, 66, 94)]], -3)
    s.midi(lead, 4, 'Lantern call', 'Prism', [CALL, HANG, RISE, FALL])
    lift = [(0, 1.74, 68, 95), (2, .78, 69, 77), (3, 1.5, 71, 88), (5.1, 3, 73, 102)]
    reach = [(1, 1.4, 69, 95), (3, .8, 71, 84), (4, 2.55, 73, 103),
             (7, .84, 76, 76), (8, 3.9, 78, 92), (12, 1.6, 76, 75), (14, 1.5, 73, 85)]
    s.midi(lead, 8, 'Over the roofs', 'Prism', [CALL, lift, reach,
           [(0, 2.5, 71, 90), (3, .74, 69, 72), (4, 5, 68, 94)]])
    s.midi(lead, 12, 'Quiet crossing', 'Silk', [
        [(2, 4.2, 66, 86), (7, .8, 68, 72), (8, 5.9, 69, 87)],
        [(0, 2.7, 68, 85), (3.1, .7, 66, 69), (4, 4.3, 64, 77)],
        [(6, 1.4, 64, 81), (8, 2.6, 66, 89), (11, 1.7, 69, 86), (14, 3, 73, 93)],
        [(2, 1.55, 71, 81), (4, 2.75, 68, 87), (8, 2.72, 65, 87)]])
    s.midi(lead, 16, 'Lantern call', 'Prism', [CALL, HANG, RISE, FALL])
    s.midi(lead, 20, 'Last train', 'Prism', [reach,
        [(0, 2.6, 71, 84), (3.08, .76, 73, 67), (4, 4.1, 76, 96)],
        RISE[:4] + [(8, 1.5, 78, 94), (10, 1.71, 76, 85), (12, 2.5, 73, 97)],
        [(0, 2.34, 71, 91), (3, .76, 69, 73), (4, 3.5, 68, 93), (10, 1.7, 65, 81)]])
    s.midi(lead, 24, 'Lights out', 'Hollow', [CALL, HANG, [(0, 7.1, 66, 88)], []], -1)
    s.midi(reply, 0, 'Around the corner', 'Silk', [[], ANSWER, TURN, []])
    s.midi(reply, 4, 'Teahouse', 'Hollow', [[], ANSWER, [], TURN])
    s.midi(reply, 8, 'Passing by', 'Hollow', [[], ANSWER, [], TURN[:2]])
    s.midi(reply, 12, 'Reflections', 'Hollow', [[], TURN, [(0, 2.4, 57, 83), (3, 1.4, 61, 75)], []])
    s.midi(reply, 16, 'Two voices', 'Hollow', [
        [(4, 2.8, 69, 80), (7.09, .7, 68, 67), (8, 1.4, 66, 70), (10, 2.9, 62, 69)],
        ANSWER, [(4, 2.7, 69, 73), (8, 1.6, 69, 72), (10, 1.5, 68, 71), (12, 2.7, 66, 80)], TURN])
    s.midi(reply, 20, 'Paper birds', 'Hollow', [[], ANSWER, [], [(12, 1.2, 56, 76), (14, 1.48, 61, 87)]])
    s.midi(reply, 24, 'Goodnight', 'Silk', [[], TURN, [(4, 3.8, 61, 84), (8, 4.4, 57, 77)], []])


# Dmaj9, E6/9, F#m9, C#m7, Bm9, C#7. Bass supplies the low roots.
CHORDS = [[54, 57, 61, 64], [56, 59, 61, 66], [52, 57, 61, 68],
          [52, 56, 59, 64], [50, 54, 57, 61], [53, 56, 59, 61]]
ROOTS = [38, 40, 30, 37, 35, 37]
VERSE = [0, 1, 2, 3]
BRIDGE = [4, 3, 0, 5]
ENDING = [0, 1, 2, None]


def harmony(s, keys, bass):
    for b, seq, name, pattern in [
            (0, VERSE, 'Shutters', [(0, 5, 65), (10, 1.4, 54)]),
            (4, VERSE, 'Neon ninths', [(2, 2.5, 74), (7, 1.2, 52), (10, 2, 65), (14, 1, 51)]),
            (8, [0, 1, 2, 5], 'Turnaround', [(2, 3, 73), (8, 1.2, 49), (11, 2.2, 64)]),
            (12, BRIDGE, 'Closing time', [(0, 7.7, 65), (10, 3.2, 52)]),
            (16, VERSE, 'Neon ninths', [(2, 2.5, 74), (7, 1.2, 52), (10, 2, 65), (14, 1, 51)]),
            (20, [0, 1, 2, 5], 'Turnaround', [(2, 3, 73), (8, 1.2, 49), (11, 2.2, 64)]),
            (24, ENDING, 'Open door', [(0, 8, 70), (11, 1.5, 48)])]:
        chords, low = [], []
        for j, chord in enumerate(seq):
            if chord is None:
                chords.append([])
                low.append([])
                continue
            notes = CHORDS[chord]
            chords.append([(t+.064*k, dur, key, v-3*k) for t, dur, v in pattern
                           for k, key in enumerate(notes) if chord != 5 or t < 9])
            root = ROOTS[chord]
            if b == 0 or b == 12 or b == 24:
                bassline = [(0, 9.5, root, 83)] if b+j != 0 else []
                if b+j in (2, 14, 25):
                    bassline += [(11, 1.63, root+7, 72), (14, 1.3, root, 82)]
            else:
                fifth = root+7 if root < 34 else root-5
                bassline = [(1, 3.25, root, 114), (5.11, .72, root+12, 72),
                            (7, 2.7, root, 105), (10, 1.7, fifth, 84), (13.05, 1.75, root, 99)]
                if j == 1:
                    bassline = [(1, 2.6, root, 110), (4.25, 1.5, root-12, 94),
                                (7, 2.85, root, 111), (11.1, 1.4, fifth, 86), (14, 1.36, 32, 87)]
                if j == 3:
                    bassline = bassline[:3]+([] if chord == 5 else [(12, 2.62, 35, 94)])
            low.append(bassline)
        s.midi(keys, b, name, 'Silk', chords)
        s.midi(bass, b, 'Underpass ' + str({16: 2, 20: 3}.get(b, b//4+1)), 'Prism', low)


def groove(s, drums):
    # The extra kick anticipates the downbeat in B; F steals the last beat.
    parts = {
        'A': ('Arcade', [0, 6, 8, 11], [4, 12], [3, 10, 15]),
        'B': ('Side step', [0, 6, 10, 14], [4, 12], [7, 9, 13]),
        'C': ('Double time', [0, 4, 8, 12], [4, 12], [3, 7, 11, 14]),
        'D': ('Shuffle', [0, 3, 6, 8, 10], [4, 12], [5, 11, 15]),
        'F': ('Cutaway', [0, 6, 8], [4, 10, 11], [2, 7]),
        'I': ('Footsteps', [0, 8], [12], [3, 6, 11]),
        'R': ('Roll up', [0, 6], [4, 8, 10, 11, 12], [7, 9]),
        'S': ('Sparks', [], [], [3, 6, 10, 15]),
    }
    for b, tag in enumerate('-SIR' 'ABAD' 'CBDF' '-SIR' 'CDAB' 'CCDF' 'IS--'):
        if tag == '-':
            continue
        name, kicks, snares, wood = parts[tag]
        hat = [56, 0, 93, 38, 55, 0, 86, 0, 61, 33, 92, 0, 56, 0, 98, 42]
        if tag == 'C':
            hat = [52, 44, 103, 44, 61, 45, 98, 44, 53, 41, 106, 38, 61, 0, 96, 56]
        if tag in 'IS':
            hat = [v if i%4 == 2 else 0 for i, v in enumerate(hat)]
        if tag in 'RF':
            hat[12:] = [0]*4

        def pad(sound, db, hits, velocities):
            steps = [0]*16
            for i, step in enumerate(hits):
                steps[step] = velocities[i]
            return dict(sound=sound, gain_db=db, steps=steps)

        velocities = [113, 66, 82, 94, 115] if tag in 'RF' else [109, 115]
        pads = [pad('kick', -1, kicks, [119, 99, 112, 95, 84]),
                pad('snare', -5, snares, velocities),
                dict(sound='hat', gain_db=-6.5, steps=hat),
                pad('perc', -9, wood, [79, 71, 62, 58])]
        s.beat(drums, b, name, pads, -3 if b < 3 or 12 <= b < 15 or b >= 24 else 0)


def texture(s, channel, bar, name, sound, gain=0):
    path = s.put(channel, bar, name, len(sound)//(2*RATE), gain)
    if not path.exists():
        pcm(path, sound)


def frame(seconds):
    return np.arange(round(seconds*RATE))/RATE


def stereo(x, pan):
    return x[:, None]*np.sqrt([1-pan, 1+pan])


def edge(x, seconds):
    n = round(seconds*RATE)
    x[-n:] *= np.linspace(1, 0, n)[:, None]
    return x


def haze(seq, rng):
    # Detuned, free-running additive string choir with a dark centre and a
    # moving upper octave. FM tine strikes travel across it in contrary motion.
    out = np.zeros((8*RATE, 2))
    for b, chord in enumerate(seq):
        if chord is None:
            continue
        start = b*2*RATE
        t = frame(min(3.4, 8-2*b))
        env = (1-np.exp(-t/.24))*np.exp(-np.maximum(0, t-1.53)/.34)
        for k, key in enumerate(CHORDS[chord]):
            for detune, pan in [(-.0037, -.9), (0, .1), (.0041, .91)]:
                a = TAU*t*hz(key)*(1+detune) + .27*np.sin(TAU*.71*t+k) + rng.uniform(0, TAU)
                x = sum(np.sin(h*a)*h**-1.24 for h in range(1, 11))
                out[start:start+len(t)] += stereo(x*env*.052, pan)
        for i, step in enumerate([0, 3.12, 6, 10, 11.1, 14]):
            j = start+round(step*RATE/8)
            key = CHORDS[chord][[2, 1, 0, 3, 2, 1][i]] + 12
            t = np.arange(min(2*RATE, len(out)-j))/RATE
            a = TAU*t*hz(key) + .35*(1-np.exp(-t/.009))
            x = np.sin(a + 1.74*np.sin(2.001*a)*np.exp(-t/.056)) + .33*np.sin(3.006*a)
            env = (1-np.exp(-t/.0017))*np.exp(-t/.143)
            out[j:j+len(t)] += stereo(x*env*(.24 if i%2 == 0 else .132), (-1)**i*.77)
    for c in range(2):
        ir = rng.normal(size=RATE)*np.exp(-frame(1)/.21)
        ir *= .29/np.linalg.norm(ir)
        out[:, c] += signal.fftconvolve(out[:, 1-c], ir)[:len(out)]
    return edge(out, .26)


def sparkles(rng):
    # A soft stereo handclap and brushed metal offbeats behind the dry rack.
    out = np.zeros((RATE*4, 2))
    for j in range(2):
        for i in range(2, 32, 2):
            clap = i%8 == 4
            if i%8 == 0:
                continue
            n = int(RATE*(i/8+.009+j*.004))
            t = np.arange(min(len(out)-n, RATE//3))/RATE
            env = np.exp(-t/.064)
            if clap:
                env += sum(np.exp(-abs(t-t0)/.004) for t0 in [.009, .021, .028])
            else:
                env *= (.48 if i%8 == 6 else .28)*(1-np.exp(-t/.022))
            band = [920, 6800] if clap else [5200, 10200]
            sos = signal.butter(2, band, fs=RATE, btype='bandpass', output='sos')
            out[n:n+len(t), j] += .17*env*signal.sosfilt(sos, rng.normal(size=len(t)))
    return edge(out, .03)


def arrange(s):
    lead = track('Lanterns', 'FFAE54', -1, send='Afterimage', level=-10)
    drums = track('Night bus', 'FF6793', -6, cutoff=[(0, 1700), (3, 3600), (4, 14500),
                  (12, 14500), (12.5, 1400), (15, 4000), (16, 15500), (24, 15400), (26, 2300)])
    bed = track('Glass canopy', '45D8C3', -10, send='Arcade room', level=-9,
                duck='Night bus', depth=6, cutoff=[(0, 1200), (4, 6400), (11, 7000),
                (13, 1600), (16, 8800), (23, 9200), (27, 1400)])
    bass = track('Midnight sub', '8C87FF', 2.5, duck='Night bus', depth=7)
    keys = track('Electric silk', '55AEFF', -9, -.24, send='Arcade room', level=-7)
    reply = track('Answer', 'FF8778', -3, .24, send='Afterimage', level=-12,
                  movement=[(0, -.5), (8, .21), (13, -.5), (17, .12), (22, -.4), (26, .24)])
    air = track('Silver rain', '8EDA65', -12, send='Arcade room', level=-10)
    echo = track('Afterimage', 'DA92F4', role='Echo')
    room = track('Arcade room', '92C2EB', role='Room')
    s.data['tracks'] = [lead, drums, bed, bass, keys, reply, air, echo, room]
    melody(s, lead, reply)
    harmony(s, keys, bass)
    groove(s, drums)
    rng = np.random.default_rng(117)
    glass = haze(VERSE, rng)
    high = haze([0, 1, 2, 5], rng)
    texture(s, bed, 0, 'Glass tide', glass, -2)
    for bar in (4, 16):
        texture(s, bed, bar, 'Glass tide', glass)
        texture(s, bed, bar+4, 'Amber tide', high)
        if bar == 4:
            texture(s, bed, 12, 'Water garden', haze(BRIDGE, rng), -3)
    texture(s, bed, 24, 'Still water', haze(ENDING, rng), -3)
    glint = sparkles(rng)
    t = frame(2)
    noise = rng.normal(size=(len(t), 2))
    airwaves = signal.sosfilt(signal.butter(2, [800, 8200], fs=RATE, btype='bandpass', output='sos'), noise, axis=0)
    swell = edge(airwaves*(t[:, None]/2)**3*.134, .094)
    for b in [3, 4, 6, 8, 11, 15, 16, 18, 20, 22, 24]:
        if b in [3, 11, 15]:
            texture(s, air, b, 'Paper wind', swell, 1 if b == 15 else -2)
        elif b == 24:
            texture(s, air, b, 'Daybreak', swell[::-1], -1)
        else:
            texture(s, air, b, 'Raindrops', glint, -2 if b < 16 else 1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('output', type=Path, help='New directory for the song and its WAVs')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        song = Song(args.cli.resolve(), Path(work))
        arrange(song)
        song.save(args.output)
