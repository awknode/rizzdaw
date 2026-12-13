# SPDX-License-Identifier: MIT OR Apache-2.0
"""Paper Lanterns. Original score, performance and samples: CC0-1.0."""

import argparse
from dataclasses import dataclass, replace
import json
from pathlib import Path
import subprocess
import tempfile
import uuid

import numpy as np
from scipy import signal
from scipy.io import wavfile


HERE = Path(__file__).resolve().parent
TITLE = 'Paper Lanterns'
BPM, PPQ = 72, 960
BEAT, BAR = 60 / BPM, 4 * PPQ
SECTIONS = [(1, 'First fold'), (5, 'A single flame'), (9, 'The crossing'),
            (15, 'Reflections'), (19, 'Updraft'), (23, 'Hundreds'),
            (29, 'Drifting'), (33, 'Daybreak')]
END = 37


def pitch(note):
    return (int(note[-1]) + 1) * 12 + 'C D EF G A B'.index(note[0]) + (
        ('#' in note) - ('b' in note))


@dataclass(order=True)
class Note:
    beat: float
    key: int
    length: float
    strength: int


# Left and right hands. Each event: beat (from zero), rolled notes in order,
# touch and pedal duration in quarters. Hold over the changes selectively.
PIANO = {
    1: [(.18, 'D3 A3', 53, 4), (.66, 'A4', 65, 2.65), (1.5, 'F5', 73, 1.5),
        (2.57, 'E5', 59, 1.17), (3.26, 'C5', 49, .93)],
    2: [(.06, 'Bb2 F3 D5', 59, 3.8), (1.87, 'A4', 44, 2), (3.03, 'F4', 41, 1.46)],
    3: [(.1, 'G2 D3', 49, 3.82), (.78, 'Bb3', 46, 2.7), (1.53, 'A4', 63, 1.6),
        (2.71, 'G4', 51, 1.14), (3.42, 'D4', 43, .72)],
    4: [(0, 'A2 E3', 47, 3.8), (.58, 'D4 E4', 54, 1.5), (2.16, 'C#4', 49, 1.7)],
    5: [(0, 'D2 A2', 62, 4), (1, 'E4 A4', 43, 2), (3.22, 'F4', 41, 1.2)],
    6: [(0, 'Bb2 F3', 56, 4.1), (2.1, 'C5', 57, 1.7), (2.95, 'A4', 48, 1.8)],
    7: [(.04, 'C3 F3', 49, 3.4), (1.37, 'C4 A4', 46, 2.3), (2.98, 'G4', 41, 1)],
    8: [(.06, 'C3 G3', 48, 3.5), (.84, 'E4', 49, 1.6), (2.36, 'G4', 54, 1.5),
        (2.95, 'C5', 59, 1.1), (3.54, 'D5', 55, .9)],
    9: [(0, 'A2 F3 C4', 62, 3.8), (2.48, 'G4', 46, 1.3)],
    10: [(.02, 'Bb2 F3', 59, 3.7), (1.53, 'C4 A4', 56, 2.2)],
    11: [(.08, 'G2 D3', 62, 4), (1, 'Bb3', 49, 2), (2.44, 'A4', 59, 1.2),
         (3.41, 'G4', 48, 1.2)],
    12: [(0, 'F2 C3', 64, 4), (.54, 'D4', 53, 2.6), (2.09, 'E5', 63, 1.5)],
    13: [(.08, 'E2 Bb2', 58, 3.7), (.96, 'G3 D4', 48, 2.3), (2.84, 'A4', 52, 1)],
    14: [(0, 'A2 E3 G3', 54, 3), (1.39, 'D4', 48, .75), (2.23, 'C#4', 44, .96)],
    15: [(.23, 'Bb2 F3', 46, 4.2), (.85, 'A3', 44, 3), (1.6, 'F4', 58, 1.4),
         (2.56, 'E4', 49, 1.17), (3.29, 'C4', 42, 1.26)],
    16: [(.04, 'A2 F3 D4', 52, 2.4), (2.42, 'C4 G4', 49, 1.8)],
    17: [(.08, 'B2 G3', 55, 3.6), (1.28, 'D4', 52, 2.4), (1.83, 'A4', 58, 1.2),
         (2.7, 'B4', 54, 1.2), (3.46, 'E5', 58, 1.17)],
    18: [(0, 'Bb2 G3 D5', 55, 1.85), (2.06, 'A2 E3', 53, 2.2), (3.32, 'E4', 44, 1.1)],
    19: [(0, 'D3 F4', 62, 3.6), (.8, 'A4', 54, 1.6), (2.26, 'E5', 58, 1.5),
         (2.94, 'D5', 53, 1.2), (3.5, 'A4', 48, .65)],
    20: [(0, 'E3 G3 C5', 61, 3.5), (1.51, 'D5', 58, 1.23), (2.3, 'E5', 62, 1.2),
         (3.6, 'C5', 54, .6)],
    21: [(0, 'F2 C3 A4', 70, 3.9), (1.15, 'G4', 47, 1.7), (2.46, 'F4', 48, 1.2)],
    22: [(.07, 'C#3 G3 A3', 66, 3.65), (1.55, 'E4', 55, 2.2), (3.35, 'A4', 63, 1.2)],
    23: [(0, 'D2 A2 D3', 81, 3.9), (1.1, 'F4', 63, 2.5), (2.48, 'A4', 62, 1.8)],
    24: [(0, 'Bb1 F2 Bb2', 78, 3.9), (1.54, 'A3 D4', 60, 2.5), (3.52, 'C5', 65, 1.5)],
    25: [(0, 'A1 F2 C3', 77, 4), (1.26, 'A3', 58, 2.5), (2.57, 'G4', 57, 1.3)],
    26: [(0, 'G1 D2 G2', 81, 3.8), (1.53, 'B3 F4', 69, 2.1), (3.05, 'D5', 73, 1.12)],
    27: [(0, 'Bb1 F2 Bb2', 84, 4), (1.3, 'D4 A4', 72, 2.27), (2.55, 'F5', 71, 1.45)],
    28: [(.04, 'A1 E2 A2', 75, 3.4), (.76, 'E4 D5', 62, 1.3), (2.22, 'C#5', 57, 1.1)],
    29: [(.14, 'Bb2 F3 A4', 58, 3.95), (1.61, 'F5', 66, 1.6), (2.71, 'E5', 54, 1.12),
         (3.43, 'C5', 45, 1.1)],
    30: [(.12, 'C3 G3 D5', 58, 3.75), (2.36, 'E4', 46, 1.8)],
    31: [(0, 'D2 A2', 57, 7.9), (1.28, 'E4 A4', 49, 2.5), (2.53, 'F#4', 54, 1.4)],
    32: [(.16, 'D3 G3 Bb4', 48, 3.55), (2.48, 'A4', 44, 1.2), (3.24, 'G4', 38, .89)],
    33: [(.22, 'D2 A2 D3', 48, 6.1), (1.16, 'A4', 47, 3.95), (2.47, 'F#5', 53, 2.8),
         (3.58, 'E5', 44, 2.74)],
    34: [(1.23, 'B4', 37, 2.8), (2.62, 'D5', 45, 4.7)],
}

