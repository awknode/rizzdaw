"""Play Low Tide with a rolling inner voice. Keep the bass and lead takes fixed."""
import argparse
import json
import os
from pathlib import Path
import subprocess as sp
import tempfile

from forge_lab_prism import renderer, digest, write
from forge_lab_stems import REFERENCE, check_reference


# Offsets in 960-PPQ ticks. The melody answers the direction of each roll.
# Each hand lifts separately; no random timing or global swing.
ROLLS = ((0, 12, 25, 42), (32, 19, 8, 0), (0, 9, 22, 36),
         (20, 11, 0, 26), (0, 16, 31, 51), (0, 8, 17, 29))
LIFTS = ((-32, -13, 2, 32), (24, -4, -15, -30), (-2, -19, -31, 11),
         (14, 0, -9, -30), (-38, -22, 0, 20), (-24, -9, 12, 36))
TOUCH = ((-3, -5, 0, 8), (4, -4, -7, 7), (-6, 1, 8, -3),
         (-4, 1, 10, -7), (-2, -3, -4, 9), (7, -4, -5, 2))


def arrange(notes, timing, touch):
    result = []
    for on, off, key, velocity, lane in notes:
        bar = on // 3840
        if timing:
            on += ROLLS[bar][lane]
            off += LIFTS[bar][lane]
        if touch:
            velocity += TOUCH[bar][lane]
        result.append([on, off, key, velocity, lane])
    return sorted(result)


def run(worker, reference, out, report_sha=REFERENCE):
    os.environ['OPENBLAS_NUM_THREADS'] = os.environ['OMP_NUM_THREADS'] = '1'
    import numpy as np
    from scipy.io import wavfile
    from forge_clock_match import match
    from forge_lab_listen import build
    from forge_lab_phase import stats

    source, stems = check_reference(reference, report_sha)
    exe, trace = renderer(worker)
    if trace['binary'] != source['worker']['binary']:
        raise ValueError('Rebuild the reference with the selected phrase worker')
    paths = stems['breath-played']
    end, notes = json.loads(paths['sequence'].read_bytes())
    out = out.resolve()
    out.mkdir(mode=0o700)
    for folder in ('legacy', 'ripple', 'matched'):
        (out/folder).mkdir()
    report = dict(script=digest(Path(__file__)), worker=trace, reference=report_sha,
                  runs={}, attacks={}, steps=[])

    def render(tag, events, pressure, length=end):
        seq = out/(tag+'.json')
        write(seq, [length, events])
        take = out/(tag+'.wav')
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            for block, wav in [(127, take), (511, Path(tmp)/'repeat.wav')]:
                row = json.loads(sp.check_output([exe, paths['recipe'], seq, '48000',
                                                  str(block), wav, '100', pressure]))
                if (row['gates'] != [len(events), 0, len(events)] or row['allocations']
                        or row['pending'] or digest(wav) != digest(take)):
                    raise ValueError(f'{tag}: gate, tail, allocation or partition mismatch')
                report['runs'][f'{tag}-{block}'] = dict(**row, wav=digest(wav),
                    sequence=digest(seq), recipe=digest(paths['recipe']), pressure=digest(pressure))
        rate, x = wavfile.read(take)
        if (rate != 48000 or x.shape != (length*30, 2) or not np.isfinite(x).all()
                or x[-4800:].any() or abs(x).max() >= 1):
            raise ValueError(f'{tag}: format, clipping or truncated tail')
        return x.astype(float)

    # Hold all other inputs fixed: 15 fresh strikes, same chord, same tick,
    # same pressure. Separate level from changes in harmonic balance.
    pressure = out/'steady.json'
    write(pressure, [[0,0], [240,.55], [1320,.55], [1440,0], [3840,0]])
    previous = None
    for v in (16, 24, 32, 40, 48, 56, 64, 72, 80, 88, 96, 104, 112, 120, 127):
        chord = [[480, 1200, k, v, lane] for _, _, k, _, lane in notes[:4]]
        x = render(f'v{v}', chord, pressure, 3840)[14400:33600]
        rms = np.mean(x*x)**.5
        if not rms:
            raise ValueError('Missing velocity response')
        unit = x/rms
        if previous is not None:
            last, level, shape = previous
            report['steps'].append(dict(start=last, end=v, db=float(20*np.log10(rms/level)),
                                 matched_delta=float(np.mean((unit-shape)**2)**.5)))
        previous = v, rms, unit

    def stem(name):
        _, raw = wavfile.read(stems[name]['wav'])
        return raw.astype(float)*source['runs'][name+'-127']['gain']

    fixed = stem('prism-legacy'), stem('crosswind-played')
    controls = {}
    for tag, timing, touch in [('grid',False,False), ('roll',True,False),
                               ('accent',False,True), ('ripple',True,True)]:
        events = arrange(notes, timing, touch)
        take = render(tag, events, paths['pressure'])
        if tag == 'grid' and digest(out/'grid.wav') != digest(paths['wav']):
            raise ValueError('Original chord stem did not null')
        controls[tag] = take
        rows = []
        for bar in range(6):
            part = events[bar*4:bar*4+4]
            if sum(n[3] for n in part) != sum(n[3] for n in notes[bar*4:bar*4+4]):
                raise ValueError('Velocity budget shifted')
            start = 3840*30*bar
            attack = take[start:start+5760]
            energy = np.cumsum(np.mean(attack**2, axis=1))
            rows.append(dict(strike_span_ms=float(np.ptp([n[0] for n in part])*.625),
                             lift_span_ms=float(np.ptp([n[1] for n in part])*.625),
                             attack_midpoint_ms=float(np.searchsorted(energy,.5*energy[-1])/48),
                             peak=float(abs(attack).max())))
        report['attacks'][tag] = rows
        if tag in ('grid', 'ripple'):
            mix = fixed[0] + take*source['runs']['breath-played-127']['gain'] + fixed[1]
            if abs(mix).max() >= 1 or mix[-4800:].any():
                raise ValueError('Mix overload or truncated release')
            folder = out/('legacy' if tag=='grid' else tag)
            wavfile.write(folder/'trio.wav', 48000, mix.astype('float32'))
            wavfile.write(folder/'chords.wav', 48000, take.astype('float32'))
            if tag=='grid' and digest(folder/'trio.wav') != source['mix']['played']['sha256']:
                raise ValueError('Reconstructed mix did not null')
            report[tag] = stats(mix)
    report['relative_rms'] = {tag:float(np.linalg.norm(x-controls['grid'])/np.linalg.norm(controls['grid']))
                              for tag,x in controls.items() if tag!='grid'}
    pairs=[]
    for name in ('trio','chords'):
        metrics = match(out, name, 18, 'ripple', refine=True)
        pairs.append(dict(study='Low Tide · staggered chords', name=name, metrics=metrics,
                          a=f'legacy/{name}.wav', b=f'ripple/{name}.wav',
                          matched_a=f'matched/{name}-A.wav', matched_b=f'matched/{name}-B.wav'))
    write(out/'report.json', report)
    write(out/'pairs.json', dict(pairs=pairs))
    build(out/'pairs.json', out/'Listen.html')
    print(report['relative_rms'], digest(out/'report.json'))


if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('worker','reference','out'):
        parser.add_argument(arg, type=Path)
    parser.add_argument('--report-sha', default=REFERENCE)
    run(**vars(parser.parse_args()))
