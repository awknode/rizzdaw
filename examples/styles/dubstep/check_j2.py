"""Offline J2: python3 -B examples/styles/dubstep/check_j2.py ABS_CLI ABS_NEW_DIR

Score project listens (compatibility prints with downstream processing). The
dithered PCM24 excerpts are for audition, not inputs to the measurements.
"""
import hashlib
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import wave


HERE = Path(__file__).resolve().parent
RATE = 48000
BPM = 140
BAR = 3840
DROPS = ((25, 40), (57, 64))
SUB_KEYS = (36, 36, 37, 36, 36, 37, 36, 36)  # seed 7, F minor, mono last-note priority
SECTIONS = (('Intro', 16, 'lead hats snare'), ('Build', 8, 'kick hats perc fx'),
            ('Drop', 16, 'kick snare hats sub bass'), ('Break', 8, 'lead hats'),
            ('Build 2', 8, 'kick perc fx'), ('Drop 2', 8, 'kick snare hats sub bass lead'))
MULTIPLIERS = {'1/4': 1, '1/8': 2, '1/8T': 3, '1/16': 4}
MATCH_FRAMES = RATE * 30 // 1000  # onset association only, not the 60 ms dip window


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def finite(v):
    return type(v) in (int, float) and math.isfinite(v)


def frame(ticks):
    # Round each absolute boundary once, ties away from zero.
    return (ticks * RATE * 60 + 480 * BPM) // (960 * BPM)


def kick_steps(rack):
    # Only accept the deterministic, unswung, four-bar fixture. Unknown
    # expression / solo / mute fields must not silently change the grid.
    require(set(rack) == {'version', 'length', 'swing', 'pads'} and rack['version'] == 2
            and rack['length'] == 64 and rack['swing'] == 0, 'unsupported kick clock')
    hits = []
    for pad in rack['pads']:
        require(set(pad) <= {'sound', 'gain_db', 'steps', 'extra', 'cycle'}, 'kick expression')
        if pad['sound'] != 'kick':
            continue
        pages = [pad['steps'], *pad.get('extra', [])]
        require(len(pages) == 4 and all(len(page) == 16 for page in pages)
                and pad.get('cycle', 64) == 64 and finite(pad['gain_db']) and pad['gain_db'] > -60,
                'invalid kick pad')
        for step, velocity in enumerate(sum(pages, [])):
            require(type(velocity) is int and 0 <= velocity <= 127, 'invalid velocity')
            if velocity:
                hits.append(step)
    require(len(hits) == len(set(hits)) == 9, 'expected nine distinct kicks per rack')
    return sorted(hits)


def validate_roll(halves):
    # Independent K8 fixture, including all the quieter pages and final rest.
    velocities = (48, 58, 69, 80, 91, 102, 113, 124)
    strides = (8, 8, 4, 4, 2, 2, 1, 1)
    require(len(halves) == 2, 'expected two roll halves')
    for half, rack in enumerate(halves):
        pad = rack['pads'][0]
        require(rack['version'] == 2 and rack['length'] == 64 and rack['swing'] == 0
                and pad['sound'] == 'snare' and pad.get('cycle', 0) == 0 and not pad.get('mute')
                and not any(p.get('solo') for p in rack['pads']), 'inactive or shifted roll')
        pages = [pad['steps'], *pad['extra']]
        expressions = pad.get('expression', [{}] * 4)
        require(len(pages) == len(expressions) == 4, 'incomplete roll')
        for page, (row, expr) in enumerate(zip(pages, expressions)):
            bar = half * 4 + page
            expected = [velocities[bar] if i % strides[bar] == 0 else 0 for i in range(16)]
            if bar == 7:
                expected[-3:] = [0] * 3
            ratchets = [2] * 13 + [1] * 3 if bar == 7 else [1] * 16
            require(row == expected and expr.get('ratchets', [1] * 16) == ratchets
                    and expr.get('probability', [100] * 16) == [100] * 16
                    and expr.get('shift', [0] * 16) == [0] * 16, f'wrong roll bar {bar + 1}')


