"""T-198: Linux experiment with one disposable, offline report child."""

import os
from pathlib import Path
import selectors
import signal
import subprocess
import sys
import tempfile
import time
import unittest


ROOT = Path(__file__).resolve().parents[1]
LIMIT = 1 << 20


def worker(mode):
    samples = Path('input').read_bytes()
    report = b'{"frames":%d}\n' % len(samples)
    out, err = sys.stdout.buffer, sys.stderr.buffer
    if mode == 'full_report':
        report = report.rjust(1048576)
    if mode in ('overflow', 'stderr_overflow'):
        stream = out if mode == 'overflow' else err
        stream.write(b' ' * (1048576 + 1))
        stream.flush()
        time.sleep(5)
    if mode in ('exact', 'exact_fail', 'combined_overflow'):
        err.write(b'x' * (1048576 - len(report)))
        err.flush()
    if mode == 'late':
        out.write(report[:1])
        out.flush()
        time.sleep(5)
        report = report[1:]
    if mode == 'trickle':
        # A sliding one-second timeout would allow the entire report through.
        for _ in range(80):
            out.write(b' ')
            out.flush()
            time.sleep(0.05)
    out.write(report)
    out.flush()
    if mode == 'combined_overflow':
        err.write(b'!')
        err.flush()
        time.sleep(5)
    if mode in ('stderr_overflow', 'exact_fail'):
        sys.exit(7)
    if mode == 'fail':
        err.write(b'private diagnostic')
        sys.exit(7)
    if mode == 'closed':
        os.close(1)
        os.close(2)
        time.sleep(5)


def collect(child, deadline, cancelled):
    out = bytearray()
    remaining = LIMIT
    with selectors.DefaultSelector() as pipes:
        pipes.register(child.stdout, selectors.EVENT_READ)
        pipes.register(child.stderr, selectors.EVENT_READ)
        while True:
            # EOF is not a successful exit. Keep the same deadline while waiting
            # for exit, and drain both pipes even if the child has already exited.
            finished = not pipes.get_map() and child.poll() is not None
            if cancelled(len(out)):
                return 'cancelled', None
            left = deadline - time.monotonic()
            if left <= 0:
                return 'timeout', None
            if finished:
                if child.returncode:
                    return 'failed', None
                return 'ok', bytes(out)
            for key, _ in pipes.select(min(left, 0.01)):
                # Probe at most one byte past the shared budget, never retain it.
                chunk = os.read(key.fd, min(16384, remaining + 1))
                if not chunk:
                    pipes.unregister(key.fileobj)
                    continue
                if len(chunk) > remaining:
                    return 'too_large', None
                remaining -= len(chunk)
                if key.fileobj is child.stdout:
                    out.extend(chunk)


def run_worker(folder, mode, timeout, cancelled):
    argv = [sys.executable, '-I', '-S', '-B', str(Path(__file__).resolve()),
            '--worker', mode]
    deadline = time.monotonic() + min(timeout, 30)
    child = subprocess.Popen(argv, cwd=folder, env={}, stdin=subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    with child.stdout, child.stderr:
        try:
            result = collect(child, deadline, cancelled)
        finally:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=1)
    return child, result


@unittest.skipUnless(sys.platform == 'linux', 'Linux process and pipe checks')
class ReviewTimeout(unittest.TestCase):
    def exercise(self, mode, status, code, reply=None, *, timeout=2, cancel=False):
        received = 0

        def cancelled(count):
            nonlocal received, last_progress
            if count > received:
                last_progress = time.monotonic()
                received = count
            return cancel and count > 0

        with tempfile.TemporaryDirectory(dir=ROOT) as folder:
            source = Path(folder, 'input')
            source.write_bytes(b'\0\x01\x02\x03')
            source.chmod(0o400)
            before = source.stat()
            start = last_progress = time.monotonic()
            child, result = run_worker(folder, mode, timeout, cancelled)
            end = time.monotonic()
            elapsed = end - start
            with self.assertRaises(ChildProcessError):
                os.waitpid(child.pid, os.WNOHANG)
            self.assertTrue(child.stdout.closed and child.stderr.closed)
            self.assertEqual(list(Path(folder).iterdir()), [source])
            self.assertEqual(source.read_bytes(), b'\0\x01\x02\x03')
            self.assertEqual(source.stat().st_ctime_ns, before.st_ctime_ns)
            self.assertEqual(result, (status, reply))
            self.assertEqual(child.returncode, code)
            self.assertLess(elapsed, timeout + 1)
            if status == 'timeout':
                self.assertGreaterEqual(elapsed, timeout)
            if mode == 'trickle':
                # Even including reap time, a full idle interval never elapsed
                # after the last observed byte. Pipe reads may coalesce writes.
                self.assertLess(end - last_progress, timeout)
            if cancel:
                self.assertLess(elapsed, timeout)
        self.assertFalse(Path(folder).exists())
        return received

    def test_success(self):
        self.exercise('ok', 'ok', 0, b'{"frames":4}\n')

    def test_failure_discards_complete_report_and_diagnostic(self):
        self.assertEqual(self.exercise('fail', 'failed', 7), 13)

    def test_timeout_before_late_reply(self):
        self.assertEqual(self.exercise('late', 'timeout', -signal.SIGKILL, timeout=0.5), 1)

    def test_progress_does_not_extend_total_deadline(self):
        received = self.exercise('trickle', 'timeout', -signal.SIGKILL, timeout=1)
        self.assertGreaterEqual(received, 2)

    def test_timeout_after_report_and_pipe_eof(self):
        self.assertEqual(self.exercise('closed', 'timeout', -signal.SIGKILL, timeout=0.5), 13)

    def test_cancel_in_flight(self):
        self.assertEqual(self.exercise('late', 'cancelled', -signal.SIGKILL, cancel=True), 1)

    def test_full_stdout_including_newline(self):
        self.exercise('full_report', 'ok', 0, b' ' * 1048563 + b'{"frames":4}\n')

    def test_exact_shared_budget(self):
        self.exercise('exact', 'ok', 0, b'{"frames":4}\n')
        self.exercise('exact_fail', 'failed', 7)

    def test_overflow_before_exit(self):
        for mode in ('overflow', 'stderr_overflow', 'combined_overflow'):
            with self.subTest(mode=mode):
                self.exercise(mode, 'too_large', -signal.SIGKILL)


if __name__ == '__main__':
    if sys.argv[1:2] == ['--worker']:
        worker(sys.argv[2])
    else:
        unittest.main()
