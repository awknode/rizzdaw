"""Coherent held A4 after the real oscillators, filter, amp and voice sum."""
import hashlib
import json
import os


def analyze(out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np

    def rms(v):
        return np.sqrt(np.mean(np.abs(v)**2))

    def spectrum(v):
        return np.fft.rfft(v[-12000:]) / 12000

    # At 4 Hz per bin, 440 Hz is bin 110. Exclude DC and Nyquist.
    k = np.arange(110,6000,110)
    freq = np.arange(1,6000)*4
    rows = []
    for name in ('neutral','moderate','narrow','extreme','moving'):
        sounds = {}
        for factor in (1,2,4,16,32):
            raw = (out/f'{name}-{factor}.f32').read_bytes()
            stereo = np.frombuffer(raw,dtype='<f4').reshape(2,48000)
            if not np.isfinite(stereo).all() or not np.array_equal(*stereo):
                raise ValueError('Expected finite mono carrier')
            sounds[factor] = (stereo[0].astype(float),hashlib.sha256(raw).hexdigest())
        ref = sounds[32][0][-12000:]
        rf = spectrum(ref)
        phase_mask = np.abs(rf[k]) > np.max(np.abs(rf[k])) * .01
        for factor,(x,digest) in sounds.items():
            y = x[-12000:]
            z = spectrum(y)
            mag = np.abs(z[1:-1])
            if abs(z[110]) < 1e-6 or rms(y) < 1e-6:
                raise ValueError('Missing A4 probe')
            fundamental = np.angle(z[110]*spectrum(x[:-12000])[110].conjugate())
            row = dict(case=name,factor=factor,sha256=digest,peak=np.max(np.abs(x)),
                       attack_step=np.max(np.abs(np.diff(x[:2400]))),dc=y.mean(),rms=rms(y),
                       centroid_hz=np.average(freq,weights=mag),
                       phase_drift_hz=fundamental/(.25*2*np.pi),
                       relative_wave_error=rms(y-ref)/rms(ref))
            if name != 'moving':
                residual = z.copy()
                residual[0] = residual[k] = 0
                row.update(legal_magnitude_error=rms(abs(z[k])-abs(rf[k]))/rms(rf[k]),
                           phase_rms_deg=rms(np.angle((z[k]*rf[k].conj())[phase_mask],deg=True)),
                           off_harmonic_rms=rms(np.fft.irfft(residual)*12000))
            rows.append(row)
        print(name,'relative differences vs 32x',*[round(r['relative_wave_error'],5) for r in rows[-5:-1]])
    (out/'spectra.json').write_text(json.dumps(rows,indent=2,allow_nan=False)+'\n')
