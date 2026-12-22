#!/usr/bin/env python3
"""Rebuild Kyle Durepos's Low Lantern miniature (Forge FW229–240)."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import subprocess


SOURCE = Path(__file__).resolve().parent / 'source'
COMMIT = '4615a2afa60a0f825f0175a7cbce98169dd4f561'
EVIDENCE_SHA256 = '4f37d12fe9a95a55cb6e0d7c5fe82341be9239fc7c893489b2a69e3187faccaf'
CLI = os.environ.get('RIZZDAW_CLI', 'rizzdaw-cli')
BAR = 3840
FRAMES = 115200  # bar at 100 BPM, 48 kHz
SECTIONS = {'intro': 1, 'A': 4, 'turnaround': 1, 'B': 3, 'reprise': 2, 'coda': 1, 'tail': 1}


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def original(filename, digest):
    data = (SOURCE / filename).read_bytes()
    check(hashlib.sha256(data).hexdigest() == digest, f'{filename}: differs from {COMMIT}')
    return json.loads(data)


def inputs():
    evidence = original('fw229-240-evidence.json', EVIDENCE_SHA256)
    recipes = {}
    for row in evidence['recipes']:
        filename = Path(row['path']).name
        recipe = original(filename, row['sha256'])
        check(recipe['version'] == 1 and len(recipe['actions']) == row['actions'], filename)
        recipes[int(filename[2:5])] = recipe
    check(set(recipes) == {229, 230, 236, 237, 239, 240}, 'Missing contributor recipe')
    return evidence, recipes


def note_rows(recipe):
    return {a['track']: a['notes'] for a in recipe['actions'] if a['op'] == 'notes'}


def expected_scores(evidence, recipes):
    """Build expectations from the source snapshots, never substitute them for note_edit."""
    control = note_rows(recipes[230])
    for track, counts in evidence['miniature']['deliberateRestAttackCounts'].items():
        notes = control[track]
        check(counts == dict(introFirstHalf=sum(n['start'] < BAR // 2 for n in notes),
                             turnaroundSecondHalf=sum(5.5 * BAR <= n['start'] < 6 * BAR for n in notes),
                             coda=sum(n['start'] >= 11 * BAR for n in notes)), f'{track}: rest counts')

    proof = evidence['newTransformEvidence']
    forward, inverse = (a['edit'] for a in recipes[236]['actions'])
    lead = control['Lead']
    indices = [i for i, n in enumerate(lead) if forward['from_tick'] <= n['start'] < forward['to_tick']]
    changed = proof['finalRows']
    check([lead[i] for i in indices] == proof['controlRows'] and len(changed) == len(indices) == 8
          and [n['key'] for n in changed] == proof['controlKeys'] == proof['finalKeys']
          and forward['diatonic']['steps'] == -inverse['diatonic']['steps'] == 2
          and forward['humanize']['seed'] == 229, 'FW236 inverse source evidence')
    # The first humanized attack is at 34558, before the original bar-10
    # boundary. Match by the original row index, not by filtering final starts.
    restored = lead.copy()
    for i, note in zip(indices, changed, strict=True):
        check(inverse['from_tick'] <= note['start'] < inverse['to_tick']
              and lead[i]['key'] == note['key'] and lead[i]['duration'] != note['duration'],
              f'FW236: inverse row {i}')
        restored[i] = note
    check([n['key'] for n in restored if n['start'] >= 11 * BAR] == proof['codaUntouchedKeys'],
          'FW236 coda')
    final = dict(control, Lead=restored)
    scores = {'control': control, 'final': final, 'alternate': final | note_rows(recipes[239]),
              'sparse': final | note_rows(recipes[240])}
    counts = {name: sum(map(len, rows.values())) for name, rows in scores.items()}
    check(counts == evidence['projectEvidence']['noteCounts'], 'Unexpected branch note counts')
    print('Verified six source recipes and inverse evidence:', counts)
    return scores


def call(*args, payload=None):
    result = subprocess.run([CLI, *args], input=payload, stdout=subprocess.PIPE)
    if result.returncode:
        raise SystemExit(f'{args[0]} failed ({result.returncode}): {result.stdout.decode(errors="replace")}')
    return json.loads(result.stdout)


def stage(parent, target, recipe):
    source, previous = parent
    # The only extra field is the current source guard. Provisional IDs in
    # plan may differ from the ones allocated during apply.
    payload = json.dumps(dict(recipe, revision=previous['revision'])).encode()
    for dry, args in [(True, ('plan', source, '-')), (False, ('apply', source, '-', target))]:
        result = call(*args, payload=payload)
        check(result['dry_run'] == dry and result['changed'] and not result['warnings']
              and result['source_revision'] == previous['revision']
              and result['actions'] == len(recipe['actions']), f"{args[0]} {target}: {result['warnings']}")
    opened = call('inspect', target)
    check(opened['revision'] == result['revision'] and not opened['read_only'] and not opened['warnings']
          and all(opened[k] == result['state'][k] for k in ('tracks', 'master', 'tempo_bpm', 'media')),
          f"{target}: reopen mismatch or warnings: {opened['warnings']}")
    if previous['media']:
        check(opened['media'] == previous['media'], f'{target}: changed backings')
    return target, opened


def verify(project, rows, recipes):
    path, state = project
    tracks = {t['name']: t for t in state['tracks']}
    check(state['ppq'] == 960 and state['tempo_bpm'] == 100 and state['overview']['bars'] == 12
          and state['master']['volume_db'] == -3 and state['track_count'] == 7
          and state['clip_count'] == state['media_count'] == 6
          and state['overview']['note_count'] == sum(map(len, rows.values())), f'{path}: form')
    for a in recipes[229]['actions']:
        if a['op'] == 'live_forge':
            track = tracks[a['name']]
            clip, = track['clips']
            check(track['forge']['enabled'] and track['forge']['patch'] == a['patch']
                  and clip['start_ticks'] == 0 and clip['length_ticks'] == 12 * BAR
                  and clip['midi']['notes'] == rows[a['name']], f"{path}: {a['name']} patch or notes")
    room = tracks['Miniature Air']
    check(room['mix']['role'] == 'Return' and room['devices'][0]['type'] == 'builtin.reverb'
          and room['devices'][0]['enabled'], f'{path}: Miniature Air')
    for a in recipes[237]['actions'][1:]:
        track = tracks[a['track']]
        mix = track['mix']
        if a['op'] == 'route':
            sends = mix['sends'] if 'sends' in mix else [
                dict(target=mix['send'], db=mix['send_db'], tap='PostFader')]
            check(sends == [dict(target=room['id'], db=a['send_db'], tap='PostFader')], a['track'])
        elif 'lane' in a:
            check(mix['volume'] == a['points'], 'Miniature Air return automation')
        else:
            bank = track['forge_lanes']
            lane, = bank['lanes']
            route = next(r for r in track['forge']['patch']['route'] if r['slot'] == 1)
            binding = dict(instrument=track['forge']['id'], slot=1, source=route['source'],
                           via=route.get('via'), dest=route['dest'])
            check(bank['bindings'] == [binding] and lane['target'] == 'forge.matrix.1.depth'
                  and len(lane['points']) == len(a['points'])
                  and all(p['tick'] == q['tick'] and p['shape'] == 'linear'
                          and math.isclose(p['value'], q['value'], abs_tol=1e-6)
                          for p, q in zip(lane['points'], a['points'])), f"{a['track']}: Matrix depth")
    subprocess.run([CLI, 'validate', path], check=True)
    print(f"Verified {path.name}: {state['overview']['note_count']} notes")


def render(project, name):
    path, _ = project
    wav = path.with_name(name + '.wav')
    subprocess.run([CLI, 'render', path, wav, '--rate', '48000', '--range', '13', '--block', '512'],
                   check=True)
    data = wav.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    check(data[:4] == b'RIFF' and data[8:12] == b'WAVE', f'{wav}: expected RIFF/WAVE')
    pos = 12
    fmt = None
    while pos + 8 <= len(data):
        tag, size = struct.unpack_from('<4sI', data, pos)
        pos += 8
        if tag == b'fmt ':
            code, channels, rate, _, stride, bits = struct.unpack_from('<HHIIHH', data, pos)
            if code == 65534:
                code = struct.unpack_from('<I', data, pos + 24)[0]
            fmt = code, channels, rate, stride, bits
        if tag == b'data':
            break
        pos += size + size % 2
    else:
        raise SystemExit(f'{wav}: missing data chunk')
    check(fmt == (3, 2, 48000, 8, 32) and size == 13 * FRAMES * 8 and pos + size <= len(data),
          f'{wav}: expected 31.2 s stereo float32')
    rms = {}
    for section, bars in SECTIONS.items():
        end = pos + bars * FRAMES * 8
        energy = peak = 0.0
        for (sample,) in struct.iter_unpack('<f', memoryview(data)[pos:end]):
            energy += sample * sample
            peak = max(peak, abs(sample))
        rms[section] = math.sqrt(energy / (bars * FRAMES * 2))
        check(math.isfinite(energy) and peak < 1, f'{wav}: nonfinite or clipped {section}')
        pos = end
    check(max(rms.values()) > 0.0001, f'{wav}: silent')
    if name == 'final':
        check(max(rms, key=rms.get) == 'B' and 0 < rms['tail'] < rms['coda'], 'Final contrast or tail')
        print('Final section RMS:', rms)
    print(wav.name, digest)
    return digest


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', nargs='?', type=Path, help='new directory with an existing parent')
    parser.add_argument('--dry-run', action='store_true', help='verify contributor inputs only; no CLI')
    parser.add_argument('--render', action='store_true', help='also export all four mixes and repeat final')
    args = parser.parse_args()
    if args.dry_run and (args.output or args.render):
        parser.error('--dry-run takes no output path or render flag')
    if not args.dry_run and not args.output:
        parser.error('choose a new output directory')
    evidence, recipes = inputs()
    scores = expected_scores(evidence, recipes)
    if args.dry_run:
        return

    out = args.output.resolve()
    out.mkdir()
    blank = out / 'Low Lantern.rizz.json'
    foundation = stage((blank, call('blank', blank)), out / 'Foundation.rizz', recipes[229])
    notes = stage(foundation, out / 'Notes.rizz', recipes[230])
    hashes = {}

    def production(parent, number, name, filename):
        project = stage(parent, out / filename, recipes[number])
        verify(project, scores[name], recipes)
        if args.render:
            hashes[name] = render(project, name)
        return project

    control = production(notes, 237, 'control', 'Control.rizz')
    final = production(control, 236, 'final', 'Low Lantern.rizz')
    if args.render:
        check(render(final, 'final-repeat') == hashes['final'], 'Final repeat differs')
    production(final, 239, 'alternate', 'Alternate.rizz')
    production(final, 240, 'sparse', 'Sparse.rizz')
    if args.render:
        check(len(set(hashes.values())) == 4, 'Expected four distinct mixes')


if __name__ == '__main__':
    main()
