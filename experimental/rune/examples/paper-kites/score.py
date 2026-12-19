"""Paper Kites — write four aligned, note-only MIDI parts for Rune Studio."""

import argparse
from pathlib import Path
from struct import pack

PPQ = 960
BAR = 4 * PPQ
END = 16 * BAR

# One line per bar: (local tick, MIDI key, gate in ticks, velocity). C4 = 60.
HOOK = [(480, 66, 350, 83), (960, 69, 390, 90), (1440, 76, 825, 105),
        (2400, 74, 670, 91)]
KITE = [
    HOOK + [(3308, 69, 392, 72)],
    [(0, 73, 1120, 93), (1440, 71, 350, 76), (1920, 69, 840, 84)],
    [(480, 66, 370, 81), (960, 69, 400, 88), (1440, 74, 840, 99),
     (2400, 73, 350, 79), (2880, 71, 760, 91)],
    [(0, 67, 650, 83), (960, 71, 1250, 94), (3416, 69, 325, 71)],
    HOOK + [(3120, 78, 530, 100)],
    [(0, 76, 780, 93), (960, 74, 380, 84), (1440, 71, 1160, 90)],
    [(0, 67, 330, 78), (720, 71, 550, 87), (1440, 76, 820, 99),
     (2400, 74, 350, 78), (2880, 71, 750, 85)],
    [(0, 69, 1350, 89), (1440, 67, 730, 76)],
    [],  # The roll and the low answer take the whole bar.
    [(1920, 69, 780, 74), (2880, 73, 810, 83)],
    [(0, 74, 1680, 90), (1920, 71, 820, 78), (2880, 67, 810, 72)],
    [(0, 69, 1620, 84), (3296, 73, 230, 70), (3560, 76, 205, 83)],
    HOOK[:-1] + [(2400, 74, 360, 91), (2880, 78, 410, 102), (3360, 81, 400, 110)],
    [(0, 79, 1260, 104), (1440, 76, 395, 89), (1920, 74, 1150, 92)],
    [(0, 71, 680, 84), (960, 74, 780, 95), (1920, 76, 630, 101),
     (2880, 73, 890, 87)],
    [(0, 74, 2880, 97)],
]

# Bass attack, bass reply, keys (low to high). Bar 15 changes on beat 3.
CHART = [
    (38, 45, (57, 62, 64)), (37, 33, (57, 61, 64)),
    (35, 42, (57, 59, 62)), (31, 38, (59, 62, 66)),
    (30, 38, (57, 62, 64)), (40, 35, (55, 59, 62)),
    (31, 38, (59, 62, 64)), (33, 40, (55, 61, 64)),
    (35, 42, (62, 66, 69, 73)), (30, 37, (57, 64, 66)),
    (31, 38, (59, 62, 66)), (33, 40, (55, 61, 64)),
    (38, 45, (57, 62, 64)), (31, 38, (59, 62, 64)),
    (40, 33, (55, 59, 62)), (38, 45, (57, 62, 66)),
]


def score():
    lead, keys, bass, wind = [], [], [], []
    for bar, phrase in enumerate(KITE, 1):
        base = (bar - 1) * BAR
        lead.extend((base + t, key, gate, vel) for t, key, gate, vel in phrase)
        root, reply, chord = CHART[bar - 1]
        if bar == 9:
            # One upward roll, growing toward C#5; release all four together.
            for i, key in enumerate(chord):
                delay = (0, 32, 70, 112)[i]
                keys.append((base + delay, key, 2640 - delay, 58 + 8 * i))
            hits = []
        elif bar in (10, 11, 12, 16):
            hits = [(0, 1680 if bar == 12 else 2760, 70, chord)]
        elif bar == 15:
            hits = [(0, 1440, 76, chord), (1920, 1580, 84, (55, 61, 64))]
        else:
            hits = [(0, 720, 74, chord), (1680, 410, 62, chord)]
            if bar in (3, 5, 7, 13, 14):
                hits.append((2880, 330, 69, chord))
        for t, gate, vel, pitches in hits:
            keys.extend((base + t, key, gate, vel) for key in pitches)

        if bar in (9, 10, 11, 12, 16):
            bass.append((base, root, 1680 if bar == 12 else 2880, 89))
        elif bar == 15:
            bass.extend([(base, root, 1560, 93), (base + 1920, reply, 1750, 99)])
        else:
            bass.extend([(base, root, 1250, 96), (base + 1920, reply, 610, 82)])
            if bar in (2, 4, 6, 7, 13, 14):
                bass.append((base + 2640, root, 570, 77))

    # Pad in long breaths; bring its inner voice forward in the middle eight beats.
    for bar, t, key, gate, vel in [
        (2, 1440, 52, 1980, 58), (3, 0, 54, 3260, 63), (4, 0, 55, 2580, 65),
        (5, 0, 54, 3420, 68), (6, 0, 52, 3240, 65), (7, 0, 50, 3520, 69),
        (8, 0, 49, 2140, 62), (9, 0, 54, 1310, 78), (9, 1440, 57, 1110, 83),
        (9, 2640, 59, 1100, 89), (10, 0, 61, 1630, 85), (10, 1920, 54, 1670, 74),
        (11, 0, 55, 3340, 66), (12, 0, 52, 1540, 61), (13, 0, 54, 3480, 72),
        (14, 0, 55, 3300, 67), (15, 0, 52, 1560, 66), (15, 1920, 49, 1740, 71),
        (16, 0, 50, 2640, 65),
    ]:
        wind.append(((bar - 1) * BAR + t, key, gate, vel))
    return {"01-kite": lead, "02-keys": keys, "03-bass": bass, "04-wind": wind}


def vlq(value):
    data = [value & 127]
    while value >= 128:
        value >>= 7
        data.append(128 | (value & 127))
    return bytes(reversed(data))


def midi(notes):
    if not 1 <= len(notes) <= 4096:
        raise ValueError("Rune needs 1–4096 notes per part")
    events = []
    free = [0] * 128
    for start, key, gate, velocity in sorted(notes):
        end = start + gate
        if not (0 <= key <= 127 and 1 <= velocity <= 127 and free[key] <= start < end <= END):
            raise ValueError(f"Invalid or overlapping note: {start}, {key}, {gate}, {velocity}")
        free[key] = end
        events.extend([(start, 0x90, key, velocity), (end, 0x80, key, 0)])
    track = bytearray.fromhex("00 ff 51 03 07 a1 20 00 ff 58 04 04 02 18 08")  # 120, 4/4
    last = 0
    for tick, status, key, velocity in sorted(events):  # off (80) before on (90)
        track.extend(vlq(tick - last))
        track.extend((status, key, velocity))
        last = tick
    track.extend(vlq(END - last) + b"\xff\x2f\x00")
    return pack(">4sIHHH4sI", b"MThd", 6, 0, 1, PPQ, b"MTrk", len(track)) + track


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path, help="new directory in an existing parent")
    output = parser.parse_args().output
    parts = {name: midi(notes) for name, notes in score().items()}
    try:
        output.mkdir()
        for name, data in parts.items():
            with (output / (name + ".mid")).open("xb") as file:
                file.write(data)
    except OSError as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