def check_chords(rows, offset):
    for row in rows:
        notes = row['midi']['notes']
        bars = row['length_ticks'] // BAR
        require(len(notes) == 3 * bars, 'incomplete chord score')
        for b in range(bars):
            chord = notes[3 * b:3 * b + 3]
            require(all(n['start'] == b * BAR and n['duration'] == 3456 and n['velocity'] > 0 for n in chord)
                    and chord[-1]['key'] == SUB_KEYS[b % 8] + offset, 'wrong mono last note')


def validate_song(pack, plan, song, state):
    for label, doc in [('plan', plan), ('song', song), ('inspect', state)]:
        require(doc['ok'] is True and type(doc['version']) is int and doc['version'] == 1, label)
    require(re.fullmatch('[0-9a-f]{64}', song['revision']) and state['revision'] == song['revision'],
            'project revision mismatch')
    require(not state['warnings'] and state['read_only'] is False, 'inspect warnings or read-only')
    require(plan['seed'] == 7 and plan['pack'] == pack and plan['bars'] == song['bars'] == 64
            and pack['meta']['bpm']['default'] == song['bpm'] == state['tempo_bpm'] == BPM
            and state['ppq'] == 960 and state['sample_rate_hint'] == RATE, 'wrong style or grid')
    sections = [(s['name'], s['bars'], ' '.join(s['active'])) for s in pack['sections']]
    require(tuple(sections) == SECTIONS, 'section order or active roles')
    roles = {s['role']: s for s in pack['tracks']}
    tracks = {t['name']: t for t in state['tracks']}
    require(set(roles) == set(tracks) == set(song['tracks']) == set('kick snare hats perc bass sub fx lead'.split())
            and len(roles) == len(pack['tracks']) == len(state['tracks']) == len(song['tracks'])
            == len({t['id'] for t in tracks.values()}), 'wrong or duplicate roles')
    for role, track in tracks.items():
        source = roles[role]['source']
        require(track['id'] and track['mute'] is False and track['solo'] is False and track['clips']
                and track['mix']['role'] == 'Track', f'{role}: inactive track')
        placements = []
        at = 0
        for _, bars, active in SECTIONS:
            if role in active.split():
                stride = 4 if 'rack' in source else bars
                placements.extend((i * BAR, stride * BAR) for i in range(at, at + bars, stride))
            at += bars
        rows = [c for c in plan['clips'] if c['track'] == role]
        require([(c['start_ticks'], c['length_ticks']) for c in rows] == placements, f'{role}: plan placements')
        if 'forge' in source:
            # Inspect exposes a padded compatibility wrapper, not source clip ends.
            slot = track['forge']
            patch = slot['patch']
            spec = source['forge']
            require(slot['enabled'] is True and slot['id'] and slot['version'] == patch['version'] == 1
                    and patch['preset'] == spec['preset'] and patch['route'] == spec['route']
                    and all(patch['set'].get(k) == v for k, v in spec['set'].items()), f'{role}: Forge patch')
            if role in ('bass', 'sub'):
                require(patch['set']['mode'] == 'mono', f'{role}: expected mono voice')
                check_chords(rows, 24 if role == 'bass' else 0)
            require(len(track['clips']) == 1 and track['clips'][0]['start_ticks'] == 0
                    and track['clips'][0]['source_offset_frames'] == 0
                    and track['clips'][0]['end_ticks'] >= sum(placements[-1]), f'{role}: print coverage')
        else:
            require([(c['start_ticks'], c['length_ticks']) for c in track['clips']] == placements,
                    f'{role}: saved placements')
            for clip, row in zip(track['clips'], rows):
                require(clip['source_offset_frames'] == 0 and clip['end_ticks'] == clip['start_ticks'] + clip['length_ticks']
                        and clip.get('rack') == row.get('rack', source.get('rack')), f'{role}: offset, end or rack')
    rolls = [clip['rack'] for clip in tracks['perc']['clips']]
    require(rolls[:2] == rolls[2:] and rolls[0] != rolls[1], 'repeated build halves')
    validate_roll(rolls[:2])
    lane, = tracks['fx']['forge_lanes']['lanes']
    require(lane['target'] == 'forge.filter1.cutoff' and
            [(p['tick'], p['value'], p['shape']) for p in lane['points']] ==
            [(61440, 160, 'linear'), (92159, 14000, 'linear'),
             (184320, 160, 'linear'), (215039, 14000, 'linear')], 'missing build automation')
    for role, expected in (('bass', 14), ('sub', 5)):
        mix = tracks[role]['mix']
        depth = mix['duck']['amount_db'] if 'duck' in mix else mix['duck_db']
        require(mix['duck_from'] == tracks['kick']['id'] and finite(depth) and depth == expected, f'{role}: duck')
    params = tracks['bass']['forge']['patch']['set']
    pattern = params['lfo1.pattern']
    require(params['lfo1.global'] is True and params['lfo1.origin'] == 'transport'
            and params['lfo1.sync'] == '1/4' and pattern['mode'] == 'reset', 'bass clock')
    steps = pattern['steps']
    require(len(steps) == 24 and all(s['length'] == '1/4' and s['rate'] in MULTIPLIERS for s in steps),
            'unsupported bass pattern')
    kicks = [frame(c['start_ticks'] + i * 240) for c in tracks['kick']['clips'] for i in kick_steps(c['rack'])]
    return [s['rate'] for s in steps], kicks


