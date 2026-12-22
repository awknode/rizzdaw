#!/usr/bin/env python3
"""Compare FW289 companions and FW277 cells on the P244–255 shared grid.

python3 wsp2-duet-compare.py SONG_SKETCH_DIR GRID.json [--json] [--production]
Pass the directory containing the original recipe basenames and companion index.
--git-ref FULL_SHA instead reads those files from a local worktree's objects;
use the worktree root as SONG_SKETCH_DIR in that case. GRID may be - for stdin.
--production adds FW254–258 written layers as a separate reference (not Lucas).
The P248–249 trigger model is built in. --p248-source FILE optionally checks
the local Rust source against the attributed upstream file's SHA-256.
No network, media, output files, or third-party Python modules needed.
"""
import argparse
import hashlib
import itertools
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from pathlib import Path
from typing import NamedTuple

BAR, CELL = 3840, 30720
OFFSETS = {'phrase_A': 7680, 'phrase_B': 38400}
GAPS = [(0, 960), (13440, 15360), (28800, 30720)]
MINOR = {0, 2, 4, 5, 7, 9, 10}
TRIADS = [{2, 5, 9}, {10, 2, 5}, {5, 9, 0}, {0, 4, 7}]
DRUMS = {'Bloom Grid Percussion', 'Percussion'}
UPSTREAM = 'ShamanicArts/manifold'
PIN = '1d4f140867c7d57f27fad2d9a3b8cdb65683f620'
TEST = ('crates/manifold-core/tests/p244_p249_shared_grid_ensemble_call_response_'
        'bridge_and_arrangement.rs')
TEST_SHA = 'f1b1342d640e4efda6c32c7c1d080224ce135698725c8aabb2fdb9026899ea85'
FALLBACKS = {'single-hand-voicing': 'pad-keys', 'sparse-accompaniment': 'low-end',
             'softer-register': 'leads', 'simplified-gate': 'gate-transition'}


def check(condition, message):
    if not condition:
        raise ValueError(message)


class Event(NamedTuple):
    start: int
    track: str
    key: int
    duration: int
    velocity: int

    @property
    def end(self):
        return self.start + self.duration

    @property
    def tonal(self):
        return self.track not in DRUMS


