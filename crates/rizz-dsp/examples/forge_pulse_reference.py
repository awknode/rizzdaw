"""Offline NumPy oracle for the coherent f32 files from forge_warp."""

from pathlib import Path
import sys

import numpy as np


N = 8192


def coefficients(width, count):
    """Integrate the two centered half-sines, translating by half a period."""
    k = np.arange(count + 1)

    def half(length):
        z = k * length
        return 0.5 * length * (np.sinc(z - 0.5) + np.sinc(z + 0.5))

    return np.exp(-1j * np.pi * k * width) * (
        half(width) - (-1)**k * half(1 - width)
    )


def project(carrier, amount, rate):
    """Periodic ideal decimator. Bounds only: no FIR cost, latency or ripple."""
    t = np.arange(N * rate) / (N * rate)
    phase = (t * carrier) % 1
    width = 0.5 - 0.49 * amount(t)
    angle = np.where(phase < width, phase / width, 1 + (phase - width) / (1 - width))
    x = np.sin(np.pi * angle) - 2 * (2 * width - 1) / np.pi
    spectrum = np.fft.rfft(x, norm='forward')[:N // 2 + 1]
    spectrum[-1] = 0
    return np.fft.irfft(spectrum, norm='forward')


def error(x, y):
    def unit(a):
        return a / np.linalg.norm(a)
    return 100 * np.linalg.norm(unit(x) - unit(y))


def load(folder, name):
    data = np.fromfile(folder / (name + '.f32'), '<f4').astype(float)
    assert data.shape == (N,) and np.isfinite(data).all(), name
    return data


def fixed(folder, fraction, carrier):
    amount = fraction / 8
    bins = np.arange(carrier, N // 2, carrier)
    c = coefficients(0.5 - 0.49 * amount, len(bins))[1:]
    ref = np.zeros(N // 2 + 1, complex)
    ref[bins] = c
    projected = np.fft.rfft(project(carrier, lambda _: amount, 64), norm='forward')
    assert abs(projected[bins] - c).max() < 1e-8
    ideal = np.fft.irfft(ref, norm='forward')
    for mode in ('legacy', 'baked'):
        x = load(folder, f'{mode}-{fraction}-{carrier}')
        spec = np.fft.rfft(x, norm='forward')
        spec[0] = 0
        assert np.argmax(abs(spec)) == carrier
        harmonics = abs(spec[bins])
        spec[bins] = 0
        upper = slice(len(bins) // 2, None)
        db = lambda v: 20 * np.log10(np.maximum(1e-20, v))
        print(amount, carrier, mode, 'DC %.7f fold %.2f dB error %.4f%% '
              'fundamental %.6f dB upper %.2f dB within 1dB %d/%d' % (
                  x.mean(), db(np.linalg.norm(spec) / np.linalg.norm(harmonics)),
                  error(x - x.mean(), ideal), db(harmonics[0] / abs(c[0])),
                  db(np.linalg.norm(harmonics[upper]) / np.linalg.norm(c[upper])),
                  (abs(db(harmonics / abs(c))) <= 1).sum(), len(c)))


def moving(folder, speed):
    def amount(t):
        return 0.5 - 0.5 * np.cos(2 * np.pi * speed * t)

    ref = project(137, amount, 64)
    legacy = load(folder, f'legacy-move-{speed}')
    # Remove the known varying cycle mean, not just the mean over the take.
    legacy += 1.96 * amount(np.arange(N) / N) / np.pi
    blend = load(folder, f'blend-move-{speed}')
    print('moving', speed, 'RMS error %', 'legacy', error(legacy, ref),
          'blend', error(blend, ref))
    for rate in (2, 4, 8, 128):
        print('ideal decimator', rate, 'RMS error %', error(project(137, amount, rate), ref))


if __name__ == '__main__':
    folder = Path(sys.argv[1])
    for fraction in (4, 7, 8):
        for carrier in (11, 73, 137, 293):
            fixed(folder, fraction, carrier)
    for speed in (1, 29):
        moving(folder, speed)
