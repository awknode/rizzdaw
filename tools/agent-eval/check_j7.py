"""Private B8 → A6 operator check. No provider or model session."""
import argparse
import array
from copy import deepcopy
import math
from pathlib import Path
import re
import sys
import time

from check_j3 import Probe, receipt, save, sha, tool
from evaluate import score
from workspace import CLI_TIMEOUT, STEMS, blank, decode, demand, encode, local, rendered_wav


# apps/rizzdaw-cli/tests/j7_routing.rs, not an example project or shortcut op.
SENDS = {'Bass': ('Space', -18, 'PostFader'), 'Pad': ('Space', -15, 'PostFader'),
         'Drums': ('Parallel', -12, 'PreFader')}
MIX = 'org.rizzdaw.mix'


class RoutingProbe(Probe):
    def invoke(self, argv, body=None):
        value = super().invoke(argv, body)
        # Current listen has no revision field. Never let observe's local
        # provenance stamp conceal a contradictory receipt from another CLI.
        if argv[0] == 'listen':
            demand(value.get('revision', self.revision) == self.revision, 'stale_listen')
        return value


class SteadyProbe(RoutingProbe):
    steady_ghost = True


def recipe(revision):
    actions = [dict(op='tempo', bpm=140)]
    actions.extend(dict(op='audio', name=n, file=n + '.wav', start_ticks=0) for n in STEMS)
    actions.extend([
        dict(op='mix', track='Ghost', mute=True),
        dict(op='add_return', name='Space', effect='reverb'),
        dict(op='insert', track='Space', type='builtin.equalizer', params={'band8_gain_db': -3}),
        dict(op='add_return', name='Parallel', effect='none'),
        dict(op='insert', track='Parallel', type='builtin.crush'),
        dict(op='bus', name='Drum bus', role='group'),
        dict(op='insert', track='Drum bus', type='builtin.compressor',
             params=dict(key='external', threshold_db=-20, ratio=4)),
        dict(op='route', track='Drum bus', key=[{'device': 'builtin.compressor', 'from': 'Kick', 'tap': 'post'}]),
        dict(op='route', track='Drums', output='Drum bus', sends=[dict(to='Parallel', db=-12, tap='pre')]),
        dict(op='mix', track='Drums', volume_db=-60),
    ])
    for name in ('Bass', 'Pad'):
        actions.append(dict(op='route', track=name, sends=[dict(to='Space', tap='post', db=SENDS[name][1])],
                            duck={'from': 'Ghost', 'db': 12, 'tap': 'pre', 'attack_ms': 1, 'release_ms': 40}))
    return dict(version=1, revision=revision, actions=actions)


def inspect(ws, path, revision=None):
    state = ws.invoke(['inspect', path])
    demand(state.get('ok') is True and state['read_only'] is False and state['warnings'] == []
           and re.fullmatch('[0-9a-f]{64}', state['revision']) and
           (revision is None or revision == state['revision']), 'unverified_revision')
    return state


def pins(ws, log):
    demand(ws.current == log['selected'] and ws.revision == log['final'], 'selection_changed')
    for name, digest in log['pins'].items():
        demand(sha(ws.root / name) == digest, 'source_changed:' + name)


def build(ws, log, record):
    record['assets'] = sorted(ws.assets)
    initial = inspect(ws, ws.current, ws.initial)
    demand(not initial['tracks'] and not initial['media'] and
           (ws.root / ws.current).read_bytes() == encode(blank()).encode(), 'not_blank')
    log['initial'] = ws.initial
    files = log['pins'] = {name: sha(ws.root / name) for name in [ws.current, *record['assets']]}
    args = recipe(ws.initial)
    for name in ('plan', 'apply'):
        log['phase'] = name
        result = tool(ws, record, name, args)
        receipt(result, args, name == 'plan')
        demand(result['warnings'] == [] and all(sha(ws.root / k) == v for k, v in files.items()), 'bad_edit')
    demand(ws.revision == result['revision'], 'apply_not_selected')
    log.update(selected=ws.current, final=ws.revision)
    for name in (ws.current, ws.current + '.json'):
        files[name] = sha(ws.root / name)
    demand(files[ws.current] == files[ws.current + '.json'], 'alias_changed')
    state = inspect(ws, ws.current, ws.revision)
    demand(state['ppq'] == 960 and state['tempo_bpm'] == 140 and len(state['media']) == 5
           and {m['path_relative'] for m in state['media']} == ws.assets, 'wrong_sources')
    project = decode((ws.root / ws.current).read_bytes())
    check_state(project, state)
    return project


