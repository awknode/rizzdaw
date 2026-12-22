"""Interactive Linux run. See README.md for the approved receipt and UI steps."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import select
import shutil
import subprocess as sp
import sys
import tempfile
import time
import wave


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def digest(path):
    result = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            result.update(block)
    return result.hexdigest()


def guard(pin, binary):
    head = sp.check_output(['git', 'log', '-1', '--format=%H %T %P'], text=True).strip()
    changes = sp.check_output(['git', 'status', '--porcelain', '-uno'], text=True)
    print(Path.cwd(), head, 'tracked:', changes or 'clean', flush=True)
    require(not changes and head.split() == [pin['commit'], pin['tree'], pin.get('parent')],
            'Checkout drift')
    features = pin.get('features')
    require(isinstance(features, str) and sorted(features.split(',')) ==
            ['manifold-experimental', 'workspace-experimental'], 'Wrong Studio features')
    require(binary.is_file() and os.access(binary, os.X_OK), 'Missing Studio executable')
    require(digest(binary) == pin['sha256'], 'Studio digest mismatch')


def measure(path):
    with wave.open(str(path), 'rb') as wav:
        rate, frames = wav.getframerate(), wav.getnframes()
        require((wav.getnchannels(), wav.getsampwidth()) == (2, 3), 'Expected stereo PCM24')
        require(frames == 16 * rate, 'Expected eight bars at 120 BPM')
        data = wav.readframes(frames)
    require(len(data) == frames * 6, 'Truncated WAV')
    # Ignore PCM dither. Locate the first frame above -60 dBFS on either channel.
    peak, first = 0, None
    for pos in range(0, len(data), 3):
        value = abs(int.from_bytes(data[pos:pos + 3], 'little', signed=True))
        if first is None and value > 8388:
            first = pos // 6
        peak = max(peak, value)
    print(path.name, digest(path), rate, frames, 'peak', peak / 2**23, 'first', first)
    require(first is not None and peak < 8388607, 'Silent or full-scale output')
    return rate


def confirm_live(child, milestone, prompt):
    """A clean exit alone cannot establish that the new window was usable."""
    def check():
        status = child.poll()
        require(status is None,
                f'reopen pid={child.pid} exited {status} before {milestone} confirmation')

    check()
    print(f'{prompt} Type {milestone}: ', end='', flush=True)
    while not select.select([sys.stdin], [], [], 0.25)[0]:
        check()
    answer = sys.stdin.readline().strip()
    check()
    require(answer == milestone, 'Stopped')
    print('reopen', child.pid, milestone, 'monotonic_ns', time.monotonic_ns(), flush=True)


def delivery_files(delivery):
    sets = list(delivery.glob('Rune Stems *'))
    require(len(sets) == 1, 'Expected one delivery')
    files = sorted(sets[0].glob('*.wav'))
    require(len(files) == 3 and files[0].name.startswith('02 - ')
            and files[1].name.startswith('03 - ') and files[2].name == 'Master.wav',
            'Unexpected master/stem inventory')
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('receipt', type=Path)
    parser.add_argument('studio', type=Path)
    parser.add_argument('--commit', required=True, help='assigned full RE2 pin')
    args = parser.parse_args()
    pin = json.loads(args.receipt.read_text())
    require(pin['commit'] == args.commit and pin['target'] == 'linux-studio-non-test',
            'Wrong receipt')
    guard(pin, args.studio)
    require(os.environ.get('DISPLAY') or os.environ.get('WAYLAND_DISPLAY'), 'No desktop')
    require(os.environ.get('PULSE_SINK'), 'Select the dedicated virtual sink first')
    os.umask(0o077)
    root = Path(tempfile.mkdtemp(prefix='rw25-', dir='/tmp'))
    print('Receipt:', pin, '\nRun directory:', root, flush=True)
    exe = root / 'studio'
    shutil.copyfile(args.studio, exe)
    exe.chmod(0o500)
    # Welcome needs the demo beside the executable. Never open the checkout copy.
    archive = root / 'demo.tar'
    sp.run(['git', 'archive', '-o', archive, args.commit, 'examples/night-market'], check=True)
    sp.run(['tar', '-xf', archive, '-C', root], check=True)
    require((root / 'examples/night-market/Night Market.rizz.json').is_file(), 'Missing demo')
    env = {k: v for k, v in os.environ.items() if k in {
        'PATH', 'LANG', 'DISPLAY', 'WAYLAND_DISPLAY', 'XDG_RUNTIME_DIR', 'XAUTHORITY',
        'PULSE_SERVER', 'PULSE_SINK', 'PULSE_COOKIE', 'DBUS_SESSION_BUS_ADDRESS',
    }}
    for key in ('HOME', 'TMPDIR', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME',
                'XDG_STATE_HOME'):
        (root / key).mkdir()
        env[key] = str(root / key)
    project = root / 'Song.rizz'
    recovered = root / 'Recovered.rizz'
    delivery = root / 'delivery'
    delivery.mkdir()
    print('Save:', project, '\nSave As:', recovered, '\nMix + stems:', delivery)

    def launch(stage, *paths):
        guard(pin, exe)
        with (root / f'{stage}.log').open('xb') as log:
            start = time.monotonic_ns()
            child = sp.Popen([exe, *paths], cwd=root, env=env, stdout=log, stderr=sp.STDOUT)
        print(stage, 'cwd', root, 'argv', child.args, 'pid', child.pid,
              'spawn_monotonic_ns', start, flush=True)
        return child

    def finish(child, expected=0):
        status = child.wait()
        print('pid', child.pid, 'exit', status, 'observed_monotonic_ns', time.monotonic_ns(),
              flush=True)
        guard(pin, exe)
        require(status == expected, 'Unexpected Studio exit')

    child = launch('cold')
    require(input('After step 5 (manual save), type saved: ') == 'saved', 'Stopped')
    original = digest(project)
    previous = set(root.glob('Song.rizz.rune_*.rizz'))
    print('Original:', original, '\nMake the unsaved change in step 6 now.')
    while True:
        require(input('Enter to check for a new checkpoint, or q to stop: ') == '', 'Stopped')
        fresh = set(root.glob('Song.rizz.rune_*.rizz')) - previous
        if fresh:
            break
    for path in sorted(fresh):
        print(path.name, digest(path))
    require(input('Type crash to kill only this test child: ') == 'crash', 'Stopped')
    require(digest(project) == original and child.poll() is None, 'Changed source or child exited')
    child.kill()
    finish(child, -9)
    print('Step 7: recover, Save As, quit.')
    finish(launch('recovery'))
    require(digest(project) == original, 'Original changed on recovery')
    saved = digest(recovered)
    print('Step 8: verify reopened session and export.', saved)
    require(input('Release keys and buttons, end the recovery driver, then type reopen: ')
            == 'reopen', 'Stopped')
    require(not any(delivery.iterdir()), 'Delivery folder already in use')
    child = launch('reopen', recovered)
    try:
        confirm_live(child, 'opened', 'Verify the new window PID and recovered controls.')
        confirm_live(child, 'exported', 'Wait for Mix + stems completion. Keep Studio open.')
        files = delivery_files(delivery)
        print('Inventory present. Quit the reopened Studio now.', flush=True)
        status = child.wait()
    finally:
        print('reopen pid', child.pid, 'exit', child.poll(), 'observed_monotonic_ns',
              time.monotonic_ns(), flush=True)
        guard(pin, exe)
    require(status == 0, 'Unexpected Studio exit')
    require(digest(project) == original and digest(recovered) == saved, 'Project changed')
    require(delivery_files(delivery) == files, 'Delivery inventory changed during quit')
    require(len({measure(path) for path in files}) == 1, 'Rates differ')


if __name__ == '__main__':
    main()
