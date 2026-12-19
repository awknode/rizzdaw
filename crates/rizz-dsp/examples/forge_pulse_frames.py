"""Static recipe comparison. Independently integrate both warped half-cycles."""
import json
from pathlib import Path
import sys

import numpy as np

from forge_pulse_decimator import decimate, fir
from forge_pulse_reference import N, error


def integrate(frame, width, count):
    # The recipe generator uses 192 harmonics. Negligible float32 rounding
    # bins above that are excluded, but the actual phases are retained.
    k = np.arange(-192, 193)
    x = np.fft.fft(frame, norm='forward')
    source = x[k]
    n = np.arange(count + 1)[:, None]
    first = k / 2 - n * width
    last = k / 2 - n * (1 - width)
    c = (width * np.sinc(first) * np.exp(1j * np.pi * first)
         + (1 - width) * np.sinc(last) * np.exp(1j * np.pi * (last + k - 2*n*width))) @ source
    # Cross-check against a dense rendering of a single warped period.
    size = 262144
    table = np.fft.irfft(x[:193], n=size, norm='forward')
    t = np.arange(size) / size
    phase = 0.5 * np.where(t < width, t/width, 1 + (t-width)/(1-width))
    cycle = np.interp(size * phase, np.arange(size + 1), np.r_[table, table[0]])
    check = np.fft.rfft(cycle, norm='forward')[:len(c)]
    assert abs(check - c).max() < 1e-6
    return c


def compare(y, ref, bins):
    ac = y - y.mean()
    ideal = np.fft.irfft(ref, norm='forward')
    spectrum = np.fft.rfft(ac, norm='forward')
    assert np.isfinite(y).all() and np.linalg.norm(ac) > 0
    norm = np.linalg.norm
    upper = bins[len(bins)//2:]
    def db(ratio):
        return 20 * np.log10(max(1e-20, ratio))
    upper_db = db(norm(spectrum[upper]) / norm(ref[upper]))
    signal = norm(spectrum[bins])
    # Weight phase by legal reference power. Missing partials are already
    # penalized by error_pct; do not interpret their noise-floor phases.
    target = ref[bins]
    actual = spectrum[bins]
    audible = (abs(target) > 1e-5 * norm(target)) & (abs(actual) > 1e-5 * signal)
    if not audible.any():
        raise ValueError('No comparable harmonics')
    angle = np.angle(actual[audible] * target[audible].conj(), deg=True)
    phase_rms = np.sqrt(np.average(angle**2, weights=abs(target[audible])**2))
    retained = 100 * (norm(target[audible]) / norm(target))**2
    centroid = np.average(bins, weights=abs(actual)**2) / np.average(bins, weights=abs(target)**2)
    spectrum[bins] = 0
    return dict(error_pct=error(ac, ideal), upper_db=upper_db, fold_db=db(norm(spectrum)/signal),
                ac_gain_db=db(norm(ac)/norm(ideal)), mean=y.mean(), peak=abs(y).max(),
                phase_rms_deg=phase_rms, compared_power_pct=retained,
                legal_centroid_change_pct=100 * (centroid - 1))


def grid_model(coeff, b, bands):
    # Emulate just the legal harmonic limits and crossfade; no table reads.
    position = bands * np.log2(N / (2*b)) - 1
    level = int(position)
    k = np.arange(1, len(coeff)+1)
    low = 2**(level/bands)
    high = 2**((level+1)/bands)
    approx = coeff * np.where(k <= low, 1., np.where(k <= high, position-level, 0.))
    upper = slice(len(k)//2, None)
    ratio = np.linalg.norm(approx[upper]) / np.linalg.norm(coeff[upper])
    return error(approx, coeff), 20*np.log10(max(1e-20, ratio))


def analyze(folder):
    grids = {bands: [] for bands in (4, 8, 12, 16)}
    results = []
    methods = [('legacy', 1), ('baked', 1), ('high', 2), ('high', 4)]
    if (folder / 'saw-4-11-dense-1.f32').exists():
        methods.append(('dense', 1))
    for label in ('saw', 'square', 'vowel', 'phased'):
        def read(tag):
            return np.fromfile(folder/f'{label}-{tag}.f32', '<f4').astype(float)
        frame = read('source')
        assert len(frame) == 2048
        for eighths in (4, 7, 8):
            c = integrate(frame, 0.5 - 0.49*eighths/8, (N//2-1)//11)
            for b in (11, 73, 137, 293):
                bins = np.arange(b, N//2, b)
                ref = np.zeros(N//2+1, complex)
                ref[bins] = c[1:len(bins)+1]
                for bands, observations in grids.items():
                    observations.append(grid_model(ref[bins], b, bands))
                modes = {}
                for tag, rate in methods:
                    y = read(f'{eighths}-{b}-{tag}-{rate}')
                    assert len(y) == N * rate
                    if rate != 1:
                        y = decimate(y.astype(np.float32), fir(rate, 16), rate).astype(float)
                    modes[tag if rate == 1 else f'{rate}x'] = compare(y, ref, bins)
                results.append(dict(frame=label, amount=eighths/8, bin=b, ideal_dc=c[0].real, modes=modes))
    for name in results[0]['modes']:
        def column(key):
            return np.array([r['modes'][name][key] for r in results])
        errors = column('error_pct')
        print(name, 'median / worst %', np.median(errors), max(errors),
              'median upper dB', np.median(column('upper_db')),
              'median fold dB', np.median(column('fold_db')),
              'wins', sum(r['modes'][name]['error_pct'] == min(v['error_pct'] for v in r['modes'].values())
                          for r in results))
    for bands, observations in grids.items():
        errors, upper = np.array(observations).T
        print('model bands/octave', bands, 'median/worst %', np.median(errors),
              max(errors), 'median upper dB', np.median(upper))
    return results


if __name__ == '__main__':
    folder = Path(sys.argv[1])
    output = Path(sys.argv[2]) if len(sys.argv) > 2 else folder/'analysis.json'
    output.write_text(json.dumps(analyze(folder), indent=2, allow_nan=False))
