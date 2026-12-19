"""Evaluate phase-continuous pitch sweeps at fixed PW using prepared mip models."""
from pathlib import Path
import sys

import numpy as np

from forge_pulse_frames import integrate
from forge_pulse_grid import grid
from forge_pulse_reference import error


N = 16384
TAU = 2 * np.pi


def path(speed, rate):
    # Integral of an exactly periodic frequency sweep, 450 full cycles.
    t = np.arange(N * rate) / (N * rate)
    phase = 450 * t - 380 * np.sin(TAU * speed * t) / (TAU * speed)
    return phase % 1, (450 - 380 * np.cos(TAU * speed * t)) / N


def target(c, speed, factor):
    # Project the entire sweep, including sidebands. Compare against the
    # same source bandwidth as the prepared tables, without their mip fades.
    phase, _ = path(speed, factor)
    assert (len(c) - 1) * 830 / N < factor / 2
    size = 262144
    cycle = np.fft.irfft(c, n=size, norm='forward')
    x = phase * size
    i = x.astype(int)
    y = cycle[i] + (x-i) * (cycle[(i+1) % size] - cycle[i])
    bins = np.fft.rfft(y, norm='forward')[:N//2+1]
    bins[-1] = 0
    return np.fft.irfft(bins, norm='forward')


def read(bank, level, phase):
    x = phase * 2048
    i = x.astype(int)
    f = x - i
    a, b, c, d = (bank[level, (i+j) % 2048] for j in range(-1, 3))
    return b + 0.5 * f * (c-a + f * (2*a-5*b+4*c-d + f * (3*(b-c)+d-a)))


def render(c, speed, dense, fade):
    limits = grid(dense)
    partials = np.arange(len(c))
    bank = np.fft.irfft(c * (partials <= limits[:, None]), n=2048, norm='forward')
    phase, frequency = path(speed, 1)
    h = 0.5 / frequency
    idx = np.searchsorted(limits, h, side='right') - 1
    assert idx.min() >= 1 and idx.max() < 40
    if dense:
        t = np.minimum(1., (h-limits[idx]) / ((limits[idx+1]-limits[idx])*fade))
    else:
        t = np.log2(h)*4 - idx

    def blend(index, amount):
        a = read(bank, index-1, phase)
        b = read(bank, index, phase)
        return a + amount * (b-a)

    signal = blend(idx, t)
    # Evaluate both sets of weights at today's phase. This isolates the mip
    # change from the oscillator's normal sample-to-sample progression.
    previous = blend(np.roll(idx, 1), np.roll(t, 1))
    return signal, np.max(abs(signal - previous))


def main(folder):
    designs = [(0, 1.), (16, 1.), (16, .5), (16, .25), (20, .25)]
    metrics = {(speed, d): [] for speed in (1, 7) for d in designs}
    exported = (folder / 'saw-4-glide-1-dense.f32').exists()
    measured = {}
    for label in ('saw', 'square', 'vowel', 'phased'):
        frame = np.fromfile(folder/f'{label}-source.f32', '<f4').astype(float)
        for amount in (.5, .875, 1.):
            c = integrate(frame, .5-.49*amount, 1023)
            c[0] = 0
            for speed in (1, 7):
                ideal = target(c, speed, 128)
                if label == 'phased' and amount == 1.:
                    delta = error(ideal, target(c, speed, 256))
                    print('128x vs 256x error %', speed, delta)
                    assert delta < .001
                for design in designs:
                    actual, step = render(c, speed, *design)
                    assert np.isfinite(actual).all()
                    metrics[speed, design].append((error(actual, ideal), step))
                    if exported and design in ((0, 1.), (16, 1.)):
                        tag = 'dense' if design[0] else 'baked'
                        path = folder/f'{label}-{int(8*amount)}-glide-{speed}-{tag}.f32'
                        rust = np.fromfile(path, '<f4').astype(float)
                        assert rust.shape == actual.shape and np.isfinite(rust).all()
                        measured.setdefault((speed, tag), []).append(
                            (error(rust, ideal), np.max(abs(rust-actual))))
    for (speed, design), rows in metrics.items():
        e, jump = np.array(rows).T
        print(speed, design, f'error % median/max {np.median(e):.3f}/{e.max():.3f} '
              f'mip delta median/max {np.median(jump):.5f}/{jump.max():.5f}')
    for key, rows in measured.items():
        errors, diffs = np.array(rows).T
        print('Rust', key, 'median/worst RMS error %', np.median(errors), errors.max(),
              'peak delta vs model', diffs.max())


if __name__ == '__main__':
    main(Path(sys.argv[1]))