# One row per starting bar. Pitch:quarters:bow pressure; '-' takes a rest.
# Some ties carry through the next bar. Each voice has its own breathing room.
CELLO = {
    3: 'G2:3:43 A2:1:45', 4: 'E3:2:48 C#3:1.4:41',
    5: 'A3:1:68 F4:1.5:77 E4:.75:68 C4:.75:59',
    6: 'D4:2.25:68 C4:.75:58 Bb3:1:54',
    7: 'A3:1.5:65 G3:.5:61 F3:1:58 D3:1:49',
    8: 'E3:1.5:57 G3:.5:54 C4:1:62 Bb3:1:59',
    9: 'A3:1.5:56 C4:.5:51 F3:1.9:59', 10: 'Bb2:2.5:65 D3:.5:57 F3:1:57',
    11: 'G3:1.5:62 D3:.5:55 G2:1:63 Bb2:1:60', 12: 'A2:2:67 D3:2:62',
    13: 'E3:1:59 G3:1:58 Bb3:1.5:62 A3:.5:58', 14: 'G3:2:57 E3:1.15:44',
    16: '-:.56 C4:1:54 A3:1.5:59 F3:.94:48', 17: 'G3:1.5:56 A3:.5:53 B3:2:60',
    18: 'Bb3:.75:55 G3:1.25:50 E3:1.73:48',
    19: 'A2:2:60 D3:1:56 F3:.5:59 A3:.5:60', 20: 'G3:1.5:65 E3:.5:54 C3:2:63',
    21: 'F3:1:63 A3:1.5:65 G3:.5:60 F3:1:64', 22: 'E3:2:70 A2:1:72 C#3:1:76',
    23: 'D3:1.5:88 A3:.5:75 D4:1:82 C4:1:75', 24: 'Bb3:1.5:81 A3:.5:73 F3:2:77',
    25: 'C3:1:75 F3:1.5:83 G3:.5:78 A3:1:82', 26: 'B3:2:89 A3:1:82 G3:1:85',
    27: 'F3:1:90 Bb3:1.5:91 A3:.5:81 F3:1:77', 28: 'E3:1.5:81 D3:.5:70 C#3:1.47:59',
    29: 'D3:2:56 F3:.75:51 A3:1.25:53', 30: 'G3:1.5:52 E3:1:49 C3:1.5:47',
    31: 'D3:4.65:55', 32: '-:.65 Bb2:1.2:46 G2:1.82:41', 33: 'D3:4.65:43',
}

