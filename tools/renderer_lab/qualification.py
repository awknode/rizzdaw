"""Read-only evidence gates. See docs/renderer-lab/qualification.md before use."""
from contextlib import ExitStack
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import sys


ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / 'tests/fixtures/projects'
PINS = {
    'sample-v1.rizz': '5c40ebcfe170364155f52738a9baf5626b8d6b0d57c8f081129a5c1674debab8',
    'sample-v1.rizz.json': '43e390ec3757a83186bd83e7e4911466c72df62e27b0527fa0c4bdf054244368',
    'v0-synthetic.json': '870655e8985775a0d9568b3649878f89aea6dde478e72494e746ed85d191d5cd',
    'v0-synthetic.expected-v1.json': '4c993418a4f0c1bdf8a2f72363cc075a752ad6c5b49468103dde10c395737ef0',
    'nl1-forge-mapped.rizz.json': '879a64330e2e108d023d9bc2f413b211c1562cfed6257bb4125a535c727645be',
}
OUTPUTS = ('master', *(f'stem-{i:02}' for i in range(1, 8)))
SIDES = ('baseline', 'candidate')
MODES = ('resident', 'paged')
STAGES = ('initial', 'reopen')
RUNS = tuple(f'{side}-{mode}-{stage}' for side in SIDES for mode in MODES for stage in STAGES)
FRAMES = 200 * 48000


def require(ok):
    if not ok:
        raise ValueError('invalid evidence')


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'), allow_nan=False).encode()


def same(actual, expected):
    # Do not let Python compare true == 1, including inside unknown extensions.
    require(canonical(actual) == canonical(expected))


def parse(data):
    def unique(pairs):
        obj = dict(pairs)
        require(len(pairs) == len(obj))
        return obj

    value = json.loads(data.decode('utf8'), object_pairs_hook=unique)
    canonical(value)  # Reject NaN/Infinity and overflow, even in unmodeled fields.
    return value


def keys(obj, names):
    require(type(obj) is dict and obj.keys() == set(names))


def sha(data):
    return hashlib.sha256(data).hexdigest()


def digest(token, size=64):
    require(re.fullmatch('[0-9a-f]{%d}' % size, token) and int(token, 16))


def migrate(old):
    """Independent projection for exactly the synthetic v0 vocabulary."""
    require(old['format'] == 'rizzdaw-project')
    same(old['version'], 0)
    song = old['song']

    def ticks(beats):
        return math.floor(beats * 960 + .5)  # Nonnegative fixture positions.

    def bus(row):
        kinds = {'filter': 'filter', 'gainpan': 'gain_pan', 'comp': 'compressor'}
        return dict(volume_db='-inf' if row['fader_db'] is None else row['fader_db'],
                    devices=[dict(id=d['uuid'], enabled=d.get('on', True), params=d['settings'],
                                  type='builtin.' + kinds[d['kind']]) for d in row.get('fx', [])])

    def clip(row):
        f = row['fades']
        return dict(id=row['uuid'], media=row['source'], source_offset_frames=row['offset'],
                    gain_db=row['gain'], start_ticks=ticks(row['at_beats']), length_ticks=ticks(row['beats']),
                    fade_in_ticks=ticks(f['in']), fade_out_ticks=ticks(f['out']),
                    fade_shape={'lin': 'linear', 'eqp': 'equal_power'}[f['curve']])

    media = []
    for ident, item in sorted(song['pool'].items()):
        ref = dict(id=ident, abs_path=item['file'], blake3=item['digest'], channels=item['ch'],
                   rate=item['hz'], frames=item['length'])
        if item['relative'] is not None:
            ref['rel_path'] = item['relative']
        media.append(ref)
    tracks = [dict(bus(lane), id=lane['uuid'], name=lane['title'], kind='audio',
                   color='#%02X%02X%02X' % tuple(lane['rgb']), pan=lane.get('balance', 0.0),
                   mute=lane.get('muted', False), solo=lane.get('soloed', False),
                   clips=[clip(c) for c in lane['regions']]) for lane in song['lanes']]
    start, end = map(ticks, song['loop_beats'])
    project = dict(id=song['uuid'], title=song['name'], tempo_bpm=song['bpm'], ppq=960,
                   created_utc=song['created'], modified_utc=song['modified'], sample_rate_hint=48000,
                   loop=dict(enabled=song['looping'], start_ticks=start, end_ticks=end),
                   media=media, tracks=tracks, master=bus(song['main_out']), extensions={})
    return dict(rizz='project', schema_version=1, app_version=old['writer'], project=project)


