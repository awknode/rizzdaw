"""Offline Forge stem energy comparison, not a perceptual masking model."""
import math

import numpy as np


def _ratio_db(lead, bed):
    # Floor each mean square at -120 dBFS; bound the difference even above FS.
    db = 10 * (math.log10(max(lead, 1e-12)) - math.log10(max(bed, 1e-12)))
    return max(-120., min(120., db))


def measure(lead, bed, hz, key):
    """Compare aligned 160 ms stereo float stems. Positive dB favors the lead.

    band_db pools Hann-windowed power within ±3% (at least two FFT bins)
    of MIDI key harmonics 1–6 below Nyquist. The bin union depends only on
    key and sample rate. broad_db uses all unwindowed samples. Both sum
    channel powers, never waveforms. Silent stems are invalid; an empty
    band uses the -120 dBFS power floor. Ratios are capped at ±120 dB.
    """
    if not math.isfinite(hz) or hz <= 0:
        raise ValueError('expected a positive finite sample rate')
    if not 0 <= key <= 127 or int(key) != key:
        raise ValueError('expected a MIDI key in [0, 127]')
    n = round(0.160 * float(hz))
    fundamental = 440 * 2 ** ((int(key) - 69) / 12)
    if fundamental >= hz / 2:
        raise ValueError('key must lie below Nyquist')
    lead, bed = np.asarray(lead), np.asarray(bed)
    for name, stem in (('lead', lead), ('bed', bed)):
        if stem.shape != (n, 2) or stem.dtype.kind != 'f' or not np.isfinite(stem).all():
            raise ValueError(f'{name}: expected finite stereo float samples of shape ({n}, 2)')

    freq = np.fft.rfftfreq(n, 1 / hz)
    mask = np.zeros(freq.size, dtype=bool)
    for harmonic in range(1, 7):
        center = harmonic * fundamental
        if center >= hz / 2:
            break
        mask |= (freq > 0) & (np.abs(freq - center) <= max(2 * hz / n, .03 * center))

    window = np.hanning(n + 1)[:-1, None]

    def powers(stem):
        samples = stem.astype(np.float64, copy=False)
        broad = np.mean(samples ** 2)
        if not np.isfinite(broad) or broad <= 0:
            raise ValueError('expected nonzero finite energy in each stem')
        bins = np.fft.rfft(samples * window, axis=0)
        power = (np.abs(bins) ** 2).mean(axis=1)
        power[1:(n + 1) // 2] *= 2  # Include negative frequencies except DC/Nyquist.
        band = power[mask].sum() / (n * np.sum(window ** 2))
        if not np.isfinite(band):
            raise ValueError('nonfinite band energy')
        return band, broad

    lead_band, lead_broad = powers(lead)
    bed_band, bed_broad = powers(bed)
    return dict(band_db=_ratio_db(lead_band, bed_band),
                broad_db=_ratio_db(lead_broad, bed_broad))


if __name__ == '__main__':
    hz = 48000
    t = np.arange(7680)[:, None] / hz
    tone = np.sin(2 * np.pi * 437.5 * t) * np.ones(2)  # Bin-centered near A4.
    for polarity in ([1, 1], [1, -1], [-1, -1]):
        gain = measure(tone * polarity, tone / 2, hz, 69)
        for db in gain.values():
            assert type(db) is float and abs(db - 6.020599913) < 1e-8
    masker = np.sin(2 * np.pi * 650 * t) * np.ones(2)
    off = measure(tone, masker, hz, 69)
    assert abs(off['broad_db']) < 1e-8 and abs(off['band_db'] - 116.9897) < 1e-4
    for bad in (tone[:-1], tone[:, 0], tone.astype(int), tone * np.nan, tone * 0):
        with np.testing.assert_raises(ValueError):
            measure(tone, bad, hz, 69)
    print('Forge floor band controls passed')
