"""Run the published Forge consumer checks on a clean combined Linux checkout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys


LIVE = ('filter1.cutoff', 'filter2.cutoff', 'osc1.pos', 'osc2.pos',
        'osc1.level', 'osc2.level', 'glide.time')
PERFORMANCE = ('performance.wheel', 'performance.pressure', 'performance.bend',
               'performance.sustain', 'performance.all_notes_off', 'performance.all_sound_off')
ADAPTER = PERFORMANCE + ('programs.factory',)
MATRIX = (
    ('Wobble 1/8T', 60, 1.0, 48000),
    ('Floor Pillow', 36, 0.75, 44100),
    ('Copper Kite', 72, 0.5, 96000),
    ('Cloud Map', 60, 0.25, 88200),
    ('Rain Chain', 64, 0.9, 192000),
)
RUNTIME = {
    'continuous_reanchors_retain_the_original_segment_anchor',
    'tempo_change_reanchors_instead_of_extending_the_old_slope',
    'live_note_seed_half_tick_is_independent_of_anchor_splitting',
    'live_stream_is_sample_accurate_block_independent_and_jump_safe',
    'negative_preroll_positions_still_deliver_live_gates',
    'live_gates_crossing_project_zero_are_block_independent',
    'compiled_score_nodes_keep_their_plan_tempo_map',
    'unanchored_live_tick_preserves_native_rounding_order',
    'live_transport_anchor_integrates_tempo_changes',
    'live_note_seed_is_exact_and_independent_of_anchor_splitting',
    'live_note_seed_integrates_anchored_tempo_changes',
}
REQUIRED = {
    'factory_program_parameter_and_unit_info_expose_canonical_presets',
    'program_change_parameter_selects_factory_preset_off_audio',
    'automation_flush_preserves_mid_block_control_write_without_queued_point',
    'replacement_generation_never_receives_outgoing_automation_writeback',
    'editor_gesture_drives_rendered_osc1_pos_bit_exactly',
    'editor_host_queue_overrides_gesture_from_queued_point',
    'editor_binding_forwards_osc1_pos_gestures_to_host_handler',
    'editor_preset_selection_uses_canonical_patch_and_prepared_handoff',
    'external_pluginval_validation_when_configured',
    'plugin_half_tick_seed_survives_continuous_reanchor_blocks',
    'plugin_tempo_change_transport_matches_shared_runtime_bit_exactly',
    'factory_patch_expands_and_exposes_live_values',
    'genuine_forge_audio_note_on_tail_and_panic',
    'parameter_queue_drives_sample_accurate_sustain_and_panic',
    'zero_frame_bufferless_process_applies_zero_valued_panic',
    'unsorted_host_events_are_ordered_without_changing_same_sample_order',
    'same_sample_host_event_order_is_preserved',
    'distinct_note_ids_overlap_and_instances_are_independent',
    'sample_rate_changes_and_offline_mode_render_finite_forge_audio',
    'host_tempo_changes_tempo_synced_modulation',
    'processing_teardown_retires_held_notes_before_restart',
    'velocity_pitch_bend_work_and_voice_stealing_is_exercised',
    'preset_key_velocity_and_sample_rate_parity_matrix_is_bit_exact',
    'host_musical_position_anchors_tempo_synced_modulation',
    'prepared_handoff_is_applied_on_callback_and_retired_off_callback',
    'zero_frame_bufferless_process_flushes_parameter_queues',
    'stable_parameter_ids_are_append_only_and_unique',
    'factory_bus_mapping_and_parameter_contracts',
    'all_notes_off_releases_but_all_sound_off_panics',
    'session_state_is_self_contained_when_preset_reference_disappears',
    'actual_plugin_matches_shared_forge_node_bit_exactly',
    'sample_offset_cutoff_automation_matches_shared_runtime_bit_exactly',
    'host_project_position_matches_shared_transport_bit_exactly',
    'plugin_render_is_block_size_independent',
    'audio_callback_performs_no_heap_allocation_or_deallocation',
    'compiled_shared_object_loads_and_renders_through_host_abi',
    'rizzdaw_native_host_renders_actual_bundle',
    'session_state_round_trip_preserves_patch_and_parameters',
    'invalid_session_state_is_rejected_without_replacing_current_patch',
    'machine_readable_parity_report_covers_registry_presets_and_audio',
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def git(*args):
    return subprocess.check_output(['git', '--no-replace-objects', *args], text=True).strip()


def validate_external(validation, target, validator):
    for name in ('embedded_vst3_host_harness', 'actual_dynamic_shared_object',
                 'rizzdaw_native_vst3_host'):
        row = validation[name]
        require(row['classification'] == 'compiled_coverage' and
                row['status'] == 'compiled_coverage_present', f'Missing Linux harness: {name}')
    observed = validation['pluginval']
    require(isinstance(observed, dict) and validation['independent_external_host'] == observed,
            'Missing independent validation receipt')
    bundle = target / 'Forge.vst3'
    binary = bundle / 'Contents/x86_64-linux/Forge.so'
    expected = dict(status='passed', classification='independently_observed_pass',
                    strictness_level=5, skip_gui_tests=True, success_marker=True, exit_code=0,
                    executable=str(validator), validated_bundle=str(bundle),
                    validated_binary=str(binary), validated_binary_len=binary.stat().st_size,
                    log_file=str(target / 'pluginval/forge-pluginval.log'))
    for key, value in expected.items():
        require(type(observed[key]) is type(value) and observed[key] == value,
                f'Unexpected pluginval {key}: {observed[key]!r}')
    # Match the adapter's pre-validation fingerprint to the final staged module.
    # The receipt also records SHA-256 and compares the actual loader binaries.
    fingerprint = 0xcbf29ce484222325
    for byte in binary.read_bytes():
        fingerprint = ((fingerprint ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    require(observed['validated_binary_fnv1a64'] == f'{fingerprint:016x}',
            'Validator saw different module bytes')


def validate_report(report, revision):
    require(report['schema_version'] == 1 and report['status'] == 'initial_m1_evidence_incomplete_m3',
            'Review new report schema or coverage level')
    require(report['working_tree_dirty'] is False and
            report['source_commit'] == report['forge_runtime']['revision'] == revision,
            'Report does not describe this clean combined revision')
    registry = report['registry']
    for section in ('forge_runtime', 'registry', 'presets'):
        require(re.fullmatch('[0-9a-f]{16}', report[section]['fingerprint']), section)
    require(registry['count'] == 394 and report['presets']['count'] == 128,
            'Review descriptor or preset inventory change')
    programs = report['presets']['program_list']
    require(report['presets']['factory_default'] == 'Wobble 1/8T' and
            programs['interface'] == 'IUnitInfo' and programs['immutable'] is True and
            programs['parameter_host_id'] == '0x46470107' and
            programs['selection_model'] == ('control-thread prepared patch replacement; '
                                            'processor automation points ignored'),
            'Review factory program binding or selection semantics')
    audio = report['audio_comparisons']
    require(any(row['name'] == 'factory_wobble_live_note_48k' and row['frames'] == 512
                and (row['preset'], row['key'], row['velocity'], row['sample_rate']) == MATRIX[0]
                for row in audio), 'Missing factory comparison')
    require(len({row['name'] for row in audio}) == len(audio), 'Duplicate comparison name')
    for preset, key, velocity, rate in MATRIX:
        # JSON represents the f32 velocity as a decimal. The audio check remains exact.
        require(any((row['preset'], row['key'], row['sample_rate'], row['frames']) ==
                    (preset, key, rate, 256) and abs(row['velocity'] - velocity) < 1e-7
                    for row in audio), f'Missing preset comparison: {preset} at {rate}')
    require(all(row['passed'] is True and row['comparison'] == 'bitwise stereo f32'
                and row['max_abs_difference'] == 0 for row in audio), 'Audio mismatch')
    supported = report['supported_parameters']
    unsupported = report['unsupported_parameters']
    require(len(unsupported) == registry['unsupported_count'] and
            len(supported['canonical']) == registry['supported_count'] and
            len(unsupported) + len(LIVE) == registry['count'] and
            len({row['key'] for row in unsupported} | set(LIVE)) == registry['count'] and
            all(row['status'] == 'unsupported' and row['reason'] for row in unsupported),
            'Unaccounted or duplicate registry entries')
    for group, keys, start in [('canonical', LIVE, 0x46470001), ('adapter', ADAPTER, 0x46470101)]:
        expected = {f'0x{start + i:08x}': key for i, key in enumerate(keys)}
        rows = supported[group]
        actual = {row['host_id']: row['key'] for row in rows if row['status'] == 'active'}
        require(actual == expected and len(rows) == len(expected),
                f'{group} host IDs: expected {expected}, reported {actual}')


def verify_suite(text, *, runtime=False):
    prefix = 'forge_node::tests' if runtime else 'tests'
    required = RUNTIME if runtime else REQUIRED
    passed = re.findall(rf'^test {prefix}::(\w+) \.\.\. ok$', text, re.M)
    require(len(set(passed)) == len(passed) and required <= set(passed),
            f'Incomplete {prefix} suite: {len(passed)} tests, missing {sorted(required-set(passed))}')
    # Only the engine command selects a subset (the ForgeNode module).
    filtered = r'\d+' if runtime else '0'
    require(re.search(rf'^test result: ok\. {len(passed)} passed; 0 failed; 0 ignored; '
                      rf'0 measured; {filtered} filtered out;', text, re.M),
            f'Skipped or filtered {prefix} tests')
    return len(passed)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('native', help='Full native commit included in HEAD')
    parser.add_argument('plugin', help='Full reviewed plugin commit included in HEAD')
    parser.add_argument('output', type=Path, help='New evidence directory outside checkout')
    args = parser.parse_args()
    root = Path.cwd()
    plugin = root / 'plugins/forge-vst3'
    target = plugin / 'target'
    out = args.output.resolve()
    require(sys.platform == 'linux' and platform.machine() == 'x86_64', 'Linux x86_64 required')
    require(Path(git('rev-parse', '--show-toplevel')) == root and not git('status', '--porcelain'),
            'Run from the root of a clean combined checkout')
    require(not out.is_relative_to(root), 'Evidence must be outside the checkout')
    require(not target.exists() and not target.is_symlink(), 'Use a fresh plugin target')
    head = git('rev-parse', 'HEAD')
    for pin in (args.native, args.plugin):
        require(re.fullmatch('[0-9a-f]{40}', pin), 'Expected a full commit ID')
        git('merge-base', '--is-ancestor', pin, head)
    git('diff', '--exit-code', args.plugin, head, '--', 'plugins/forge-vst3')
    require((plugin / 'Cargo.lock').is_file(), 'No locked plugin suite')
    out.mkdir()
    env = {key: val for key, val in os.environ.items()
           if not key.startswith(('CLAP_', 'VST', 'RIZZ_', 'RUST_TEST_', 'CARGO_BUILD_TARGET'))}
    env['RUST_TEST_THREADS'] = '1'
    evidence = dict(native=args.native, plugin=args.plugin, combined=head,
                    tree=git('rev-parse', 'HEAD^{tree}'), platform=platform.platform(),
                    compiler=subprocess.check_output(['rustc', '-Vv'], text=True),
                    lock=digest(plugin / 'Cargo.lock'), checker=digest(Path(__file__)), steps=[])

    def run(folder, label, command):
        path = out / (label + '.log')
        with path.open('xb') as log:
            process = subprocess.run(command.split(), cwd=folder, env=env,
                                     stdout=log, stderr=subprocess.STDOUT, timeout=2700)
        evidence['steps'].append(dict(name=label, command=command, code=process.returncode,
                                      sha256=digest(path)))
        require(process.returncode == 0, f'{label} failed: {path}')
        return path.read_text()

    try:
        # Without this setting the plugin test returns early and Cargo still counts a pass.
        validator = Path(env.get('FORGE_PLUGINVAL', ''))
        require(validator.is_absolute() and validator.is_file() and os.access(validator, os.X_OK),
                'Set FORGE_PLUGINVAL to an absolute path to the trusted pluginval executable')
        evidence['validator'] = digest(validator)
        vm = run(root, 'editor', 'cargo test --locked -p rizz-vm --no-default-features --lib forge')
        require(re.search(r'test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;', vm),
                'Missing headless editor checks')
        runtime = run(root, 'runtime', 'cargo test --locked -p rizz-engine --lib forge_node::tests::')
        evidence['runtime_passed'] = verify_suite(runtime, runtime=True)
        # Keep both nested Cargo builds and loaders on the same fresh target.
        env['CARGO_TARGET_DIR'] = str(target)
        text = run(plugin, 'plugin', 'cargo test --locked')
        evidence['plugin_passed'] = verify_suite(text)
        require(digest(validator) == evidence['validator'], 'Validator changed during tests')
        validation_log = target / 'pluginval/forge-pluginval.log'
        require(validation_log.is_file() and validation_log.stat().st_size,
                'Missing external validation log')
        shutil.copyfile(validation_log, out / validation_log.name)
        evidence['validation_log'] = digest(validation_log)
        report = target / 'forge-parity-report.json'
        shutil.copyfile(report, out / report.name)
        evidence['report'] = digest(report)
        evidence['module'] = digest(target / 'debug/libforge_vst3.so')
        require(digest(target / 'Forge.vst3/Contents/x86_64-linux/Forge.so') == evidence['module'],
                'Host tested a different module')
        require(git('rev-parse', 'HEAD') == head and not git('status', '--porcelain'),
                'Combined source changed during tests')
        data = json.loads(report.read_text())
        evidence['coverage'] = data['status']
        validate_report(data, head)
        validate_external(data['compatibility_results'], target, validator)
        evidence['consumer_checks'] = 'passed'
    except Exception as error:
        evidence.update(consumer_checks='failed', error=str(error))
        raise
    finally:
        (out / 'receipt.json').write_text(json.dumps(evidence, indent=2) + '\n')
    print(f"{head}: {evidence['plugin_passed']} plugin tests; coverage {data['status']}")


if __name__ == '__main__':
    main()
