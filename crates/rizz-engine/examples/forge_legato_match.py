"""Measure retargets and package private fixed-gain comparisons after forge_legato_listen.py."""
import csv
import json
import os
from pathlib import Path
import sys

import numpy as np
from scipy.io import wavfile

from forge_clock_match import match, pack


def analyze(root):
    with (root / 'legacy/events.csv').open() as f:
        edges = [int(row['frame']) for row in csv.DictReader(f) if row['lane'] == '1']
    if len(edges) != 24:
        raise ValueError('Unexpected retarget schedule')
    mask = np.zeros(288000, dtype=bool)
    for frame in edges:
        mask[frame:frame + 47] = True  # At sample 48 the target must be exact.
    metrics = {}
    audio = []
    for variant in ('legacy', 'ramp'):
        rate, samples = wavfile.read(root / variant / 'legato.wav')
        if rate != 48000 or samples.shape != (len(mask), 2):
            raise ValueError('Unexpected WAV dimensions')
        audio.append(samples)
        jumps = [abs(np.diff(samples[t-1:t+48], axis=0)).max() for t in edges]
        metrics[variant] = dict(median_peak_step=float(np.median(jumps)), worst_step=float(max(jumps)))
    changed = np.any(audio[0] != audio[1], axis=1)
    if changed[~mask].any() or not all(changed[t:t+47].any() for t in edges):
        raise ValueError('Unexpected differences outside or missing inside the transition windows')
    metrics['changed_frames'] = int(changed.sum())
    return metrics


def main(root, out):
    os.umask(0o077)
    results = analyze(root)
    (root / 'matched').mkdir()
    for name in ('equal', 'legato'):
        results[name] = match(root, name, 6, 'ramp')
    (root / 'comparison.json').write_text(json.dumps(results, indent=2))
    (root / 'LISTEN.txt').write_text(
        'Private Forge legato study. Start quietly. Compare matched/legato-A and B.\n'
        'Listen for clicks where the upper melody joins or leaves the held bass.\n'
        'At 2 s the returning bass is louder; at 4 s listen to the faster phrase.\n'
        'Do the accents lose definition? equal-A/B are the constant-velocity control.\n'
        'A: original. B: one-millisecond gain ramp. Raw WAVs and events included.\n')
    pack(root, out)


if __name__ == '__main__':
    main(Path(sys.argv[1]), Path(sys.argv[2]))
