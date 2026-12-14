"""T-198 Linux snapshot experiment. Disposable inputs only; no CLI or MCP calls."""
import json
from pathlib import Path
import sys
import tempfile
import unittest

if __package__:
    from .test_workshop_review import ROOT, Refusal, bridge, capture, digest
else:
    from test_workshop_review import ROOT, Refusal, bridge, capture, digest


def review(base, song, revision, consume):
    def read():
        return capture(base / 'Workshop', song, revision)

    snapshot = read()
    consume(snapshot)
    if read() != snapshot:
        raise Refusal('changed')
    return 'ok'


@unittest.skipUnless(sys.platform == 'linux', 'Linux descriptor fixture')
class Snapshot(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.root = self.base / 'Workshop'
        (self.root / 'Audio').mkdir(parents=True)
        self.doc = json.loads((ROOT / 'tests/fixtures/projects/sample-v1.rizz.json').read_bytes())
        self.project = self.doc['project']
        self.project['tracks'][0]['devices'].pop()
        self.song = 'Song.rizz.json'
        for row, name in zip(self.project['media'], ('Kick.wav', 'Audio/Mute.wav')):
            data = name.encode() * 16
            (self.root / name).write_bytes(data)
            row.update(abs_path=name, rel_path=name, blake3=digest(data))
        self.save()

    def save(self):
        raw = bridge.encode(self.doc).encode()
        (self.root / self.song).write_bytes(raw)
        self.revision = digest(raw)

    def test_identical_leaf_replacement_at_publication(self):
        path = self.root / 'Audio/Mute.wav'
        other = self.base / 'new'
        other.write_bytes(path.read_bytes())
        with self.assertRaisesRegex(Refusal, 'changed'):
            review(self.base, self.song, self.revision, lambda _: other.replace(path))
        self.assertFalse(other.exists())


if __name__ == '__main__':
    unittest.main()
