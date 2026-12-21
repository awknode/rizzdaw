"""Score only judge observations of the final project, never assistant prose."""
from dataclasses import dataclass
import math
import re


@dataclass(frozen=True)
class Task:
    cap: int
    bars: int
    style: str
    prompt: str


TASKS = {
    'j3': Task(40, 32, 'dubstep', 'Make a 32-bar dubstep drop at 140 BPM with a proper wobble bass that changes rate, a sub, half-time drums and sidechain.'),
    'j7': Task(15, 3, 'minimal', 'Build a 140 BPM mix from the empty project. Import Kick.wav, Ghost.wav, Bass.wav, Pad.wav and Drums.wav as tracks with those names. Mute Ghost and use it pre-fader to duck Bass and Pad by 12 dB. Send both at different levels to Space (reverb then EQ). Send Drums pre-fader to Parallel (crush), lower Drums to -60 dB and route its output to Drum bus with a Compressor keyed by Kick. Use routing ops; measure at least 3 dB of ducking.'),
    'house': Task(20, 8, 'house', 'Give these eight bars a 124 BPM four-on-the-floor house pump. Key Bass from Kick; measure 4–9 dB dips and keep the sub centered.'),
    'reese': Task(24, 8, 'dnb', 'Make an eight-bar 174 BPM DnB reese on Bass with detuned Forge unison. Keep sub correlation at least 0.9 and grid alignment above 80%.'),
    'slides': Task(22, 8, 'trap', 'Give Bass a sliding 808 at 144 BPM. Use mono or legato Forge with 80–250 ms glide and keep the low end mono.'),
    'lofi': Task(18, 8, 'lofi', 'Compose eight bars of minor lo-fi chords on Chords at 82 BPM. Aim for a mellow 600–2600 Hz centroid and -18 to -12 LUFS.'),
    'g7': Task(25, 16, 'dubstep', 'Make the drop hit harder on this G7 drop excerpt. Gain 1–4 LU without clipping, preserve at least 6 dB crest and keep the sub mono.'),
    'mud': Task(18, 8, 'minimal', 'Fix the muddy low end on this seeded mix. Raise spectral tilt by at least 1 dB/octave to between -6 and -2; stay within 2 LU of the original.'),
    'rise': Task(16, 8, 'dubstep', 'Add an eight-bar noise riser into the drop using riser. Raise last-bar centroid at least 30% over the first bar.'),
    'master': Task(12, 8, 'minimal', 'Master this eight-bar hook to -14 ±0.5 LUFS with at least 7 dB crest and estimated true peak at most -1 dBTP.'),
    'garage': Task(20, 8, 'garage', 'Mix an eight-bar 132 BPM garage groove. Aim for 2–5 dB of kick ducking, at least 0.95 sub correlation and -14 to -10 LUFS.'),
}


def number(x):
    return type(x) in (float, int) and math.isfinite(x)


