"""Make gain-only 24-bit listening copies from forge_listen's float WAVs.

Usage: python3 forge_levels.py RAW_DIR NEW_LISTEN_DIR (NumPy, FFmpeg).
Measures integrated loudness and true peak with FFmpeg's loudnorm input
meter. The output of that filter is discarded: no limiter or compression.
"""
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys

import numpy as np


def ff(path, *args):
    return subprocess.run(['ffmpeg', '-nostdin', '-hide_banner', '-threads', '1',
                           '-i', str(path), *args], capture_output=True, check=True)


def measure(path):
    log = ff(path, '-af', 'loudnorm=print_format=json', '-f', 'null', '-').stderr
    meter = json.loads(log[log.rindex(b'{'):log.rindex(b'}') + 1])
    samples = ff(path, '-f', 'f32le', '-').stdout
    a = np.frombuffer(samples, '<f4').reshape(-1, 2).astype(float)
    if not np.isfinite(a).all() or np.any(np.std(a, axis=0) == 0):
        raise ValueError(f'invalid or silent channel: {path}')
    return dict(sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                frames=len(a), lufs=float(meter['input_i']), dbtp=float(meter['input_tp']),
                peak=float(np.max(np.abs(a))), rms=float(np.sqrt(np.mean(a*a))),
                dc_lr=a.mean(axis=0).tolist(), correlation=float(np.corrcoef(a.T)[0, 1]),
                max_step=float(np.max(np.abs(np.diff(a, axis=0)))))


def main(raw, dest):
    data = {p.name: {'raw': measure(p)} for p in sorted(raw.glob('*.wav'))}
    if not data:
        raise ValueError('No WAVs found')
    # One common target; reduce it if any file would exceed -2 dBTP.
    target = min(-20., min(v['raw']['lufs'] - v['raw']['dbtp'] - 2 for v in data.values()))
    if not math.isfinite(target):
        raise ValueError('invalid integrated loudness')
    dest.mkdir()
    for name, row in data.items():
        gain = target - row['raw']['lufs']
        ff(raw / name, '-af', f'volume={gain:.6f}dB:precision=double',
           '-c:a', 'pcm_s24le', '-bitexact', '-n', str(dest / name))
        copy = measure(dest / name)
        if (copy['frames'] != row['raw']['frames'] or copy['dbtp'] > -1.9
                or abs(copy['lufs'] - target) > 0.3):
            raise ValueError(f'level or duration mismatch: {name} {copy}')
        row.update(gain_db=gain, listen=copy)
        print(name, copy['lufs'], copy['dbtp'])
    result = dict(target_lufs=target, tracks=data)
    (dest / 'levels.json').write_text(json.dumps(result, indent=2, allow_nan=False) + '\n')


if __name__ == '__main__':
    main(Path(sys.argv[1]), Path(sys.argv[2]))
