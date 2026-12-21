"""Cross-platform layout smoke test. The binaries here are synthetic."""

import json
from pathlib import Path
import plistlib
import struct
import subprocess
import sys
import tempfile
import unittest


class StudioBundle(unittest.TestCase):
    def test_staging(self):
        with tempfile.TemporaryDirectory() as tmp:
            stage = Path(tmp)
            script = Path(__file__).resolve().with_name("studio_macos.py")
            command = [sys.executable, str(script), "--studio", "studio", "--cli", "cli",
                       "--output", "Audio 🎹.app", "--minimum", "14.0"]
            app = stage / "Audio 🎹.app"
            (stage / "studio").write_bytes(b"\xcf\xfa\xed\xfeGUI")
            (stage / "cli").write_bytes(b"\x7fELF")
            result = subprocess.run(command, cwd=stage, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(app.exists())
            (stage / "cli").write_bytes(b"\xca\xfe\xba\xbeCLI")
            subprocess.run(command, cwd=stage, check=True)
            contents = app / "Contents"
            info = plistlib.loads((contents / "Info.plist").read_bytes())
            self.assertEqual(info["CFBundlePackageType"], "APPL")
            self.assertEqual(info["LSMinimumSystemVersion"], "14.0")
            self.assertIn("microphone", info["NSMicrophoneUsageDescription"])
            for name, src in [(info["CFBundleExecutable"], "studio"), ("rizzdaw-cli", "cli")]:
                exe = contents / "MacOS" / name
                self.assertEqual(exe.read_bytes(), (stage / src).read_bytes())
                self.assertTrue(exe.stat().st_mode & 0o111)
            resources = contents / "Resources"
            icns = (resources / info["CFBundleIconFile"]).read_bytes()
            self.assertEqual(struct.unpack_from(">4sI", icns), (b"icns", len(icns)))
            self.assertIn(b"ic10", icns)
            examples = resources / "examples"
            for relative in ("night-market/Night Market.rizz.json", "afterglow/Afterglow-Mix.rizz.json"):
                project = examples / relative
                for media in json.loads(project.read_bytes())["project"]["media"]:
                    self.assertTrue((project.parent / media["rel_path"]).is_file())
            self.assertEqual(len(list(examples.rglob("*.wav"))), 42)
            self.assertFalse(list(examples.rglob("*.py")))
            result = subprocess.run(command, cwd=stage, capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertTrue((contents / "Info.plist").exists())


if __name__ == "__main__":
    unittest.main()
