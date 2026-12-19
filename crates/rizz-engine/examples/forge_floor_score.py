"""Kite String — 100 BPM, 4/4, 960 PPQ. Bars 1–4 lift a rising fifth and
two falling steps through the octaves, then invert it. The holdout (5–6)
tugs B7 back to low E; bar 7 rings out. Quiet Prism notes duck into Breath
unisons in both registers; rests expose the accented replies as controls.
"""


def scores():
    # Bar-local onset, release, key, velocity. The hook starts a sixteenth late.
    phrases = (
        ((240, 640, 52, 36), (720, 1140, 59, 72), (1200, 1580, 57, 43),
         (1680, 2200, 55, 30), (2880, 3550, 59, 114)),
        ((240, 620, 48, 39), (720, 1120, 55, 78), (1200, 1610, 54, 38),
         (1680, 2070, 52, 26), (2160, 2540, 55, 35), (3240, 3690, 67, 111)),
        ((240, 650, 69, 42), (720, 1150, 76, 85), (1200, 1590, 74, 40),
         (1680, 2240, 72, 28), (2880, 3570, 71, 121)),
        ((240, 660, 74, 43), (720, 1130, 67, 81), (1200, 1600, 69, 38),
         (1680, 2080, 71, 32), (2160, 2520, 72, 41), (3240, 3600, 66, 115)),
        ((480, 1140, 69, 118), (1200, 1620, 72, 29), (1680, 2100, 71, 43),
         (2160, 2570, 66, 70), (2640, 3060, 63, 34), (3120, 3500, 59, 32)),
        ((480, 1350, 64, 112), (1440, 1860, 59, 40), (1920, 2340, 55, 35),
         (2400, 2820, 54, 27), (2880, 3600, 52, 42)),
    )
    chords = (
        (52, 59, 66, 67),  # Em(add9)
        (48, 55, 64, 71),  # Cmaj7
        (45, 55, 71, 72),  # Am9, no fifth
        (50, 54, 60, 71),  # D13, no fifth
        (47, 54, 63, 69),  # B7
        (52, 55, 59, 66),  # Em(add9)
    )
    lead, bed = [], []
    for bar, (phrase, chord) in enumerate(zip(phrases, chords)):
        start = bar * 3840
        for on, off, key, velocity in phrase:
            lead.append([start + on, start + off, key, velocity, 0])
        for lane, key in enumerate(chord):
            on = start + (0, 52, 96, 156)[lane]
            bed.append([on, start + 3720, key, (82, 73, 68, 76)[lane], lane])
    return {'lead': [26880, lead], 'bed': [26880, bed]}