def validate_report(report, track, bars):
    tap = 'track_post_fader' if track else 'master'
    require(type(report['version']) is int and report['version'] == 1 and report['track'] == track
            and report['tap'] == tap and report['grid_bpm'] == BPM and report['sample_rate_hz'] == RATE
            and report['start_sample'] == frame((bars.start - 1) * BAR)
            and report['end_sample'] == frame((bars.stop - 1) * BAR), f'{tap}: invalid tap/grid/span')
    require([r['bar'] for r in report['per_bar']] == list(bars)
            and all(type(r['snare_on_three']) is bool for r in report['per_bar']), f'{tap}: bad bar evidence')
    require([(r['bar'], r['beat']) for r in report['per_beat']] == [(b, i) for b in bars for i in range(1, 5)]
            and all(type(r['beat']) is int for r in report['per_beat']), f'{tap}: bad beat grid')


def journey(bass, rates):
    result = []
    for index, bar in enumerate(bass['per_bar']):
        b = bar['bar']
        expected = [rates[((b - 1) * 4 + i) % len(rates)] for i in range(4)]
        uniform = len(set(expected)) == 1
        rows = [bar] if uniform else bass['per_beat'][4 * index:4 * index + 4]
        intervals = []
        for row, division in zip(rows, expected):
            target = BPM * MULTIPLIERS[division] / 60
            reading = row.get('journey') or {}
            hz = reading.get('rate_hz')
            ok = reading.get('division') == division and finite(hz) and target * .97 <= hz <= target * 1.03
            intervals.append(dict(beat=row.get('beat'), expected=division, target_hz=target,
                                  measured=reading.get('division'), measured_hz=hz, passed=ok))
        result.append(dict(bar=b, scope='bar' if uniform else 'beats', intervals=intervals,
                           passed=all(i['passed'] for i in intervals)))
    return result


def coverage(grid, detected):
    """The scheduled kick windows are disjoint. Never reuse or cherry-pick a hit."""
    require(all(b - a > 2 * MATCH_FRAMES for a, b in zip(grid, grid[1:])), 'ambiguous kick grid')
    events = []
    unmatched = []
    index = 0
    for expected in grid:
        while index < len(detected) and detected[index]['at_sample'] < expected - MATCH_FRAMES:
            unmatched.append(detected[index])
            index += 1
        hit = None
        if index < len(detected) and detected[index]['at_sample'] <= expected + MATCH_FRAMES:
            hit = detected[index]
            index += 1
        observed = hit['at_sample'] if hit else None
        dip = hit['dip_db'] if hit else None
        events.append(dict(expected_sample=expected, detected_sample=observed,
                           delta_samples=observed - expected if hit else None, dip_db=dip,
                           passed=finite(dip) and dip >= 3))
    unmatched.extend(detected[index:])
    return events, unmatched


