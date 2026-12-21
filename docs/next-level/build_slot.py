#!/usr/bin/env python3
"""Run a batch of Linux checks in one temporary, worktree-private Cargo target.

From any Next Level worktree, use the integration checkout's copy:
  python3 ../nl1/docs/next-level/build_slot.py --quick cargo check --locked -p rizz-dsp
  python3 ../nl1/docs/next-level/build_slot.py bash scripts/check-linux.sh
"""
import fcntl
import os
from pathlib import Path
import signal
import shutil
import subprocess
import sys
import tempfile

GIB = 1024 ** 3
RESERVE = 4 * GIB
BUILD = 7 * GIB
QUICK = 2 * GIB
CACHE = 3 * GIB


def enable_cache(env, pool):
    # Optional local installation, never a downloaded tool from the task tree.
    cache = pool / 'tools/usr/bin/sccache'
    if (not os.access(cache, os.X_OK) or 'RUSTC_WRAPPER' in env or
            'NL_UNCACHED' in env or any(k.startswith('SCCACHE_') for k in env)):
        return
    env.update(RUSTC_WRAPPER=str(Path(__file__).resolve().with_name('cache_registry.sh')),
               NL_SCCACHE=str(cache), SCCACHE_SERVER_UDS=str(pool / 'cache.sock'),
               SCCACHE_DIR=str(pool / 'cache'), SCCACHE_CACHE_SIZE='3G',
               SCCACHE_IDLE_TIMEOUT='600')


def supervise(command, env, disk):
    def interrupted(number, _frame):
        raise SystemExit(128 + number)

    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGHUP, interrupted)
    child = subprocess.Popen(command, env=env, start_new_session=True)
    try:
        while True:
            try:
                return child.wait(timeout=2)
            except subprocess.TimeoutExpired:
                if shutil.disk_usage(disk).free < RESERVE:
                    sys.exit('Stopping this build: disk below the 4 GiB reserve')
    finally:
        if child.poll() is None:
            try:
                os.killpg(child.pid, signal.SIGTERM)
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(child.pid, signal.SIGKILL)
                child.wait()
            except ProcessLookupError:
                child.wait()


def run(command):
    quick = command[:1] == ['--quick']
    if quick:
        command = command[1:]
    if not command:
        sys.exit('Supply a command to run in a private target')
    root = Path(subprocess.check_output(['git', 'rev-parse', '--show-toplevel'],
                                        text=True).strip()).resolve()
    common = Path(subprocess.check_output(['git', 'rev-parse', '--git-common-dir'],
                                          text=True).strip()).resolve()
    # Every linked checkout sees this same lock. Never clean another checkout.
    pool = common.parent.parent / 'rizzdaw-target' / 'next-level'
    pool.mkdir(mode=0o700, parents=True, exist_ok=True)
    # Keep one CPU for the short queue. When disk is tight or there's only
    # one CPU, short commands take the same lock as the main build.
    cores = len(os.sched_getaffinity(0))
    parallel = RESERVE + BUILD + QUICK + CACHE
    separate = quick and cores > 1 and shutil.disk_usage(pool).free >= parallel
    with (pool / ('quick.lock' if separate else 'build.lock')).open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        free = shutil.disk_usage(pool).free
        required = parallel if separate else RESERVE + (QUICK if quick else BUILD)
        if free < required:
            sys.exit(f'Build deferred: {free/GIB:.1f} GiB free; need '
                     f'{required/GIB:.0f} GiB including reserve')
        with tempfile.TemporaryDirectory(dir=pool, prefix=f'nl-{root.name}-') as dest:
            env = os.environ.copy()
            env.pop('UPDATE_SNAPSHOTS', None)
            env.pop('DEEPSEEK_API_KEY', None)
            env['PATH'] = str(Path.home() / '.cargo/bin') + os.pathsep + env.get('PATH', '')
            jobs = 1 if quick else max(1, min(3, cores - 1))
            env.update(CARGO_TARGET_DIR=dest, CARGO_PROFILE_DEV_DEBUG='0',
                       CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS=str(jobs))
            if free >= parallel:
                enable_cache(env, pool)
            print(f'Build slot: {root.name}, {jobs} jobs, {free/GIB:.1f} GiB free', flush=True)
            return supervise(command, env, pool)


if __name__ == '__main__':
    sys.exit(run(sys.argv[1:]))
