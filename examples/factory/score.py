"""Ten original four-bar studies. Pitches are diatonic degrees, zero = tonic."""

from dataclasses import dataclass
from struct import pack


@dataclass(frozen=True)
class Study:
    title: str
    style: str
    bpm: int
    key: str
    harmony: str
    hook: str
    bass: str
    stabs: str
    kicks: str
    backbeat: str
    groove: str
    swing: int

    @property
    def root(self):
        return 'C Db D Eb E F Gb G Ab A Bb B'.split().index(self.key.rstrip('m'))

    @property
    def scale(self):
        return 'Minor' if self.key.endswith('m') else 'Major'

    def pitch(self, degree):
        scale = (0, 2, 3, 5, 7, 8, 10) if self.scale == 'Minor' else (0, 2, 4, 5, 7, 9, 11)
        octave, index = divmod(degree, 7)
        return 60 + self.root + 12 * octave + scale[index]


# Each rhythm string lists sixteenth onsets in hex. Hooks are step:relative
# degree; changing the underlying chord recontextualizes the same contour.
STUDIES = [
    Study('Silt Radio', 'dusty hip hop', 84, 'Dm', '0523', '1:2 4:4 7:3 a:2 e:0',
          '06b', '09', '06a', '4c', 'pocket', 13),
    Study('Rose Quartz', 'deep house', 120, 'Ab', '3514', '2:4 5:5 6:4 a:2 c:1 e:2',
          '26ae', '27ae', '048c', '4c', 'straight', 8),
    Study('Signal Hill', 'liquid breaks', 168, 'Em', '0356', '0:4 3:7 6:6 8:4 e:2',
          '03ab', '06c', '03a', '4c', 'push', 6),
    Study('Cinder', 'half time trap', 144, 'Gm', '0563', '0:7 6:4 9:2 b:3 c:2',
          '05bd', '0b', '057b', '8', 'straight', 3),
    Study('Hammock', 'island pop', 96, 'F', '0423', '3:0 6:2 8:4 b:7 e:6',
          '069d', '26ae', '069', '3bc', 'pocket', 4),
    Study('Polar Light', 'ambient downtempo', 75, 'Am', '5032', '0:2 7:1 a:4',
          '0a', '0', '0a', '8', 'straight', 2),
    Study('Gold Wire', 'disco funk', 112, 'Bb', '1405', '1:4 3:2 4:0 7:2 a:4 d:7',
          '0359ce', '169c', '0478c', '4c', 'push', 14),
    Study('Blue Finch', 'soul swing', 90, 'Eb', '2514', '2:2 3:4 6:7 9:6 c:4',
          '047ac', '05a', '078e', '4c', 'shuffle', 0),
    Study('Lift Shaft', 'techno', 135, 'Cm', '0063', '0:0 3:4 6:2 9:7 c:6 f:4',
          '1379bf', '36b', '048c', '6c', 'straight', 1),
    Study('Kite String', 'garage', 128, 'Bm', '0325', '2:7 6:2 7:3 a:4 d:2',
          '059e', '25bd', '059e', '4c', 'shuffle', 3),
]

BAR = 3840
PARTS = ('Bass', 'Chords', 'Lead', 'Arp', 'Answer')


def steps(pattern):
    return [int(ch, 16) for ch in pattern]


def phrase(study, part, section='theme'):
    notes = []
    chords = steps(study.harmony)
    if section == 'bridge':
        chords = [chords[2], 1, 5, 4]
    elif section == 'tail':
        chords = [3, 4, 0, 0]

    for bar, degree in enumerate(chords):
        root = degree if degree < 4 else degree - 7
        low = study.pitch(degree) - 24
        if low > 44:
            low -= 12

        def play(step, gate, key, velocity):
            tick = round(step * 240)
            duration = min(round(gate * 240), BAR - tick)
            notes.append(dict(start=bar * BAR + tick, duration=duration,
                              key=key, velocity=velocity))

        def pulse(hits):
            for i, t in enumerate(hits):
                delay = (study.swing + (29 if study.groove == 'shuffle' else 0)) / 100
                start = t + (delay if t % 2 else 0)
                gap = (hits[i + 1] if i + 1 < len(hits) else 16) - start
                yield i, start, gap

        if part == 'Bass':
            hits = steps(study.bass if section == 'theme' else '07c')
            for i, t, gap in pulse(hits):
                offset = (0, 12 if bar % 2 else 0, 7, 0, 12, 7)[i]
                play(t, gap * .74, low + offset, (113, 85, 103, 108, 78, 88)[i])
        elif part == 'Chords':
            hits = steps(study.stabs if section == 'theme' else ('0a' if bar < 3 else '0'))
            for i, t, gap in pulse(hits):
                # Close-position seventh, nearest inversion around middle C.
                keys = sorted((study.pitch(root + d) - 53) % 12 + 53 for d in (0, 2, 4, 6))
                for j, key in enumerate(keys):
                    play(t + .045*j, gap * (.58 if section == 'theme' else .84),
                         key, 77 - 4*j - 6*(i % 2))
        elif part == 'Lead':
            if section == 'tail':
                if bar < 3:
                    play(0, (5, 7, 13)[bar], study.pitch([5, 4, 7][bar]), 91 - 9*bar)
                continue
            pairs = [p.split(':') for p in study.hook.split()]
            hits = [int(t, 16) for t, _ in pairs]
            for i, t, gap in pulse(hits):
                if bar % 2 and i >= len(hits) - 2:
                    continue  # leave room for the answer
                d = int(pairs[i][1])
                if bar == 2 and i == 1:
                    d += 2
                if section == 'bridge':
                    d = 7 - d
                play(t, gap * (.95 if bar % 2 else .74), study.pitch(root + d),
                     103 - i % 3 * 9 + bar * 2)
        elif part == 'Arp':
            hits = steps('03689be' if bar % 2 else '02579ce')
            for i, t, gap in pulse(hits):
                d = (0, 4, 2, 6, 7, 4, 2)[i]
                play(t, gap * .52, study.pitch(root + d), 87 - 11*(i % 3))
        elif part == 'Answer' and bar % 2:
            for i, t, gap in pulse(steps('9bce' if bar == 1 else '8ad')):
                d = (2, 4, 6, 4)[i] if bar == 1 else (4, 2, 0)[i]
                play(t, gap * .8, study.pitch(root + d) - 12, 89 - 4*i)
    return sorted(notes, key=lambda n: (n['start'], n['key']))