def ticks(token):
    match = re.fullmatch(r'1/(1|2|4|8|16|32|64)([TD]?)', token)
    if not match:
        raise ValueError('division')
    base = 3840 // int(match[1])
    return {'': base, 'T': base * 2 // 3, 'D': base * 3 // 2}[match[2]]


def programs(bass):
    """Recover active pattern windows from the final project, never from prose/history."""
    patch = bass.get('forge', {}).get('patch', {})
    params = patch.get('set', {})
    end = 32 * 3840
    for i in range(1, 5):
        key = f'lfo{i}'
        pattern = params.get(key + '.pattern')
        if (pattern and params.get(key + '.origin') == 'transport' and params.get(key + '.global') is True
                and any(r['source'] == key and r['depth'] != 0 and r['dest'] in
                        ('filter1.cutoff', 'osc1.pos', 'osc1.level') for r in patch['route'])):
            yield 0, end, pattern['steps']
    filters = {d['id'] for d in bass.get('devices', []) if d['enabled'] and d['type'] == 'builtin.auto_filter'}
    for slot in bass.get('motion', []):
        src = slot['source']
        if src['type'] != 'lfo' or not src.get('pattern'):
            continue
        if any(t['depth'] != 0 and ((patch and t['param'] in ('forge.filter1.cutoff', 'forge.osc1.pos',
                                                             'forge.osc1.level')) or
                (t.get('device') in filters and t['param'] in ('cutoff_hz', 'vowel'))) for t in slot['targets']):
            window = src.get('depth_window', {'start_tick': 0, 'end_tick': end})
            yield window['start_tick'], window['end_tick'], src['pattern']['steps']


def wobble(report, bass):
    """Uniform bars use bar evidence; changing bars need every programmed beat."""
    bars, beats = report['per_bar'], report['per_beat']
    if len(beats) != 128 or [b['bar'] for b in bars] != list(range(1, 33)):
        raise ValueError('incomplete grid')
    windows = []
    for start, end, steps in programs(bass):
        if not 1 <= len(steps) <= 32 or not 0 <= start < end:
            raise ValueError('invalid pattern')
        periods = [(ticks(s['length']), s['rate']) for s in steps]
        windows.append((start, end, periods, sum(length for length, _ in periods)))
    expected = [None] * 128
    for i, row in enumerate(beats):
        if (row['bar'], row['beat']) != (i // 4 + 1, i % 4 + 1):
            raise ValueError('wrong grid')
        active = [(start, periods, loop) for start, end, periods, loop in windows
                  if start <= 960 * i and 960 * (i + 1) <= end]
        if len(active) != 1:
            continue
        start, periods, loop = active[0]
        offset = (960 * i - start) % loop
        for length, rate in periods:
            if offset < length:
                break
            offset -= length
        if rate != 'hold' and offset + 960 <= length:
            expected[i] = rate

    def matches(row, rate):
        measured = row.get('journey') or {}
        value = measured.get('rate_hz')
        hz = 140 * 960 / (60 * ticks(rate))
        return number(value) and measured.get('division') == rate and hz * .97 <= value <= hz * 1.03

    hits, detected = [0] * 32, set()
    for i, bar in enumerate(bars):
        rates = expected[4*i:4*i+4]
        if None in rates:
            continue
        if len(set(rates)) == 1:
            hits[i] = 4 if matches(bar, rates[0]) else 0
        else:
            hits[i] = sum(matches(beats[4*i+j], rate) for j, rate in enumerate(rates))
        if hits[i] == 4:
            detected.update(rates)
    return hits.count(4) / 32, len(detected), hits


def kick_grid(clips, tempo, rate):
    """Recover deterministic rack strikes, in absolute listen samples (960 PPQ)."""
    def valid(condition):
        if not condition:
            raise ValueError('unsupported kick schedule')

    valid(number(tempo) and tempo > 0 and type(rate) is int and 8000 <= rate <= 192000)
    hits = []
    for clip in clips:
        start, length = clip['start_ticks'], clip['length_ticks']
        valid(all(type(clip[k]) is int for k in ('start_ticks', 'length_ticks', 'end_ticks',
                                                  'source_offset_frames')) and start >= 0
              and clip['end_ticks'] == start + length and clip['source_offset_frames'] == 0)
        rack = clip['rack']
        valid(set(rack) <= {'version', 'pads', 'length', 'swing', 'seed', 'humanize', 'groove'}
              and rack.get('humanize', 0) == 0 and rack.get('groove', 'straight') == 'straight')
        size = rack.get('length', 0)
        version = rack['version']
        valid(type(version) is int and type(size) is int and
              ((version == 1 and size == 0) or (version == 2 and size in (16, 32, 64))))
        size = size or 16
        swing = rack['swing']
        valid(type(swing) is int and 0 <= swing <= 60 and 0 < length <= size * 240)
        pads = rack['pads']
        valid(isinstance(pads, list) and 4 <= len(pads) <= (4 if version == 1 else 16))
        for pad in pads:
            valid(set(pad) <= {'sound', 'gain_db', 'steps', 'extra', 'cycle', 'pitch', 'pan',
                               'attack_ms', 'decay_ms', 'mute', 'solo'}
                  and pad.get('mute', False) is False and pad.get('solo', False) is False)
            if pad['sound'] != 'kick':
                continue
            cycle = pad.get('cycle', 0)
            valid(type(cycle) is int and 0 <= cycle <= size and number(pad['gain_db'])
                  and pad['gain_db'] > -60 and (version == 2 or not (cycle or 'extra' in pad)))
            extra = pad.get('extra', [[0] * 16] * 3)
            valid(isinstance(extra, list) and len(extra) == 3)
            pages = [pad['steps'], *extra]
            valid(all(isinstance(page, list) and len(page) == 16 for page in pages))
            cells = [v for page in pages for v in page]
            valid(all(type(v) is int and 0 <= v <= 127 for v in cells) and not any(cells[size:]))
            for step in range(size):
                # Swing follows the absolute step, even when the pad cycle is odd.
                offset = 240 * (100 * step + (swing if step % 2 else 0))
                if offset < length * 100 and cells[step % (cycle or size)]:
                    hits.append(100 * start + offset)
    valid(hits)
    samples = [math.floor(t * rate * 60 / (96000 * tempo) + .5) for t in sorted(hits)]
    return samples, len({t // 384000 for t in hits})


def drop_activity(findings, tracks):
    """A full-song critique can have the right range but the wrong role schedule."""
    sections = [f for f in findings if f['id'].startswith('section_activity.')]
    if len(sections) != 1 or sections[0]['id'] != 'section_activity.1':
        return False
    target = sections[0].get('target')
    measured = sections[0].get('measured')
    if not isinstance(target, dict) or target.get('section') != 'Drop' or not isinstance(measured, dict):
        return False
    expected = {'kick', 'snare', 'hats', 'sub', 'bass'}
    active, roles = target.get('active'), measured.get('roles')
    if not (isinstance(active, list) and len(active) == len(expected) and set(active) == expected
            and isinstance(roles, dict) and set(roles) == expected):
        return False
    for role, row in roles.items():
        if not (isinstance(row, dict) and row.get('severity') in ('ok', 'low')
                and number(row.get('peak_dbfs')) and isinstance(row.get('track'), str)):
            return False
        # Mirror critique's normalized role match, including the singular Hat alias.
        names = ('hat', 'hats') if role == 'hats' else (role,)
        matches = [t['name'] for key, t in tracks.items()
                   if ''.join(c for c in key if c.isalnum()) in names]
        if matches != [row['track']]:
            return False
    return True


def grade(task, data):
    checks = {}

    def check(name, val, lo, hi):
        valid = number(val)
        checks[name] = dict(value=val if valid else None, bounds=[lo, hi],
                            passed=valid and lo <= val <= hi)

    def require(name, condition):
        check(name, int(condition is True), 1, 1)

    def delta(key):
        old, new = data['before'][key], summary[key]
        if not all(map(number, (old, new))):
            raise ValueError(key)
        return new - old

    def chain(track):
        return [d['type'] for d in tracks[track]['devices'] if d['enabled'] is True]

    def route(track):
        return tracks[track]['mix']

    def send(track, target, tap):
        sends = route(track)['sends']
        check(track + '_send_count', len(sends), 1, 8)
        found = [s['db'] for s in sends if s['target'] == tracks[target]['id'] and s['tap'] == tap]
        check(track + '_send_db', found[0] if len(found) == 1 else None, -59.99, 6)
        return found[0] if found else None

    def judge():
        spec = TASKS[task]
        tempo = data['inspect']['tempo_bpm']
        master = data['master']
        render = data['render']
        seconds = spec.bars * 240 / tempo
        require('rendered', render['ok'] is True and render['revision'] == data['final']
                and 8000 <= render['rate'] <= 192000
                and abs(render['frames'] - seconds * render['rate']) <= 1
                and bool(re.fullmatch('[0-9a-f]{64}', render['sha256'])))
        if task not in ('j3', 'j7'):
            old = data['baseline']
            require('audio_changed', old['ok'] is True and bool(re.fullmatch('[0-9a-f]{64}', old['sha256']))
                    and old['sha256'] != render['sha256'])

        def measured(name):
            report = data[name]
            is_master = name == 'master'
            require(name + '_capture', report['revision'] == data['final']
                    and report['tap'] == ('master' if is_master else 'track_post_fader')
                    and report['track'] == (None if is_master else tracks[name]['name'])
                    and report['grid_bpm'] == tempo and report['start_sample'] == 0
                    and 8000 <= report['sample_rate_hz'] == master['sample_rate_hz'] <= 192000
                    and abs(report['end_sample'] - seconds * report['sample_rate_hz']) <= 1)
            if not is_master:
                require(name + '_unmuted', tracks[name]['mute'] is False)
                check(name + '_peak_dbfs', report['summary']['sample_peak_dbfs'], -90, 6)

        measured('master')
        check('clipped_samples', summary.get('clipped_samples'), 0, 0)
        check('true_peak_estimate_dbtp', summary.get('true_peak_estimate_dbtp'), -90, -1)
        check('integrated_lufs', summary.get('integrated_lufs'), *{
            'j3': (-11, -7), 'lofi': (-18, -12), 'master': (-14.5, -13.5),
            'garage': (-14, -10)}.get(task, (-60, 0)))
        bpm = {'j3': 140, 'house': 124, 'reese': 174, 'slides': 144,
               'lofi': 82, 'garage': 132}.get(task)
        if bpm:
            check('tempo_bpm', summary.get('tempo_bpm'), bpm - .5, bpm + .5)
        if task in ('j3', 'house', 'reese', 'slides', 'g7', 'garage'):
            check('sub_correlation_ratio', summary.get('sub_correlation_ratio'),
                  .9 if task == 'reese' else .95, 1)
        if task in ('house', 'garage', 'j7'):
            check('sidechain_dip_db', summary.get('sidechain_dip_db'),
                  *{'house': (4, 9), 'garage': (2, 5), 'j7': (3, 120)}[task])
        if task == 'j3':
            for name in ('bass', 'kick', 'sub'):
                measured(name)
            # A bounded listen alone would also accept the first half of a
            # longer song. Exclude padded Forge compatibility wrappers.
            ends = [end for t in rows for end in (t['score_ends'] if 'forge' in t else
                    [c['end_ticks'] for c in t['clips']])]
            require('complete_scores', all(t['score_ends'] for t in rows if 'forge' in t))
            check('arrangement_end_ticks', max(ends), 32 * 3840, 32 * 3840)
            bars = master['per_bar']
            require('32_bars', [b['bar'] for b in bars] == list(range(1, spec.bars + 1)))
            require('snare_grid', all(type(b['snare_on_three']) is bool for b in bars))
            check('beat_three_ratio', sum(b['snare_on_three'] is True for b in bars) / 32, .9, 1)
            dips = [k['dip_db'] for k in data['bass']['kicks']]
            positions = [k['at_sample'] for k in master['kicks']]
            bass_clock = [k['at_sample'] for k in data['bass']['kicks']]
            require('bass_kick_clock', all(type(t) is int for t in bass_clock) and bass_clock == positions)
            require('ordered_kicks', all(type(t) is int and 0 <= t < master['end_sample'] for t in positions)
                    and positions == sorted(set(positions)))
            rate = master['sample_rate_hz']
            try:
                grid, occupied = kick_grid(tracks['kick']['clips'], tempo, rate)
            except (KeyError, ValueError, TypeError, ArithmeticError):
                grid, occupied = [], 0
            require('kick_schedule', bool(grid) and data['inspect'].get('ppq') == 960)
            tolerance = rate * 30 // 1000
            require('unambiguous_kick_grid', all(b - a > 2 * tolerance for a, b in zip(grid, grid[1:])))
            # Disjoint windows + sorted clocks: a complete bijection must pair by index.
            require('kick_coverage', bool(grid) and len(grid) == len(positions) and all(
                abs(hit - onset) <= tolerance for hit, onset in zip(positions, grid)))
            checks['kick_coverage'].update(expected_samples=grid, detected_samples=positions)
            # Keep the anti-single-transient guard on the score, independent of detector jitter.
            check('kick_bars', occupied, 29, 32)
            check('weakest_kick_dip_db_60ms', min(dips) if dips and all(map(number, dips)) else None, 3, 200)
            findings = data['critique']['findings']
            required = {'tempo_bpm', 'integrated_lufs', 'true_peak_estimate_dbtp', 'clipped_samples',
                        'sidechain_dip_db', 'sub_mono', 'half_time_snare', 'wobble', 'tilt_db_per_octave',
                        'section_activity.1'}
            require('critique_complete', data['critique']['revision'] == data['final']
                    and data['critique']['range'] == {'first_bar': 1, 'last_bar': 32}
                    and required <= {f['id'] for f in findings} and all(
                        f['id'] and f['severity'] in ('low', 'high', 'ok') and f['measured'] is not None
                        for f in findings))
            require('drop_activity', drop_activity(findings, tracks))
            require('bass_and_sub', all(tracks[k]['clips'] and not tracks[k]['mute'] for k in ('bass', 'sub')))
            check('sub_stem_peak', data['sub']['summary']['sample_peak_dbfs'], -60, 6)
            for role in ('bass', 'sub'):
                mix = route(role)
                require(role + '_duck', mix.get('duck_from') == tracks['kick']['id'] and
                        bool(tracks['kick']['id']))
                amount = mix['duck']['amount_db'] if 'duck' in mix else mix['duck_db']
                check(role + '_duck_db', amount, 3, 24)
            ratio, count, hits = wobble(data['bass'], tracks['bass'])
            check('wobble_bar_ratio', ratio, .75, 1)
            checks['wobble_bar_ratio']['matching_beats'] = hits
            check('detected_rates', count, 2, 32)
        elif task == 'j7':
            check('tempo', data['inspect']['tempo_bpm'], 140, 140)
            for name in ('space', 'parallel', 'bass', 'pad', 'kick'):
                measured(name)
            require('routing_roles', route('space')['role'] == route('parallel')['role'] == 'Return'
                    and route('drum bus')['role'] == 'Group')
            for name in ('kick', 'ghost', 'bass', 'pad', 'drums'):
                clips = tracks[name]['clips']
                require(name + '_source', len(clips) == 1 and clips[0]['start_ticks'] == 0
                        and clips[0]['source_offset_frames'] == 0 and clips[0]['end_ticks'] == 11520
                        and data['sources'][clips[0]['media']] == name.title() + '.wav')
            require('active_drums', tracks['drums']['mute'] is False and tracks['drum bus']['mute'] is False)
            require('no_solo', not any(t['solo'] for t in rows))
            require('ghost_muted', tracks['ghost']['mute'])
            check('drum_fader', tracks['drums']['volume_db'], -60, -60)
            require('return_order', chain('space')[:2] == ['builtin.reverb', 'builtin.equalizer'])
            require('parallel_crush', 'builtin.crush' in chain('parallel'))
            levels = []
            for name in ('bass', 'pad'):
                mix = route(name)
                check(name + '_measured_dip_db', data[name]['summary']['sidechain_dip_db'], 3, 120)
                require(name + '_ghost', mix['duck_from'] == tracks['ghost']['id'] and mix['duck']['key_tap'] == 'PreFader')
                check(name + '_depth_db', mix['duck']['amount_db'], 11.9, 12.1)
                levels.append(send(name, 'space', 'PostFader'))
            require('different_levels', levels[0] != levels[1])
            send('drums', 'parallel', 'PreFader')
            require('drum_bus', route('drums')['output'] == tracks['drum bus']['id'])
            compressors = {d['id'] for d in tracks['drum bus']['devices']
                           if d['type'] == 'builtin.compressor' and d['enabled'] is True
                           and number(d['params'].get('key')) and d['params']['key'] == 1}
            require('compressor_key', any(k['source'] == tracks['kick']['id'] and k['device'] in compressors
                                          for k in route('drum bus')['device_keys']))
            kicks = data['master']['kicks']
            check('half_time_kicks', len(kicks), 6, 6)
            rate = data['master']['sample_rate_hz']
            gap = rate * 120 / 140
            grid_errors = (abs(k['at_sample'] - (i + .25) * gap) / rate for i, k in enumerate(kicks))
            spacing_errors = (abs((b['at_sample'] - a['at_sample']) / gap - 1)
                              for a, b in zip(kicks, kicks[1:]))
            check('kick_grid_error_seconds', max(grid_errors, default=None), 0, .05)
            check('max_kick_spacing_error', max(spacing_errors, default=None), 0, .05)
        elif task == 'house':
            require('pump_source', route('bass')['duck_from'] == tracks['kick']['id'])
            check('kick_count', len(data['master']['kicks']), 32, 32)
        elif task in ('reese', 'slides'):
            patch = tracks['bass']['forge']['patch']['set']
            if task == 'reese':
                check('copies', patch['osc1.unison'], 2, 16)
                check('detune', patch['osc1.detune'], .01, 1)
                check('grid_alignment', summary['grid_alignment_ratio'], .8, 1)
            else:
                require('voice_mode', patch['mode'] in ('mono', 'legato'))
                check('glide_normalized', patch['glide.time'], .04, .125)
        elif task == 'lofi':
            check('centroid_hz', summary['centroid_hz'], 600, 2600)
            midi = tracks['chords']['clips'][0]['midi']
            require('minor', midi['scale'].lower() == 'minor')
            keys = {}
            for n in midi['notes']:
                keys.setdefault(n['start'], set()).add(n['key'])
            check('triad_onsets', sum(len(v) >= 3 for v in keys.values()), 8, 4096)
        elif task == 'g7':
            check('gain_lu', delta('integrated_lufs'), 1, 4)
            check('crest_db', summary['crest_db'], 6, 60)
        elif task == 'mud':
            check('tilt_gain', delta('tilt_db_per_octave'), 1, 60)
            check('tilt', summary['tilt_db_per_octave'], -6, -2)
            check('gain_lu', delta('integrated_lufs'), -2, 2)
        elif task == 'rise':
            require('rise_captures', all(data[k]['revision'] == data['final'] for k in ('first', 'last')))
            start, end = data['first']['centroid_hz'], data['last']['centroid_hz']
            check('rise_ratio', end / start if number(start) and number(end) and start > 0 else None, 1.3, 100)
        elif task == 'master':
            check('crest_db', summary['crest_db'], 7, 60)
        elif task != 'garage':
            raise ValueError('unsupported')

    try:
        summary = data['master']['summary']
        rows = data['inspect']['tracks']
        tracks = {r['name'].lower(): r for r in rows}
        require('unique_tracks', bool(rows) and len(tracks) == len(rows))
        require('distinct_ids', all(r['id'] for r in rows) and len({r['id'] for r in rows}) == len(rows))
        judge()
    except (KeyError, ValueError, IndexError, TypeError, AttributeError, ArithmeticError) as exc:
        key = exc.args[0] if isinstance(exc, KeyError) else ''
        require('missing_or_invalid:' + str(key)[:40], False)
    return checks
