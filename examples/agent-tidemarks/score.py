"""Tidemarks. All note clocks are local; all automation clocks are absolute."""

BPM, BAR, RATE = 96, 3840, 48000
FRAMES = RATE * 240 // BPM  # exactly 120000 frames per bar

# Root for the bass, then a close upper voicing shared by pad and plucked part.
CHORDS = {
    'f': (30, (57, 61, 64, 68)),  # F#m9
    'd': (38, (57, 61, 62, 66)),  # Dmaj7
    'a': (33, (56, 59, 61, 64)),  # Amaj9
    'e': (40, (56, 59, 61, 64)),  # E6
    'b': (35, (57, 59, 62, 66)),  # Bm7
    's': (37, (56, 59, 61, 66)),  # C#7sus4
    'c': (37, (56, 59, 61, 65)),  # C#7
    'z': (30, (54, 57, 61, 68)),  # F# minor, add 9
}
# One symbol per bar. The last rest leaves the returns room to decay.
FORM = {
    'Sounding':   'fdes',
    'Channels':   'fdaefdbc',
    'Crest':      'daefdbsc',
    'Undertow':   'bfdebfsc',
    'Slipstream': 'fadebdsc',
    'Stillwater': 'dbfadbsc',
    'Highwater':  'daefdbsc',
    'Strand':     'dez-',
}
BARS = sum(map(len, FORM.values()))


def sections():
    first = 1
    for name, chords in FORM.items():
        yield name, first, len(chords)
        first += len(chords)


# Flint: (sixteenth, key, length in sixteenths, accent). The opening question
# F# G# C# A returns over D, then as a descending answer in the coda.
LEAD = {
    'Sounding': [
        [(6, 66, 3, 64), (10, 68, 2, 56), (13, 73, 3, 73)],
        [(0, 69, 7, 68)], [], [(10, 64, 2, 55), (13, 66, 2, 65)],
    ],
    'Channels': [
        [(2, 61, 4, 76), (8, 64, 3, 69), (11, 66, 4, 80)],
        [(1, 69, 5, 78), (7, 66, 2, 65), (10, 62, 4, 74)],
        [(4, 61, 7, 70), (12, 59, 2, 63)],
        [(0, 56, 5, 68), (10, 59, 2, 64), (13, 64, 2, 75)],
        [(2, 61, 3, 83), (6, 64, 2, 67), (9, 66, 6, 85)],
        [(1, 69, 3, 86), (5, 73, 3, 80), (10, 69, 4, 75)],
        [(0, 71, 8, 83), (11, 69, 3, 67)],
        [(0, 68, 5, 77), (7, 65, 3, 68), (12, 61, 2, 63)],
    ],
    'Crest': [
        [(0, 66, 3, 99), (3, 68, 2, 79), (6, 73, 5, 108), (12, 69, 3, 93)],
        [(2, 71, 2, 77), (5, 69, 5, 95), (11, 64, 2, 78), (14, 68, 2, 89)],
        [(0, 71, 6, 104), (7, 73, 2, 85), (10, 76, 4, 98)],
        [(1, 73, 9, 95), (13, 69, 2, 81)],
        [(0, 66, 3, 98), (3, 68, 2, 76), (6, 73, 4, 102), (11, 74, 4, 105)],
        [(0, 71, 4, 94), (6, 69, 3, 80), (10, 66, 5, 91)],
        [(2, 61, 4, 82), (7, 66, 3, 89), (11, 68, 4, 94)],
        [(0, 65, 7, 91), (10, 61, 3, 73)],
    ],
    'Slipstream': [
        [(3, 69, 2, 77), (6, 73, 6, 88), (13, 68, 2, 70)],
        [(0, 69, 4, 83), (7, 64, 4, 76)],
        [(1, 62, 2, 75), (4, 66, 3, 85), (10, 69, 5, 88)],
        [(0, 68, 6, 83), (9, 64, 4, 72)],
        [(2, 59, 3, 74), (6, 62, 2, 77), (9, 66, 5, 90)],
        [(0, 69, 4, 95), (6, 73, 4, 91), (12, 74, 3, 99)],
        [(0, 73, 2, 92), (3, 71, 2, 83), (6, 68, 5, 90), (12, 66, 3, 80)],
        [(0, 65, 10, 88)],
    ],
    'Stillwater': [
        [], [(8, 71, 6, 57)], [(1, 73, 11, 65)], [],
        [(4, 74, 6, 68)], [(2, 71, 4, 61), (9, 69, 5, 65)],
        [(0, 68, 5, 74), (8, 66, 6, 70)], [(0, 65, 6, 74)],
    ],
    'Strand': [
        [(0, 73, 5, 83), (7, 69, 3, 69), (11, 66, 3, 72)],
        [(2, 68, 5, 65), (9, 64, 4, 56)], [(0, 66, 9, 68)], [],
    ],
}


