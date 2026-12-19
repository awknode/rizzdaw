"""Private clock A/B prep. Run on the local output of forge_clock_listen.py."""
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import zipfile

import numpy as np
from scipy.io import wavfile


def loudness(path):
    cmd = ['ffmpeg', '-nostdin', '-hide_banner', '-threads', '1', '-i', path,
           '-af', 'loudnorm=I=-20:TP=-2:LRA=11:print_format=json', '-f', 'null', '-']
    text = subprocess.run(cmd, check=True, capture_output=True, text=True).stderr
    # Some FFmpeg builds append muxer statistics after the loudnorm object.
    metrics, _ = json.JSONDecoder().raw_decode(text[text.rindex('{'):])
    values = [float(metrics[k]) for k in ('input_i', 'input_tp')]
    if not all(map(math.isfinite, values)):
        raise ValueError('Invalid loudness measurement')
    return values


def match(root, name, seconds, candidate='anchored', *, refine=False):
    paths = [root / label / (name + '.wav') for label in ('legacy', candidate)]
    waves = []
    for path in paths:
        rate, data = wavfile.read(path)
        if rate != 48000 or data.shape != (int(rate * seconds), 2) or not np.isfinite(data).all():
            raise ValueError(f'{path}: bad format, duration or nonfinite samples')
        waves.append(data.astype(np.float64))
    diff = waves[1] - waves[0]
    changed = np.flatnonzero(np.any(diff != 0, axis=1))
    raw = [loudness(path) for path in paths]
    target = min(-20., *(i - peak - 2.1 for i, peak in raw))
    report = dict(raw_lufs_dbtp=raw, target_lufs=target, changed_frames=len(changed),
                  first_changed=int(changed[0]) if len(changed) else None,
                  difference_rms=float(np.sqrt(np.mean(diff * diff))), matched={})
    for label, path, (level, _) in zip(('A', 'B'), paths, raw):
        gain = target - level
        out = root / 'matched' / f'{name}-{label}.wav'
        # Constant gain, no dynamic normalization, compressor, resampling or limiter.
        cmd = ['ffmpeg', '-nostdin', '-v', 'error', '-n', '-threads', '1', '-i', path,
               '-af', f'volume={gain:.9f}dB:precision=double', '-c:a', 'pcm_s24le', out]
        subprocess.run(cmd, check=True)
        measured, peak = loudness(out)
        # Absolute gating can move after a large gain change. Re-encode once
        # from the untouched float input, never normalize the first copy.
        if refine and abs(measured - target) > 0.1 and peak <= -2.5:
            gain += target - measured
            correction = out.with_suffix('.refined.wav')
            cmd[cmd.index('-af') + 1] = f'volume={gain:.9f}dB:precision=double'
            subprocess.run([*cmd[:-1], correction], check=True)
            measured, peak = loudness(correction)
            os.replace(correction, out)
        if abs(measured - target) > 0.1 or peak > -2.:
            raise ValueError(f'{out}: loudness or peak outside tolerance')
        report['matched'][label] = dict(gain_db=gain, lufs=measured, dbtp=peak)
    return report


def main(root, output):
    os.umask(0o077)
    (root / 'matched').mkdir(exist_ok=True)
    results = {name: match(root, name, seconds) for name, seconds in
               [('clock_120', 6.5), ('clock_120_60_120', 8.5)]}
    (root / 'comparison.json').write_text(json.dumps(results, indent=2))
    (root / 'LISTEN.txt').write_text(
        'Forge: live clock study (private). Start at low volume.\n'
        'Compare matched/clock_120_60_120-A.wav and -B.wav from the beginning.\n'
        '0-2 s: opening riff. 2-6 s: half tempo. 6 s: return to 120 BPM.\n'
        'Listen for the brightness of the first bass attack at each change,\n'
        'the filter rhythm on the held D, and whether the offbeat notes line up.\n'
        'Use clock_120-A/B as a steady-tempo control. A = legacy; B = anchored.\n'
        'Matched copies use fixed gain. Raw float files and event schedules are\n'
        'in legacy/ and anchored/. Patch and performance: forge_clock_listen.rs.\n')
    pack(root, output)


def pack(root, output):
    files = sorted(p for p in root.rglob('*') if p.is_file() and p.name != 'SHA256SUMS')
    checks = {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in files}
    manifest = root / 'SHA256SUMS'
    manifest.write_text(''.join(f'{digest}  {key}\n' for key, digest in checks.items()))
    with zipfile.ZipFile(output, 'x', compression=zipfile.ZIP_DEFLATED) as archive:
        for path in files + [manifest]:
            archive.write(path, path.relative_to(root))
    with zipfile.ZipFile(output) as archive:
        for key, digest in checks.items():
            if hashlib.sha256(archive.read(key)).hexdigest() != digest:
                raise ValueError(f'{key}: archive checksum mismatch')
    print((root / 'comparison.json').read_text())
    print(output.stat().st_size, hashlib.sha256(output.read_bytes()).hexdigest())


if __name__ == '__main__':
    main(Path(sys.argv[1]), Path(sys.argv[2]))
