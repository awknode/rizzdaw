"""Check coherent A4 spectra in a completed Forge lab tone directory (NumPy).

Only the analytic controls have known above-Nyquist components. A matching
frequency in a captured stream is not evidence of its signal path or origin.
"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path

os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
import numpy as np


RATE, F0, SIZE = 48000, 440, 12000
BIN_HZ = RATE // SIZE
LEGAL = np.arange(F0, RATE // 2, F0) // BIN_HZ
# First reflection: harmonics 55..109 in (Nyquist, sample rate).
REFLECT = (RATE - np.arange(55, 110) * F0) // BIN_HZ
OFF = np.ones(SIZE // 2 + 1, dtype=bool)
OFF[0] = OFF[LEGAL] = False
OTHER = OFF.copy()
OTHER[REFLECT] = False


def spectrum(x):
    """Single-sided mean-square per bin. The last bin has no conjugate pair."""
    z = np.fft.rfft(x) / SIZE
    power = abs(z)**2
    power[1:-1] *= 2
    if not math.isclose(power.sum(), np.mean(x*x), rel_tol=1e-12):
        raise ValueError('Spectral power mismatch')
    return z, power


def measure(x):
    z, power = spectrum(x)
    carrier = power[LEGAL[0]]
    if carrier < 1e-12:
        raise ValueError('Missing A4 carrier')
    off = power[OFF].sum()
    peak = np.where(OFF, power, 0).argmax()
    return dict(dc=float(z[0].real), carrier_rms=math.sqrt(carrier),
                legal_rms=math.sqrt(power[LEGAL].sum()), nyquist_rms=math.sqrt(power[-1]),
                off_harmonic_rms=math.sqrt(off),
                off_harmonic_dbc=10 * math.log10(off / carrier) if off else None,
                reflection_bin_rms=math.sqrt(power[REFLECT].sum()),
                other_off_rms=math.sqrt(power[OTHER].sum()),
                strongest_off_hz=int(peak * BIN_HZ) if off else None,
                strongest_off_rms=math.sqrt(power[peak]) if off else 0.)


def controls():
    # Evaluate analytic functions at host sample times. No engine or file I/O.
    t = np.arange(SIZE) / RATE
    phase = 2 * np.pi * F0 * t
    sine = np.sin(phase)
    legal = sum(np.sin(h * phase) / h for h in range(1, 55))
    # Independent expected frequencies, including the 54th/55th boundary.
    lines = [(55, 23800, .01), (81, 12360, .003), (109, 40, .001)]
    injected = legal + sum(a * np.sin(h * phase) for h, _, a in lines)
    # An in-band signal can produce indistinguishable samples. Conversely,
    # harmonic 1199 folds to -440 Hz and disappears into a legal bin.
    in_band = legal - sum(a * np.sin(2 * np.pi * hz * t) for _, hz, a in lines)
    np.testing.assert_allclose(injected, in_band, rtol=0, atol=1e-11)
    collision = sine + .1 * np.sin(1199 * phase)
    moving = sine * (1 + .2 * np.cos(2 * np.pi * 8 * t))
    rows = dict(sine=measure(sine), legal_54=measure(legal), known_folds=measure(injected),
                legal_collision=measure(collision), intentional_am=measure(moving))
    for name in ('sine', 'legal_54', 'legal_collision'):
        np.testing.assert_allclose(rows[name]['off_harmonic_rms'], 0, atol=1e-10)
    np.testing.assert_allclose(rows['legal_collision']['carrier_rms'], .9 / math.sqrt(2))
    np.testing.assert_allclose(rows['intentional_am']['other_off_rms'], .1)
    _, p = spectrum(injected)
    for _, hz, a in lines:
        np.testing.assert_allclose(p[hz // BIN_HZ], a*a / 2, rtol=1e-8)
    expected = math.sqrt(sum(a*a / 2 for _, _, a in lines))
    for key in ('off_harmonic_rms', 'reflection_bin_rms'):
        np.testing.assert_allclose(rows['known_folds'][key], expected, rtol=1e-8)
    return dict(results=rows, injected_order_hz_peak=lines,
                in_band_equivalent_max_delta=float(np.max(abs(injected - in_band))))


def analyze(root):
    calibration = controls()
    manifest = (root / 'spectra.json').read_bytes()
    entries = json.loads(manifest)
    expected = {(name, factor) for name in ('neutral', 'moderate', 'narrow', 'extreme', 'moving')
                for factor in (1, 2, 4, 16, 32)}
    if len(entries) != len(expected) or {(e['case'], e['factor']) for e in entries} != expected:
        raise ValueError('Expected the complete 25-stream tone matrix')
    rows = []
    for entry in entries:
        case, factor = entry['case'], entry['factor']
        path = root / f'{case}-{factor}.f32'
        raw = path.read_bytes()
        digest = sha256(raw).hexdigest()
        if digest != entry['sha256']:
            raise ValueError(f'Changed input: {path}')
        pcm = np.frombuffer(raw, dtype='<f4').reshape(2, RATE)
        if not np.isfinite(pcm).all() or not np.array_equal(*pcm):
            raise ValueError(f'Expected finite planar dual mono: {path}')
        first, last = pcm[0, -2*SIZE:].astype(float).reshape(2, SIZE)
        result = measure(last)
        if case != 'moving':
            np.testing.assert_allclose(result['off_harmonic_rms'], entry['off_harmonic_rms'],
                                       rtol=1e-8, atol=1e-14)
        earlier, _ = spectrum(first)
        later, _ = spectrum(last)
        shift = np.angle(later[LEGAL[0]] * earlier[LEGAL[0]].conjugate())
        rows.append(dict(case=case, factor=factor, sha256=digest, modulated=case == 'moving',
                         drift_hz=float(shift * BIN_HZ / (2 * np.pi)),
                         previous_off_rms=measure(first)['off_harmonic_rms'], **result))
    return dict(rate_hz=RATE, fundamental_hz=F0, window_frames=SIZE, bin_hz=BIN_HZ,
                spectra_sha256=sha256(manifest).hexdigest(), controls=calibration, rows=rows,
                method='Last 250 ms rectangular; previous 250 ms checks carrier drift. '
                       'Off = all except DC and H1..54, including Nyquist. dBc vs A4. '
                       'H55..109 reflection bins are a subset, not attribution. '
                       'Moving includes intentional 8 Hz modulation; exclude from static rankings.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('tone', type=Path)
    parser.add_argument('output', type=Path, help='new JSON file')
    args = parser.parse_args()
    report = analyze(args.tone)
    with args.output.open('x', encoding='utf8') as file:
        json.dump(report, file, indent=2, allow_nan=False)
        file.write('\n')