def score(first, last, master, bass, rates, kicks):
    bars = range(first, last + 1)
    validate_report(master, None, bars)
    validate_report(bass, 'bass', bars)
    start, end = master['start_sample'], master['end_sample']
    grid = [sample for sample in kicks if start <= sample < end]
    require(len(grid) == 9 * len(bars) // 4, 'kick schedule incomplete')
    detected = bass['kicks'] or []
    positions = [k['at_sample'] for k in detected]
    ordered = (all(type(t) is int and start <= t < end for t in positions)
               and positions == sorted(set(positions)))
    clock = [k['at_sample'] for k in master['kicks'] or []]
    events, extra = coverage(grid, detected)
    hits = [r['bar'] for r in master['per_bar'] if r['snare_on_three']]
    rates_by_bar = journey(bass, rates)
    good = sum(r['passed'] for r in rates_by_bar)
    summary = master['summary']
    tempo = summary['tempo_bpm']
    corr = summary['sub_correlation_ratio']
    lufs = summary['integrated_lufs']
    peak = summary['true_peak_estimate_dbtp']
    clipped = summary['clipped_samples']
    checks = dict(tempo=finite(tempo) and abs(tempo - BPM) <= .5,
                  snare=len(hits) / len(bars) >= .90, rate=good / len(bars) >= .75,
                  mono=finite(corr) and .95 <= corr <= 1,
                  kick_coverage=ordered and bool(positions) and positions == clock and not extra
                  and all(e['detected_sample'] is not None for e in events),
                  dip=bool(detected) and all(e['passed'] for e in events)
                  and all(finite(k['dip_db']) and k['dip_db'] >= 3 for k in extra),
                  loudness=finite(lufs) and -11 <= lufs <= -7,
                  estimated_peak=finite(peak) and peak <= -1,
                  clean=type(clipped) is int and clipped == 0)
    return dict(span=f'{first}:{last}', bars=len(bars), start_sample=start, end_sample=end,
                master_summary=summary, snare_bars=hits, snare_ratio=len(hits) / len(bars),
                rate_bars=good, rate_ratio=good / len(bars), journey=rates_by_bar,
                expected_kicks=len(grid), detected_kicks=len(detected), master_kick_samples=clock,
                matched_kicks=sum(e['detected_sample'] is not None for e in events),
                kicks=events, unmatched_detections=extra, checks=checks, passed=all(checks.values()))


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            h.update(block)
    return h.hexdigest()


def sub_frequency(payload, key):
    # Only for the dry mono sine: check every positive crossing, avoiding
    # edge transients, the downstream delay, and master kick harmonics.
    require(len(payload) == RATE // 2 * 8, 'short sub window')
    crossings = []
    prev = peak = 0.0
    for i, (left, right) in enumerate(struct.iter_unpack('<ff', payload)):
        require(math.isfinite(left) and left == right, 'non-mono sub print')
        if prev < 0 <= left:
            crossings.append(i - left / (left - prev))
        peak = max(peak, abs(left))
        prev = left
    require(peak > .001 and len(crossings) >= 30, 'quiet or missing sub')
    expected = 440 * 2 ** ((key - 69) / 12)
    require(all(abs(RATE / (b - a) - expected) <= .5 for a, b in zip(crossings, crossings[1:])),
            f'sub is not a sustained MIDI {key}')
    return RATE * (len(crossings) - 1) / (crossings[-1] - crossings[0])


def measure_sub(root, state):
    track, = [t for t in state['tracks'] if t['name'] == 'sub']
    clip, = track['clips']
    ref, = [m for m in state['media'] if m['id'] == clip['media']]
    name = ref['path_relative']
    require(re.fullmatch(r'forge-[0-9a-f-]{36}\.wav', name), 'expected sibling Forge print')
    path = root / name
    require(path.is_file() and not path.is_symlink(), 'missing sub print')
    readings = []
    with path.open('rb') as src:
        # RizzDAW's own extensible float32 stereo Forge print, not an arbitrary WAV.
        header = src.read(68)
        size = ref['length_frames'] * 8
        require(header[:20] == b'RIFF' + struct.pack('<I', size + 60) + b'WAVEfmt (\0\0\0'
                and struct.unpack('<HHIIHH', header[20:36]) == (65534, 2, RATE, RATE * 8, 8, 32)
                and header[44:60] == bytes.fromhex('0300000000001000800000aa00389b71')
                and header[60:] == b'data' + struct.pack('<I', size)
                and path.stat().st_size == size + 68, 'unexpected sub print format')
        for first, last in DROPS:
            for bar in range(first, last + 1):
                key = SUB_KEYS[(bar - first) % 8]
                src.seek(68 + (frame((bar - 1) * BAR) + RATE // 2) * 8)
                hz = sub_frequency(src.read(RATE // 2 * 8), key)
                readings.append(dict(bar=bar, key=key, hz=hz))
    return readings


def pcm_offset(src, size):
    # Python <3.12 wave cannot read the CLI's extensible PCM24 headers.
    riff, length, kind = struct.unpack('<4sI4s', src.read(12))
    require(riff == b'RIFF' and kind == b'WAVE' and length + 8 == size, 'invalid RIFF size')
    offset = None
    formatted = False
    while src.tell() < size:
        tag, n = struct.unpack('<4sI', src.read(8))
        end = src.tell() + n + n % 2
        require(end <= size, 'truncated chunk')
        if tag == b'fmt ':
            require(not formatted and 16 <= n <= 64, 'invalid fmt size')
            fmt = src.read(n)
            code, channels, rate, speed, stride, bits = struct.unpack('<HHIIHH', fmt[:16])
            pcm = bytes.fromhex('0100000000001000800000aa00389b71')
            require(code == 1 or (code == 65534 and fmt[18:20] == b'\x18\0' and fmt[24:40] == pcm),
                    'expected PCM')
            require((channels, rate, speed, stride, bits) == (2, RATE, RATE * 6, 6, 24), 'PCM format mismatch')
            formatted = True
        elif tag == b'data':
            require(formatted and offset is None and n == frame(64 * BAR) * 6, 'expected 64 full bars')
            offset = src.tell()
        src.seek(end)
    require(offset is not None, 'missing PCM data')
    return offset


def excerpt(full, path, first, last):
    start, end = frame((first - 1) * BAR), frame(last * BAR)
    size = (end - start) * 6
    with full.open('rb') as src:
        offset = pcm_offset(src, full.stat().st_size)
        src.seek(offset + start * 6)
        payload = src.read(size)
        require(len(payload) == size, 'short PCM read')
    with path.open('xb') as f, wave.open(f, 'wb') as out:
        out.setparams((2, 3, RATE, 0, 'NONE', 'not compressed'))
        out.writeframes(payload)
    return dict(file=path.name, frames=end - start, sha256=digest(path))


def pooled(results):
    totals = {k: sum(r[k] for r in results) for k in
              ('bars', 'rate_bars', 'expected_kicks', 'detected_kicks', 'matched_kicks')}
    totals['snare_bars'] = sum(len(r['snare_bars']) for r in results)
    totals['snare_ratio'] = totals['snare_bars'] / totals['bars']
    totals['rate_ratio'] = totals['rate_bars'] / totals['bars']
    return totals


def load(raw):
    def unique(items):
        obj = dict(items)
        require(len(items) == len(obj), 'duplicate JSON key')
        return obj

    obj = json.loads(raw, object_pairs_hook=unique)
    json.dumps(obj, allow_nan=False)  # includes exponent overflow
    return obj


def run(cli, folder, metrics):
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith('RIZZ_')}

    def call(label, *args, expect_refusal=False):
        argv = list(map(str, args))
        metrics['commands'].append(argv)
        print(label, *argv, flush=True)
        result = subprocess.run([str(cli), *argv], cwd=folder, env=env, stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=600, check=False)
        if result.stderr:
            (folder / (label + '.stderr')).write_bytes(result.stderr)
        if expect_refusal:
            require(result.returncode > 0, f'{label}: existing song folder must be refused')
            return
        require(result.returncode == 0, f'{label}: CLI exit {result.returncode}: {result.stdout[:400]!r}')
        if args[0] != 'render':
            (folder / (label + '.json')).write_bytes(result.stdout)
            return load(result.stdout)

    pack_file = HERE / 'style.json'
    metrics.update(cli_sha256=digest(cli), pack_sha256=digest(pack_file))
    pack = load(pack_file.read_bytes())
    generate = ('style', '--generate', HERE, '--seed', '7')
    plan = call('plan', *generate)
    require(plan == call('repeat', *generate), 'seeded plan changed')
    def create(label, name, **kwargs):
        return call(label, 'style', 'dubstep', '--out', folder / name, '--seed', '7', **kwargs)

    song = create('song', 'song')
    project = folder / 'song' / 'Song.rizz'
    require(Path(song['project']) == project and project.is_file() and not project.is_symlink(), 'project path')
    state = call('inspect', 'inspect', project)
    rates, kicks = validate_song(pack, plan, song, state)
    metrics.update(revision=song['revision'], project_sha256=digest(project), pattern=rates,
                   sub_print=measure_sub(project.parent, state),
                   track_ids={t['name']: t['id'] for t in state['tracks']})
    full = folder / 'master.wav'
    render = ('--range', '64', '--rate', '48000', '--block', '512', '--pcm24')
    call('render', 'render', project, full, *render)
    metrics['master_pcm24_sha256'] = digest(full)
    for first, last in DROPS:
        span = f'{first}:{last}'
        result = dict(span=span, passed=False)
        metrics['drops'].append(result)
        try:
            result['excerpt'] = excerpt(full, folder / f'drop-{first}.wav', first, last)
            listen = ('listen', project, '--range', span)
            master = call(f'master-{first}', *listen)
            bass = call(f'bass-{first}', *listen, '--track', 'bass')
            result.update(score(first, last, master, bass, rates, kicks))
            print(span, result['checks'], flush=True)
        except (OSError, ValueError, KeyError, TypeError, struct.error, subprocess.SubprocessError) as e:
            result['error'] = str(e)
            metrics['errors'].append(f'{span}: {e}')
    # Compare the actual reopened renders. Freshly created identities and
    # relative media paths make project bytes unsuitable for seed parity.
    copy = create('second-song', 'second')
    sibling = folder / 'second' / 'Song.rizz'
    require(Path(copy['project']) == sibling and sibling.is_file() and not sibling.is_symlink(), 'repeat path')
    validate_song(pack, plan, copy, call('second-inspect', 'inspect', sibling))
    repeated = folder / 'second.wav'
    call('second-render', 'render', sibling, repeated, *render)
    metrics['repeat_pcm24_sha256'] = digest(repeated)
    require(metrics['repeat_pcm24_sha256'] == metrics['master_pcm24_sha256'], 'seeded render changed')

    def published_files():
        return {p.relative_to(project.parent): digest(p) for p in project.parent.rglob('*') if p.is_file()}

    before = published_files()
    create('existing', 'song', expect_refusal=True)
    require(before == published_files(), 'existing song contents changed')
    metrics['existing_song_preserved'] = True
    final = call('final', 'inspect', project)
    metrics['final_revision'] = final['revision']
    require(final['revision'] == song['revision'] and digest(project) == metrics['project_sha256'],
            'project changed during measurement')
    require(digest(cli) == metrics['cli_sha256'] and digest(pack_file) == metrics['pack_sha256'],
            'CLI or pack changed during measurement')
    if not metrics['errors']:
        metrics['pooled_counts'] = pooled(metrics['drops'])
        metrics['passed'] = all(r['passed'] for r in metrics['drops'])


def main(args):
    if len(args) != 2 or not all(Path(a).is_absolute() for a in args):
        print(__doc__, file=sys.stderr)
        return 2
    cli, folder = map(Path, args)
    try:
        folder.mkdir(mode=0o700, exist_ok=False)
    except OSError as e:
        print(e, file=sys.stderr)
        return 2
    metrics = dict(version=1, seed=7, passed=False, errors=[], drops=[], commands=[],
                   scope='Compatibility project listen; PCM24 excerpts for audition only',
                   policy='Both drops must pass independently; no pooled level estimates',
                   kick_match_ms=30, dip_window_ms=60)
    try:
        run(cli.resolve(strict=True), folder.resolve(), metrics)
    except Exception as e:  # preserve partial evidence even for malformed CLI output
        metrics['errors'].append(f'{type(e).__name__}: {e}')
    with (folder / 'metrics.json').open('x', encoding='utf-8') as out:
        json.dump(metrics, out, allow_nan=False, indent=2)
        out.write('\n')
    for error in metrics['errors']:
        print(error, file=sys.stderr)
    return 2 if metrics['errors'] else int(not metrics['passed'])


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
