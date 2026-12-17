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
MATRIX = (
    ('Wobble 1/8T', 60, 1.0, 48000),
    ('Floor Pillow', 36, 0.75, 44100),
    ('Copper Kite', 72, 0.5, 96000),
    ('Cloud Map', 60, 0.25, 88200),
    ('Rain Chain', 64, 0.9, 192000),
)
REQUIRED = {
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
    audio = report['audio_comparisons']
    require(any(row['name'] == 'factory_wobble_live_note_48k' and row['frames'] == 512
                and row['sample_rate'] == 48000 for row in audio), 'Missing factory comparison')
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
    for group, keys, start in [('canonical', LIVE, 0x46470001), ('adapter', PERFORMANCE, 0x46470101)]:
        expected = {f'0x{start + i:08x}': key for i, key in enumerate(keys)}
        rows = supported[group]
        actual = {row['host_id']: row['key'] for row in rows if row['status'] == 'active'}
        require(actual == expected and len(rows) == len(expected),
                f'{group} host IDs: expected {expected}, reported {actual}')


def verify_suite(text):
    passed = re.findall(r'^test tests::(\w+) \.\.\. ok$', text, re.M)
    require(len(set(passed)) == len(passed) >= 28 and REQUIRED <= set(passed),
            f'Incomplete plugin suite: {len(passed)} tests, missing {sorted(REQUIRED-set(passed))}')
    require(f'test result: ok. {len(passed)} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;' in text,
            'Skipped or filtered plugin tests')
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
        vm = run(root, 'editor', 'cargo test --locked -p rizz-vm --no-default-features --lib forge')
        require(re.search(r'test result: ok\. [1-9]\d* passed; 0 failed; 0 ignored;', vm),
                'Missing headless editor checks')
        # The embedded host invokes cargo build and loads a module under this exact path.
        env['CARGO_TARGET_DIR'] = str(target)
        text = run(plugin, 'plugin', 'cargo test --locked')
        evidence['plugin_passed'] = verify_suite(text)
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
        evidence['consumer_checks'] = 'passed'
    except Exception as error:
        evidence.update(consumer_checks='failed', error=str(error))
        raise
    finally:
        (out / 'receipt.json').write_text(json.dumps(evidence, indent=2) + '\n')
    print(f"{head}: {evidence['plugin_passed']} plugin tests; coverage {data['status']}")


if __name__ == '__main__':
    main()