def pattern(track, section):
    """Return no events for whole-section tacets (no backing required)."""
    notes = []
    big = section in ('Crest', 'Highwater')
    quiet = section in ('Sounding', 'Stillwater', 'Strand')
    for i, chord in enumerate(FORM[section]):
        if chord == '-':
            continue
        root, keys = CHORDS[chord]

        def play(step, key, length, velocity, delay=0):
            # Lean on the odd sixteenths; the release stays anchored to the grid.
            lag = delay + (32 if step % 2 else 0)
            notes.append(dict(start=i * BAR + step * 240 + lag, key=key,
                              duration=length * 240 - 48 - lag, velocity=velocity))

        if track == 'Flint' and section != 'Undertow':
            for event in LEAD['Crest' if section == 'Highwater' else section][i]:
                play(*event)
        elif track == 'Drift' and section != 'Undertow':
            # Spread the attacks from the inside out. Pull the third down on
            # the last sus resolution; leave space after stabs in Slipstream.
            for j, key in enumerate(keys):
                length = 10 if section == 'Slipstream' or chord == 'z' else 16
                play(0, key, length, (61 if quiet else 78 if big else 69) - j * 3,
                     (52, 0, 28, 79)[j])
        elif track == 'Plumb' and section not in ('Sounding', 'Stillwater'):
            if section == 'Strand':
                play(0, root, 10, 76 - 6 * i)
            else:
                play(0, root, 4 if big else 6, 101 if big else 89)
                if big or i % 2:
                    play(6, root + 12, 2, 76)
                play(9 if i % 2 else 8, root, 4, 89 if big else 77)
                if i != 7:
                    play(14, root + 7, 2, 71 + i)
                if section == 'Highwater':
                    play(5, root + 7, 1, 67)
        elif track == 'Skiff' and section in ('Crest', 'Undertow', 'Stillwater', 'Highwater'):
            # The answer becomes the foreground in the instrumental break.
            steps = {'Crest': (4, 10, 14), 'Undertow': (0, 3, 6, 8, 11, 14),
                     'Stillwater': (2, 8, 12), 'Highwater': (2, 5, 8, 10, 13, 15)}[section]
            for n, step in enumerate(steps):
                index = (n * 3 + i) % 4
                key = keys[index] + (12 if n % 3 == 1 or quiet else 0)
                play(step, key, 3 if quiet else 1, (59 if quiet else 83) - 5 * (n % 3), 16)
        elif track == 'Shingle' and not quiet:
            # Three registers of one struck sound: tuned thud, rim and grit.
            half = section == 'Undertow'
            for step in ((0, 10) if half else (0, 6, 8, 11) if big else (0, 6, 10)):
                play(step, 30, 2, 114 if step == 0 else 94)
            for step in ((8,) if half else (4, 12)):
                play(step, 54, 1, 99 if big else 87, 26)
            for step in range(2, 16, 2 if big else 4):
                play(step, 90, 1, 61 if step % 4 else 43, 12)
            if section == 'Highwater' or i in (3, 7):
                for step in (13, 15):
                    play(step, 78, 1, 53 + (step - 13) * 8)
    return sorted(notes, key=lambda n: (n['start'], n['key']))


