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
RATE = 24000  # source files; the project runs at 48 kHz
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
                master=dict(devices=[], volume_db=0), media=[], tracks=[])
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