def smf(study, notes):
    """Type 0, 960 PPQ. Note-offs sort before new onsets at a shared tick."""
    def vlq(n):
        result = [n & 127]
        while n >= 128:
            n >>= 7
            result.insert(0, 128 | (n & 127))
        return bytes(result)

    events = []
    for n in notes:
        start, end = n['start'], n['start'] + n['duration']
        assert 0 <= start < end <= 4 * BAR
        events.append((start, bytes([144, n['key'], n['velocity']])))
        events.append((end, bytes([128, n['key'], 0])))
    events.append((4 * BAR, b'\xff\x2f\x00'))
    track = bytearray(b'\x00\xff\x51\x03' + round(60_000_000 / study.bpm).to_bytes(3, 'big'))
    last = 0
    for tick, msg in sorted(events):
        track.extend(vlq(tick - last) + msg)
        last = tick
    return pack('>4sIHHH4sI', b'MThd', 6, 0, 1, 960, b'MTrk', len(track)) + track


def kit(index):
    """A pair of self-contained, synthesized racks for each study."""
    study = STUDIES[index // 2]
    lift = index % 2
    pads = []

    def pad(sound, db, pitch, pan, decay, hits, velocities):
        pages = [[0]*16 for _ in range(4)]
        for page, row in zip(pages, hits):
            for i, step in enumerate(row):
                page[step] = velocities[i % len(velocities)]
        p = dict(sound=sound, gain_db=db, pitch=pitch, pan=pan, decay_ms=decay,
                 steps=pages[0], extra=pages[1:], expression=[{} for _ in range(4)])
        pads.append(p)

    def edit(bar, field, step, value, default=0):
        pads[-1]['expression'][bar].setdefault(field, [default]*16)[step] = value

    kicks = steps(study.kicks) + ([14 if index % 4 == 1 else 3] if lift else [])
    pad('kick', -1, index % 9 - 5, 0, 180 + 23*(index % 8),
        [kicks, kicks + [13 - index % 3]], [120, 95, 110, 103, 82])
    back = steps(study.backbeat)
    pad('snare', -4, 3 - index % 8, -6, 120 + 13*(index % 7),
        [back, back + [15]], [110, 116, 70, 46])
    for bar in (0, 1):
        for t in back:
            edit(bar, 'shift', t, 5 + index % 8)
    edit(1, 'ratchets', 15, 2 + lift, 1)
    hats = steps(('02468ace', '0268abe', '026ace', '024689ce')[index // 2 % 4])
    pad('hat', -7, 7 - index % 13, 21, 31 + 6*(index % 7),
        [hats, hats + [13, 15]], [60, 97, 58, 82])
    edit(1, 'ratchets', 13, 2 + lift, 1)
    edit(1, 'probability', 15, 68, 100)
    pad('clap', -9, 5 - index % 11, 12, 145 + 6*index, [[back[-1]], back], [79, 96])
    edit(0, 'shift', back[-1], -8)
    wood = steps(('37d', '59b', '36b', '17a', '39e')[index % 5])
    pad('perc', -7, index % 12 - 6, -32, 82 + index * 4, [wood, wood], [82, 65, 73])
    for i, t in enumerate(wood):
        edit(1, 'pitch', t, (5, 7, -5)[i])
        edit(1, 'pan', t, (72, -12, 50)[i])
    pad('hat', -11, -7 + index % 5, -24, 210, [[6], [2, 10]], [81, 99])
    edit(1, 'probability', 2, 78, 100)
    pad('perc', -7, -12 + index % 4, 25, 240, [[11], [10, 12, 14]], [62, 88, 65])
    edit(1, 'pitch', 14, -4)
    pad('snare', -11, 7 + index % 6, -18, 65, [[3, 9], [7, 11]], [54, 45])
    edit(0, 'probability', 3, 54, 100)
    return dict(version=2, length=32, groove=study.groove, swing=study.swing,
                seed=713 + 31*index, humanize=9 + index, pads=pads)
