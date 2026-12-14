"""T-198: saved-project workshop fixtures only. No CLI or tool registration."""
import hashlib
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('bridge', ROOT / 'scripts/rizz-mcp.py')
bridge = importlib.util.module_from_spec(spec)
with patch('sys.stdout'), patch('sys.stderr'):  # Don't reconfigure the test runner.
    spec.loader.exec_module(bridge)


class Refusal(ValueError):
    pass


def digest(data):
    return hashlib.sha256(data).hexdigest()


def capture(root, song, revision):
    path = bridge.workshop_path(root, song, bridge.project_name)
    if not path or not bridge.ordinary(path):
        raise Refusal('project')
    data = path.read_bytes()
    if digest(data) != revision:
        raise Refusal('stale')
    return data


class Workshop(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name) / 'Workshop'
        self.root.mkdir()
        self.song = self.root / 'Demo.rizz.json'
        self.doc = json.loads((ROOT / 'tests/fixtures/projects/sample-v1.rizz.json').read_bytes())
        self.project = self.doc['project']
        self.plugin = self.project['tracks'][0]['devices'].pop()
        self.media = self.project['media']
        for item, name in zip(self.media, ('Kick.wav', 'Pads.wav')):
            data = b'fixture:' + name.encode()
            (self.root / name).write_bytes(data)
            item.update(rel_path=name, abs_path=name, blake3=digest(data))
        self.save()

    def save(self):
        data = bridge.encode(self.doc).encode()
        self.song.write_bytes(data)
        self.revision = digest(data)

    def snapshot(self):
        return capture(self.root, self.song.relative_to(self.root).as_posix(), self.revision)

    def test_even_unused_absolute_fallback_refused(self):
        self.project['tracks'][1]['clips'].clear()
        self.media[1]['abs_path'] = str(self.root.parent / 'Pads.wav')
        self.save()
        with self.assertRaisesRegex(Refusal, 'path'):
            self.snapshot()


if __name__ == '__main__':
    unittest.main()
