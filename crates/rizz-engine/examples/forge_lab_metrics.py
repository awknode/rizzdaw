"""Offline measurements for raw stereo Forge renders. No gain or resampling."""
from hashlib import sha256
import math
from pathlib import Path
import warnings

import numpy as np
from scipy.io import wavfile


def _spectrum(audio, hz):
    """Sample up to 64 evenly spaced windows, including both ends of long files."""
    size = 8192
    width = min(size, len(audio))
    span = len(audio) - width
    count = min(64, 1 + math.ceil(span / (size // 2)))
    # Omit the zero endpoints so even a one-frame input has a nonzero window.
    window = np.hanning(width + 2)[1:-1, None]
    freq = np.fft.rfftfreq(size, 1 / hz)
    power = np.zeros_like(freq)
    for start in np.linspace(0, span, count, dtype=int):
        segment = audio[start:start + width] * window
        # Sum channel powers, not waveforms: anti-phase content still counts.
        bins = np.fft.rfft(segment, n=size, axis=0)
        power += (np.abs(bins) ** 2).sum(axis=1)
    power[1:-1] *= 2  # Negative frequencies, excluding DC and Nyquist.
    total = power.sum()
    if total:
        power /= total
    cuts = np.searchsorted(freq, [80, 250, 2000, 6000, 12000])
    names = ('band_0_80', 'band_80_250', 'band_250_2000', 'band_2000_6000',
             'band_6000_12000', 'band_12000_up')
    bands = {key: float(band.sum()) for key, band in zip(names, np.split(power, cuts))}
    return dict(centroid_hz=float(np.sum(freq * power)), **bands)


def _release(audio, hz, frame):
    if frame is None:
        return None, None
    if (isinstance(frame, bool) or not isinstance(frame, (int, np.integer))
            or not 0 <= int(frame) <= len(audio)):
        raise ValueError('release_frame must be an integer in [0, frames] or None')
    tail = audio[int(frame):]
    active = np.any(np.abs(tail) > 0.001, axis=1)
    duration = len(tail) - int(np.argmax(active[::-1])) if active.any() else 0
    quiet = len(tail) - duration
    return 1000 * duration / hz, quiet * 20 < hz


def _rms(samples):
    return math.sqrt(np.mean(samples * samples))


def analyze(path, release_frame=None, loudness=True):
    """Return JSON-ready metrics for a nonempty, finite stereo float32 WAV.

    Peak and RMS use all channel samples (linear); above_fs counts |sample| > 1.
    DC is each channel mean. Correlation is Pearson r, null for constant channels.
    Crest is 20 log10(peak/RMS); mono loss is 20 log10(RMS/RMS((L+R)/2)),
    capped at 120 dB. Both dB ratios are zero for silence. Max step is the largest
    absolute adjacent change within either channel, indexed at the earliest later
    frame (zero-based; zero step and null index for a single frame).

    Tail RMS covers the last 100 ms or the entire file if shorter. release_frame
    is the absolute zero-based final key-up, including the EOF boundary. Measure
    through the last subsequent frame above -60 dBFS in either channel (inclusive
    of key-up, zero ms if none). Fewer than 50 ms of trailing quiet after that
    marks the observation censored. Both release fields are null if unknown.

    Centroid and band_* fractions use the same summed one-sided Hann-windowed
    power, including DC (zero metrics for zero power). Bands are lower-inclusive
    in Hz, last through Nyquist. These describe spectral balance, not aliasing.
    PCM and 1024-frame block hashes cover interleaved LE f32 without headers or
    padding. loudness=False skips FFmpeg and returns null lufs/dbtp; otherwise
    meter errors, including nonfinite readings, propagate to the caller.
    """
    path = Path(path)
    # SciPy can return a shorter, otherwise valid array from a truncated WAV.
    with warnings.catch_warnings():
        warnings.filterwarnings('error', 'Reached EOF prematurely|Incomplete chunk ID',
                                wavfile.WavFileWarning)
        try:
            hz, samples = wavfile.read(path)
        except wavfile.WavFileWarning as error:
            raise ValueError(f'{path}: {error}') from error
    hz = int(hz)
    if (hz <= 0 or samples.ndim != 2 or samples.shape[1] != 2 or not len(samples)
            or samples.dtype.kind != 'f' or samples.dtype.itemsize != 4):
        raise ValueError(f'{path}: expected nonempty stereo float32 WAV with positive rate')
    if not np.isfinite(samples).all():
        raise ValueError(f'{path}: nonfinite PCM sample')

    pcm = memoryview(np.ascontiguousarray(samples, dtype='<f4')).cast('B')
    block_bytes = 1024 * 2 * 4
    blocks = [sha256(pcm[i:i + block_bytes]).hexdigest()
              for i in range(0, len(pcm), block_bytes)]

    audio = samples.astype(np.float64)
    release_ms, censored = _release(audio, hz, release_frame)
    peak = float(np.max(np.abs(audio)))
    rms = _rms(audio)
    mono = _rms(audio.mean(axis=1))
    mono_ratio = min(1., max(1e-6, mono / rms)) if rms else 1.
    dc_left, dc_right = audio.mean(axis=0).tolist()
    correlation = None
    if np.all(np.ptp(audio, axis=0) > 0):
        correlation = float(np.corrcoef(audio.T)[0, 1])

    steps = np.abs(np.diff(audio, axis=0))
    max_step, step_frame = 0., None
    if steps.size:
        index = int(steps.argmax())
        max_step, step_frame = float(steps.flat[index]), index // 2 + 1
    del steps

    lufs = dbtp = None
    if loudness:
        from forge_clock_match import loudness as measure_loudness
        lufs, dbtp = measure_loudness(path)

    return dict(frames=len(audio), hz=hz, pcm_sha256=sha256(pcm).hexdigest(), blocks=blocks,
                peak=peak, rms=rms, crest_db=20 * math.log10(peak / rms) if rms else 0.,
                dc_left=dc_left, dc_right=dc_right, correlation=correlation,
                mono_loss_db=-20 * math.log10(mono_ratio),
                max_step=max_step, max_step_frame=step_frame,
                above_fs=int(np.count_nonzero(np.abs(audio) > 1)),
                tail_rms=_rms(audio[-math.ceil(hz / 10):]),
                release_ms=release_ms, release_censored=censored,
                lufs=lufs, dbtp=dbtp, **_spectrum(audio, hz))
