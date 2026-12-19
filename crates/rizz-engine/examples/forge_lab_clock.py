"""Three-way, temporary-source clock regression and matched listening study."""
import csv
from hashlib import sha256
import io
import json
import math
import os
from pathlib import Path
import shutil
from statistics import median
import struct
import subprocess as sp
import tarfile
import tempfile

from forge_clock_listen import CLOCK
from forge_lab_build import BASE, HERE, digest, git


# LX-GRID-13. Expected stereo fingerprints from the Plugin tests, not from
# the Lab binaries under comparison. Only the direct engine path runs here.
PLUGIN = '44b09733b3876116c8040f48f740a809afed0ac5'
HISTORY = {'gap': (5, 'c0bb2db72299d9c5'), 'all_valid': (5, 'c0bb2db72299d9c5'),
           'restart': (6, 'ee10f4a5719eaba5'), 'seek': (4, 'd2d2dff9d4ea5b81')}
PROBE = 'clock_sequence'
PASSING = 'ec05bd0aaca17876370079456e74d524b1160d39'
DEV_CMD = ['cargo', 'build', '--locked', '--offline', '-p', 'rizz-engine', '--example', PROBE]
PROBE_CMD = DEV_CMD + ['--config', 'profile.dev.package.rizz-engine.opt-level=2',
                       '--config', 'profile.dev.package.rizz-dsp.opt-level=2']