def validate_grid(f):
    g = f['shared_grid']
    expected = dict(key='D natural minor', tempo_bpm=108, meter='4/4', ppq=960,
                    ticks_per_bar=BAR, bars=20, total_ticks=76800,
                    chord_cycle=['Dm', 'Bb', 'F', 'C'], turnaround='A7', resolution='Dm')
    check(all(g[k] == v for k, v in expected.items()), 'Unexpected shared grid')
    bounds = [0, 7680, 38400, 69120, 72960, 76800]
    names = ['intro', 'phrase_A', 'phrase_B', 'turnaround', 'release_ending']
    check([s['name'] for s in f['sections']] == names, 'Unexpected form')
    for s, a, b in zip(f['sections'], bounds, bounds[1:]):
        check(s['ticks'] == [a, b] and s['bars'] == [a // BAR + 1, b // BAR], s['name'])
        if s['name'] in OFFSETS:
            check(s['harmony'] == 'Dm-Bb-F-C x2', s['harmony'])


def actions(load, *stems):
    result = []
    for name in stems:
        doc = load(name + '-recipe.json')
        check(doc['version'] == 1, name)
        result.extend(doc['actions'])
    return result


def foundation(ops):
    check([a['bpm'] for a in ops if a['op'] == 'tempo'] == [108], 'Tempo')
    check(all(a['op'] in {'tempo', 'master', 'live_forge'} for a in ops), 'Foundation')
    voices = [a for a in ops if a['op'] == 'live_forge']
    check(all(a['bars'] == 8 for a in voices), 'Expected eight bars')
    return {a['name'] for a in voices}


def notes(ops, length=CELL):
    rows = []
    for a in ops:
        check(a['op'] == 'notes', a['op'])
        for n in a['notes']:
            e = Event(track=a['track'], **n)
            check(0 <= e.start < e.end <= length and 0 <= e.key <= 127 and
                  0 < e.velocity <= 127, str(e))
            rows.append(e)
    return sorted(rows)


def edit(rows, ops, clips=None):
    """Model only the exact subset of note_edit used by these recipes."""
    rows = rows.copy()
    for a in ops:
        track = a['track']
        if a['op'] == 'notes':  # complete track replacements; keep other tracks
            rows = [e for e in rows if e.track != track] + notes([a])
            continue
        check(a['op'] == 'note_edit' and (not clips or a['clip'] == clips[track]), str(a))
        d = a['edit']
        if 'quantize' in d or 'shift_ticks' in d:
            check(track in DRUMS and clips, str(a))
            rows = [e for e in rows if e.track != track]  # no post-swing event list
            continue
        check(not d.get('copy') and not set(d).difference({
            'copy', 'from_tick', 'to_tick', 'transpose', 'velocity_delta',
            'length_ratio', 'chord_inversion'}), str(a))
        groups = defaultdict(list)
        for i, e in enumerate(rows):
            if track == e.track and d['from_tick'] <= e.start < d['to_tick']:
                groups[e.start].append(i)
        check(groups, str(a))
        for group in groups.values():
            inv = d.get('chord_inversion', 0)
            check(inv in (-1, 0, 1), str(a))
            pivot = (min if inv > 0 else max)(group, key=lambda i: rows[i].key)
            for i in group:
                e = rows[i]
                num, den = d.get('length_ratio', (1, 1))
                duration, remainder = divmod(e.duration * num, den)
                check(not remainder, 'Fractional gate')
                rows[i] = e._replace(key=e.key + d.get('transpose', 0) + (12*inv if i == pivot else 0),
                                     duration=duration, velocity=e.velocity + d.get('velocity_delta', 0))
    return sorted(rows)


def rests(rows):
    end = 0
    for e in rows:  # sorted; merge overlapping or adjacent gates
        if e.start > end:
            yield [end, e.start]
        end = max(end, e.end)
    if end < CELL:
        yield [end, CELL]


def stats(rows):
    empty = list(rests(rows))
    attacks = sorted({e.start for e in rows})
    return dict(notes=len(rows), attacks=attacks,
                durations=dict(sorted(Counter(e.duration for e in rows).items())),
                midi=dict(sorted(Counter(e.key for e in rows).items())),
                rests=empty, rest_ticks=sum(b-a for a, b in empty),
                provisional_gap_attacks=[[s for s in attacks if a <= s < b] for a,b in GAPS],
                provisional_gap_held_ticks=[b-a-sum(max(0, min(b,y)-max(a,x)) for x,y in empty)
                                            for a,b in GAPS])


def compare(left, right=None):
    """All pair counts use positive-length overlaps, not just shared starts."""
    inner = right is None
    if inner:
        right = left
    attacks = {e.start for e in left}
    shared = {e.start for e in right if e.start in attacks}
    if inner:
        shared = {s for s, n in Counter(e.start for e in left).items() if n > 1}
    hits = []
    for i, x in enumerate(left):
        if not x.tonal:
            continue
        for j, y in enumerate(right):
            if y.start >= x.end:
                break
            if (inner and j <= i) or not y.tonal or y.end <= x.start or (x.key-y.key) % 12:
                continue
            hits.append([i, j, max(x.start, y.start), min(x.end, y.end), (y.key-x.key)//12])
    result = dict(shared_attacks=sorted(shared), hits=hits,
                  unison=sum(k == 0 for *_, k in hits), octaves=sum(k != 0 for *_, k in hits),
                  by_octave_distance=dict(sorted(Counter(abs(k) for *_, k in hits).items())),
                  same_track_name_hits=sum(left[i].track == right[j].track for i,j,*_ in hits),
                  simultaneous_unison=sum(left[i].start == right[j].start and k == 0 for i,j,_,_,k in hits),
                  simultaneous_octaves=sum(left[i].start == right[j].start and k != 0 for i,j,_,_,k in hits),
                  same_start_gate_pitch=sum(left[i].start == right[j].start and k == 0 and
                                            left[i].duration == right[j].duration for i,j,_,_,k in hits))
    if not inner:
        empty = list(rests(right))
        result['left_attacks_in_right_rest'] = sorted(s for s in attacks if any(a <= s < b for a,b in empty))
        result['left_notes_fully_in_right_rest'] = [i for i,e in enumerate(left)
                                                   if any(a <= e.start and e.end <= b for a,b in empty)]
    return result


def describe(rows, ranges, placements):
    result = stats(rows)
    result.update(events=rows, internal=compare(rows), tracks={},
                  absolute_attacks={p:[OFFSETS[p]+s for s in result['attacks']] for p in placements},
                  outside_minor=[i for i,e in enumerate(rows) if e.tonal and e.key % 12 not in MINOR],
                  outside_attack_triad=[i for i,e in enumerate(rows) if e.tonal and
                                        e.key % 12 not in TRIADS[e.start // BAR % 4]],
                  D3_candidates=[[i,(e.key-50)//12] for i,e in enumerate(rows) if e.tonal and e.key % 12 == 2])
    for name in sorted({e.track for e in rows}):
        part = [e for e in rows if e.track == name]
        st = stats(part)
        st['timbral'] = name in DRUMS
        if name in ranges:
            lo, hi = ranges[name]
            st.update(index_range=[lo, hi], outside_index_range=[i for i,e in enumerate(rows)
                      if e.track == name and not lo <= e.key <= hi])
        result['tracks'][name] = st
    return result


def frame48(tick):
    # Absolute 48 kHz transport position at 108 BPM, nearest frame, no drift.
    # 48000 * 60 / (108 * 960) = 250/9 frames/tick; ties impossible.
    return (tick * 250 + 4) // 9


def p248_schedule():
    """Transcribe control changes (not DSP output) of the pinned P248–249 test."""
    bars = []
    for b in range(1, 21):
        root = 50 if b in (1, 2, 20) else 45 if b == 19 else (50,46,53,48)[(b-3)%4]
        tick = (b-1)*BAR
        bars.append(dict(bar=b, tick=tick, root=root, study_frame=(b-1)*12000,
                         projected_48k_frame=frame48(tick),
                         pluck_midi=root if b < 20 else None,
                         pluck_strength=None if b == 20 else .45 if b < 3 else .70 if b <= 10 else .88,
                         bow_target_midi=None if b < 3 else root+12,
                         bow_pressure=0 if b < 3 or b == 20 else .50 if b <= 10 else .62,
                         bow_action='muted' if b < 3 else 'release' if b == 20 else
                                    'pressure_on' if b == 3 else 'retarget',
                         granulator_gain=0 if b < 3 else .30 if b == 19 else .22))
    return dict(source=f'https://github.com/{UPSTREAM}/blob/{PIN}/{TEST}',
                source_sha256=TEST_SHA, source_method='manual control schedule transcription',
                functions=['bar_root_midi:58–68',
                           'p248_p249_twenty_bar_machine_readable_ensemble_exchange:233–386'],
                bars=bars, study_rate_hz=48000, study_frames_per_bar=12000,
                study_final_zero_gain_frames=[19*12000+3840, 240000],
                projected_48k_end_frame=frame48(20*BAR),
                notes=[
                    'Bars 1–19 have pluck triggers. Positive bow pressure targets are control writes, not proven reattacks.',
                    'No scored pluck offs or audible durations. Granulator gain is not a grain onset; no independent drone event lane.',
                    '20-bar study uses 12,000 frames/bar at 48 kHz, not 108 BPM. Bar 20 releases bow and fades the mix over 3,840 study frames.',
                    '108 BPM frames are projected from absolute ticks, nearest integer at 48 kHz, never cumulative bar rounding.',
                    'P245–247 compact motif, P250–251 seek and P252–255 loop/workload are separate tests, not additional attacks.'])


def at_reference(rows, phrase, schedule):
    """Compare written gates to control instants; never assign a pluck length."""
    origin = OFFSETS[phrase]
    marks = []
    result = dict(marks=marks, shared_attack_ticks=[], pitched_attack_ticks=[],
                  prior_gate_ticks=[], empty_ticks=[], in_provisional_gaps=[],
                  projected_48k_shared_frames=[], attack_matches={}, prior_gate_matches={},
                  bar_target_matches={})
    for bar in schedule['bars']:
        tick = bar['tick']
        t = tick-origin
        if not 0 <= t < CELL:
            continue
        new = [i for i,e in enumerate(rows) if e.start == t]
        held = [i for i,e in enumerate(rows) if e.start < t < e.end]
        rounded = [i for i,e in enumerate(rows) if frame48(origin+e.start) == bar['projected_48k_frame']]
        if rounded:
            result['projected_48k_shared_frames'].append(bar['projected_48k_frame'])
        if new:
            result['shared_attack_ticks'].append(tick)
        if any(rows[i].tonal for i in new):
            result['pitched_attack_ticks'].append(tick)
        if held:
            result['prior_gate_ticks'].append(tick)
        if not new and not held:
            result['empty_ticks'].append(tick)
        if any(a <= t < b for a,b in GAPS):
            result['in_provisional_gaps'].append(tick)
        marks.append(dict(bar=bar['bar'], tick=tick, attack_ids=new, prior_gate_ids=held,
                          projected_frame_attack_ids=rounded))
        for voice, target in [('pluck',bar['pluck_midi']), ('bow_control',bar['bow_target_midi'])]:
            for key, ids in [('attack_matches',new), ('prior_gate_matches',held),
                             ('bar_target_matches',[i for i,e in enumerate(rows) if t <= e.start < t+BAR])]:
                dest = result[key].setdefault(voice, dict(unison=[], octave=[]))
                for i in ids:
                    e = rows[i]
                    delta = e.key-target
                    if e.tonal and delta % 12 == 0:
                        dest['octave' if delta else 'unison'].append([tick, i, delta//12])
    return result


def analyze(load, grid, production):
    validate_grid(grid)
    idx = load('fw289-300-companion-index.json')
    check(len(idx['pairs']) == 6, 'Expected six base duets')
    datasets, ranges, roles = {}, {}, {}
    for pair in idx['pairs']:
        name = pair['id']
        base = 'fw289-' + name
        voices = foundation(actions(load, base+'-foundation'))
        rows = notes(actions(load, base+'-duet'))
        check(voices == set(pair['voices']) == {e.track for e in rows}, name)
        check(Counter(e.track for e in rows) == pair['noteCounts'], name+' index counts')
        for track in voices:
            keys = [e.key for e in rows if e.track == track]
            check([min(keys), max(keys)] == pair['writtenRanges'][track], track)
            ranges[track] = list(map(int, pair['playableRanges'][track].split()[0].split('..')))
        datasets[name] = rows
        roles[name] = {k:pair[k] for k in ('voices','label','articulations')}
    for name, source in FALLBACKS.items():
        datasets[name] = edit(datasets[source], actions(load, 'fw289-'+name+'-fallback'))
    companions = list(datasets)
    f = foundation(actions(load, *(f'fw277-foundation-cell-{i}' for i in (1,2,3))))
    cell = notes(actions(load, 'fw278-reusable-harmonic-cell', 'fw279-rhythm-cell'))
    copies = actions(load, 'fw277-editable-duplicate')
    clips = {a['track']:a['name'] for a in copies if a['op'] == 'midi_clip' and
             a['at_bar'] == 9 and a['copy_from'] == a['track']}
    check(f == set(clips) == {e.track for e in cell} and len(copies) == 6, 'Unexpected copies')
    variation = actions(load, 'fw280-pattern-variation')
    alternate = actions(load, 'fw286-alternate-arrangement')
    routing = actions(load, 'fw281-point-automation','fw282-matrix-modulation', 'fw283-sends',
                      'fw284-returns','fw285-gain-staging')
    check(all(a['op'] in {'automate','route','add_return','mix','master'} for a in routing), 'FW281–285')
    datasets['cell'] = cell
    datasets['primary_B_pitched'] = edit(cell, variation, clips)
    datasets['alternate_B_pitched'] = edit(datasets['primary_B_pitched'], alternate, clips)
    placements = {name:list(OFFSETS) for name in companions + ['cell']}
    placements.update(primary_B_pitched=['phrase_B'], alternate_B_pitched=['phrase_B'])
    if production:
        full = notes(actions(load, 'fw254-bass-pickup','fw255-responding-lead','fw256-chord-motif',
                             'fw257-evolving-pad','fw258-rhythm'), 76800)
        for p, t in OFFSETS.items():
            check(not any(e.start < t < e.end or e.start < t+CELL < e.end for e in full),
                  'FW254–258 gate crosses phrase boundary')
            key = 'written_FW254_258_'+p
            datasets[key] = [e._replace(start=e.start-t) for e in full if t <= e.start < t+CELL]
            placements[key] = [p]
    versus = {}
    for l, r in itertools.combinations(datasets, 2):
        if not set(placements[l]).intersection(placements[r]):
            continue
        if FALLBACKS.get(r) == l or {l,r} <= {'cell','primary_B_pitched','alternate_B_pitched'}:
            continue  # alternative versions, not concurrent voices
        versus.setdefault(l, {})[r] = compare(datasets[l], datasets[r])
    schedule = p248_schedule()
    return dict(grid=grid['shared_grid'], sections=grid['sections'], manifold_roles=grid['voices'],
                p248_p249=schedule, manifold_note_comparison={
                    name:{p:at_reference(rows,p,schedule) for p in placements[name]}
                    for name,rows in datasets.items()},
                full_non_doubling_verdict=None, index_sheet_status=idx['lucasSheetStatus'],
                roles=roles, fallbacks=FALLBACKS, offsets=OFFSETS, provisional_gaps=GAPS,
                gap_absolute={p:[[t+a,t+b] for a,b in GAPS] for p,t in OFFSETS.items()},
                unmodeled_percussion_edits=[a for a in variation+alternate if a['track'] in DRUMS],
                conventions=[
                    'Local half-open ticks. Add phrase offset for proposed global placement. No implied looping.',
                    'events: [start,track,MIDI,duration,velocity]. IDs are zero-based event indices.',
                    'hits: [leftID,rightID,start,end,signed octaves right-left]; internal pairs counted once.',
                    'shared_attacks: distinct equal starts including timbral percussion; internal = multiple notes.',
                    'Unisons/octaves: overlapping pitched note pairs only. D3_candidates: [eventID, octaves from MIDI 50 assuming C4=60], not timed drone hits.',
                    'Triad test uses chord at attack, one chord/bar. Nonmembers and index range exceptions are counts, not errors.',
                    'Cell also represents unedited duplicate. Primary/alternate B model +1 lowest up, -1 highest down; omit swung percussion including its rests/attacks.',
                    'FW281–285 do not edit notes. FW287 blockers excluded. Optional written FW254–258 excludes FW260 edits.',
                    'P248–249 comparison: absolute ticks; matches = [reference tick, FW event ID, signed FW minus target octaves].',
                    'Prior gates started before and end after the mark. Bar-target matches include all starts in the bar, not proven sustained overlap.',
                    'Pluck triggers and bow controls only. No full-score non-doubling or audible-sustain verdict.'],
                scores={k:describe(v, ranges, placements[k]) for k,v in datasets.items()}, versus=versus)


def summary(data):
    print('Proposed phrase origins:', OFFSETS, '  provisional gaps:', data['gap_absolute'])
    print('Score                     notes starts restT gap-heldT       nonDm range internalU/O cellStarts/U/O')
    for name, s in data['scores'].items():
        c = data['versus'].get(name, {}).get('cell')
        u = s['internal']
        ranges = sum(len(t.get('outside_index_range',[])) for t in s['tracks'].values())
        counts = f"{len(c['shared_attacks'])}/{c['unison']}/{c['octaves']}" if c else '-'
        print(f"{name:26} {s['notes']:4} {len(s['attacks']):5} {s['rest_ticks']:6} "
              f"{str(s['provisional_gap_held_ticks']):17} {len(s['outside_minor']):3} {ranges:5} "
              f"{u['unison']:4}/{u['octaves']:<6} {counts}")
    print('U/O = overlapping unison / nonzero octave note pairs. Range = outside index count where indexed.')
    print('P248–249:', data['p248_p249']['source'])
    print('At downbeats: distinct FW attack ticks (all/pitched), prior-gate ticks, pitched attack counts U/O')
    print('Score                         phrase all/pitch prior pluck  bow-target')
    for name, phases in data['manifold_note_comparison'].items():
        for phase, values in phases.items():
            counts = [f"{len(m['unison'])}/{len(m['octave'])}" for m in values['attack_matches'].values()]
            print(f"{name:30} {phase[-1]}      {len(values['shared_attack_ticks'])}/{len(values['pitched_attack_ticks'])}"
                  f"       {len(values['prior_gate_ticks'])}    {counts[0]:6} {counts[1]}")
    print(*data['p248_p249']['notes'][2:4], sep='\n')
    print(*data['conventions'][6:], sep='\n')


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('directory', type=Path)
    p.add_argument('grid')
    p.add_argument('--production', action='store_true')
    p.add_argument('--p248-source', type=Path, help='Check optional local pinned Rust source SHA-256')
    p.add_argument('--json', action='store_true', help='Full event, rest, gap and collision ledgers on stdout')
    p.add_argument('--git-ref', help='Optional 40-digit commit ID; requires local git')
    args = p.parse_args()
    if args.git_ref and not re.fullmatch('[0-9a-fA-F]{40}', args.git_ref):
        p.error('Use a full commit ID')
    hashes = {}

    def load(name):
        check(Path(name).name == name, 'Unexpected file name')
        if args.git_ref:
            obj = args.git_ref+':experimental/forge-visual-model/song-sketch/'+name
            raw = subprocess.check_output(['git','-C',str(args.directory),'cat-file','blob',obj])
        else:
            raw = (args.directory / name).read_bytes()
        hashes[name] = hashlib.sha256(raw).hexdigest()
        return json.loads(raw)

    try:
        if args.p248_source:
            hashes[TEST] = hashlib.sha256(args.p248_source.read_bytes()).hexdigest()
            check(hashes[TEST] == TEST_SHA, 'P248–249 source differs from pinned upstream bytes')
        raw = sys.stdin.buffer.read() if args.grid == '-' else Path(args.grid).read_bytes()
        hashes['grid'] = hashlib.sha256(raw).hexdigest()
        data = analyze(load, json.loads(raw), args.production)
        data['sha256'] = hashes
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as e:
        p.error(str(e))
    if args.json:
        print(json.dumps(data, ensure_ascii=False))
    else:
        summary(data)


if __name__ == '__main__':
    main()
