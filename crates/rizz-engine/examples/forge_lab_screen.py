"""Replay the first PW, stress and legato study without a build or new renders.

Each input here is a particular completed experiment, including its build trace.
Do not substitute a newer build or interpret historical timing as a fresh gate.
"""
import csv
from hashlib import sha256
import io
import json
import math
import os
from pathlib import Path

INPUTS = {
    'tone02/spectra.json': 'da1b7c0112d4b5f0f9a858a14e9d107fdd6cfa30cfc04d711b99b37b7a805d25',
    'tone02/source.json': 'a2c3e14e88cafef31c2b85e5c95e538f93235036001233c1d0e0d03bd399454d',
    'osc01/osc.csv': '6520fe8dc3dd98fd228abe2f8a5e4a39168b6a05736c14cb3be25b8ca57e6e88',
    'osc01/source.json': '89b7245b5cf8a7b3772c091a023d21878b4b66d0926d69320b4352c843280b7d',
    'stress01/stress.csv': 'e69594b52165bf3127ef97e098e5ecaa4169c51c82276e873f389889e485a849',
    'stress01/source.json': '672ff0dff380546b6e0962039580b95d2e4980b110f2411920201f9c042611bc',
    'voice01/pairs.json': '67853f48ef82991e5c731bbaeeac56b9beb9adb777a738fe03db991a71fcd8fc',
    'voice01/inputs.json': 'c9e72e98e2136a44cfa58b55ba5ff1a84d922b6c315c6d749d68de186126477d',
}
VOICE_RUNS = 'c1eea8098b477c38c07866ac57e9612c55ac632b6759ba1784ac0570e0833e5b'


def verified(file, expected):
    data = file.read_bytes()
    if sha256(data).hexdigest() != expected:
        raise ValueError(f'Stale or changed evidence: {file.name}')
    return data


def db(ratio):
    return 20 * math.log10(ratio)


def tones(root, rows, np):
    result = {}
    for row in rows:
        name, factor = row['case'], row['factor']
        file = root / 'tone02' / f'{name}-{factor}.f32'
        raw = np.frombuffer(verified(file, row['sha256']), dtype='<f4').reshape(2, 48000)
        if not np.array_equal(*raw):
            raise ValueError('Undetuned mono control lost channel identity')
        x = raw[0, -12000:].astype(float)
        spectrum = np.fft.rfft(x) / len(x)
        power = abs(spectrum)**2
        # Exclude Nyquist. Static off-grid terms may include nonlinearity and
        # numerical leakage. In the moving case sidebands are intentional.
        bands = 2 * power[1:-1].sum()
        item = dict(rms_ac=math.sqrt(bands), dc=float(x.mean()), peak=row['peak'],
                    upper_energy_share=float(2 * power[1500:-1].sum() / bands),
                    phase_drift_cents=1200 * math.log2(1 + row['phase_drift_hz'] / 440),
                    difference_vs_32=row['relative_wave_error'])
        if name != 'moving':
            item.update(legal_rms=math.sqrt(2 * power[110:-1:110].sum()),
                        magnitude_error=row['legal_magnitude_error'],
                        residual=row['off_harmonic_rms'])
        result.setdefault(name, {})[factor] = item
    for group in result.values():
        for row in group.values():
            row['peak_delta_db'] = db(row['peak'] / group[1]['peak'])
            row['ac_delta_db'] = db(row['rms_ac'] / group[1]['rms_ac'])
        group['reference_gap_below_1pct'] = group[16]['difference_vs_32'] < .01
    return result


def cost(rows):
    summary = {}
    for row in rows:
        if row['mode'] == 'hook1':
            continue
        mode = row['mode'] + (row['factor'] if row['mode'] == 'fixed' else '')
        ns = 1e9 * int(row['block']) / int(row['hz'])
        summary.setdefault(mode, []).append(dict(
            hz=int(row['hz']), voices=int(row['voices']), block=int(row['block']),
            unison=[int(row['u1']), int(row['u2'])],
            thread_p99_fraction=int(row['cpu_p99_ns']) / ns,
            wall_p99_fraction=int(row['wall_p99_ns']) / ns,
            late=int(row['late_cpu'])))
    for mode, cells in summary.items():
        if len(cells) != 20:
            raise ValueError(f'Incomplete cost matrix: {mode}')
    return summary