def verify(log, grade, data, render, master):
    demand(log['initial'] == data['initial'] and log['final'] == data['inspect']['revision'] == data['final']
           and not data['errors'] and not grade['tool_errors'] and grade['calls'] == 4, 'disconnected_judge')
    checks = grade['checks']
    demand('max_kick_spacing_error' in checks and set(grade['failures']) <= checks.keys()
           and all(checks[key]['passed'] for key in (
        'rendered', 'master_capture', 'kick_capture', 'bass_capture', 'pad_capture', 'space_capture',
        'parallel_capture', *(name.lower() + '_source' for name in STEMS))), 'incomplete_judge')
    demand(dict(render, revision=log['final']) == data['render'] and
           dict({k: v for k, v in master.items() if k != 'per_beat'}, revision=log['final']) == data['master'],
           'operator_judge_mismatch')


def tracks(project):
    rows = project['project']['tracks']
    by_name = {t['name']: t for t in rows}
    demand(len(rows) == len({t['id'] for t in rows}) == 8 and
           set(by_name) == {*STEMS, 'Space', 'Parallel', 'Drum bus'}, 'wrong_tracks')
    return by_name


def bindings(project):
    rows = tracks(project)
    for name, row in rows.items():
        route = row.get(MIX, {})
        if name in SENDS:
            target, db, tap = SENDS[name]
            demand(route['version'] == 2 and route['role'] == 'Track' and row['pan'] == 0
                   and row['volume_db'] == (-60 if name == 'Drums' else 0)
                   and route['sends'] == [dict(target=rows[target]['id'], db=db, tap=tap)],
                   'unexpected_send:' + name)
        else:
            demand(not route.get('sends') and not route.get('send'), 'extra_send')
    for name in ('Space', 'Parallel'):
        row = rows[name]
        demand(row[MIX]['role'] == 'Return' and not row['clips'] and not row['mute']
               and row['volume_db'] == row['pan'] == 0, 'unexpected_return')


def check_state(project, state):
    rows = tracks(project)
    demand(state['tempo_bpm'] == 140 and state['ppq'] == 960 and len(state['tracks']) == len(rows)
           and {t['name'] for t in state['tracks']} == set(rows), 'wrong_control')
    for t in state['tracks']:
        row = rows[t['name']]
        demand(all(t[k] == row[k] for k in ('id', 'mute', 'solo', 'volume_db', 'pan')) and
               [c['media'] for c in t['clips']] == [c['media'] for c in row['clips']] and
               [d['id'] for d in t['devices']] == [d['id'] for d in row['devices']], 'wrong_track')
        route = row.get(MIX, {})
        if route.get('version') == 2:
            demand(all(t['mix'][k] == route[k] for k in ('role', 'sends', 'output', 'duck_from')),
                   'wrong_route')


