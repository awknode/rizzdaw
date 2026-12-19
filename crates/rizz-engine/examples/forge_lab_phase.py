"""Locate stereo-to-mono losses in a Forge raw/listen pair set (NumPy, SciPy).

Input is a directory containing raw/manifest.json and listen/levels.json,
with their corresponding WAVs. Analyze the original levels; never resample.
"""
import argparse
from hashlib import sha256
import io
import json
import math
import os
from pathlib import Path

os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
import numpy as np
from scipy.io import wavfile
from scipy.signal import butter, sosfiltfilt


def audio(path, expected, rate, frames):
    data = path.read_bytes()
    if sha256(data).hexdigest() != expected['sha256']:
        raise ValueError(f'Changed input: {path}')
    hz, samples = wavfile.read(io.BytesIO(data))
    if hz != rate or frames != expected['frames'] or samples.shape != (frames, 2):
        raise ValueError(f'Unexpected WAV layout: {path}')
    # SciPy left-justifies signed 24-bit samples in int32.
    if samples.dtype.kind == 'i':
        samples = samples.astype(float) / (1 << (samples.dtype.itemsize * 8 - 1))
    if samples.dtype.kind != 'f' or not np.isfinite(samples).all():
        raise ValueError(f'Expected finite float or signed PCM: {path}')
    return samples.astype(float, copy=False)


def stats(x):
    left, right = x.T
    mid = (left + right) * .5
    side = (left - right) * .5
    m, s = np.mean(mid*mid), np.mean(side*side)
    # M² + S² = (L² + R²)/2. Preserve DC for the real mono fold,
    # remove channel means only for Pearson correlation.
    loss = -10 * math.log10(max(1e-12, m/(m+s))) if m+s else 0.
    l_ac, r_ac = left - left.mean(), right - right.mean()
    scale = math.sqrt((l_ac @ l_ac) * (r_ac @ r_ac))
    corr = float(np.clip((l_ac @ r_ac) / scale, -1, 1)) if scale else None
    return dict(correlation=corr, stereo_rms=math.sqrt(m+s), mono_rms=math.sqrt(m),
                side_rms=math.sqrt(s), mono_loss_db=loss)


def controls():
    a = np.array([-1., 1., -1., 1.])
    cases = {'in_phase': a, 'inverted': -a, 'one_channel': a*0,
             'orthogonal': np.array([-1., -1., 1., 1.])}
    result = {label: stats(np.column_stack((a, b))) for label, b in cases.items()}
    np.testing.assert_allclose([r['mono_loss_db'] for r in result.values()],
                               [0, 120, 3.01029995664, 3.01029995664])
    if [r['correlation'] for r in result.values()] != [1., -1., None, 0.]:
        raise ValueError('Stereo calibration failed')
    return result


def windows(demo, rate):
    beat = 60 * rate / demo['bpm']
    for i in range(math.ceil(demo['frames'] * 8 / beat)):
        start, end = round(i * beat / 8), round((i+4) * beat / 8)
        if end > demo['frames']:
            break
        center = (start + end) // 2
        keys = sorted(note['key'] for note in demo['notes']
                      if note['start_frame'] <= center < note['off_frame'])
        yield dict(start_frame=start, end_frame=end, start_s=start/rate, end_s=end/rate,
                   bar=i//32 + 1, beat=1 + (i % 32)/8, gated_midi_at_center=keys,
                   tail_start=i >= demo['bars'] * 32)


def summarize(x, grid, full_rms=None):
    rows = [dict(**w, **stats(x[w['start_frame']:w['end_frame']])) for w in grid]
    if full_rms is None:
        full_rms = [r['stereo_rms'] for r in rows]
    # Relative gates keep the raw and gain-only scans comparable, and avoid
    # ranking cancellation in silence or a negligible low-frequency component.
    floor = max(full_rms) * 10**(-25/20)
    active = [r for r, level in zip(rows, full_rms)
              if r['stereo_rms'] > 0 and r['stereo_rms'] >= max(floor, .1 * level)]
    defined = [r for r in active if r['correlation'] is not None]
    negative = [r for r in defined if r['correlation'] < 0]
    return dict(whole=stats(x), active_windows=len(active), negative_windows=len(negative),
                min_correlation=min(defined, key=lambda r: r['correlation'], default=None),
                worst_loss=max(active, key=lambda r: r['mono_loss_db'], default=None),
                loudest_negative=max(negative, key=lambda r: r['stereo_rms'], default=None)), full_rms


def analyze(root):
    calibration = controls()
    manifest = (root / 'raw/manifest.json').read_bytes()
    levels = (root / 'listen/levels.json').read_bytes()
    score = json.loads(manifest)
    tracks = json.loads(levels)['tracks']
    files = {d['file'] for d in score['demos']}
    if (score['meter'] != '4/4' or not files or files != set(tracks)
            or len(files) != len(score['demos'])
            or any(files != {p.name for p in (root / kind).glob('*.wav')}
                   for kind in ('raw', 'listen'))):
        raise ValueError('Expected complete matched 4/4 raw and listen sets')
    rate = score['sample_rate_hz']
    sos = butter(4, (20, 120), btype='bandpass', output='sos', fs=rate)
    rows = []
    for demo in score['demos']:
        name = demo['file']
        pair = tracks[name]
        grid = list(windows(demo, rate))
        row = dict(file=name, bpm=demo['bpm'], windows=len(grid), gain_db=pair['gain_db'])
        for kind in ('raw', 'listen'):
            x = audio(root / kind / name, pair[kind], rate, demo['frames'])
            if kind == 'raw':
                expected = x * 10**(pair['gain_db']/20)
            else:
                row['gain_null_peak'] = float(np.max(abs(expected - x)))
            # Filter the continuous file, never reset at a note or window edge.
            bass = sosfiltfilt(sos, x, axis=0, padlen=min(rate//4, len(x)-1))
            full, rms = summarize(x, grid)
            low, _ = summarize(bass, grid, rms)
            row[kind] = dict(sha256=pair[kind]['sha256'], full=full, bass=low)
        rows.append(row)
    return dict(rate_hz=rate, manifest_sha256=sha256(manifest).hexdigest(),
                levels_sha256=sha256(levels).hexdigest(), controls=calibration, rows=rows,
                method='Pearson L/R; loss = 20 log10(stereo RMS / RMS((L+R)/2)), '
                       '120 dB cap. Bass = 20–120 Hz Butterworth N=4 forward/backward. '
                       'Half-beat windows every 1/8 beat incl. tails. Start bar/beat 1-based; '
                       'frames [start,end). Rank only windows within 25 dB of peak full-window '
                       'RMS and with >=1% local full power. Whole-file measures ungated.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('colors', type=Path)
    parser.add_argument('output', type=Path, help='new JSON file')
    args = parser.parse_args()
    report = analyze(args.colors)
    with args.output.open('x', encoding='utf8') as file:
        json.dump(report, file, indent=2, allow_nan=False)
        file.write('\n')