def references():
    docs = {}
    for name, pin in PINS.items():
        folder = ROOT / 'experimental/rune/tests/fixtures' if name.startswith('nl1-') else FIXTURES
        data = (folder / name).read_bytes()
        if name.endswith('.json'):
            data = data.replace(b'\r\n', b'\n')
            docs[name] = parse(data)
        require(sha(data) == pin)
    old = migrate(docs['v0-synthetic.json'])
    same(old, docs['v0-synthetic.expected-v1.json'])
    # Post-codec snapshots, unlike the intermediate migration DTO.
    devices = old['project']['tracks'][0]['devices']
    devices[0]['params']['mode'] = 'high_pass'
    del devices[1]['params']
    sample = docs['sample-v1.rizz.json']
    return {'v0-synthetic.json': old, 'sample-v1.rizz.json': sample, 'sample-v1.rizz': sample,
            'nl1-forge-mapped.rizz.json': docs['nl1-forge-mapped.rizz.json']}


def producers(rows):
    keys(rows, SIDES)
    for row in rows.values():
        keys(row, ('revision', 'binary_sha256'))
        digest(row['revision'], 40)
        digest(row['binary_sha256'])
    require(rows['baseline']['binary_sha256'] != rows['candidate']['binary_sha256'])


def history(manifest):
    keys(manifest, ('schema', 'producers', 'cases', 'newer', 'bad_v0'))
    require(manifest['schema'] == 'history/v1')
    producers(manifest['producers'])
    refs = references()
    keys(manifest['cases'], refs)
    for name, expected in refs.items():
        row = manifest['cases'][name]
        same(row, dict(source_schema_version=0 if name.startswith('v0-') else 1,
                       before=PINS[name], after=PINS[name], read_only=False, warnings=[],
                       save_as=True, opened=expected, saved=expected, reopened=expected,
                       baseline_reopened=expected))
    future = dict(refs['sample-v1.rizz.json'], schema_version=2)
    pin = sha(canonical(future))
    same(manifest['newer'], dict(before=pin, after=pin, source_schema_version=2,
                                 read_only=True, save_refused=True, wrote=False))
    bad = parse((FIXTURES / 'v0-synthetic.json').read_bytes())
    bad['song']['lanes'][0]['fx'][0]['kind'] = 'reverb'
    pin = sha(canonical(bad))
    same(manifest['bad_v0'], dict(before=pin, after=pin, error='migration', wrote=False))
    return dict(roundtrips=len(refs), negative_controls=2)


def regular(path):
    require(not path.is_symlink() and path.is_file() and path.stat().st_nlink == 1)
    return path


def verify_file(path, pin):
    h = hashlib.sha256()
    with regular(path).open('rb') as f:
        require(path.stat().st_size > 0)
        for chunk in iter(lambda: f.read(65536), b''):
            h.update(chunk)
    require(h.hexdigest() == pin)


def pcm(folder, rows, output):
    """One pass over all eight runs. Compare raw bits, including signed zeros."""
    hashes = [hashlib.sha256() for _ in RUNS]
    active = [False] * len(RUNS)
    identical = [True] * len(RUNS)
    with ExitStack() as stack:
        streams = [stack.enter_context(regular(folder / f'{run}.{output}.f32le').open('rb'))
                   for run in RUNS]
        for start in range(0, FRAMES, 8192):
            n = min(FRAMES - start, 8192)
            for i, stream in enumerate(streams):
                chunk = stream.read(n * 8)
                require(len(chunk) == n * 8)
                hashes[i].update(chunk)
                if i and chunk == ref:
                    active[i] |= ref_active
                    continue
                samples = struct.unpack(f'<{2*n}f', chunk)
                require(all(map(math.isfinite, samples)))
                sound = any(samples)
                active[i] |= sound
                if i:
                    identical[i] = False
                else:
                    ref, ref_active = chunk, sound
        require(all(active) and not any(s.read(1) for s in streams))
    for run, h in zip(RUNS, hashes):
        require(h.hexdigest() == rows[run]['outputs'][output])
    return identical.count(False)