def cost(values):
    ordered = sorted(values)
    if not ordered or ordered[0] <= 0:
        raise ValueError('Missing callback timing')
    def percentile(p):
        return ordered[(len(ordered)*p + 99)//100 - 1]
    return dict(p50_ns=percentile(50), p95_ns=percentile(95), p99_ns=percentile(99),
                worst_ns=ordered[-1], callbacks=len(ordered),
                late=sum(ns*48000 > 64*10**9 for ns in ordered))


def inspect(data):
    cases = data['cases']
    if (data['hz'] != 48000 or data['block'] != 64 or data['warmup'] != 4
            or data['repeats'] != 32 or cases.keys() != HISTORY.keys()):
        raise ValueError('Unexpected clock matrix')
    timings = {}
    for name, (blocks, _) in HISTORY.items():
        row = cases[name]
        timings[name] = row.pop('thread_wall_ns')
        bits = row['stereo_bits']
        if (len(row['steps']) != blocks or len(timings[name]) != blocks*data['repeats']
                or len(bits) != 2*64*blocks or row['first'] != 17
                or row['allocations'] or row['invalid']):
            raise ValueError(f'Clock callback contract mismatch: {name}')
        # Independently re-read the planar little-endian floats, as in
        # Plugin stereo_fingerprint. Preserve the actual bits in each raw file.
        h = 0xcbf29ce484222325
        for byte in struct.pack(f'<{len(bits)}I', *bits):
            h = ((h ^ byte)*0x100000001b3) & 0xffffffffffffffff
        if f'{h:016x}' != row['fnv64']:
            raise ValueError(f'Inconsistent stereo fingerprint: {name}')
    return timings


def compare_passing(observation):
    """Localize 48 kHz divergence without accepting a new historical hash."""
    raw = git('show', PASSING+':plugins/forge-vst3/fixtures/clock-grid/passing-linux.json')
    identity = sha256(raw).hexdigest()
    if identity != '6cb2adacf81af7baa33de5ffcfa8e314996912cc1b11b814c41c9ca4ee45faad':
        raise ValueError('Unexpected PL-GRID-25 reference')
    reference = json.loads(raw)
    capture = json.loads(observation.read_bytes())
    inspect(capture)
    if capture['table_blake3'] != [v['source_frames_blake3'] for v in reference['patch']['tables']]:
        raise ValueError('Different table inputs')
    report = dict(reference=identity, observed=digest(observation), cases={})
    def samples(words):
        return struct.unpack(f'<{len(words)}f',struct.pack(f'<{len(words)}I',*words))
    for name, (blocks, historical) in HISTORY.items():
        key = {'restart':'stopped_restart_48000', 'seek':'seek_48000'}.get(
            name,'continuous_missing_recovered_ppq_48000')
        ref = reference['sequences'][key]
        n = blocks*64
        if (ref['frames'] != n or ref['sample_rate'] != 48000
                or ref['historical_hash_fnv1a64'] != historical):
            raise ValueError(key)
        words = capture['cases'][name]['stereo_bits']
        text = ref['left_u32_hex']+ref['right_u32_hex']
        expected = [int(text[i:i+8],16) for i in range(0,len(text),8)]
        changed = [i for i in range(n) if words[i]!=expected[i] or words[n+i]!=expected[n+i]]
        y = samples(expected)
        delta = [a-b for a,b in zip(samples(words),y,strict=True)]
        energy = sum(d*d for d in delta)
        report['cases'][name] = dict(changed_frames=len(changed), first=changed[0] if changed else None,
            peak_error=max(map(abs,delta)), relative_db=10*math.log10(energy/sum(s*s for s in y)) if energy else None,
            first_words=[[hex(words[i]),hex(expected[i])] for i in (changed[0],changed[0]+n)] if changed else [])
    return report


def profiles(out, dev, opt):
    # Historical pins come from the default Plugin test profile. Check them
    # on the ordinary unoptimized Lab build. Compare the exact output bits of
    # both consumers *within* each profile, including the opt-2 cost workers.
    if dev['recipe_blake3'] != opt['recipe_blake3']:
        raise ValueError('Clock recipe differs across profiles')
    delta = dict(recipe_blake3=dev['recipe_blake3'], dev_tables=dev['table_blake3'],
                 opt2_tables=opt['table_blake3'], cases={})
    failures = []
    for name, (blocks, expected) in HISTORY.items():
        a, b = dev['cases'][name], opt['cases'][name]
        if a['steps'] != b['steps']:
            raise ValueError('Clock schedules differ across profiles')
        x, y = a['stereo_bits'], b['stereo_bits']
        frames = blocks*64
        changed = [i for i in range(frames) if x[i] != y[i] or x[i+frames] != y[i+frames]]
        first = changed[0] if changed else None
        delta['cases'][name] = dict(plugin=expected, dev=a['fnv64'], opt2=b['fnv64'],
                                    first_changed=first, changed_frames=len(changed))
        if a['fnv64'] != expected:
            failures.append(name)
    delta['history_failures'] = failures
    (out/'profiles.json').write_text(json.dumps(delta, indent=2))
    return delta


def paired(out, workers, inputs, dev):
    labels = ('legacy', 'corrected')
    if len(set(inputs['workers'].values())) != 2:
        raise ValueError('Indistinguishable clock binaries')
    runs = []
    reference = None
    totals = {label: {name: [] for name in HISTORY} for label in labels}
    # Alternate order after both builds. Each worker warms and replays the
    # same short sequences; setup, patch binding and hashing are not timed.
    for i in range(6):
        order = labels[::-1] if i % 2 else labels
        pair = dict(order=order)
        for label in order:
            raw = sp.check_output([workers[label]])
            (out/f'{i}-{label}.json').write_bytes(raw)
            data = json.loads(raw)
            pair[label] = {}
            for name, samples in inspect(data).items():
                totals[label][name].extend(samples)
                thread, wall = zip(*samples, strict=True)
                pair[label][name] = dict(thread=cost(thread), wall=cost(wall))
            if reference is None:
                reference = data
            elif data != reference:
                raise ValueError('Clock recipe, schedules or outputs differ')
        runs.append(pair)
    comparison = profiles(out, dev, reference)
    summary = {}
    for name in HISTORY:
        summary[name] = {}
        for column, clock in enumerate(('thread', 'wall')):
            ratios = [r['corrected'][name][clock]['p50_ns'] / r['legacy'][name][clock]['p50_ns']
                      for r in runs]
            pooled = {label: cost(v[column] for v in totals[label][name]) for label in labels}
            summary[name][clock] = dict(**pooled, median_paired_p50_ratio=median(ratios))
        print(name, comparison['cases'][name], 'paired p50 thread ratio',
              round(summary[name]['thread']['median_paired_p50_ratio'], 4))
    for row in reference['cases'].values():
        del row['stereo_bits']
    report = dict(inputs=inputs, profiles=comparison, shared=reference, pairs=runs, summary=summary)
    (out/'report.json').write_text(json.dumps(report, indent=2, allow_nan=False))
    # Preserve timing results even when the historical consumer identity gate
    # fails. A local baseline/candidate match cannot authorize a new pin.
    if comparison['history_failures']:
        raise ValueError(f"Plugin history mismatch: {comparison['history_failures']}; see profiles.json")


def correct(src):
    # Fail closed if the archived trial's implementation changes. All edits
    # are made in the isolated target, never on a consumer or lab checkout.
    node = src / 'crates/rizz-engine/src/forge_node.rs'
    shutil.copyfile(HERE / 'lab/segment_grid.rs', node.parent / 'forge_node/segment_grid.rs')
    text = node.read_text()
    changes = [
        ('    transport_anchor_valid: bool,',
         '    transport_anchor_valid: bool,\n    modulation_grid: GridAnchor,'),
        ('            transport_anchor_valid: false,',
         '            transport_anchor_valid: false,\n            modulation_grid: GridAnchor::default(),'),
        ('            self.map = map;', '            self.map = map;\n            self.refresh_grid();'),
        ('            self.transport_anchor_valid = true;',
         '            self.transport_anchor_valid = true;\n            self.refresh_grid();'),
        ('    fn live_transport_eligible(&self) -> bool {', '''    fn refresh_grid(&mut self) {
        self.modulation_grid = segment_grid::resolve(
            self.transport_anchor_sample, self.transport_anchor_music,
            self.map.tempo().get(), self.map.sample_rate(),
        );
    }

    fn live_transport_eligible(&self) -> bool {'''),
        ('''        let grid = GridAnchor {
            sample: self.transport_anchor_sample,
            tick: self.transport_anchor_tick,
        };''', '        let grid = self.modulation_grid;')]
    for before, after in changes:
        if text.count(before) != 1:
            raise ValueError('Clock projection drift: ' + before)
        text = text.replace(before, after)
    node.write_text(text+'\nmod segment_grid;\n')
    return digest(node)


def run(out):
    out = out.resolve()
    out.mkdir(mode=0o700)
    os.environ['OPENBLAS_NUM_THREADS'] = '1'
    target = Path(os.environ['CARGO_TARGET_DIR']).resolve()
    delta = git('diff', CLOCK+'^', CLOCK)
    info = dict(base=BASE, experiment=CLOCK, delta=sha256(delta).hexdigest(),
                correction=digest(HERE / 'lab/segment_grid.rs'), binaries={})
    results = {}
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        src = Path(tmp)
        with tarfile.open(fileobj=io.BytesIO(git('archive', BASE))) as archive:
            archive.extractall(src, filter='data')
        directory = src / 'crates/rizz-engine/examples'
        directory.mkdir(exist_ok=True)
        examples = ['forge_clock_edges', 'forge_clock_listen']
        for name in examples:
            shutil.copyfile(HERE / (name+'.rs'), directory / (name+'.rs'))
        probe = directory / (PROBE+'.rs')
        shutil.copyfile(HERE/'lab'/probe.name, probe)
        inputs = dict(plugin_contract=PLUGIN, base=BASE, experiment=CLOCK, delta=info['delta'],
                      correction=info['correction'], fixture=digest(probe), lock=digest(src/'Cargo.lock'),
                      rustc=sp.check_output(['rustc', '-vV'], text=True), cmd=PROBE_CMD, workers={},
                      history_cmd=DEV_CMD, history_workers={})
        workers = {}
        dev = None
        (out/'grid13').mkdir()
        for label in ('legacy', 'anchored', 'corrected'):
            if label == 'anchored':
                sp.run(['git','apply','-'], input=delta, cwd=src, check=True)
            if label == 'corrected':
                info['node'] = correct(src)
            sp.run(['cargo','build','--locked','--offline','-p','rizz-engine',
                    '--example',examples[0],'--example',examples[1]], cwd=src, check=True)
            edges, listen = [target/'debug/examples'/name for name in examples]
            info['binaries'][label] = [digest(edges),digest(listen)]
            raw = sp.check_output([edges])
            (out/(label+'.csv')).write_bytes(raw)
            results[label] = {r['case']:r for r in csv.DictReader(io.StringIO(raw.decode()))}
            sp.run([listen, out/label], check=True)
            if label in ('legacy', 'corrected'):
                sp.run(DEV_CMD, cwd=src, check=True)
                exe = target/'debug/examples'/PROBE
                inputs['history_workers'][label] = digest(exe)
                raw = sp.check_output([exe])
                (out/'grid13'/f'dev-{label}.json').write_bytes(raw)
                observation = json.loads(raw)
                inspect(observation)
                if dev is None:
                    dev = observation
                elif dev != observation:
                    raise ValueError('Default-profile legacy and corrected outputs differ')
                sp.run(PROBE_CMD, cwd=src, check=True)
                workers[label] = src / (PROBE+'-'+label)
                shutil.copy2(exe, workers[label])
                inputs['workers'][label] = digest(workers[label])
        sp.run(['cargo','test','--locked','--offline','-p','rizz-engine','--lib',
                'segment_grid::tests','--','--test-threads=1'], cwd=src, check=True)
        inputs['node'] = info['node']
        paired(out/'grid13', workers, inputs, dev)
        info['grid13_report'] = digest(out/'grid13/report.json')
    legacy, trial, fixed = results.values()
    def audio(r):
        return r['onset'], r['hash'], r['cutoff_hash']
    if not (len(fixed) == 10 and fixed.keys() == trial.keys() == legacy.keys()
            and trial['tie_95']['onset'] == '367' and legacy['tie_zero']['onset'] == '368'
            and audio(legacy['tie_zero']) == audio(fixed['tie_zero']) == audio(fixed['tie_95'])
            and trial['tie_106']['onset'] == '367'
            and audio(legacy['tie_106']) == audio(fixed['tie_106']) == audio(fixed['tie_zero'])
            and all(audio(rows['reacquired']) == audio(rows['explicit']) for rows in results.values())
            and all(fixed[k] == trial[k] for k in trial if k not in ('tie_95','tie_106'))
            and fixed['slow']['onset'] == '24000' and legacy['slow']['onset'] == '48000'):
        raise ValueError('Unexpected trace change')
    from forge_clock_match import match
    from forge_lab_listen import build
    (out/'matched').mkdir()
    pairs = []
    for name, seconds in [('clock_120',6.5),('clock_120_60_120',8.5)]:
        if len({digest(out/k/(name+'.csv')) for k in results}) != 1:
            raise ValueError('Different schedules')
        if digest(out/'anchored'/(name+'.wav')) != digest(out/'corrected'/(name+'.wav')):
            raise ValueError('Correction affected an unrelated passage')
        metric = match(out, name, seconds, 'corrected')
        if metric['first_changed'] != (None if seconds == 6.5 else 96000):
            raise ValueError('Unexpected musical onset')
        pairs.append(dict(study='Live modulation clock', name=name, metrics=metric,
                          a=f'legacy/{name}.wav', b=f'corrected/{name}.wav',
                          matched_a=f'matched/{name}-A.wav', matched_b=f'matched/{name}-B.wav'))
    manifest = out/'pairs.json'
    manifest.write_text(json.dumps(dict(pairs=pairs, inputs=info), indent=2))
    build(manifest, out/'review.html')
    print('Both equivalent grids restored, other eight traces unchanged; A/B cases:',
          [p['metrics']['changed_frames'] for p in pairs])