def control(project, kind, name=None):
    """Never edit a selected file. Every control starts from the very same final bytes."""
    if kind == 'no-ghost':
        demand(name in ('Bass', 'Pad'), 'wrong_ghost_target')
        copy = control(project, 'reference', name)
        tracks(copy)['Ghost']['clips'] = []
        return copy
    copy = deepcopy(project)
    rows = tracks(copy)
    if kind == 'ghost-only':
        for source in STEMS:
            if source != 'Ghost':
                rows[source]['clips'] = []
        return copy
    for source in SENDS:
        keep = (source != name if kind == 'minus' else source == name)
        if not keep or kind in ('reference', 'direct', 'fader-off'):
            rows[source][MIX]['sends'] = []
    if kind == 'off':
        return copy
    target, db, tap = SENDS[name]
    src, dest = rows[name], rows[target]
    if kind == 'muted':
        dest['mute'] = True
    elif kind in ('flat', 'lower', 'fader', 'fader-off'):
        dest['devices'] = []
        if kind == 'lower':
            src[MIX]['sends'][0]['db'] = db - 6
        elif kind.startswith('fader'):
            src['volume_db'] = 0 if tap == 'PreFader' else -9
    elif kind in ('direct', 'reference'):
        # Independent, send-free path. The muted detector must still duck the
        # selected signal. A centered Group applies unity balance, matching the
        # pre-pan drum plane; ordinary Tracks retain equal-power center pan.
        for other in STEMS:
            if other not in (name, 'Ghost'):
                rows[other]['clips'] = []
        if tap == 'PreFader':
            src[MIX]['role'] = 'Group'
        src[MIX]['output'] = None
        src['volume_db'] = 0
        if kind == 'direct':
            dest[MIX]['role'] = 'Group'
            src[MIX]['output'] = dest['id']
            src['volume_db'] = db
    else:
        demand(kind in ('only', 'minus'), 'unknown_control')
    return copy


def audio(path, receipt, geometry):
    pcm = array.array('f')
    demand(receipt == rendered_wav(path, pcm=pcm) and receipt['ok'] is True and
           (receipt['rate'], receipt['frames']) == geometry and len(pcm) == 2 * geometry[1], 'wrong_render')
    if sys.byteorder != 'little':
        pcm.byteswap()
    demand(all(map(math.isfinite, pcm)), 'invalid_pcm')
    return pcm


def capture(ws, log, project, geometry, kind, name=None):
    label = (name + '-' if name else '') + kind
    log['phase'] = 'control_' + label
    pins(ws, log)
    song, wav = label + '.rizz', label + '.wav'
    copy = control(project, kind, name)
    save(ws.root / song, copy)
    digest = sha(ws.root / song)
    state = inspect(ws, song)
    revision = state['revision']
    demand(revision not in (log['initial'], log['final']) and
           all(v['revision'] != revision for v in log['controls'].values()), 'reused_revision')
    check_state(copy, state)
    demand(not (ws.root / wav).exists(), 'stale_output')
    result = ws.invoke(['render', song, wav, '--range', '3'])
    pcm = audio(ws.root / wav, result, geometry)
    demand(inspect(ws, song, revision) == state and sha(ws.root / song) == digest, 'control_changed')
    pins(ws, log)
    log['controls'][label] = dict(source_revision=ws.revision, project=song, sha256=digest,
                                  revision=revision, wav=wav, render=result)
    return pcm


def compare(actual, baseline, reference, db):
    """Signed stereo waveform null, plus measured gain independent of fit residual."""
    demand(len(actual) == len(baseline) == len(reference) > 0, 'length_mismatch')
    scale = 10 ** (db / 20)
    power = error = dot = peak = 0.
    for on, off, ref in zip(actual, baseline, reference):
        delta = on - off
        peak = max(peak, abs(delta))
        power += ref * ref
        dot += ref * delta
        error += (delta - scale * ref) ** 2
    demand(power > 0 and all(map(math.isfinite, (power, dot, error))), 'invalid_reference')
    gain = 20 * math.log10(dot / power) if dot > 0 else None
    residual = math.sqrt(error / power) / scale
    return dict(expected_db=db, measured_db=gain, relative_rms_error=residual, peak=peak,
                passed=gain is not None and abs(gain - db) <= .01 and residual <= .0001 and peak > 10**(-90/20))


def measure(name, full, off, take):
    target, db, tap = SENDS[name]
    reference = take('reference')
    direct = take('direct')
    # The Space chain is linear at these settings. Never infer the gain of
    # the nonlinear crush from a wet/dry level ratio: drive its direct twin.
    tests = dict(flat=compare(take('flat'), off, reference, db),
                 lower=compare(take('lower'), off, reference, db - 6),
                 fader=compare(take('fader'), take('fader-off'), reference,
                               db if tap == 'PreFader' else db - 9),
                 isolated=compare(take('only'), off, direct, 0),
                 merged=compare(full, take('minus'), direct, 0))
    muted = take('muted')
    demand(len(muted) == len(off), 'length_mismatch')
    leak = max(abs(a - b) for a, b in zip(muted, off))
    return dict(target=target, tap=tap, db=db, muted_peak_error=leak, tests=tests,
                passed=leak <= 1e-6 and all(t['passed'] for t in tests.values()))


