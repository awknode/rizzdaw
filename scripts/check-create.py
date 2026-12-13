"""Exercise discover -> inspect -> plan -> apply -> reopen -> render in a fresh folder."""
import argparse
from array import array
from copy import deepcopy
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import wave

ROOT = Path(__file__).resolve().parents[1]
DEMO = ROOT / 'examples' / 'afterglow'
PATCH = 'org.rizzdaw.mix'
PATTERN = 'org.rizzdaw.pattern'


def check(condition, message):
    if not condition:
        raise SystemExit(message)


def verify(cli, folder):
    shutil.copytree(DEMO, folder)
    source = folder / 'Afterglow-Mix.rizz.json'
    demo = json.loads(source.read_text(encoding='utf8'))
    demo['project']['tracks'][3]['future'] = {'keep': [True, 'test']}
    source.write_text(json.dumps(demo), encoding='utf8')
    original = source.read_bytes()

    def call(*args, recipe=None, fail=False):
        r = subprocess.run([cli, *args], cwd=folder, capture_output=True, timeout=60,
                           input=json.dumps(recipe).encode() if recipe else None)
        check((r.returncode != 0) == fail, f'{args}: {r.stdout[:500]} {r.stderr[:500]}')
        return json.loads(r.stdout or r.stderr)

    catalog = call('actions')
    for op in ('compose', 'notes', 'automate', 'route', 'mix'):
        check(f'"{op}"' in json.dumps(catalog), f'Undiscoverable operation {op}')
    before = call('inspect', source)
    recipe = json.loads((folder / 'moonrise.recipe.json').read_text(encoding='utf8'))
    recipe['revision'] = before['revision']
    files = set(folder.iterdir())
    call('plan', source, '-', recipe=recipe)
    check(files == set(folder.iterdir()) and source.read_bytes() == original, 'Plan wrote files')
    output = folder / 'Moonrise.rizz.json'
    broken = deepcopy(recipe)
    broken['actions'].append({'op': 'route', 'track': 'Rhythm', 'output': 'Rhythm'})
    call('apply', source, '-', output, recipe=broken, fail=True)
    check(not output.exists(), 'Failed batch created an output')
    call('apply', source, '-', output, recipe=recipe)
    saved = output.read_bytes()
    after = call('inspect', output)
    check(before['revision'] != after['revision'], 'Stale revision after apply')
    call('plan', output, '-', recipe=recipe, fail=True)
    call('apply', source, '-', output, recipe=recipe, fail=True)
    check(source.read_bytes() == original and output.read_bytes() == saved, 'Overwrote a project')
    changed = json.loads(saved)
    lead = changed['project']['tracks'][3]
    check(lead['future'] == {'keep': [True, 'test']}, 'Lost unknown field')
    notes = lead['clips'][0][PATTERN]['midi']['notes']
    check(notes and notes != demo['project']['tracks'][3]['clips'][0][PATTERN]['midi']['notes'],
          'Generated pattern missing after reopen')
    check(len(lead[PATCH]['cutoff']) == 4, 'Filter sweep missing')
    print(f'Agent edits: {len(notes)} notes, four cutoff points, safe plan, rollback and reopen')

    def render(project, name, block):
        dest = folder / f'{name}.wav'
        subprocess.run([cli, 'render', project, dest, '--block', str(block), '--pcm24'],
                       cwd=folder, timeout=90, check=True, stdout=subprocess.DEVNULL)
        return dest

    small = render(output, 'small', 64)
    check(small.read_bytes() == render(output, 'large', 4096).read_bytes(),
          'The sweep changed with render block size')
    unfiltered = folder / 'No filter.rizz'
    call('apply', output, '-', unfiltered, recipe={'version': 1, 'actions': [
        {'op': 'automate', 'track': 'Lead', 'lane': 'cutoff', 'points': []}]})
    dry = render(unfiltered, 'dry', 512)

    def left(path):
        with wave.open(str(path), 'rb') as f:
            check(f.getparams()[:4] == (2, 3, 48000, 384000), 'Unexpected WAV geometry')
            raw = f.readframes(f.getnframes())
        return array('f', (int.from_bytes(raw[i:i+3], 'little', signed=True) / 8388608
                           for i in range(0, len(raw), 6)))

    x, y = left(small), left(dry)
    diff = max(abs(a-b) for a, b in zip(x, y))
    check(diff > .0001 and max(map(abs, x)) < .999, 'Missing filter effect or clipping')
    print(f'Moonrise: identical at 64/4096 frames, cutoff peak difference {diff:.5f}')

    # Exercise the catalog as an agent would: use its own examples and point
    # them at the new song. Keep the two MIDI replacements on separate tracks.
    starter = folder / 'First song'
    created = call('new-song', starter, '--bpm', '105', '--root', '57', '--scale', 'minor')
    song = starter / 'Song.rizz'
    current = call('inspect', song)
    check(current['revision'] == created['revision'], 'Creator and inspector revisions differ')
    examples = {a['op']: deepcopy(a['example']) for a in catalog['actions']}
    examples['clip']['clip'] = 'Lead'
    examples['trim']['clip'] = 'Lead'
    examples['notes']['track'] = 'Bass'
    call('beat', 'pulse', starter / examples['audio']['file'], '--bpm', str(examples['tempo']['bpm']))
    order = ('mix', 'bus', 'route', 'automate', 'tempo', 'master', 'loop', 'clip',
             'trim', 'insert', 'device', 'compose', 'notes', 'tone', 'audio', 'rack',
             'crossfade', 'uncrossfade')
    check(set(order) == set(examples), 'Exercise every published recipe action')
    batch = {'version': 1, 'revision': current['revision'], 'actions': [examples[k] for k in order]}
    variation = starter / 'Variation.rizz'
    call('plan', song, '-', recipe=batch)
    call('apply', song, '-', variation, recipe=batch)
    result = call('inspect', variation)
    check(result['track_count'] == 5 and result['device_count'] == 1,
          'Expected the new room, beat track and built-in filter')
    check(result['tempo_bpm'] == examples['tempo']['bpm'], 'Expected the requested tempo')
    check(call('inspect', song)['revision'] == created['revision'], 'Starter song was modified')
    render(variation, 'variation', 512)
    print(f'Starter: {len(order)} catalog operations planned, applied, reopened and rendered')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        verify(parser.parse_args().cli.resolve(strict=True), Path(tmp) / 'Workshop with spaces')
