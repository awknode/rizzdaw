"""Three-way, temporary-source clock regression and matched listening study."""
import csv
from hashlib import sha256
import io
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import tarfile
import tempfile

from forge_clock_listen import CLOCK
from forge_lab_build import BASE, HERE, digest, git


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
        sp.run(['cargo','test','--locked','--offline','-p','rizz-engine','--lib',
                'segment_grid::tests','--','--test-threads=1'], cwd=src, check=True)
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