def sine_depth(frequency, onset, rate):
    """Expected power ratio for a linked peak follower driven by a 100 Hz sine."""
    # The -6 dBFS default means exactly 0.5. The 0.8-amplitude sine
    # falls below that twice per cycle, even in the middle of a burst.
    envelope = wet = dry = 0.
    for i in range(round(rate * .09)):
        target = min(1., 1.6 * abs(math.sin(math.tau * 100 * i / rate)))
        seconds = .001 if target > envelope else .04
        envelope = target + (envelope - target) * math.exp(-1 / (rate * seconds))
        if i >= round(rate * .04):
            power = math.sin(math.tau * frequency * (onset + i / rate)) ** 2
            dry += power
            wet += power * 10 ** (-12 * envelope / 10)
    return 10 * math.log10(dry / wet)


def ghost_depth(keyed, unkeyed, rate, *, sine_hz=None):
    """Require both attenuation and release for each of the six bursts."""
    demand(len(keyed) == len(unkeyed) == 2 * round(rate * 36 / 7), 'wrong_ghost_span')

    def attenuation(start, end):
        a, b = 2 * round(rate * start), 2 * round(rate * end)
        on, off = (sum(v*v for v in signal[a:b]) for signal in (keyed, unkeyed))
        return 10 * math.log10(off / on) if on > 0 and off > 0 else None

    dips, expected, recovery = [], [], []
    for i in range(6):
        onset = (i + .25) * 6 / 7
        dips.append(attenuation(onset + .04, onset + .09))
        # Ten release time constants after the 110 ms trigger. This window
        # also fits after the final hit, with over 80 ms before render end.
        recovery.append(attenuation(onset + .51, onset + .56))
        expected.append(12. if sine_hz is None else sine_depth(sine_hz, onset, rate))
    depth_ok = all(x is not None and target - .1 <= x <= target + .1 for x, target in zip(dips, expected))
    recovered = all(x is not None and abs(x) <= .01 for x in recovery)
    return dict(dips_db=dips, expected_db=expected, recovery_db=recovery, passed=depth_ok and recovered)


def ghost_controls(ws, log, project, geometry):
    # Both reference paths exclude audible Kick and all other source clips.
    # Remove only Ghost's clips in their twins. Mixer settings must be identical.
    result = {}
    for name in ('Bass', 'Pad'):
        ref = log['controls'][name + '-reference']
        keyed = audio(ws.root / ref['wav'], ref['render'], geometry)
        dry = capture(ws, log, project, geometry, 'no-ghost', name)
        result[name] = ghost_depth(keyed, dry, geometry[0], sine_hz={'Bass': 320, 'Pad': 400}[name])
    ghost = capture(ws, log, project, geometry, 'ghost-only')
    result['solo_peak'] = max(map(abs, ghost))
    result['passed'] = result['solo_peak'] == 0 and all(result[n]['passed'] for n in ('Bass', 'Pad'))
    return result


def steady_controls(cli, root, original, geometry):
    """Build a fresh calibration project using the same ops and a flat key."""
    root.mkdir(mode=0o700)
    log = dict(phase='blank', commands=[], controls={}, passed=False)
    record = dict(task='j7', assets=[], transcript=[])
    try:
        ws = SteadyProbe(cli, root, None, log, task='j7')
        project = build(ws, log, record)
        bindings(project)
        for name in record['assets']:
            demand((log['pins'][name] != original['pins'][name]) == (name == 'Ghost.wav'),
                   'wrong_calibration_stem:' + name)
        for name in ('Bass', 'Pad'):
            keyed = capture(ws, log, project, geometry, 'reference', name)
            dry = capture(ws, log, project, geometry, 'no-ghost', name)
            label = name + '-no-ghost'
            demand(log['controls'][label]['render'] == original['controls'][label]['render'],
                   'calibration_changed_dry_audio:' + name)
            log[name] = ghost_depth(keyed, dry, geometry[0])
        ghost = capture(ws, log, project, geometry, 'ghost-only')
        log['solo_peak'] = max(map(abs, ghost))
        pins(ws, log)
        inspect(ws, ws.current, ws.revision)
        log.update(phase='complete', passed=log['solo_peak'] == 0 and log['Bass']['passed'] and log['Pad']['passed'])
        return {key: log[key] for key in ('Bass', 'Pad', 'solo_peak', 'passed')}
    finally:
        save(root / 'receipts.json', log)