FIRST = {
    8: '-:3 E5:1:47', 9: 'C5:.75:61 A5:1.5:72 G5:.75:66 E5:1:62',
    10: 'F5:2.5:68 D5:.5:58 C5:1:54', 11: 'Bb4:1:58 G5:1.5:70 F5:.5:64 D5:1:61',
    12: 'E5:1.5:69 F5:.5:68 A5:1:72 G5:1:67', 13: 'F5:.75:64 E5:1.75:62 D5:1.5:58',
    14: 'Bb4:1:61 A4:2:48',
    18: '-:2.5 A4:1.5:50', 19: 'F5:1.5:66 E5:.5:58 C5:1:61 D5:1:63',
    20: 'G5:1.5:69 E5:1:63 D5:.5:60 C5:1:59', 21: 'A4:.75:57 C5:.75:65 F5:1:69 G5:1.5:71',
    22: 'A5:1.66:77 G5:.67:71 E5:.67:69 A5:1:79',
    23: 'D6:1.5:87 C6:.5:81 A5:1:83 F5:1:78',
    24: 'A5:.75:78 F6:1.5:91 E6:.75:85 C6:1:82',
    25: 'D6:1.5:86 C6:.5:83 A5:1.25:79 G5:.75:73',
    26: 'B5:1.5:85 A5:.5:79 G5:1:84 D6:1:87',
    27: 'F6:1.85:94 E6:.65:87 D6:.75:86 C6:.75:79',
    28: 'A5:1.5:77 G5:.5:68 E5:1.3:56', 29: 'D5:2.8:51',
    30: '-:1.55 G5:1:42 E5:1.45:46', 31: 'D5:4.04:47',
    32: 'G4:1:44 Bb4:1.5:47 A4:4.55:42',
}

SECOND = {
    6: '-:1 F4:2.95:39', 7: 'C5:2:45 A4:1.8:42', 8: 'G4:2.5:47 E4:1.5:51',
    9: 'F4:1:54 A4:2:56 C5:1:51', 10: 'D5:1:56 C5:1:50 A4:2:54',
    11: 'G4:2.5:53 Bb4:1.5:55', 12: 'A4:2:61 C5:1:64 D5:1:65',
    13: 'Bb4:1:59 G4:1.5:51 E4:1.5:54', 14: 'D4:2:49 C#4:1.23:42',
    17: '-:1.25 G4:1.75:44 D5:1:50', 18: 'Bb4:2:49 A4:1.5:47',
    19: '-:1.5 A4:1:54 F5:1.5:60', 20: 'E5:1:59 C5:1.5:57 G4:1.5:58',
    21: 'A4:1.5:62 C5:.5:57 D5:1:59 C5:1:62', 22: 'E5:1.5:69 C#5:1:64 E5:1.5:68',
    23: 'F5:1:77 A5:1.5:79 G5:.5:72 E5:1:69', 24: 'D5:2:77 F5:1:73 A5:1:78',
    25: 'C6:.75:78 A5:1.25:71 F5:1:74 C5:1:70',
    26: 'D5:1:74 F5:1:76 G5:1.5:81 A5:.5:77', 27: 'Bb5:1.5:84 A5:1:78 F5:1.5:74',
    28: 'E5:1:69 D5:1:64 C#5:1.3:55', 29: 'A4:2.5:44 F4:1.5:41',
    30: 'G4:2.5:45 C5:1.5:43', 31: 'A4:3.41:43',
}

