"""Moving PW reference on captured recipe frames; offline model, not consumer PCM."""
from hashlib import sha256
import json
from pathlib import Path
import sys

import numpy as np

from forge_pulse_decimator import decimate, fir
from forge_pulse_frames import integrate
from forge_pulse_reference import N, error


def reference(x):
    spectrum = np.fft.rfft(x, norm='forward')[:N//2 + 1].copy()
    spectrum[-1] = 0
    return np.fft.irfft(spectrum, norm='forward')


def cycle(frame):
    # Restrict to source harmonics (the same convention as integrate()).
    bins = np.fft.rfft(frame, norm='forward')[:193]
    table = np.fft.irfft(bins, n=262144, norm='forward')
    # Remove the *instantaneous* cycle mean, not a high-pass over the output.
    # The warped cycle integral is affine in the two segment widths.
    odd = np.arange(1, len(bins), 2)
    # The sine coefficient is -2 Im(X_k), with mean 2/(pi k) on [0,1/2].
    half = -np.sum(bins[odd].imag / odd) * 4 / np.pi

    def sample(carrier, amounts, rate):
        t = np.arange(N * rate) / rate
        amount = np.interp(t, np.arange(N + 1), np.r_[amounts, amounts[0]])
        width = 0.5 - 0.49 * amount
        phase = (t * carrier % N) / N
        warped = np.where(phase < width, phase / width, 1 + (phase-width)/(1-width)) * 0.5
        pos = len(table) * warped
        i = pos.astype(int)
        value = table[i] + (pos - i) * (table[(i+1) % len(table)] - table[i])
        return value - bins[0].real - (2*width - 1) * half
    return sample


def metrics(y, ideal):
    def stats(x):
        p = abs(np.fft.rfft(x, norm='forward'))**2
        return np.average(np.arange(len(p)), weights=p), np.sqrt(np.mean(x*x))
    centroid, rms = stats(y)
    ref_centroid, ref_rms = stats(ideal)
    return dict(error_pct=error(y, ideal), centroid_pct=100*(centroid/ref_centroid-1),
                rms=rms, gain_db=20*np.log10(rms/ref_rms), dc=y.mean(), peak=max(abs(y)))


def study(folder, dest):
    cases = []
    sources = {}
    for label in ['saw','square','vowel','phased']:
        raw = (folder / f'{label}-source.f32').read_bytes()
        sources[label] = sha256(raw).hexdigest()
        frame = np.frombuffer(raw, '<f4').astype(float)
        if len(frame) != 2048 or not np.isfinite(frame).all():
            raise ValueError('Expected one complete finite recipe frame')
        render = cycle(frame)
        for width, span in [('ordinary',0.25),('extreme',0.5)]:
            middle = 0.5 - span
            # Test the static control at the maximum compression of each sweep.
            upper = 0.5 + span
            for speed in [0,1,29]:
                amount = (np.full(N, upper) if speed == 0 else
                          middle + span*(1 - np.cos(2*np.pi*speed*np.arange(N)/N)))
                carrier = 137
                dense = render(carrier,amount,256)
                ideal = reference(dense)
                # Measure convergence before interpreting finite-cost models.
                gap = error(reference(dense[::2]), ideal)
                if speed == 0:
                    bins = np.arange(carrier,N//2,carrier)
                    spec = np.zeros(N//2+1,complex)
                    spec[bins] = integrate(frame,0.5-0.49*upper,len(bins))[1:]
                    exact = np.fft.irfft(spec,norm='forward')
                    if error(exact, ideal) > 0.1:
                        raise ValueError(f'Static oracle disagreement: {label} {width}')
                    ideal = exact
                modes = {}
                for rate in [1,2,4]:
                    signal = dense[::256//rate]
                    y = signal if rate == 1 else decimate(signal, fir(rate,16), rate)
                    modes[str(rate)] = metrics(y,ideal)
                cases.append(dict(frame=label, width=width, speed=speed, carrier=carrier,
                                  convergence_pct=gap, modes=modes))
    with dest.open('x') as out:
        json.dump(dict(sources=sources, cases=cases),out,allow_nan=False)
    for width in ['ordinary','extreme']:
        for speed in [0,1,29]:
            group=[x for x in cases if x['width']==width and x['speed']==speed]
            print(width,speed,'max reference gap %',round(max(x['convergence_pct'] for x in group),4),
                  'median errors % 1/2/4x',*[round(np.median([x['modes'][k]['error_pct'] for x in group]),3)
                                            for k in ['1','2','4']])


if __name__ == '__main__':
    study(Path(sys.argv[1]),Path(sys.argv[2]))
