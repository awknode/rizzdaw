"""T-202: rehearse one saved-project edit with a prebuilt rizzdaw-cli."""
import argparse
import copy
import hashlib
import json
import math
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import wave


HERE = Path(__file__).resolve().parent
EXAMPLE = HERE.parent / 'examples' / 'night-market'
SOURCE = 'Night Market.rizz.json'
EDITED = 'Edited.rizz'
REVISION = '144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903'
TRACK = '5b23d5cd-5ee4-5a18-81be-a8968a04c103'
CLIP = '5a72f376-08cd-5688-806c-ce502f8e551f'
BAR = 3840
RATE = 48000
FIRST = 96000  # Review bars 2–4, including pre-roll from zero at 120 BPM.
END = 384000
REVIEW = ('--start', str(BAR), '--end', str(4 * BAR), '--track', TRACK)
parse_float = runpy.run_path(str(HERE / 'render-parity.py'))['parse']


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def inventory(folder):
    return {p.name: digest(p) for p in folder.iterdir()}


def target(state):
    track, = [t for t in state['tracks'] if t['id'] == TRACK]
    clip, = [c for c in track['clips'] if c['id'] == CLIP]
    require(track['name'] == 'Glass canopy' and clip['name'] == 'Glass tide', 'target names')
    require(clip['start_ticks'] == 0 and clip['length_ticks'] == 4 * BAR, 'clip span')
    return clip


def levels(samples):
    peak = energy = 0.0
    count = 0
    for x in samples:
        peak = max(peak, abs(x))
        energy += x * x
        count += 1
    return 20 * math.log10(peak), 10 * math.log10(energy / count)


def dry_reference(folder):
    # First Glass tide: stereo, zero offset, no fades. Independent centre pan.
    with wave.open(str(folder / 'glass-tide.wav')) as wav:
        require((wav.getframerate(), wav.getnchannels(), wav.getsampwidth(), wav.getnframes())
                == (RATE, 2, 2, END), 'unexpected Glass tide format')
        wav.setpos(FIRST)
        pcm = wav.readframes(END - FIRST)
    return levels(x / 32768 / math.sqrt(2) for x, in struct.iter_unpack('<h', pcm))


def check_levels(tap, expected):
    require(tap['channels'] == 2 and tap['valid_frames'] == END - FIRST
            and tap['clipped_samples'] == 0, f"invalid audio: {tap['tap']}")
    for field, value in zip(('sample_peak_dbfs', 'rms_dbfs'), expected):
        actual = tap[field]
        require(abs(actual - value) < 0.0001, f"{tap['tap']} {field}: {actual} vs {value}")


