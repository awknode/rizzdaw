"""Exercise the editable Radio Walk handoff and the sign of a known take offset."""
import argparse
import json
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import wave
# Windows consoles commonly use a legacy code page; never let a non-ASCII
# status glyph crash the report.
sys.stdout.reconfigure(errors="replace")
sys.stderr.reconfigure(errors="replace")

ROOT = Path(__file__).resolve().parents[1]
RECIPE = ROOT / 'examples' / 'afterglow' / 'radio-walk.recipe.json'


def check(ok, reason):
    if not ok:
        raise SystemExit(reason)


def verify(cli, root):
    def command(*args, recipe=None, fail=False):
        p = subprocess.run([cli, *args], capture_output=True, timeout=60, cwd=root,
                           input=json.dumps(recipe).encode() if recipe else None)
        check((p.returncode != 0) == fail, f'{args}: {p.stdout[:500]} {p.stderr[:500]}')
        if not fail and args[0] != 'render':
            return json.loads(p.stdout)

    song = root / 'Radio Walk'
    source = song / 'Song.rizz'
    intro = command('new-song', song, '--bars', '4', '--bpm', '120', '--root', '57', '--scale', 'minor')
    original = source.read_bytes()
    beat = command('beat', 'breaks', song / 'Breaks.wav', '--bpm', '120')
    recipe = json.loads(RECIPE.read_bytes())
    recipe['revision'] = intro['revision']
    plan = command('plan', source, '-', recipe=recipe)
    check(plan['changed'] and plan['dry_run'], 'No change planned')
    take = song / 'Radio.rizz'
    command('apply', source, '-', take, recipe=recipe)
    data = command('inspect', take)
    check(data['rack'] == beat['rack'], 'Drum draft differs from the printed bar')
    kit = next(t for t in data['tracks'] if t['name'] == 'Kit')
    check(all(c.get('rack') == beat['rack'] for c in kit['clips']), 'Missing per-clip drum recipe')
    check([c['start_ticks'] for c in kit['clips']] == [0, 3840, 7680, 11520], 'Unexpected grid')
    check(source.read_bytes() == original, 'Starter changed')

    # An editable draft is not an instruction to change the arrangement.
    edit = {'version': 1, 'revision': data['revision'], 'actions': [{'op': 'rack', 'rack': 'house'}]}
    alt = song / 'Variation.rizz'
    command('apply', take, '-', alt, recipe=edit)
    updated = command('inspect', alt)
    check(updated['rack'] != data['rack'], 'Draft did not change')
    check(next(t for t in updated['tracks'] if t['name'] == 'Kit')['clips'] == kit['clips'],
          'Draft edit changed a printed clip')
    command('plan', alt, '-', recipe=edit, fail=True)
    for project in (take, alt):
        command('render', project, project.with_suffix('.wav'), '--pcm24')
    check(take.with_suffix('.wav').read_bytes() == alt.with_suffix('.wav').read_bytes(),
          'Changing a draft changed the audio on the timeline')
    report = command('analyze', take.with_suffix('.wav'))
    check(report['frames'] == 384000 and report['sample_peak'] > .01, 'Invalid mix')
    print(f"Radio Walk: editable rack, four clips, unchanged PCM after draft edit, "
          f"{report['sample_peak_dbfs']:.2f} dBFS peak")

    # A unique aperiodic sound: gain changes and low background noise should
    # not affect the measured lag. The take is deliberately 600 samples late.
    rng = random.Random(96)
    ref = [rng.randrange(-12000, 12001) for _ in range(96000)]
    take = [rng.randrange(-25, 26) + (ref[i-600]//2 if i >= 600 else 0) for i in range(len(ref))]
    for name, samples in [('ref.wav', ref), ('mic.wav', take), ('silent.wav', [0]*len(ref))]:
        with wave.open(str(root / name), 'wb') as w:
            w.setparams((1, 2, 48000, 0, 'NONE', 'not compressed'))
            w.writeframes(struct.pack(f'<{len(samples)}h', *samples))
    offset = command('align', 'ref.wav', 'mic.wav')
    check(offset['lag_frames'] == 600 and abs(offset['correction_ms'] + 12.5) < .001,
          f'Expected a 12.5 ms earlier placement: {offset}')
    command('align', 'ref.wav', 'silent.wav', fail=True)
    print('Alignment: 600 frames late, correction −12.5 ms; silence rejected')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    binary = 'rizzdaw-cli.exe' if sys.platform == 'win32' else 'rizzdaw-cli'
    parser.add_argument('--cli', type=Path, default=ROOT / 'target' / 'debug' / binary)
    with tempfile.TemporaryDirectory() as tmp:
        verify(parser.parse_args().cli.resolve(strict=True), Path(tmp))
