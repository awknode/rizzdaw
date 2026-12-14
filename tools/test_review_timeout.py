"""T-198: Linux experiment with one disposable, offline report child."""

import os
from pathlib import Path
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
    if mode == 'overflow':
        sys.stdout.buffer.write(b' ' * (1048576 + 1))
        sys.stdout.buffer.flush()
        time.sleep(5)
    sys.stdout.buffer.write(report)


def collect(child, timeout):
    try:
        out, err = child.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        return 'timeout', None
    if len(out) + len(err) > LIMIT:
        return 'too_large', None
    return 'ok', out


@unittest.skipUnless(sys.platform == 'linux', 'Linux process and pipe checks')
class ReviewTimeout(unittest.TestCase):
    def exercise(self, mode, status, code, reply=None, timeout=1):
        with tempfile.TemporaryDirectory(dir=ROOT) as folder:
            source = Path(folder, 'input')
            source.write_bytes(b'\0\x01\x02\x03')
            source.chmod(0o400)
            before = source.stat()
            argv = [sys.executable, '-I', '-S', '-B', str(Path(__file__).resolve()),
                    '--worker', mode]
            with subprocess.Popen(argv, cwd=folder, env={}, stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
                try:
                    result = collect(child, timeout)
                finally:
                    if child.poll() is None:
                        child.kill()
                    child.wait(timeout=1)
            with self.assertRaises(ChildProcessError):
                os.waitpid(child.pid, os.WNOHANG)
            self.assertEqual(list(Path(folder).iterdir()), [source])
            self.assertEqual(source.read_bytes(), b'\0\x01\x02\x03')
            self.assertEqual(source.stat().st_ctime_ns, before.st_ctime_ns)
            self.assertEqual(result, (status, reply))
            self.assertEqual(child.returncode, code)

    def test_success(self):
        self.exercise('ok', 'ok', 0, b'{"frames":4}\n')

    def test_overflow_before_exit(self):
        self.exercise('overflow', 'too_large', -signal.SIGKILL)


if __name__ == '__main__':
    if sys.argv[1:2] == ['--worker']:
        worker(sys.argv[2])
    else:
        unittest.main()