def journey(cli, folder):
    def call(*args, recipe=None, refusal=None):
        p = subprocess.run([cli, *args], input=recipe, cwd=folder, capture_output=True,
                           text=True, encoding='utf-8', timeout=120)
        code = refusal[0] if refusal else 0
        require(p.returncode == code, f'{args}: exit {p.returncode}: {p.stderr[:500]}')
        if refusal:
            error = json.loads(p.stderr)
            require(not p.stdout and error['ok'] is False and error['error']['code'] == refusal[1],
                    f'{args}: unexpected refusal: {error}')
            return
        if args[0] == 'render':
            return
        result = json.loads(p.stdout)
        require(result['ok'] is True and result['version'] == 1, f'{args}: invalid response')
        return result

    files = [EXAMPLE / SOURCE, *sorted(EXAMPLE.glob('*.wav'))]
    require(len(files) == 39 and sum(f.stat().st_size for f in files) < 32 * 2**20,
            'unexpected Night Market fixture size')
    original = {p.name: digest(p) for p in files}
    for path in files:
        shutil.copyfile(path, folder / path.name)
    require(inventory(folder) == original, 'copy differs from example')
    print('fixture SHA256 (sorted JSON name-to-SHA256 map):',
          hashlib.sha256(json.dumps(original, sort_keys=True).encode()).hexdigest())
    initial = call('inspect', SOURCE)
    require(initial['revision'] == REVISION and not initial['read_only'] and not initial['warnings'],
            'unexpected baseline or load warning')
    require((initial['ppq'], initial['tempo_bpm'], initial['sample_rate_hint']) == (960, 120, RATE),
            'unexpected timing')
    require({m['path_relative'] for m in initial['media']} == set(original) - {SOURCE}, 'media set')
    require(target(initial)['gain_db'] == -2, 'initial gain')
    print('baseline', REVISION, 'track', TRACK, 'clip', CLIP)
    dry = dry_reference(folder)

    def measure(project, revision, db, output):
        response = call('review', project, '--revision', revision, *REVIEW)
        report = response['report']
        require(response['revision'] == revision and response['block_frames'] == 512
                and report['sample_rate_hz'] == RATE and report['ppq'] == 960
                and report['ticks'] == {'start': BAR, 'end': 4 * BAR}
                and report['frames'] == {'start': FIRST, 'end': END}, 'wrong review range')
        mix, selected = report['audio']
        require(mix['tap'] == {'source': 'master'} and selected['tap'] ==
                {'source': 'independent_dry', 'track_id': TRACK}, 'wrong taps')
        check_levels(selected, (v + db for v in dry))
        call('render', project, output, '--rate', str(RATE), '--block', '512', '--range', '4')
        audio = parse_float((folder / output).read_bytes(), END)
        section = audio.data[FIRST * 8:]
        check_levels(mix, levels(x for x, in struct.iter_unpack('<f', section)))
        print(output, json.dumps(audio.stats, sort_keys=True))
        for tap in (mix, selected):
            print(tap['tap']['source'], f"peak {tap['sample_peak_dbfs']:.6f} dBFS",
                  f"RMS {tap['rms_dbfs']:.6f} dBFS, {tap['integrated_lufs']:.6f} LUFS")
        return section, report['snapshot_id']

    reference, snapshot = measure(SOURCE, REVISION, -2, 'reference.wav')
    baseline = {**original, 'reference.wav': digest(folder / 'reference.wav')}
    expected = copy.deepcopy(initial)
    target(expected)['gain_db'] = -3
    state = {k: v for k, v in expected.items()
             if k not in ('revision', 'read_only', 'warnings', 'version', 'ok')}
    recipe = json.dumps({'version': 1, 'revision': REVISION, 'actions': [
        {'op': 'clip', 'track': TRACK, 'clip': CLIP, 'gain_db': -3}]})

    def propose(project):
        before = inventory(folder)
        plan = call('plan', project, '-', recipe=recipe)
        require(plan['source_revision'] == REVISION and plan['dry_run'] and plan['changed']
                and plan['actions'] == 1 and plan['state'] == state, 'unexpected preview')
        require(inventory(folder) == before, 'proposal wrote files')

    propose(SOURCE)  # Reject by discarding the plan: no apply call.
    require(inventory(folder) == baseline and call('inspect', SOURCE) == initial, 'reject mutated input')

    # Make a real intervening save on another copy, leaving the baseline untouched.
    stale = folder / 'Concurrent.rizz.json'
    shutil.copyfile(folder / SOURCE, stale)
    propose(stale.name)
    local = json.loads(stale.read_bytes())
    target(local['project'])['gain_db'] = -4
    stale.write_text(json.dumps(local), encoding='utf-8')
    changed = call('inspect', stale.name)
    require(changed['revision'] != REVISION and target(changed)['gain_db'] == -4, 'local save')
    protected = {**baseline, stale.name: digest(stale)}
    refused = (2, 'stale_revision')
    call('review', stale.name, '--revision', REVISION, *REVIEW, refusal=refused)
    call('plan', stale.name, '-', recipe=recipe, refusal=refused)
    call('apply', stale.name, '-', 'Stale.rizz', recipe=recipe, refusal=refused)
    require(inventory(folder) == protected, 'stale request wrote files')
    print('discard unchanged; concurrent -4 dB: review, plan and apply refused stale_revision')

    propose(SOURCE)
    applied = call('apply', SOURCE, '-', EDITED, recipe=recipe)
    revision = applied['revision']
    require(applied['source_revision'] == REVISION and revision != REVISION and applied['changed']
            and not applied['dry_run'] and applied['actions'] == 1 and applied['state'] == state,
            'apply differs from preview')
    protected[EDITED] = digest(folder / EDITED)
    call('apply', SOURCE, '-', EDITED, recipe=recipe, refusal=(4, 'output_exists'))
    expected['revision'] = revision
    require(call('inspect', EDITED) == expected, 'reopened state differs beyond requested gain')
    print('reopened', revision, 'absolute -2 -> -3 dB; repeat refused output_exists')
    edited, new_snapshot = measure(EDITED, revision, -3, 'edited.wav')
    require(new_snapshot != snapshot, 'unchanged review snapshot')
    delta = (a - b for (a,), (b,) in zip(struct.iter_unpack('<f', reference),
                                          struct.iter_unpack('<f', edited)))
    peak, rms = levels(delta)
    require(rms > -80, 'negligible mix difference')
    print(f'bars 2-4 mix null: peak {peak:.6f} dBFS, RMS {rms:.6f} dBFS')
    protected['edited.wav'] = digest(folder / 'edited.wav')
    require(inventory(folder) == protected and original == {p.name: digest(p) for p in files},
            'input, media or protected output changed, or unexpected files left behind')
    print('unchanged project and 38 WAVs; private files:', sum(p.stat().st_size for p in folder.iterdir()),
          'bytes')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cli', type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='musical-review-') as temp:
        journey(args.cli.resolve(strict=True), Path(temp))
    print('PASS saved-project CLI; private copy removed')


if __name__ == '__main__':
    main()
