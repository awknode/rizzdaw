"""Portable Forge verification (Python stdlib; run also requires locked Cargo).

  python3 scripts/verify_portable.py plan
  python3 scripts/verify_portable.py run target/run-a
  python3 scripts/verify_portable.py compare target/run-a target/run-b

Exchange entire output directories. No external host, SDK, editor or private
input. Exit 0 = exact, 1 = different PCM, 2 = incomplete/invalid evidence.
"""

import argparse
import cmath
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import struct
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'fixtures' / 'portable-state'
RATES = (44100, 48000, 88200, 96000, 192000)
TESTS = [
    'portable_state_fixture_matrix_matches_live_behavior',
    'checked_in_linux_vstpreset_fixture_restores_bit_exactly',
    'checked_in_legacy_flood_lock_vstpreset_matches_exact_and_legacy_state_audio',
    'vst3_preset_container_round_trip_restores_fresh_instance_bit_exactly',
    'session_state_is_self_contained_when_preset_reference_disappears',
    'invalid_patch_restore_preserves_state_and_rendered_audio_bit_exactly',
    'interchange_corpus_positive_patches_replace_render_and_recall',
    'preset_key_velocity_and_sample_rate_parity_matrix_is_bit_exact',
    'focused_key_velocity_parity_matrix_is_bit_exact',
    'sample_offset_live_destination_automation_matches_shared_runtime_bit_exactly',
    'sample_offset_performance_automation_matches_shared_runtime_bit_exactly',
    'irregular_block_automation_matches_shared_runtime_bit_exactly',
    'dense_irregular_host_queues_reach_final_point_without_callback_allocation',
    'vst3_reused_note_id_sustain_channel_overlap_matches_shared_runtime_bit_exactly',
    'matched_live_schedule_ids_pressure_sustain_and_peer_fingerprints',
    'parameter_queue_drives_sample_accurate_sustain_and_panic',
    'audio_callback_performs_no_heap_allocation_or_deallocation',
    'sample_rate_changes_and_offline_mode_render_finite_forge_audio',
    'two_instance_session_reopen_reverse_order_partitions_match_same_history_pcm',
    'two_instance_factory_modified_sessions_recall_independent_patches_and_audio',
    'dual_rate_wet_instances_isolate_program_change_and_track_transport_jumps',
    'plugin_tempo_change_transport_matches_shared_runtime_bit_exactly',
    'host_transport_loop_matches_shared_runtime_bit_exactly',
    'pressure_bend_manual_glide_slur_matches_shared_runtime_bit_exactly',
    'pressure_bend_manual_glide_processing_reset_matches_clean_instance',
    'offline_nonzero_render_ranges_match_complete_song_at_automation_boundaries',
]
CAPTURE = 'capture_portable_pcm'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def plan():
    raw = (FIXTURES / 'matrix.json').read_bytes()
    matrix = json.loads(raw)
    positive = matrix['positive_cases']
    negative = matrix['negative_cases']
    presets = matrix['preset_references']
    require((len(positive), len(negative), len(presets)) == (352, 15, 128), 'matrix counts')
    require(len({p['name'] for p in presets}) == 128, 'duplicate preset identity')
    states = {}
    for row in positive + negative:
        path = (FIXTURES / row['file']).resolve()
        require(FIXTURES in path.parents, 'fixture outside corpus')
        data = path.read_bytes()
        require(sha(data) == row['sha256'] and len(data) == row['bytes'], row['file'])
        if row['kind'] == 'preset':
            preset = presets[row['subject_index']]
            state = json.loads(data)
            require(row['subject_name'] == preset['name'] and
                    sha(state['patch'].encode()) == preset['patch_sha256'] and
                    ('recipes' in state) == (row['state_class'] == 'exact'), row['id'])
            states[preset['index'], row['state_class']] = row['file']

    # parity_matrix_cases in src/tests.rs; extend beyond the 256-frame ABI
    # check to capture more of the attack, including slower pads and risers.
    cases = []
    for index, preset in enumerate(presets):
        require(index == preset['index'], 'preset order')
        cases.append(dict(**preset, key=sum(preset['key_range']) // 2,
                          velocity=(0.25, 0.5, 0.75, 1.0)[index % 4],
                          rate=RATES[index % 5], frames=4096, onset=1,
                          exact=states[index, 'exact'], legacy=states[index, 'legacy']))
    cases.append(dict(index=128, name='D minor short hook', rate=48000, bpm=124,
                      frames=116129, preset='Wobble 1/8T', root=62, bars=1))
    exchange = ROOT / 'fixtures' / 'preset-exchange'
    containers = {name: sha((exchange / name).read_bytes()) for name in (
        'rain-chain-linux.vstpreset', 'flood-lock-legacy-linux.vstpreset')}
    return dict(schema='forge-portable-pcm/v1', format='interleaved LR f32le',
                matrix_sha256=sha(raw), containers=containers, cases=cases,
                required=['tests::' + t for t in TESTS] + [CAPTURE])


def dump(path, value):
    path.write_text(json.dumps(value, indent=2, allow_nan=False) + '\n', encoding='utf-8')


def suite(target, names, env, ignored=False):
    cmd = ['cargo', 'test', '--locked', '--release', *target, '--', '--exact',
           '--test-threads=1', '--format=pretty', '--color=never']
    if ignored:
        cmd.append('--ignored')
    result = subprocess.run(cmd + names, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                            encoding='utf-8', errors='replace')
    print(result.stdout, file=sys.stderr)
    result.check_returncode()
    # Cargo exits successfully even for zero matches, ignored tests and typos.
    passed = {s[5:-len(' ... ok')] for s in result.stdout.splitlines()
              if s.startswith('test ') and s.endswith(' ... ok')}
    require(passed == set(names), f'missing/unexpected tests: {passed ^ set(names)}')


