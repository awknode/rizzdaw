"""Finite causal Pulse Width decimation model. Run beside forge_pulse_reference.py."""
import sys
from pathlib import Path

import numpy as np
from scipy.signal import firwin, freqz, upfirdn

from forge_pulse_reference import N, coefficients, error, load, project


def fir(rate, delay):
    # Odd symmetric FIR, integer base-rate group delay. Only calculate the
    # decimated outputs. At 2x, alternating noncentral weights are zero.
    taps = firwin(2 * rate * delay + 1, 1 / rate, window=('kaiser', 8.0))
    return taps.astype(np.float32)


def carrier_signal(carrier, amounts, rate):
    # Sample-causal controls: interpolate from the last knot to the current
    # one. Periodic history models the steady state, not a zero-state onset.
    t = np.arange(N * rate) / rate
    amount = np.interp(t, np.arange(N + 1), np.r_[amounts, amounts[0]])
    phase = ((t * carrier) % N) / N
    w = 0.5 - 0.49 * amount
    angle = np.where(phase < w, phase / w, 1 + (phase - w) / (1 - w))
    return (np.sin(np.pi * angle) - 2 * (2 * w - 1) / np.pi).astype(np.float32)


def decimate(x, taps, rate):
    delay = (len(taps) - 1) // (2 * rate)
    # Include history plus enough future samples to compensate delay for
    # analysis only. A real-time path must delay dry/other voices as well.
    padded = np.pad(x, rate * delay, mode='wrap')
    return upfirdn(taps, padded, down=rate)[2 * delay:2 * delay + N]


def measure(folder):
    motion = {}
    for speed in (1, 29):
        def shape(t):
            return 0.5 - 0.5 * np.cos(2 * np.pi * speed * t)
        motion[speed] = (shape(np.arange(N) / N), project(137, shape, 64))
    for rate in (2, 4):
        for delay in (8, 16, 32):
            taps = fir(rate, delay)
            hz, response = freqz(taps, worN=65536, fs=rate * 48000)
            db = 20 * np.log10(np.maximum(1e-12, abs(response)))
            # A unit impulse aligns at the expected causal delay, without
            # relying on circular alignment or shifting by cross-correlation.
            impulse = np.zeros(4 * delay * rate, np.float32)
            impulse[0] = 1
            assert np.argmax(abs(upfirdn(taps, impulse, down=rate))) == delay
            errors = [error(decimate(carrier_signal(137, a, rate), taps, rate), ref)
                      for a, ref in motion.values()]
            print(f'{rate}x delay={delay} taps={len(taps)} '
                  f'pass<=20kHz min={db[hz <= 20000].min():.3f}dB '
                  f'stop>=28kHz max={db[hz >= 28000].max():.1f}dB '
                  f'moving={errors[0]:.3f}/{errors[1]:.3f}%')
            if delay != 16:
                continue
            for amount in (0.5, 1.):
                for b in (11, 73, 137, 293):
                    bins = np.arange(b, N // 2, b)
                    ref = np.zeros(N // 2 + 1, complex)
                    ref[bins] = coefficients(0.5 - 0.49 * amount, len(bins))[1:]
                    ideal = np.fft.irfft(ref, norm='forward')
                    signal = carrier_signal(b, np.full(N, amount), rate)
                    x = decimate(signal, taps, rate).astype(float)
                    spec = np.fft.rfft(x, norm='forward')
                    spec[0] = 0
                    assert np.argmax(abs(spec)) == b
                    harmonics = abs(spec[bins])
                    spec[bins] = 0
                    upper = slice(len(bins) // 2, None)
                    loss = np.linalg.norm(harmonics[upper]) / np.linalg.norm(ref[bins][upper])
                    fold = np.linalg.norm(spec) / np.linalg.norm(harmonics)
                    baked = load(folder, f'baked-{int(8*amount)}-{b}')
                    print(f'  {amount:g} bin={b} upper={20*np.log10(loss):.3f}dB '
                          f'fold={20*np.log10(fold):.2f}dB '
                          f'error={error(x-x.mean(),ideal):.4f}% '
                          f'baked={error(baked-baked.mean(),ideal):.4f}%')


if __name__ == '__main__':
    measure(Path(sys.argv[1]))