VIOLA = {
    5: '-:1.5 A3:2.5:43', 6: 'F3:2:47 A3:1.8:42', 7: 'C4:1.5:49 A3:.5:44 F3:2:42',
    8: 'C4:2:49 D4:1:48 E4:1:52', 9: 'C4:2:54 A3:1:50 C4:1:52',
    10: 'Bb3:1:55 F4:1.5:61 E4:.75:52 C4:.75:51', 11: 'D4:2:55 F4:1:56 G4:1:58',
    12: 'F4:2.5:59 E4:1.5:57', 13: 'D4:2:53 Bb3:2:49', 14: 'A3:3.19:47',
    18: 'D4:2.5:46 E4:1.5:48', 19: 'F4:1:51 D4:1.5:57 A3:1.5:51',
    20: 'C4:2:58 E4:1:53 G4:1:59', 21: 'F4:1:61 C4:2:60 A3:1:58',
    22: 'A3:1:63 E4:1:65 G4:1:69 E4:1:66', 23: 'A4:2:74 F4:1:70 D4:1:69',
    24: 'F4:1.5:74 D4:1:72 C4:.5:69 Bb3:1:67', 25: 'C4:2:71 A4:1:74 F4:1:70',
    26: 'G4:1.5:76 F4:.5:75 D4:1:77 B3:1:73', 27: 'D4:1:80 F4:1.5:82 A4:1.5:72',
    28: 'A4:1:70 G4:1:64 E4:1.3:56', 29: 'F4:1.5:49 D4:2.5:48', 30: 'C4:3.7:43',
    31: 'D4:2.3:46 F#4:1.7:44', 32: 'D4:3.7:44', 33: 'F#4:3.86:40',
}

BASS = {
    9: 'A2:3.7:65', 10: 'Bb2:3.7:68', 11: 'G2:3.8:72', 12: 'F2:3.7:72',
    13: 'E2:3.72:65', 14: 'A2:2.95:58',
    19: 'A2:3.7:60', 20: 'E2:3.8:66', 21: 'F2:3.7:75', 22: 'C#2:3.8:78',
    23: 'D2:3.8:93', 24: 'Bb1:3.6:97', 25: 'A1:3.8:93', 26: 'G1:3.8:98',
    27: 'Bb1:3.73:99', 28: 'A1:3.23:86', 29: 'Bb1:3.5:62', 30: 'C2:3.7:61',
    31: 'D2:6.56:64', 33: 'D2:4.8:46',
}


def score():
    rng = np.random.default_rng(731)
    # A shared push into the rising sequence, tenuto at the two half cadences.
    def place(bar, beat):
        t = bar - 1 + beat / 4
        drift = np.interp(t, [0, 4, 8, 12, 13.8, 15, 18, 21, 23, 26, 27.9, 29, 32, 34],
                          [.02, .07, -.02, -.07, .11, .02, -.04, -.12, -.03, -.09, .12, .06, .08, .2])
        return t * 4 + drift + rng.normal(0, .014)

    piano = []
    for bar, chords in PIANO.items():
        for beat, keys, vel, length in chords:
            start = place(bar, beat)
            for i, key in enumerate(keys.split()):
                start += rng.uniform(.027, .062) if i else 0
                piano.append(Note(start, pitch(key), length, vel + rng.integers(-2, 3).item()))
    parts = {'Felt': piano}
    for name, rows in [('Cellos', CELLO), ('Violin I', FIRST), ('Violin II', SECOND),
                       ('Violas', VIOLA), ('Basses', BASS)]:
        part = parts[name] = []
        for bar, row in rows.items():
            beat = 0
            for token in row.split():
                key, length, *vel = token.split(':')
                if key != '-':
                    assert not part or part[-1].beat + part[-1].length < (bar-1)*4 + beat + .28
                    part.append(Note(place(bar, beat), pitch(key), float(length), int(vel[0])))
                beat += float(length)
    return parts


TAU = 2 * np.pi


def rms(y):
    return np.sqrt(np.mean(y ** 2))


def smooth(x):
    x = np.clip(x, 0, 1)
    return x * x * (3 - 2 * x)


def friction(t, rate, rng, low, high):
    noise = rng.standard_normal(len(t))
    sos = signal.butter(2, [low, high], 'bandpass', fs=rate, output='sos')
    y = signal.sosfilt(sos, noise)
    return y / rms(y)