def song(folder, manifest):
    keys(manifest, ('schema', 'producers', 'inventory', 'mapping', 'runs'))
    require(manifest['schema'] == 'song/v1')
    producers(manifest['producers'])
    inventory, mapping, runs = (manifest[k] for k in ('inventory', 'mapping', 'runs'))
    keys(inventory, ('project', 'media'))
    media = inventory['media']
    require(type(media) is list and 0 < len(media) <= 9999)
    keys(mapping, OUTPUTS)
    for token in mapping.values():
        digest(token)
    require(len(set(mapping.values())) == len(OUTPUTS))
    keys(runs, RUNS)
    files = {'manifest.json', 'project.bin'}
    files.update(f'media-{i:04}.bin' for i in range(len(media)))
    for run in RUNS:
        side, mode, stage = run.split('-')
        row = runs[run]
        outputs = row['outputs']
        keys(outputs, OUTPUTS)
        for value in outputs.values():
            digest(value)
        files.update(f'{run}.{o}.f32le' for o in OUTPUTS)
        initial = f'{side}-{mode}-initial'
        saved = runs[initial]['saved_sha256']
        files.add(f'{initial}.saved')
        same(row, dict(side=side, mode=mode, stage=stage, binary_sha256=manifest['producers'][side]['binary_sha256'],
                       inventory_sha256=sha(canonical(inventory)), mapping=mapping, saved_sha256=saved,
                       opened_sha256=inventory['project'] if stage == 'initial' else saved,
                       rate=48000, channels='LR f32le', start_frame=0, frames=FRAMES, block=512,
                       warnings=[], underruns=0, fallback=False, outputs=outputs))
    for path in folder.iterdir():
        require(path.name in files)
        files.remove(path.name)
    require(not files)
    verify_file(folder / 'project.bin', inventory['project'])
    for i, pin in enumerate(media):
        verify_file(folder / f'media-{i:04}.bin', pin)
    for run in RUNS:
        if run.endswith('-initial'):
            verify_file(folder / f'{run}.saved', runs[run]['saved_sha256'])
    differences = sum(pcm(folder, runs, output) for output in OUTPUTS)
    return dict(runs=len(RUNS), samples_per_run=FRAMES * 2 * len(OUTPUTS),
                comparisons=(len(RUNS)-1) * len(OUTPUTS), different=differences)


def main(args):
    # No argparse, tracebacks, paths, raw inputs or producer-controlled strings in reports.
    try:
        if args == ['fixtures']:
            result = dict(public_references=len(references()), native_evidence=False)
        else:
            command, directory, pin_file = args
            require(command in ('history', 'custodian-song'))
            folder = Path(directory)
            require(not folder.is_symlink())
            with regular(Path(pin_file)).open('rb') as stream:
                pin = stream.read(67)
                require(re.fullmatch(rb'[0-9a-f]{64}(?:\r?\n)?', pin))
            with regular(folder / 'manifest.json').open('rb') as stream:
                data = stream.read(2**22 + 1)
            require(len(data) <= 2**22 and sha(data).encode() == pin[:64])
            manifest = parse(data)
            if command == 'history':
                require(list(folder.iterdir()) == [folder / 'manifest.json'])
                result = history(manifest)
            else:
                result = song(folder, manifest)
    except (ValueError, TypeError, KeyError, OSError, OverflowError, RecursionError):
        print('{"status":"invalid"}')
        return 2
    failed = bool(result.get('different'))
    print(json.dumps(dict(result, status='different' if failed else 'ok')))
    return int(failed)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
