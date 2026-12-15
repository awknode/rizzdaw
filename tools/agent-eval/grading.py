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


def wobble(beats, steps):
    """Require three matching beats per bar, and two distinct correct rates."""
    if len(beats) != 128 or not 1 <= len(steps) <= 32:
        raise ValueError('incomplete grid')
    periods = [(ticks(s['length']), s['rate']) for s in steps]
    loop = sum(length for length, _ in periods)
    hits, detected = [0] * 32, set()
    for i, row in enumerate(beats):
        if (row['bar'], row['beat']) != (i // 4 + 1, i % 4 + 1):
            raise ValueError('wrong grid')
        offset = (960 * i + 480) % loop
        for length, rate in periods:
            if offset < length:
                break
            offset -= length
        if rate == 'hold':
            continue
        hz = 140 * 960 / (60 * ticks(rate))
        measured = row['journey']
        value = measured['rate_hz']
        if (number(value) and measured['division'] == rate
                and hz * .97 <= value <= hz * 1.03):
            hits[i // 4] += 1
            detected.add(rate)
    return sum(n >= 3 for n in hits) / 32, len(detected)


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
        require('edited', data.get('edited'))
        require('rendered', data.get('rendered'))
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
            master = data['master']
            # A bounded listen alone would also accept the first half of a
            # longer song. Exclude padded Forge compatibility wrappers.
            ends = [c['end_ticks'] for t in rows if 'forge' not in t for c in t['clips']]
            check('arrangement_end_ticks', max(ends), 32 * 3840, 32 * 3840)
            bars = master['per_bar']
            require('32_bars', [b['bar'] for b in bars] == list(range(1, spec.bars + 1)))
            require('snare_grid', all(type(b['snare_on_three']) is bool for b in bars))
            check('beat_three_ratio', sum(b['snare_on_three'] is True for b in bars) / 32, .9, 1)
            dips = [k['dip_db'] for k in master['kicks']]
            positions = [k['at_sample'] for k in master['kicks']]
            require('ordered_kicks', all(type(t) is int and t >= 0 for t in positions)
                    and positions == sorted(set(positions)))
            check('weakest_kick_dip_db_60ms', min(dips) if dips and all(map(number, dips)) else None, 3, 200)
            findings = data['critique']['findings']
            require('critique_complete', bool(findings) and all(
                f['id'] and f['severity'] in ('low', 'high', 'ok') for f in findings))
            require('bass_and_sub', all(tracks[k]['clips'] and not tracks[k]['mute'] for k in ('bass', 'sub')))
            check('sub_stem_peak', data['sub']['sample_peak_dbfs'], -60, 6)
            for role in ('bass', 'sub'):
                mix = route(role)
                require(role + '_duck', mix.get('duck_from') == tracks['kick']['id'] and
                        bool(tracks['kick']['id']))
                amount = mix['duck']['amount_db'] if 'duck' in mix else mix['duck_db']
                check(role + '_duck_db', amount, 3, 24)
            ratio, count = wobble(data['bass']['per_beat'], data['program'])
            check('wobble_bar_ratio', ratio, .75, 1)
            check('detected_rates', count, 2, 32)
        elif task == 'j7':
            check('tempo', data['inspect']['tempo_bpm'], 140, 140)
            require('distinct_ids', all(r['id'] for r in rows) and len({r['id'] for r in rows}) == len(rows))
            require('routing_roles', route('space')['role'] == route('parallel')['role'] == 'Return'
                    and route('drum bus')['role'] == 'Group')
            require('source_clips', all(tracks[n]['clips'] for n in ('kick', 'ghost', 'bass', 'pad', 'drums')))
            require('ghost_muted', tracks['ghost']['mute'])
            check('drum_fader', tracks['drums']['volume_db'], -60, -60)
            require('return_order', chain('space')[:2] == ['builtin.reverb', 'builtin.equalizer'])
            require('parallel_crush', 'builtin.crush' in chain('parallel'))
            levels = []
            for name in ('bass', 'pad'):
                mix = route(name)
                require(name + '_ghost', mix['duck_from'] == tracks['ghost']['id'] and mix['duck']['key_tap'] == 'PreFader')
                check(name + '_depth_db', mix['duck']['amount_db'], 11.9, 12.1)
                levels.append(send(name, 'space', 'PostFader'))
            require('different_levels', levels[0] != levels[1])
            send('drums', 'parallel', 'PreFader')
            require('drum_bus', route('drums')['output'] == tracks['drum bus']['id'])
            compressors = {d['id'] for d in tracks['drum bus']['devices']
                           if d['type'] == 'builtin.compressor' and d['enabled'] is True}
            require('compressor_key', any(k['source'] == tracks['kick']['id'] and k['device'] in compressors
                                          for k in route('drum bus')['device_keys']))
            kicks = data['master']['kicks']
            check('half_time_kicks', len(kicks), 6, 6)
            rate = data['master']['sample_rate_hz']
            gap = rate * 120 / 140
            check('max_kick_spacing_error', max(abs((b['at_sample'] - a['at_sample']) / gap - 1)
                                                 for a, b in zip(kicks, kicks[1:])), 0, .05)
            for name in ('space', 'parallel'):
                check(name + '_peak_dbfs', data[name]['sample_peak_dbfs'], -90, 6)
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
            require('riser_op', data.get('riser'))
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
        judge()
    except (KeyError, ValueError, IndexError, TypeError, AttributeError, ArithmeticError) as exc:
        key = exc.args[0] if isinstance(exc, KeyError) else ''
        require('missing_or_invalid:' + str(key)[:40], False)
    return checks
