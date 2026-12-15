"""Original mono style-pack sources. Run sound.py NEW_DIRECTORY [--seed N]."""
import argparse
import math
from pathlib import Path
import random
import struct
import wave


RATE = 48000
SECONDS = dict(kick=0.65, snare=0.48, riser=2, downlifter=2,
               impact=1.6, vinyl=2, noise=2)


def samples(kind, seed):
    """One independent stream per asset; no order or process hash dependency."""
    rng = random.Random(f"style-v1:{seed}:{kind}")
    size = round(SECONDS[kind] * RATE)
    phase = low = tick = 0.0
    pitch = rng.uniform(47, 54)
    for i in range(size):
        t = i / RATE
        u = i / (size - 1)
        white = rng.uniform(-1, 1)
        low += 0.14 * (white - low)
        if kind == 'kick':
            # Integrate a diving oscillator and layer a short noisy click.
            phase += math.tau * (pitch + 155 * math.exp(-53*t)) / RATE
            x = 0.78 * math.sin(phase) * math.exp(-6*t)
            x += 0.43 * (white-low) * math.exp(-620*t)
        elif kind == 'snare':
            phase += math.tau * (185 + 60 * math.exp(-70*t)) / RATE
            x = 0.62 * math.sin(phase) * math.exp(-23*t)
            x += 0.62 * (white-low) * math.exp(-11*t)
        elif kind in ('riser', 'downlifter'):
            sweep = u if kind == 'riser' else 1-u
            phase += math.tau * 120 * 2**(4*sweep) / RATE
            x = (0.06 + 0.65*sweep**2) * (0.48*math.sin(phase) + 0.7*low + 0.2*white)
        elif kind == 'impact':
            phase += math.tau * (38 + 66 * math.exp(-18*t)) / RATE
            x = 0.8 * math.sin(phase) * math.exp(-4*t) + 0.65*low*math.exp(-2.8*t)
            x += 0.5 * white * math.exp(-38*t)
        elif kind == 'vinyl':
            if rng.random() < 14 / RATE:
                tick = rng.uniform(-0.38, 0.38)
            tick *= 0.91
            x = tick + 0.045*low + 0.006*white
        else:
            x = 0.12 * white
        edge = min(1.0, i / 12, (size-1-i) / 480)
        yield round(32767 * edge * math.tanh(x))


def generate(directory, seed=0):
    directory = Path(directory)
    # Reserve a new pack before rendering anything. Never merge into an
    # existing folder, and do not follow a symlink or overwrite a late file.
    directory.mkdir(parents=True)
    for kind in SECONDS:
        with (directory / f'{kind}.wav').open('xb') as file, wave.open(file, 'wb') as dest:
            dest.setparams((1, 2, RATE, 0, 'NONE', 'not compressed'))
            dest.writeframes(b''.join(struct.pack('<h', v) for v in samples(kind, seed)))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    parser.add_argument('--seed', type=int, default=0)
    args = parser.parse_args()
    try:
        generate(args.directory, args.seed)
    except FileExistsError as exc:
        parser.error(f'{exc.filename} already exists. Choose a new pack directory.')