def felt(note, rate, rng):
    f = 440 * 2 ** ((note.key - 69) / 12)
    duration = note.length * BEAT
    t = np.arange(round((duration + .47) * rate)) / rate
    v = note.strength / 80
    # Two decay slopes: the hammer transient loses upper partials quickly,
    # then a beating pair of unisons carries the sound under the pedal.
    stiffness = .00010 + .00026 * (f / 860) ** 1.8 + .00012 * (58 / f) ** 2
    y = np.zeros_like(t)
    for h in range(1, 32):
        freq = h * f * np.sqrt(1 + (h*h - 1) * stiffness)
        if freq > 7400:
            break
        body = np.interp(freq, [25, 62, 110, 190, 327, 420, 660, 900, 1620, 2500, 5200],
                         [.21, .49, .82, 1.16, .76, 1, .66, .82, .51, .32, .14])
        body *= rng.uniform(.80, 1.17) * np.sin(h * np.pi / 8.35) / (h ** 1.38)
        tau = (.98 + 1.22 / (1 + f / 180)) / (1 + (freq / 1350) ** 1.3 + .055 * h)
        loss = np.exp(-t / tau)
        phase = TAU * freq * t + rng.normal(0, .3)
        struck = np.sin(phase) * loss ** 3.2
        coupled = np.sin(phase * (1 + .00124 * rng.uniform(.65, 1.27)) + .4) * loss
        y += body * np.exp(-freq / (850 + 1450 * v*v)) * (.74 * struck + .55 * coupled)
    y /= rms(y[:rate // 6])
    y *= 1 - np.exp(-t / (.003 + .004 * (1.1 - v)))
    y += friction(t, rate, rng, 75, 680) * .49 * np.exp(-t * 41)
    y += friction(t, rate, rng, 1050, 4250) * .095 * v * np.exp(-t * 79)
    y *= smooth(t / .002) * np.exp(-np.maximum(0, t - duration) * 15)
    return y * .093 * v ** 1.8 * smooth((t[-1] - t) / .08)


def bowed(note, rate, rng, section, interval, joined):
    # Section sizes, approximate air/wood resonance and bridge hill.
    count, air, bridge = {'Violin I': (4, 299, 2810), 'Violin II': (3, 280, 2660),
                          'Violas': (3, 225, 2220), 'Cellos': (2, 104, 1460)}[section]
    f = 440 * 2 ** ((note.key - 69) / 12)
    v = note.strength / 90
    length = note.length * BEAT
    release = .12 if joined else .29
    t = np.arange(round((length + release) * rate)) / rate
    # Crescendo through the bow, losing brilliance near both ends.
    at = min(length * .49, (.52 - .31 * v) * (.52 if interval else 1.25))
    env = smooth(t / at) * smooth((t[-1] - t) / (release * 1.88))
    swell = np.sin(np.pi * np.minimum(1, t / length) ** rng.uniform(.62, 1.6))
    weight = .62 + .38 * swell
    y = np.zeros_like(t)
    for player in range(count):
        # Small differences in finger placement, shifts, vibrato rate and
        # onset keep the players from locking into a single oscillator.
        def drift(spacing):
            knots = np.arange(0, t[-1] + spacing, spacing)
            return np.interp(t, knots, rng.standard_normal(len(knots)))

        cents = rng.normal(0, 3.6) + 3.2 * drift(.15) + .74 * drift(.009)
        cents -= np.clip(interval * 8, -42, 42) * np.exp(-t / .055)
        speed = rng.uniform(4.55, 5.95) + .23 * drift(.27)
        vibrato = np.sin(TAU * np.cumsum(speed) / rate + rng.uniform(0, TAU))
        cents += vibrato * rng.uniform(9, 20) * smooth(t / .28) * weight
        phase = TAU * f * np.cumsum(2 ** (cents / 1200)) / rate + rng.uniform(0, TAU)
        voice = np.zeros_like(t)
        bow = rng.uniform(.092, .167)
        for h in range(1, min(49, int(rate * .45 / f) + 1)):
            freq = h * f
            body = np.interp(freq, [0, air * .79, air, air * 1.3, air * 1.65, air * 1.93,
                                    bridge * .53, bridge, bridge * 1.32, 6300],
                             [.37, .62, 1, .64, 1.24, .83, .66, 1.13, .69, .14])
            amp = body * rng.uniform(.62, 1.32) * np.sinc(h * bow * .62) / h ** .82
            amp *= np.exp(-freq / (1350 + 2950 * v*v))
            # Change bow contact with pressure. Upper partials move most.
            pressure = 1 - min(.75, freq / 3000) * (1 - weight * env)
            voice += amp * np.sin(phase * h + rng.normal(0, .61)) * pressure
        y += voice * (1 + .056 * drift(.085)) * smooth(t / rng.uniform(.03, .11))
    y /= rms(y)
    y += friction(t, rate, rng, air * 1.4, bridge * 1.44) * (.032 + .155 * np.exp(-t * 18))
    level = .087 * v ** 1.85 * min(1.22, (500 / f) ** .29)
    return y * weight * env * level


def perform(name, part, rate, seed):
    rng = np.random.default_rng(seed)
    y = np.zeros(round(4 * (END-1) * BEAT * rate))
    for i, note in enumerate(part):
        start = note.beat * BEAT
        if name == 'Felt':
            sample = felt(note, rate, rng)
        else:
            prev = part[i-1]
            interval = note.key - prev.key if i and note.beat < prev.beat + prev.length + .2 else 0
            joined = i+1 < len(part) and part[i+1].beat < note.beat + note.length + .2
            if joined:
                note = replace(note, length=part[i+1].beat - note.beat)
            start -= .065 if interval else .147
            sample = bowed(note, rate, rng, name, interval, joined)
        frame = round(start * rate)
        y[frame:frame+len(sample)] += sample
    # Simulate nearby floor, music stands and sympathetic body reflections.
    taps = np.zeros(round(.17 * rate))
    for ms, db in [(6, -21), (13, -23), (19, -24), (36, -27), (48, -28)]:
        taps[round(rate * (ms + rng.uniform(-1.5, 1.5)) / 1000)] = 10 ** (db / 20)
    taps += rng.standard_normal(len(taps)) * np.exp(-np.arange(len(taps)) / rate * 26) * .004
    y += signal.oaconvolve(y, taps)[:len(y)]
    return y


# The same playing also drives editable native layers. The upper reed follows
# the theme from desk to desk, dropping an octave at the high point.
def tone(preset, a, b, attack, decay, sustain, release, cutoff, **changes):
    matrix = [dict(source=src, target=dst, depth=depth) for src, dst, depth in [
        ('Envelope', 'Cutoff', 17), ('Velocity', 'Cutoff', 22),
        ('Lfo', 'Phase', 3), ('Envelope', 'Blend', 8)]]
    patch = dict(a=a, b=b, interval=0, blend=19, unison=2, detune=5, sub=0, noise=0,
                 filter='Low', cutoff=cutoff, resonance=3, attack=attack, decay=decay,
                 sustain=sustain, release=release, rise=attack, fall=decay, lfo=49,
                 matrix=matrix, arp='Off', division=2, gate=100, drive=3, ring=0,
                 chorus=7, brightness=0, motion=0, body=0, space=0)
    return dict(preset=preset, patch=dict(patch, **changes))


TONES = {
    'Velvet': tone('Velvet Felt', 'Sine', 'Triangle', 16, 930, 7, 340, 30,
                   interval=12, blend=12, detune=2, lfo=7),
    'Reed': tone('Ember Glow', 'Reed', 'Sine', 163, 710, 63, 262, 31,
                 blend=45, detune=6, chorus=12),
    'Basses': tone('Ember Smoke', 'Triangle', 'Saw', 265, 1090, 81, 525, 37,
                   blend=24, detune=3, lfo=12, rise=704, drive=11),
}

# Bar ranges are half-open; MIDI clips are rendered independently to preserve
# the correct source origin when opened, edited or moved in the piano roll.
LIVE = {'Velvet': [(1, 5), (5, 9), (9, 15), (15, 19), (19, 23), (23, 29), (29, 33), (33, 37)],
        'Reed': [(5, 9), (9, 15), (19, 23), (23, 29)],
        'Basses': [(9, 15), (19, 23), (23, 29), (29, 35)]}
PRINTS = {
    'Felt': (22050, [(1, 37)]), 'Violin I': (22050, [(8, 15), (18, 34)]),
    'Violin II': (18000, [(6, 15), (17, 32)]), 'Violas': (16200, [(5, 15), (17, 35)]),
    'Cellos': (19200, [(2, 15), (16, 35)]),
}


def pattern(name, start, end, parts):
    source = {'Reed': 'Cellos' if start == 5 else 'Violin I', 'Velvet': 'Felt', 'Basses': 'Basses'}[name]
    notes = []
    limit = (end - start) * BAR
    for note in parts[source]:
        # Allow a downbeat to be played ahead of the barline.
        beat = note.beat - (start - 1) * 4
        if not -.2 <= beat < (end - start) * 4 - .2:
            continue
        onset = max(0, round(beat * PPQ) - (0 if name == 'Velvet' else 92))
        duration = min(round(note.length * PPQ * .94), limit - onset - 70)
        transpose = -12 if name == 'Reed' and start == 23 else 0
        notes.append(dict(start=onset, duration=duration, key=note.key + transpose, velocity=note.strength))
    assert notes and min(n['duration'] for n in notes) > 0
    midi = dict(version=1, bars=end-start, step=240, root=2, scale='Minor', tone=TONES[name], notes=notes)
    return dict(version=1, instrument='synth', midi=midi)


def uid(name):
    return str(uuid.uuid5(uuid.NAMESPACE_URL, 'org.rizzdaw/showcase/paper-lanterns/' + name))


def project():
    date = '2026-12-13T00:00:00Z'
    return dict(id=uid(TITLE), title=TITLE, created_utc=date, modified_utc=date,
                tempo_bpm=BPM, ppq=PPQ, sample_rate_hint=48000, extensions={},
                loop=dict(start_ticks=0, end_ticks=4*BAR, enabled=False),
                tracks=[], media=[], master=dict(volume_db=0, devices=[]))


def save(path, data):
    doc = dict(app_version='0.1.0', project=data, rizz='project', schema_version=1)
    path.write_bytes((json.dumps(doc, indent=2) + '\n').encode())


def track(name, color='#FFCC99', volume=0, pan=0):
    return dict(id=uid(name), name=name, kind='audio', clips=[], devices=[], color=color,
                mute=False, solo=False, volume_db=volume, pan=pan)


def clip(tr, media, start, end, title, offset=0, midi=None):
    data = dict(id=uid(tr['name'] + '/' + str(start)), media=media['id'], name=title,
                source_offset_frames=offset, start_ticks=(start-1)*BAR, length_ticks=(end-start)*BAR,
                color=tr['color'], fade_in_ticks=0, fade_out_ticks=0, fade_shape='linear', gain_db=0)
    if midi:
        data['org.rizzdaw.pattern'] = midi
    tr['clips'].append(data)


def probe(cli, folder, files):
    # Let RizzDAW calculate native frame counts and file hashes.
    empty, result = folder / 'empty.rizz.json', folder / 'index.rizz.json'
    save(empty, project())
    actions = [dict(op='audio', file=file, name=Path(file).stem) for file in files]
    subprocess.run([cli, 'apply', empty, '-', result], text=True, check=True,
                   input=json.dumps(dict(version=1, actions=actions)), stdout=subprocess.DEVNULL)
    media = {m['rel_path']: dict(m, abs_path=m['rel_path'], id=uid(m['rel_path']))
             for m in json.loads(result.read_bytes())['project']['media']}
    empty.unlink()
    result.unlink()
    return media


def backings(cli, folder, parts):
    # Use one temporary carrier to render the actual native patches dry.
    carrier = 'carrier.wav'
    wavfile.write(folder / carrier, 8000, np.zeros(160100, dtype=np.int16))
    data = project()
    media = probe(cli, folder, [carrier])[carrier]
    data['media'].append(media)
    tr = track('Native')
    data['tracks'].append(tr)
    cursor = 1
    order = []
    for name, spans in LIVE.items():
        for start, end in spans:
            stop = cursor + end - start
            clip(tr, media, cursor, stop, name, midi=pattern(name, start, end, parts))
            order.append((name, start, cursor, stop))
            cursor = stop
    path = folder / 'native.rizz.json'
    save(path, data)
    out = folder / 'native.wav'
    subprocess.run([cli, 'render', path, out, '--rate', '24000'], check=True, stdout=subprocess.DEVNULL)
    rate, raw = wavfile.read(out)
    assert rate == 24000
    for name, start, cursor, stop in order:
        chunk = raw[(cursor-1)*80000:(stop-1)*80000].mean(axis=1)
        assert rms(chunk) > .0001
        pcm(folder / f'{name} {start:02}.wav', 8000, signal.resample_poly(chunk, 1, 3))


def pcm(path, rate, y):
    assert np.max(np.abs(y)) < .999, path
    wavfile.write(path, rate, np.pad(np.rint(y * 32767).astype(np.int16), (0, 64)))


def device(name, **params):
    return dict(id=uid('device/' + name), type='builtin.' + name, enabled=True, params=params)


# Fader, balance, post-fader hall send and hand rides (bar, dB).
HALL = 'Concert hall'
MIX = {
    'Felt': ('Felt piano', '#FFC782', -1, -.07, -5, [(1, 1), (5, 0), (14, 0), (15, 2), (18, 0), (29, 0), (33, 1)]),
    'Velvet': ('Velvet · resonance', '#F6A553', -10, .14, -4, []),
    'Violin I': ('Violins I', '#FC8A91', -1, -.39, -4, [(9, 0), (14, -2), (18, -2), (23, 1), (27, 1), (29, -1)]),
    'Violin II': ('Violins II', '#EF83B6', -4, .38, -4, [(9, -1), (14, -2), (19, 0), (28, 0), (30, -2)]),
    'Violas': ('Violas', '#C18CDE', -4, -.16, -5, []),
    'Cellos': ('Cellos', '#8CA7FF', -2, .23, -6, [(3, -1), (5, 2), (8, 1), (9, -1), (16, 1), (20, 0), (29, -1)]),
    'Reed': ('Ember · reed', '#68DDCB', -11, .08, -3, [(5, 0), (14, -2), (19, -1), (23, 2), (28, 0)]),
    'Basses': ('Ember · basses', '#68C3DA', -2, .02, -11, [(9, 0), (22, 0), (23, 1), (28, 1), (31, 0), (34, -4)]),
    HALL: (HALL, '#BCBEDE', 0, 0, -12, []),
}


def arrange(parts, media):
    data = project()
    data['media'] = [media[file] for file in sorted(media)]
    cues = [dict(label=label, color=i, start_ticks=(bar-1)*BAR, end_ticks=(end-1)*BAR)
            for i, ((bar, label), (end, _)) in enumerate(zip(SECTIONS, SECTIONS[1:] + [(END, '')]))]
    data['extensions']['org.rizzdaw.sections'] = dict(version=1, cues=cues)
    for key, (name, color, volume, pan, send, rides) in MIX.items():
        tr = track(name, color, volume, pan)
        data['tracks'].append(tr)
        tr['org.rizzdaw.mix'] = dict(version=1, role='Group' if key == HALL else 'Track',
                                    output=None, send=None if key == HALL else uid(HALL), send_db=send,
                                    duck_from=None, duck_db=9, position=None, pan=[],
                                    volume=[dict(tick=(b-1)*BAR, value=v) for b, v in rides])
        if key == HALL:
            tr['devices'].append(device('reverb', mode='hall', size=71, predelay_ms=26,
                                        damping=42, width=99, decay_ms=3280, mix=100))
        elif key in LIVE:
            for start, end in LIVE[key]:
                clip(tr, media[f'{key} {start:02}.wav'], start, end, dict(SECTIONS)[start],
                     midi=pattern(key, start, end, parts))
        else:
            rate, spans = PRINTS[key]
            for first, stop in spans:
                edges = [first] + [b for b, _ in SECTIONS if first < b < stop] + [stop]
                for start, end in zip(edges, edges[1:]):
                    title = dict(SECTIONS).get(start, name)
                    clip(tr, media[f'{key} {first:02}.wav'], start, end, title,
                         offset=round((start-first)*4*BEAT*rate))
    data['master']['devices'] = [
        device('compressor', threshold_db=-11, ratio=1.45, attack_ms=37, release_ms=235),
        device('limiter', drive_db=5.5, ceiling_db=-1.6, release_ms=160),
    ]
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('--out', type=Path, default=HERE)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    parts = score()
    with tempfile.TemporaryDirectory(dir=args.out) as temp:
        folder = Path(temp)
        backings(args.cli, folder, parts)
        for i, (name, (rate, spans)) in enumerate(PRINTS.items()):
            y = perform(name, parts[name], rate, 9821+i)
            for start, end in spans:
                chunk = y[round((start-1)*4*BEAT*rate):round((end-1)*4*BEAT*rate)]
                pcm(folder / f'{name} {start:02}.wav', rate, chunk)
        files = sorted(p.name for p in folder.glob('*.wav') if p.stem not in ('carrier', 'native'))
        media = probe(args.cli, folder, files)
        for file in files:
            (folder / file).replace(args.out / file)
    path = args.out / (TITLE + '.rizz.json')
    save(path, arrange(parts, media))
    subprocess.run([args.cli, 'validate', path], check=True)


if __name__ == '__main__':
    main()