def isolate(ws, log, project, mix, render):
    bindings(project)
    geometry = render['rate'], render['frames']
    full = audio(mix, render, geometry)
    log['controls'] = {}
    evidence = log['sends'] = {}
    off = capture(ws, log, project, geometry, 'off')
    direct = []
    for name in SENDS:
        def take(kind, source=name):
            pcm = capture(ws, log, project, geometry, kind, source)
            if kind == 'direct':
                direct.append(pcm)
            return pcm
        evidence[name] = measure(name, full, off, take)
    # A common extra path could cancel in all three leave-one-out differences.
    reference = array.array('d', map(sum, zip(*direct, strict=True)))
    log['reconstruction'] = compare(full, off, reference, 0)
    log['ghost'] = ghost_controls(ws, log, project, geometry)
    for item in log['controls'].values():
        demand(sha(ws.root / item['project']) == item['sha256'] and
               rendered_wav(ws.root / item['wav']) == item['render'], 'control_evidence_changed')
    demand(rendered_wav(mix) == render, 'final_render_changed')
    return (log['reconstruction']['passed'] and log['ghost']['passed'] and
            all(result['passed'] for result in evidence.values()))


def check(cli, root):
    demand(cli.is_absolute() and cli.is_file() and root.is_absolute(), 'absolute_paths')
    local(root.parent)
    root.mkdir(mode=0o700)
    start = time.monotonic()
    log = dict(mode='offline_operator', model_gate=None, technical=False, musical=None, isolation=None,
               phase='blank', timeout_seconds=CLI_TIMEOUT, commands=[], errors=[])
    record = dict(task='j7', assets=[], transcript=[], observations={})
    try:
        log['cli_sha256'] = sha(cli)
        ws = RoutingProbe(cli, root, None, log, task='j7')
        project = build(ws, log, record)
        log['phase'] = 'operator'
        render = tool(ws, record, 'render', {})
        mix = root / log['commands'][-1]['argv'][2]
        master = tool(ws, record, 'listen', {})
        pins(ws, log)
        log['phase'] = 'judge'
        data = record['observations'] = ws.observe()
        record['wall_seconds'] = round(time.monotonic() - start, 3)
        grade = log['grade'] = score(record)
        verify(log, grade, data, render, master)
        log['phase'] = 'controls'
        isolation = isolate(ws, log, project, mix, render)
        log['phase'] = 'steady'
        log['steady'] = steady_controls(cli, root / 'steady', log, (render['rate'], render['frames']))
        pins(ws, log)
        inspect(ws, ws.current, ws.revision)
        demand(sha(cli) == log['cli_sha256'], 'cli_changed')
        log.update(phase='complete', technical=True, musical=grade['passed'],
                   isolation=isolation and log['steady']['passed'])
    except Exception as e:
        log['errors'].append(f'{type(e).__name__}: {e}')
    finally:
        save(root / 'record.json', record)
        save(root / 'bootstrap.json', log)
    print(encode({k: log[k] for k in ('phase', 'technical', 'musical', 'isolation', 'model_gate', 'errors')}))
    return 2 if not log['technical'] else int(not (log['musical'] and log['isolation']))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('cli', type=Path)
    parser.add_argument('new_directory', type=Path)
    args = parser.parse_args()
    try:
        raise SystemExit(check(args.cli, args.new_directory))
    except (OSError, ValueError) as e:
        parser.error(str(e))
