"""Kite String: separate the effect of a softer touch curve from chord voicing."""
import argparse
import copy
import json
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess as sp
import tempfile

from forge_lab_prism import HERE, digest, renderer, write

RATE = 48000
TICK = 30  # samples at 960 PPQ, 100 BPM
BAR = 3840
PARTS = {'prism': ('lead', 'prism'), 'lift': ('lead', 'prism-lift'),
         'bed': ('bed', 'breath'), 'open': ('open', 'breath')}
MIXES = {'original': ('prism', 'bed'), 'touch': ('lift', 'bed'),
         'voicing': ('prism', 'open'), 'both': ('lift', 'open')}


def prepare(out):
    from forge_floor_score import scores
    from forge_floor_voicing import revoice
    from forge_floor_midi import export

    parts = scores()
    original = copy.deepcopy(parts)
    alternate = revoice(parts['lead'], parts['bed'])
    if original != parts or alternate[0] != parts['bed'][0]:
        raise ValueError('Original score or duration changed')
    changes = []
    for a, b in zip(parts['bed'][1], alternate[1], strict=True):
        if a[:2] != b[:2] or a[3:] != b[3:] or (b[2] - a[2]) % 12:
            raise ValueError('Expected octave substitutions only')
        if a[2] != b[2]:
            if any(b[2] == pitch and v >= 110 and t < b[1] and b[0] < off
                   for t, off, pitch, v, _ in parts['lead'][1]):
                raise ValueError('Created a unison on a lead accent')
            changes.append([a[0], a[2], b[2]])
    if not changes:
        raise ValueError('No independent voicing contrast')
    parts['open'] = alternate
    for tag, seq in parts.items():
        if seq[0] != 7 * BAR:
            raise ValueError('Expected six bars and a release bar')
        write(out/f'{tag}.score.json', seq)
        export(out/f'{tag}.mid', seq, 'Kite String '+tag)
    for name in sorted({patch for _, patch in PARTS.values()}):
        shutil.copyfile(HERE/'lab'/f'{name}.patch.json', out/f'{name}.patch.json')
    return parts, changes


def render(exe, out, parts, report):
    import numpy as np
    from scipy.io import wavfile

    flat = out/'flat.json'
    write(flat, [[0, 0], [7 * BAR, 0]])
    audio = {}
    for name, (tag, recipe) in PARTS.items():
        patch, score = out/f'{recipe}.patch.json', out/f'{tag}.score.json'
        path = out/'stems'/f'{name}.wav'
        count = len(parts[tag][1])
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for block, dest in [(127, path), (511, Path(tmp)/'repeat.wav')]:
                cmd = [exe, patch, score, str(RATE), str(block), dest, '100', flat]
                row = json.loads(sp.check_output(cmd))
                if (row['allocations'] or row['pending'] or row['gates'] != [count, 0, count]
                        or digest(dest) != digest(path)):
                    raise ValueError(f'Lifetime or partition mismatch: {name} {block}')
                report['runs'].append(dict(row, name=name, block=block, wav=digest(dest),
                                           patch=digest(patch), score=digest(score)))
        rate, x = wavfile.read(path)
        if (rate != RATE or x.shape != (7 * BAR * TICK, 2) or not np.isfinite(x).all()
                or not x.any() or x[-4800:].any() or abs(x).max() >= 1):
            raise ValueError(f'Invalid stem: {name}')
        audio[name] = x.astype(float)
    return audio


def compare(parts, audio):
    from forge_floor_bands import measure

    rows = []
    for t, off, key, velocity, _ in parts['lead'][1]:
        # After the attack, wholly inside the same note. Measure the actual
        # lead stem including its prior releases, never an isolated restart.
        begin = t * TICK + RATE // 50
        stop = begin + RATE * 160 // 1000
        if stop > off * TICK:
            raise ValueError('Measurement window crosses note-off')
        window = slice(begin, stop)
        levels = {name: measure(audio[lead][window], audio[bed][window], RATE, key)
                  for name, (lead, bed) in MIXES.items()}
        rows.append(dict(tick=t, bar=t//BAR+1, key=key, velocity=velocity, levels=levels))
    groups = {'soft': [r for r in rows if r['velocity'] <= 44],
              'accent': [r for r in rows if r['velocity'] >= 110]}
    for label, test in [('low', lambda r: r['key'] < 60), ('high', lambda r: r['key'] >= 60),
                        ('closing', lambda r: r['bar'] > 4)]:
        groups[label] = [r for r in groups['soft'] if test(r)]
    summaries = {}
    for label, group in groups.items():
        if not group:
            raise ValueError('Missing control group: '+label)
        summaries[label] = {}
        for name in ('touch', 'voicing', 'both'):
            def deltas(metric):
                return [r['levels'][name][metric] - r['levels']['original'][metric] for r in group]
            band = deltas('band_db')
            broad = deltas('broad_db')
            summaries[label][name] = dict(n=len(band), band_db=median(band),
                worst_db=min(band), improved=sum(d > .01 for d in band), broad_db=median(broad),
                selective_db=median(a-b for a,b in zip(band, broad)))
    return rows, summaries


def run(worker, out):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    from scipy.io import wavfile
    from forge_lab_listen import build
    from forge_lab_phase import stats
    from forge_clock_match import match

    exe, trace = renderer(worker)
    out = out.resolve()
    out.mkdir(mode=0o700)
    for name in ('stems', 'legacy', 'compare', 'matched'):
        (out/name).mkdir()
    parts, changes = prepare(out)
    scripts = ['forge_lab_floor', 'forge_floor_score', 'forge_floor_voicing', 'forge_floor_bands',
               'forge_floor_midi', 'forge_lab_midi', 'forge_lab_prism', 'forge_clock_match']
    report = dict(worker=trace, rate=RATE, ppq=960, bpm=100, changes=changes, runs=[], mix={},
                  scripts={s: digest(HERE/(s+'.py')) for s in scripts})
    audio = render(exe, out, parts, report)
    report['notes'], report['summary'] = compare(parts, audio)
    pairs = []
    for name, (lead, bed) in MIXES.items():
        mix = audio[lead] + audio[bed]
        if abs(mix).max() >= 1:
            raise ValueError('Mix overload: '+name)
        path = out/'stems'/f'{name}.wav'
        wavfile.write(path, RATE, mix.astype('float32'))
        report['mix'][name] = dict(stats(mix), peak=float(abs(mix).max()), sha256=digest(path))
        if name == 'original':
            continue
        os.link(out/'stems/original.wav', out/'legacy'/path.name)
        os.link(path, out/'compare'/path.name)
        metrics = match(out, name, 16.8, 'compare', refine=True)
        if metrics['first_changed'] is None or max(p for _,p in metrics['raw_lufs_dbtp']) >= -1:
            raise ValueError('Missing contrast or insufficient headroom: '+name)
        pairs.append(dict(study='Kite String', name=name, metrics=metrics,
            a='legacy/'+path.name, b='compare/'+path.name,
            matched_a=f'matched/{name}-A.wav', matched_b=f'matched/{name}-B.wav'))
    write(out/'report.json', report)
    write(out/'pairs.json', dict(pairs=pairs))
    build(out/'pairs.json', out/'Listen.html')
    print('Octave changes', changes)
    for group, summary in report['summary'].items():
        print(group, {k:round(v['band_db'], 3) for k,v in summary.items()})
    print({k:sum(row[k] for row in report['runs']) for k in ('callbacks','allocations','late')})


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('worker', type=Path)
    parser.add_argument('out', type=Path)
    run(**vars(parser.parse_args()))
