"""Q3: exercise WASAPI priority handling in a disposable export of HEAD."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[1]
MSVC = 'x86_64-pc-windows-msvc'
TARGETS = (MSVC, 'x86_64-pc-windows-gnu')
STREAM_HASH = '0eaba9f10e5ef4181433b98acd91db9d8e517c6d5f1281d2bc9046cc00dc57b6'


def git(*args):
    return subprocess.check_output(['git', '--no-replace-objects', *args], cwd=ROOT, text=True).strip()


def prepare(tmp, pin):
    archive = tmp / 'snapshot.zip'
    git('archive', '--format=zip', '-o', str(archive), pin, 'Cargo.toml', 'Cargo.lock',
        'rust-toolchain.toml', 'vendor', 'apps', 'crates', 'test-support', 'tools/check-cpal.py',
        'tools/wasapi_priority', 'tools/wasapi_priority.py')
    src = tmp / 'src'
    with zipfile.ZipFile(archive) as export:
        export.extractall(src)
    if (src / 'tools/wasapi_priority.py').read_text(encoding='utf-8') != Path(__file__).read_text(encoding='utf-8'):
        raise ValueError('run the probe committed at HEAD')
    subprocess.run([sys.executable, '-B', 'tools/check-cpal.py'], cwd=src, check=True)
    vendor = src / 'vendor/cpal/src'
    stream = vendor / 'host/wasapi/stream.rs'
    if hashlib.sha256(stream.read_bytes()).hexdigest() != STREAM_HASH:
        raise ValueError('review the new priority implementation before instrumenting it')

    # Wrap only the two OS calls. Preserve the worker, error construction,
    # callback dispatch, registration lifetime and teardown under test.
    text = stream.read_text(encoding='utf-8')
    calls = {
        'mmcss': 'audio_thread_priority::promote_current_thread_to_real_time(period_frames, sample_rate)',
        'fallback': '''Threading::SetThreadPriority(
                thread_handle,
                Threading::THREAD_PRIORITY_TIME_CRITICAL,
            )''',
    }
    for name, call in calls.items():
        if text.count(call) != 1:
            raise ValueError('unexpected priority call: ' + name)
        text = text.replace(call, f'crate::priority_probe::{name}(|| {call})')
    stream.write_text(text, encoding='utf-8', newline='\n')
    with (vendor / 'lib.rs').open('a', encoding='utf-8', newline='\n') as f:
        f.write('\n#[cfg(all(windows, feature = "realtime"))]\npub mod priority_probe;\n')
    templates = src / 'tools/wasapi_priority'
    shutil.copyfile(templates / 'injection.rs', vendor / 'priority_probe.rs')
    shutil.copyfile(templates / 'worker.rs', src / 'crates/rizz-audio-io/tests/priority_probe.rs')
    return src


def exercise(binary, out, env):
    failed = []
    for direction in ('output', 'input'):
        for mode in ('normal', 'fallback', 'denied'):
            case = f'{direction}/{mode}'
            log = out / f'{direction}-{mode}.log'
            print(case, flush=True)
            settings = dict(env, RIZZ_PROBE_DIRECTION=direction, RIZZ_PROBE_MODE=mode)
            with log.open('xb') as f:
                try:
                    result = subprocess.run([binary, '--exact', 'priority_worker', '--ignored',
                                             '--nocapture', '--test-threads=1'], cwd=out, env=settings,
                                            stdout=f, stderr=subprocess.STDOUT, timeout=300)
                except subprocess.TimeoutExpired:
                    failed.append(case + ' timeout')
                    continue
            text = log.read_text(encoding='utf-8', errors='replace')
            print(text, flush=True)
            expected = f'verified {case} mmcss_attempts=155 fallbacks={0 if mode == "normal" else 155}'
            if result.returncode or expected not in text or '1 passed; 0 failed' not in text:
                failed.append(case)
    if failed:
        raise SystemExit('Failed priority probes: ' + ', '.join(failed))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('out', type=Path, help='new evidence directory')
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--check', choices=TARGETS, help='compile and lint only')
    group.add_argument('--live', action='store_true', help='use the default Windows output and safe input')
    args = parser.parse_args()
    if args.live and os.name != 'nt':
        parser.error('--live requires a native Windows MSVC host')
    pin = git('rev-parse', 'HEAD')
    out = args.out.resolve()
    out.mkdir(parents=True)
    (out / 'pin').write_text(pin + '\n', encoding='utf-8')
    scratch = Path(os.environ.get('CARGO_TARGET_DIR') or out).resolve()
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        tmp = Path(folder)
        src = prepare(tmp, pin)
        env = dict(os.environ, CARGO_TARGET_DIR=str(tmp / 'target'))
        options = ['--locked', '--target', args.check or MSVC, '-p', 'rizz-audio-io', '--test', 'priority_probe']
        cmd = ['cargo', 'clippy', *options, '--', '-D', 'warnings'] if args.check else [
            'cargo', 'test', *options, '--no-run', '--message-format=json']
        print(pin, *cmd, flush=True)
        with (out / 'build.log').open('xb') as f:
            result = subprocess.run(cmd, cwd=src, env=env, stdout=subprocess.PIPE, stderr=f)
        (out / 'build.stdout').write_bytes(result.stdout)
        if result.returncode:
            raise SystemExit(f'Build failed; see {out / "build.log"}')
        if args.live:
            records = map(json.loads, result.stdout.splitlines())
            executable, = [item['executable'] for item in records if item.get('executable')
                           and item['target']['name'] == 'priority_probe']
            exercise(executable, out, env)


if __name__ == '__main__':
    main()
