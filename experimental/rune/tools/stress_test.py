"""Run with python3 -B experimental/rune/tools/stress_test.py."""

import json
from pathlib import Path
import tempfile
import unittest
from uuid import UUID
import wave

import stress


class Fixtures(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_project_and_audio(self):
        source = json.loads((stress.SOURCE / "Afterglow.rizz.json").read_bytes())
        output = self.root / "suite"
        paths = stress.generate(output)
        expected = [(8, 64), (32, 256), (64, 512), (128, 1024), (128, 10000)]
        self.assertEqual([p.name for p in paths], [f"stress-{t}-{c}.rizz.json" for t, c in expected])
        media = {m["id"]: m for m in source["project"]["media"]}
        for item in media.values():
            path = output / item["rel_path"]
            self.assertEqual(path.parent, output)
            self.assertEqual(path.read_bytes(), (stress.SOURCE / path.name).read_bytes())
            with wave.open(str(path)) as audio:
                self.assertEqual(audio.getnframes(), item["frames"])
                self.assertEqual(audio.getframerate(), 48000)

        ids = {UUID(key) for key in media}
        for path, (rows, total) in zip(paths, expected):
            doc = json.loads(path.read_bytes())
            self.assertEqual(doc["rizz"], "project")
            self.assertEqual(doc["schema_version"], 1)
            project = doc["project"]
            self.assertEqual(project.keys(), source["project"].keys())
            self.assertEqual(project["media"], source["project"]["media"])
            tracks = project["tracks"]
            self.assertEqual(len(tracks), rows)
            counts = [len(track["clips"]) for track in tracks]
            self.assertEqual(sum(counts), total)
            self.assertEqual(counts, [79] * 16 + [78] * 112 if total == 10000 else [8] * rows)
            self.assertEqual(project["loop"]["end_ticks"], max(counts) * 3840)
            before = len(ids)
            ids.add(UUID(project["id"]))
            for row, track in enumerate(tracks):
                original = source["project"]["tracks"][row % 4]
                ids.add(UUID(track["id"]))
                for bar, clip in enumerate(track["clips"]):
                    ids.add(UUID(clip["id"]))
                    self.assertEqual(clip["start_ticks"], bar * 3840)
                    self.assertEqual(clip["length_ticks"], 3840)
                    self.assertEqual(clip["media"], original["clips"][0]["media"])
                    frames = media[clip["media"]]["frames"]
                    offset = clip["source_offset_frames"]
                    self.assertEqual(offset, bar * 96000 % frames)
                    self.assertLessEqual(offset + 96000, frames)
            self.assertEqual(len(ids) - before, 1 + rows + total)

    def test_byte_identical_in_different_directories(self):
        first = stress.generate(self.root / "one")
        second = stress.generate(self.root / "two")
        for a, b in zip(first, second):
            self.assertEqual(a.read_bytes(), b.read_bytes())

    def test_refuses_existing_output(self):
        existing = self.root / "break.wav"
        existing.write_bytes(b"keep")
        for path in (self.root, existing):
            with self.assertRaises(FileExistsError):
                stress.generate(path)
        self.assertEqual(list(self.root.iterdir()), [existing])
        self.assertEqual(existing.read_bytes(), b"keep")


if __name__ == "__main__":
    unittest.main()