def patch(table, pos, level, cutoff, envelope, dest, depth, **extra):
    attack, decay, sustain, release = envelope
    settings = {'osc1.table': table, 'osc1.pos': pos, 'osc1.level': level,
                'filter1.mode': 'low', 'filter1.cutoff': cutoff, 'polyphony': 8,
                'env1.attack': attack, 'env1.decay': decay, 'env1.sustain': sustain,
                'env1.release': release, **extra}
    return dict(version=1, set=settings,
                route=[dict(slot=1, source='velocity', dest=dest, depth=depth)])


PATCHES = {
    'Drift': patch('Slow Braid', .34, .35, .54, (.036, .65, .65, .67), 'osc1.pos', .12,
                   **{'osc1.unison': 2, 'osc1.detune': .06, 'osc1.spread': .74}),
    'Plumb': patch('Low Voltage', .21, .65, .35, (.0006, .5, .66, .38), 'filter1.cutoff', .09,
                   **{'osc2.table': 'Basic', 'osc2.level': .18}),
    'Shingle': patch('Sand Tray', .48, .67, .73, (.0001, .42, 0, .31), 'osc1.level', .14,
                     **{'osc2.table': 'Basic', 'osc2.level': .18}),
    'Skiff': patch('Wire Chime', .28, .46, .68, (.0003, .52, .12, .53), 'osc1.pos', .18),
    'Flint': patch('Gold Keys', .45, .56, .6, (.001, .58, .45, .53), 'osc1.pos', -.125,
                   **{'osc2.table': 'Basic', 'osc2.level': .12}),
}

# (elapsed bars, physical value), with signed Matrix movement through zero.
CURVES = {
    ('Drift', 'filter1.cutoff'): [(0, 580), (12, 2200), (19, 3500), (28, 1600), (36, 650),
                                  (43, 1250), (44, 4100), (52, 1800), (55, 440)],
    ('Shingle', 'filter1.cutoff'): [(4, 2000), (12, 7400), (20, 2800), (35, 6500),
                                    (44, 9200), (51, 6800), (52, 1500)],
    ('Skiff', 'osc1.level'): [(12, .3125), (19, .375), (20, .625), (27, .5),
                              (36, .375), (43, .5), (44, .375), (52, .25)],
    ('Flint', 'matrix.1.depth'): [(0, -.125), (11, .125), (12, .375), (20, .125),
                                  (35, .25), (36, -.25), (43, -.125), (44, .5), (54, 0)],
    ('Flint', 'filter1.cutoff'): [(0, 1250), (12, 4200), (19, 3100), (28, 2400), (35, 4300),
                                  (36, 1050), (44, 5300), (51, 6500), (54, 1450)],
}
# The first pass peaked at -23.35 dBFS. Lift sources together (+9 dB),
# preserving the balance of post-fader sends. Don't double-boost the returns.
MIX = {'Drift': (1, -.23), 'Plumb': (5, 0), 'Shingle': (5, 0), 'Skiff': (1, .33),
       'Flint': (4, .08), 'Grotto': (-6, 0), 'Ripple': (-8, -.16)}
MASTER_DB = 5
RETURNS = {'Grotto': 'reverb', 'Ripple': 'delay'}
SENDS = {'Drift': {'Grotto': -14}, 'Shingle': {'Grotto': -21}, 'Skiff': {'Ripple': -12},
         'Flint': {'Grotto': -10, 'Ripple': -15}}


def finish():
    actions = [dict(op='automate', track=track, target='forge:' + key,
                    points=[dict(tick=bar * BAR, value=v) for bar, v in curve])
               for (track, key), curve in CURVES.items()]
    actions.extend(dict(op='add_return', name=name, effect=effect) for name, effect in RETURNS.items())
    for track, sends in SENDS.items():
        actions.append(dict(op='route', track=track, sends=[dict(to=name, db=db, tap='post')
                                                           for name, db in sends.items()]))
    actions.extend(dict(op='mix', track=name, volume_db=db, pan=pan) for name, (db, pan) in MIX.items())
    actions.append(dict(op='master', volume_db=MASTER_DB))
    return actions
