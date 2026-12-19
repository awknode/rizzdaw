"""Compare equal-memory static PW mip grids over held-out pitches, without playback."""
from pathlib import Path
import sys

import numpy as np

from forge_pulse_frames import integrate


def grid(dense):
    # Existing bank has 41 slots including repeated low limits. Reallocate
    # those slots to unique limits, reserving an exact prefix for high notes.
    if not dense:
        return 2 ** (np.arange(41) / 4)
    limits = np.r_[np.arange(1, dense), np.round(np.geomspace(dense, 1024, 42-dense))]
    assert len(limits) == 41 and (np.diff(limits) > 0).all()
    return limits


def evaluate(power, nyquist_ratio, dense, fade):
    # The ideal target is restricted to the same 1023 positive coefficients
    # a prepared 2048-point cycle could represent. No folding or resampling
    # errors here. Compare coefficient gain only, before interpolation.
    h = nyquist_ratio
    limits = grid(dense)
    idx = np.searchsorted(limits, h, side='right') - 1
    assert (idx >= 0).all() and (idx < 40).all()
    lo = limits[np.maximum(idx-1, 0)].astype(int)
    hi = limits[idx].astype(int)
    if dense:
        t = np.minimum(1., (h - hi) / ((limits[idx+1] - hi) * fade))
    else:
        t = np.log2(h)*4 - idx
    legal = (np.ceil(h) - 1).astype(int)
    assert ((hi <= legal) | (t == 0)).all()
    # Parseval with one shared gain on the entire newly introduced band.
    total = power[legal]
    base = power[lo]
    band = power[hi] - base
    output = base + t*t * band
    corr = (base + t*band) / np.sqrt(total*output)
    err = 100 * np.sqrt(2 - 2*np.clip(corr, 0, 1))
    loss = 10*np.log10(output/total)
    assert np.isfinite(err).all() and (output <= total + 1e-12).all()
    return err, loss


def main(folder):
    # Whole keyboard over four rates. Only include notes with 1..1023 legal
    # harmonics, so the table-length ceiling cannot bias choice of spacing.
    notes = np.arange(21, 109)
    hz = 440 * 2.**((notes - 69)/12)
    ratios = np.array([44100, 48000, 88200, 96000])[:, None] / (2*hz)
    ratios = ratios[ratios < 1024]
    data = []
    for label in ('saw', 'square', 'vowel', 'phased'):
        frame = np.fromfile(folder / f'{label}-source.f32', '<f4').astype(float)
        for amount in (0.5, 0.875, 1.):
            c = integrate(frame, 0.5-0.49*amount, 1023)[1:]
            data.append(np.r_[0, np.cumsum(abs(c)**2)])
    print(len(ratios)*len(data), 'pitch/rate/frame/width cases')
    for dense in (0, 8, 12, 16, 20):
        for fade in ((1.,) if not dense else (1., .5, .25)):
            metrics = [evaluate(p, ratios, dense, fade) for p in data]
            err, loss = (np.concatenate(x) for x in zip(*metrics))
            print(f'prefix {dense:2d} fade {fade:.2f} error % median/p95/max '
                  f'{np.median(err):.3f}/{np.percentile(err,95):.3f}/{err.max():.3f} '
                  f'AC gain p05 {np.percentile(loss,5):.3f} dB')


if __name__ == '__main__':
    main(Path(sys.argv[1]))
