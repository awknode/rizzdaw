"""Prism Lift: compare two velocity tapers using only stock matrix routes."""
import argparse
import copy
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, digest, renderer, write


def recipes():
    base = json.loads((HERE/'lab/prism.patch.json').read_bytes())
    yield 'legacy', base
    # Add 1/8 of full oscillator level at zero touch. Both tapers return
    # to the original level at maximum touch. The second has zero slope there.
    linear = copy.deepcopy(base)
    linear['set']['osc1.level'] += .125
    linear['route'].append(dict(slot=4, source='velocity', dest='osc1.level', depth=-.125))
    yield 'linear', linear
    yield 'lift', json.loads((HERE/'lab/prism-lift.patch.json').read_bytes())


def answer():
    # A quiet D minor pickup becomes the upper answer. The last statement
    # overlaps the low D with an open fifth; leave a bar for the release.
    return [19200, [
        [0, 1350, 38, 34, 0], [720, 1150, 53, 24, 1], [1440, 2250, 57, 46, 1],
        [2400, 2780, 60, 62, 1], [2880, 3600, 62, 108, 1],
        [3840, 5610, 34, 43, 0], [4080, 4720, 53, 28, 1], [4800, 5440, 57, 52, 1],
        [5520, 5920, 60, 75, 1], [6000, 7200, 65, 115, 1],
        [7680, 9410, 36, 36, 0], [8400, 8840, 55, 24, 1], [9120, 10000, 60, 45, 1],
        [10080, 10510, 64, 87, 1], [10560, 11480, 67, 127, 1],
        [11520, 14520, 38, 58, 0], [12000, 14040, 57, 40, 1],
        [12480, 13050, 65, 73, 2], [13200, 14760, 62, 31, 2]]]


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build

    exe, trace = renderer(worker)
    out.mkdir(mode=0o700)
    report = dict(worker=trace, script=digest(Path(__file__)), runs=[], ladder={}, patches={})
    variants = dict(recipes())
    for label, patch in variants.items():
        folder = out/label
        folder.mkdir()
        write(folder/'patch.json', patch)
        report['patches'][label] = digest(folder/'patch.json')

    def take(label, score, path, hz, block):
        row = json.loads(sp.check_output([exe, out/label/'patch.json', score, str(hz), str(block), path]))
        rate, x = wavfile.read(path)
        frames = json.loads(score.read_bytes())[0] * hz // 1920
        if (rate != hz or x.shape != (frames, 2) or row['allocations'] or row['pending']
                or not np.isfinite(x).all() or np.max(abs(x)) >= 1 or x[-hz//10:].any()):
            raise ValueError(f'Invalid {label} render: {score}')
        report['runs'].append(dict(row, label=label, score=digest(score), hz=hz,
                                   block=block, wav=digest(path)))
        return x.astype(float)

    def level(x):
        return float(10*np.log10(np.mean(x*x)))

    # Fresh voice history for every cell, including unison oscillator phase.
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        folder = Path(tmp)
        for key in (38, 50, 62, 74):
            table = report['ladder'][key] = {}
            for v in (12, 24, 36, 48, 64, 80, 96, 108, 115, 120, 124, 127):
                score = out/f'{key}-{v}.json'
                write(score, [3840, [[0, 1920, key, v, 0]]])
                row = table[v] = {}
                for name in variants:
                    wav = out/name/f'{key}-{v}.wav'
                    x = take(name, score, wav, 48000, 127)
                    row[name] = level(x[:48000])
                    if name == 'legacy':
                        ref = x
                    elif v == 127 and not np.array_equal(ref, x):
                        raise ValueError(f'Maximum accent changed: {name}, {key}')
            for name in variants:
                if min(np.diff([r[name] for r in table.values()])) <= 0:
                    raise ValueError(f'Non-monotonic dynamics: {name}, {key}')
            if (table[24]['lift'] - table[24]['legacy'] < 1
                    or abs(table[115]['lift'] - table[115]['legacy']) > .05):
                raise ValueError(f'Soft touch or accent out of bounds: {key}')
            for v in (24, 36, 115, 127):
                print(key, v, {k:round(a-table[v]['legacy'], 4) for k,a in table[v].items()})

        score = out/'answer.json'
        write(score, answer())
        for hz in (44100, 48000, 88200, 96000):
            for name in variants:
                path = out/name/('answer.wav' if hz == 48000 else f'answer-{hz}.wav')
                a = take(name, score, path, hz, 127)
                b = take(name, score, folder/f'{name}-{hz}.wav', hz, 511)
                if not np.array_equal(a, b):
                    raise ValueError(f'Partition mismatch: {name}, {hz}')

    (out/'matched').mkdir()
    metrics = match(out, 'answer', 10, 'lift', refine=True)
    write(out/'pairs.json', dict(pairs=[dict(study='Prism Lift', name='Answer', metrics=metrics,
        a='legacy/answer.wav', b='lift/answer.wav', matched_a='matched/answer-A.wav',
        matched_b='matched/answer-B.wav')]))
    build(out/'pairs.json', out/'Listen.html')
    report.update(comparison=metrics, answer=digest(score))
    write(out/'report.json', report)
    print(len(report['runs']), {k:sum(r[k] for r in report['runs']) for k in
          ('callbacks','late','allocations')}, metrics)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker', type=Path)
    parser.add_argument('out', type=Path)
    run(**vars(parser.parse_args()))
