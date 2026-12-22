#!/usr/bin/env python3
"""Tidemarks — build 56 bars of independently editable Forge MIDI from blank."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import subprocess

from score import (BAR, BARS, BPM, FRAMES, MASTER_DB, MIX, PATCHES, RATE, RETURNS, SENDS,
                   finish, pattern, sections)


CLI = os.environ.get('RIZZDAW_CLI', 'rizzdaw-cli')
ANSWER = 'Flint Highwater'
MIB = 1 << 20


def check(condition, why):
    if not condition:
        raise SystemExit(why)


def encode(obj):
    return (json.dumps(obj, sort_keys=True, indent=2, allow_nan=False) + '\n').encode()


def score():
    """Build ordinary v1 actions and a separate, fully expanded expected score."""
    batches = {}
    clips = {}
    for track, patch in PATCHES.items():
        edits = []
        for section, first, bars in sections():
            notes = pattern(track, section)
            if not notes:
                continue
            label = f'{track} {section}'
            clips[label] = dict(track=track, at_bar=first, bars=bars, notes=notes)
            if not edits:
                if not batches:
                    edits.append(dict(op='tempo', bpm=BPM))
                edits.append(dict(op='live_forge', name=track, patch=patch, bars=bars))
                edits.append(dict(op='clip', track=track, clip=track, name=label,
                                  start_ticks=(first - 1) * BAR))
            elif label == ANSWER:
                check(notes == clips['Flint Crest']['notes'], 'Expected the original hook')
                edits.append(dict(op='midi_clip', track=track, name=label, at_bar=first,
                                  copy_from='Flint Crest'))
                continue
            else:
                edits.append(dict(op='midi_clip', track=track, name=label, at_bar=first, bars=bars))
            edits.append(dict(op='notes', track=track, clip=label, notes=notes))
        batches[track] = edits

    # Local bars 3–4 dip below the pluck; the V7 suspension then jumps up.
    batches['Lift'] = [
        dict(op='note_edit', track='Flint', clip=ANSWER,
             edit=dict(from_tick=2 * BAR, to_tick=4 * BAR, transpose=-12, velocity_delta=-6)),
        dict(op='note_edit', track='Flint', clip=ANSWER,
             edit=dict(from_tick=6 * BAR, to_tick=8 * BAR, transpose=12, velocity_delta=9)),
    ]
    for note in clips[ANSWER]['notes']:
        bar = note['start'] // BAR
        if bar in (2, 3):
            note['key'] -= 12
            note['velocity'] -= 6
        elif bar in (6, 7):
            note['key'] += 12
            note['velocity'] += 9
    batches['Tidemarks'] = finish()
    return {name: dict(version=1, actions=actions) for name, actions in batches.items()}, clips


def manifest(recipes, clips):
    costs = dict.fromkeys(recipes, 0)
    totals = dict.fromkeys(PATCHES, 0)
    rows = {}
    for name, clip in clips.items():
        track, bars, notes = clip['track'], clip['bars'], clip['notes']
        costs[track] += bars * FRAMES * 8 + 4096
        totals[track] += len(notes)
        held = {}
        for n in notes:
            end = n['start'] + n['duration']
            check(held.get(n['key'], 0) <= n['start'] < end <= bars * BAR
                  and 0 <= n['key'] <= 127 and 1 <= n['velocity'] <= 127, f'{name}: {n}')
            held[n['key']] = end
        check((clip['at_bar'] - 1) * BAR + max(held.values()) <= (BARS - 1) * BAR,
              f'{name}: keep the final bar free')
        rows[name] = dict(at_bar=clip['at_bar'], bars=bars, notes=len(notes),
                          notes_sha256=hashlib.sha256(encode(notes)).hexdigest())
    batches = {}
    for i, (name, recipe) in enumerate(recipes.items(), 1):
        check(costs[name] <= 64 * MIB and 1 <= len(recipe['actions']) <= 128
              and len(encode(dict(recipe, revision='0' * 64))) <= MIB, f'{name}: batch too large')
        batches[name] = dict(file=f'{i:02}-{name}.json', audio_budget_bytes=costs[name],
                             sha256=hashlib.sha256(encode(recipe)).hexdigest())
    check(len(clips) == 29 and max(totals.values()) <= 4096 and BARS == 56, 'Unexpected score size')
    return dict(bpm=BPM, bars=BARS, frames=BARS * FRAMES, sample_rate=RATE, batches=batches,
                notes_by_track=totals, clips=rows)


def call(*args, payload=None):
    result = subprocess.run([CLI, *args], input=payload, stdout=subprocess.PIPE)
    if result.returncode:
        raise SystemExit(f'{args[0]} failed ({result.returncode}): {result.stdout.decode(errors="replace")}')
    return json.loads(result.stdout)


def sparsify(out, media):
    # Linux util-linux skips allocated all-zero blocks, preserving WAV hashes.
    path = out / media['path_relative']
    check(path.parent.parent == out and path.parent.name.startswith('Forge-')
          and path.name == f"midi-{media['id']}.wav" and path.resolve() == path
          and path.stat().st_nlink == 1, f'Unexpected backing path: {path}')
    before = hashlib.sha256(path.read_bytes()).digest()
    subprocess.run(['fallocate', '--dig-holes', path], check=True)
    check(hashlib.sha256(path.read_bytes()).digest() == before, f'Backing changed: {path}')


def stage(source, state, target, recipe, sparse):
    payload = encode(dict(recipe, revision=state['revision']))
    planned = call('plan', source, '-', payload=payload)
    check(planned['dry_run'] and planned['changed'] and not planned['warnings']
          and planned['source_revision'] == state['revision']
          and planned['actions'] == len(recipe['actions']), f"{target}: plan {planned['warnings']}")
    saved = call('apply', source, '-', target, payload=payload)
    check(not saved['dry_run'] and saved['changed'] and not saved['warnings']
          and saved['source_revision'] == state['revision'] and saved['actions'] == planned['actions']
          and saved['state']['clip_count'] == planned['state']['clip_count'],
          f"{target}: apply {saved['warnings']}")
    old = {m['id'] for m in state['media']}
    if sparse:
        for m in saved['state']['media']:
            if m['id'] not in old:
                sparsify(target.parent, m)
    reopened = call('inspect', target)
    check(reopened['revision'] == saved['revision'] and not reopened['warnings']
          and not reopened['read_only'] and all(reopened[k] == saved['state'][k]
                                               for k in ('tracks', 'master', 'media', 'tempo_bpm')),
          f"{target}: reopen mismatch or warnings {reopened['warnings']}")
    print(f"Verified {target.name}: {reopened['clip_count']} clips")
    return reopened


def by_clip(song):
    return {c['name']: c for t in song['tracks'] for c in t['clips']}


def verify(song, clips):
    tracks = {t['name']: t for t in song['tracks']}
    actual = by_clip(song)
    media = {m['id']: m for m in song['media']}
    check(song['tempo_bpm'] == BPM and song['ppq'] == 960 and song['overview']['bars'] == BARS
          and song['overview']['note_count'] == sum(len(c['notes']) for c in clips.values())
          and song['master']['volume_db'] == MASTER_DB and tracks.keys() == MIX.keys(), 'Master or form')
    check(song['clip_count'] == song['media_count'] == len(clips) == len(media)
          and len({c['id'] for c in actual.values()}) == len(clips)
          and {c['media'] for c in actual.values()} == media.keys(), 'Expected independent backings')
    for label, expected in clips.items():
        clip = actual[label]
        bars = expected['bars']
        check(clip in tracks[expected['track']]['clips'] and clip['midi']['bars'] == bars
              and clip['midi']['notes'] == expected['notes'] and clip['length_ticks'] == bars * BAR
              and clip['start_ticks'] == (expected['at_bar'] - 1) * BAR
              and media[clip['media']]['length_frames'] == bars * FRAMES, label)
    for name, patch in PATCHES.items():
        slot = tracks[name]['forge']
        check(slot['enabled'] and slot['patch'] == patch, f'{name} patch')
    for name, (db, pan) in MIX.items():
        t = tracks[name]
        check(t['volume_db'] == db and math.isclose(t['pan'], pan, abs_tol=1e-6), f'{name} mix')
    for name, effect in RETURNS.items():
        t = tracks[name]
        device = t['devices'][0]
        check(t['mix']['role'] == 'Return' and device['enabled']
              and device['type'] == 'builtin.' + effect, f'{name} FX')
    for name, sends in SENDS.items():
        mix = tracks[name]['mix']
        # Single post-fader sends may be represented by a v1 patch.
        got = mix['sends'] if 'sends' in mix else [
            dict(target=mix['send'], db=mix['send_db'], tap='PostFader')]
        check(got == [dict(target=tracks[key]['id'], db=db, tap='PostFader')
                      for key, db in sends.items()], f'{name} sends')
    for edit in finish():
        if edit['op'] == 'automate':
            bank = tracks[edit['track']]['forge_lanes']
            lanes = {lane['target']: lane['points'] for lane in bank['lanes']}
            key = edit['target'].replace(':', '.')
            check(lanes[key] == [dict(shape='linear', **p) for p in edit['points']], key)
    lead = tracks['Flint']
    check(lead['forge_lanes']['bindings'] == [dict(instrument=lead['forge']['id'], slot=1,
                                                  source='velocity', via=None, dest='osc1.pos')],
          'Flint: missing Matrix velocity binding')


def measure(wav):
    # Listen selects at most 4.8M frames; analyze the actual export by section.
    summaries = {}
    for name, first, bars in sections():
        last = first + bars - 1
        report = call('listen', wav, '--bpm', str(BPM), '--range', f'{first}:{last}')
        check(report['sample_rate_hz'] == RATE and report['start_sample'] == (first - 1) * FRAMES
              and report['end_sample'] == last * FRAMES, f'{name}: listen range')
        summary = report['summary']
        peak = summary['sample_peak_dbfs']
        check(peak is not None and -80 < peak < 0 and summary['clipped_samples'] == 0,
              f'{name}: silent, nonfinite or clipping: {peak} dBFS')
        print(f"{name:12} {peak:.2f} dBFS peak, {summary['integrated_lufs']} LUFS")
        summaries[name] = summary
    peak = max(row['sample_peak_dbfs'] for row in summaries.values())
    check(-12 <= peak <= -3, f'Check mix headroom: full-song sample peak {peak} dBFS')
    wav.with_name('measurements.json').write_bytes(encode(summaries))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', nargs='?', type=Path, help='new directory with an existing parent')
    parser.add_argument('--dry-run', action='store_true', help='check recipes only; no CLI')
    parser.add_argument('--sparse', action='store_true', help='Linux: dig holes in new silent backings')
    parser.add_argument('--render', action='store_true', help='render stereo float32 at 48 kHz')
    parser.add_argument('--measure', action='store_true', help='render and run listen on each section')
    args = parser.parse_args()
    if args.dry_run and (args.render or args.measure or args.sparse):
        parser.error('--dry-run only accepts an optional output path')
    if not args.output and not args.dry_run:
        parser.error('choose a new output directory')
    if args.sparse and not shutil.which('fallocate'):
        parser.error('--sparse requires fallocate with --dig-holes')

    recipes, clips = score()
    music = manifest(recipes, clips)
    print(f"{BARS} bars, {len(clips)} clips, {sum(music['notes_by_track'].values())} notes")
    print('Manifest SHA-256:', hashlib.sha256(encode(music)).hexdigest())
    if not args.output:
        return
    out = args.output.resolve()
    out.mkdir()
    (out / 'manifest.json').write_bytes(encode(music))
    for name, recipe in recipes.items():
        (out / music['batches'][name]['file']).write_bytes(encode(recipe))
    if args.dry_run:
        return

    # blank derives the project title from the filename. Leave the binary
    # name available for the finished song in the same directory.
    source = out / 'Tidemarks.rizz.json'
    state = call('blank', source)
    for name, recipe in recipes.items():
        target = out / f'{name}.rizz'
        result = stage(source, state, target, recipe, args.sparse)
        if name == 'Lift':
            before, after = by_clip(state), by_clip(result)
            check(before[ANSWER]['midi'] == before['Flint Crest']['midi']
                  and before.keys() == after.keys()
                  and [k for k in before if before[k] != after[k]] == [ANSWER]
                  and before[ANSWER]['id'] == after[ANSWER]['id']
                  and result['media'] == state['media'], 'Independent hook edit')
        source, state = target, result
    verify(state, clips)
    subprocess.run([CLI, 'validate', source], check=True)
    if args.render or args.measure:
        wav = out / 'Tidemarks.wav'
        subprocess.run([CLI, 'render', source, wav, '--rate', str(RATE), '--range', str(BARS)],
                       check=True)
        check(0 < wav.stat().st_size - FRAMES * BARS * 8 <= 4096, 'Unexpected WAV size')
        if args.measure:
            measure(wav)


if __name__ == '__main__':
    main()