def headroom(rows):
    base = {(r['program'], r['variant']): r for r in rows
            if r['fixture'] == 'arrangement' and r['block'] == '127'}
    result = []
    for (program, variant), row in base.items():
        if variant not in ('q85', 'q100'):
            continue
        control = base[program, 'velocity']
        # Same musical sequence, four-way stack and velocity route. Compare
        # the edited cascade as a whole, not resonance in isolation.
        result.append(dict(program=int(program), variant=variant,
                           overs=int(row['overs']), peak_dbfs=db(float(row['peak'])),
                           peak_delta_db=db(float(row['peak']) / float(control['peak'])),
                           rms_delta_db=db(float(row['rms']) / float(control['rms'])),
                           step_delta_db=db(float(row['step']) / float(control['step']))))
    return result


def edges(root, pairs, np):
    from scipy.io import wavfile
    from scipy.signal import butter, sosfilt
    directory = root / 'voice01'
    runs = {p: p.read_bytes() for variant in ('legacy', 'ramp')
            for p in sorted((directory / variant).glob('*.json'))}
    if len(runs) != 16 or sha256(b''.join(runs.values())).hexdigest() != VOICE_RUNS:
        raise ValueError('Unexpected voice configuration or PCM identity')
    hp = butter(4, 6000, fs=48000, btype='highpass', output='sos')
    results = []
    for pair in pairs:
        waves = []
        for key in ('a', 'b'):
            file = directory / pair[key]
            info = json.loads(runs[file.with_suffix('.json')])
            hz, x = wavfile.read(io.BytesIO(verified(file, info['sha256'])))
            if hz != 48000 or x.shape != (192000, 2) or not np.isfinite(x).all():
                raise ValueError('Unexpected voice capture')
            waves.append(x.astype(float))
        # Filter continuously, including the signal preceding the event. Group
        # overlapping windows on rapid returns so their energy counts only once.
        mask = np.zeros(len(x), dtype=bool)
        possible = mask.copy()
        for sample in pair['metrics']['events']:
            mask[sample:sample+144] = True
            possible[sample:sample+48] = True
        if not np.array_equal(waves[0][~possible], waves[1][~possible]):
            raise ValueError('Unexpected change outside gain windows')
        energy = [np.mean(sosfilt(hp, wave, axis=0)[mask]**2) for wave in waves]
        results.append(dict(name=pair['name'], frames=int(mask.sum()),
                            high_band_db=10 * math.log10(energy[1] / energy[0]),
                            raw_lufs_delta=pair['metrics']['raw_lufs_dbtp'][1][0] -
                                           pair['metrics']['raw_lufs_dbtp'][0][0]))
    return results


def run(root, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    data = {name: verified(root / name, digest) for name, digest in INPUTS.items()}
    def read_csv(path):
        return csv.DictReader(io.StringIO(data[path].decode('utf8')))
    report = dict(inputs=INPUTS, voice_runs=VOICE_RUNS,
                  analysis=sha256(Path(__file__).read_bytes()).hexdigest(),
                  tone=tones(root, json.loads(data['tone02/spectra.json']), np),
                  historical_cost=cost(read_csv('osc01/osc.csv')),
                  headroom=headroom(read_csv('stress01/stress.csv')),
                  edge=edges(root, json.loads(data['voice01/pairs.json'])['pairs'], np))
    text = json.dumps(report, indent=2, allow_nan=False) + '\n'
    with out.open('x', encoding='utf8') as file:
        file.write(text)
    print('Historical p99 thread budget exceedances per 20 cells:',
          {k: sum(row['thread_p99_fraction'] >= 1 for row in cells)
           for k, cells in report['historical_cost'].items()})
    print('Retarget high-band dB:', [round(row['high_band_db'], 2) for row in report['edge']])
    print('Report SHA256', sha256(text.encode()).hexdigest())