def read_pcm(folder, case):
    path = folder / f"{case['index']:03}.f32le"
    data = path.read_bytes()
    require(len(data) == case['frames'] * 8, f'wrong frame count: {path}')
    values = struct.unpack(f'<{len(data) // 4}f', data)
    require(all(map(math.isfinite, values)), f'nonfinite: {path}')
    require(any(values[::2]) and any(values[1::2]), f'silent channel: {path}')
    return data, values


def run(folder, spec):
    folder = folder.resolve()
    folder.mkdir(parents=True, exist_ok=False)
    dump(folder / 'plan.json', spec)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith('FORGE_')}
    env['FORGE_PORTABLE_OUTPUT'] = str(folder)
    suite(['--lib'], spec['required'][:-1], env)
    suite(['--test', 'portable_pcm'], [CAPTURE], env, ignored=True)
    hashes = [sha(read_pcm(folder, case)[0]) for case in spec['cases']]
    report = dict(system=platform.system(), arch=platform.machine(),
                  passed=spec['required'], pcm_sha256=hashes)
    dump(folder / 'report.json', report)
    return report


def fft(values):
    if len(values) == 1:
        return values
    evens, odds = fft(values[::2]), fft(values[1::2])
    rotated = [v * cmath.exp(-2j * math.pi * k / len(values)) for k, v in enumerate(odds)]
    return ([a + b for a, b in zip(evens, rotated)] +
            [a - b for a, b in zip(evens, rotated)])


def diagnostics(a, b, rate):
    # Aggregate power of the residual over both channels and all non-overlapping
    # 256-frame rectangular windows, zero-pad the final window. Never a tolerance.
    delta = [x - y for x, y in zip(a, b)]
    power = [0.] * 129
    for offset in range(0, len(delta), 512):
        for channel in (0, 1):
            window = delta[offset + channel:offset + 512:2]
            if any(window):
                spectrum = fft(window + [0.] * (256 - len(window)))
                for k in range(129):
                    power[k] += abs(spectrum[k]) ** 2
    dominant = max(range(129), key=power.__getitem__)
    return dict(peak_error=max(map(abs, delta)),
                rms_error=math.sqrt(math.fsum(x*x for x in delta) / len(delta)),
                dominant_error_hz=dominant * rate / 256 if power[dominant] else None,
                residual_bin_power=power)


def compare_hashes(reference, candidate, spec):
    """Compare without transporting audio. Never accept an unverified local report."""
    expected = json.loads(reference.read_bytes())
    canonical = (json.dumps(spec, indent=2, allow_nan=False) + '\n').encode()
    require(expected['plan_sha256'] == sha(canonical), 'reference plan mismatch')
    require(json.loads((candidate / 'plan.json').read_bytes()) == spec, 'different plan')
    report = json.loads((candidate / 'report.json').read_bytes())
    require(report['passed'] == spec['required'], 'incomplete tests')
    for hashes in (expected['pcm_sha256'], report['pcm_sha256']):
        require(isinstance(hashes, list) and len(hashes) == len(spec['cases']), 'incomplete hashes')
        require(all(isinstance(h, str) and len(h) == 64 and set(h) <= set('0123456789abcdef')
                    for h in hashes), 'invalid digest')
    differences = []
    for i, case in enumerate(spec['cases']):
        actual = sha(read_pcm(candidate, case)[0])
        require(report['pcm_sha256'][i] == actual, f'PCM digest mismatch: {i}')
        if expected['pcm_sha256'][i] != actual:
            differences.append(dict(index=i, name=case['name'], rate=case['rate'],
                                    expected=expected['pcm_sha256'][i], actual=actual))
    return dict(exact=not differences, compared=len(spec['cases']), differences=differences)


def compare(left, right, spec):
    reports = []
    for folder in (left, right):
        require(json.loads((folder / 'plan.json').read_bytes()) == spec, 'different plan')
        report = json.loads((folder / 'report.json').read_bytes())
        require(report['passed'] == spec['required'], 'incomplete tests')
        require(len(report['pcm_sha256']) == len(spec['cases']), 'incomplete hashes')
        reports.append(report)
    differences = []
    for i, case in enumerate(spec['cases']):
        a, x = read_pcm(left, case)
        b, y = read_pcm(right, case)
        require(all(sha(data) == r['pcm_sha256'][i] for data, r in zip((a, b), reports)),
                f'PCM digest mismatch: {i}')
        if a != b:
            first = next(j for j, pair in enumerate(zip(a, b)) if pair[0] != pair[1])
            differences.append(dict(index=i, name=case['name'], first_frame=first // 8,
                                    channel='LR'[(first // 4) % 2],
                                    **diagnostics(x, y, case['rate'])))
    return dict(exact=not differences, compared=len(spec['cases']), differences=differences)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest='command', required=True)
    commands.add_parser('plan')
    commands.add_parser('run').add_argument('folder', type=Path)
    for name in ('compare', 'compare-hashes'):
        diff = commands.add_parser(name)
        diff.add_argument('reference', type=Path)
        diff.add_argument('candidate', type=Path)
    args = parser.parse_args()
    try:
        result = plan()
        if args.command == 'run':
            result = run(args.folder, result)
        elif args.command == 'compare':
            result = compare(args.reference, args.candidate, result)
        elif args.command == 'compare-hashes':
            result = compare_hashes(args.reference, args.candidate, result)
        print(json.dumps(result, indent=2, allow_nan=False))
        return 0 if result.get('exact', True) else 1
    except (ValueError, OSError, KeyError, TypeError, IndexError, subprocess.SubprocessError) as exc:
        print(f'Invalid verification: {exc}', file=sys.stderr)
        return 2


if __name__ == '__main__':
    sys.exit(main())
