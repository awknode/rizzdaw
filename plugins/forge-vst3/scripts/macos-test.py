"""Synthetic format and packaging tests. Never loads code or invokes Apple tools."""

import json
import os
from pathlib import Path
import plistlib
from struct import pack
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

PLUGIN = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PLUGIN.parents[1] / "scripts/macos"))
import distribute
import macho


ARM = (0x100000C, 0)
INTEL = (0x1000007, 3)


def thin(cpu=ARM, kind=6, platform=1, flags=15):
    strings = b"\0_GetPluginFactory\0_bundleEntry\0_bundleExit\0"
    symbols = b"".join(pack("<IBBHQ", strings.index(name), flags, 1, 0, 1)
                       for name in (b"_GetPluginFactory", b"_bundleEntry", b"_bundleExit"))
    return (pack("<8I", 0xFEEDFACF, *cpu, kind, 2, 48, 0, 0)
            + pack("<6I", 0x32, 24, platform, 0, 0, 0)
            + pack("<6I", 2, 24, 80, 3, 128, len(strings)) + symbols + strings)


def fat(second=INTEL, right=thin(INTEL), offset=512):
    return (pack(">II", 0xCAFEBABE, 2)
            + pack(">5I", *ARM, 256, len(thin()), 8)
            + pack(">5I", *second, offset, len(right), 8)).ljust(256, b"\0") + thin().ljust(256, b"\0") + right


class MacTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.module = self.root / "module"
        self.out = self.root / "output"
        self.notices = self.root / "notices"
        self.notices.write_text("blake3 1\nrustfft 6\nserde_json 1\nvst3 0\n")

    def package(self, data, arch, success=True):
        self.module.write_bytes(data)
        result = subprocess.run([sys.executable, "-B", PLUGIN / "package.py", "--macos", self.module,
                                 "--macos-arch", arch, "--third-party-notices", self.notices,
                                 "--output", self.out], capture_output=True,
                                env={**os.environ, "SOURCE_DATE_EPOCH": "1234567890"})
        self.assertEqual(result.returncode, 0 if success else 2, result.stderr)

    def test_bundle(self):
        self.package(fat(), "universal2")
        staging = self.out / "staging"
        bundle = staging / "Forge.vst3"
        self.assertEqual(distribute.preflight(bundle)["architecture"], "universal2")
        plist = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
        resources = bundle / "Contents/Resources"
        module = json.loads((resources / "moduleinfo.json").read_bytes())
        self.assertEqual(plist["CFBundleVersion"], module["Version"])
        self.assertEqual(plist["CFBundleShortVersionString"], module["Version"])
        self.assertEqual(module["Classes"][0]["CID"], "52495A5A464F52474553594E00000001")
        self.assertEqual((resources / "THIRD_PARTY_LICENSES.md").read_bytes(), self.notices.read_bytes())
        self.assertIn("~/Library/Audio/Plug-Ins/VST3/", (resources / "INSTALL.txt").read_text())
        manifest = (staging / "manifest.json").read_text()
        self.assertNotIn(str(self.root), manifest)
        self.assertEqual(set(json.loads(manifest)["modules"]["macos"]["slice_sha256"]), {"arm64", "x86_64"})
        with zipfile.ZipFile(self.out / "Forge-vst3.zip") as archive:
            mode = archive.getinfo("Forge.vst3/Contents/MacOS/Forge").external_attr >> 16
            self.assertEqual(mode, 0o755)
        files = [self.out / f"Forge-vst3.{ext}" for ext in ("zip", "tar.gz")]
        first = [p.read_bytes() for p in files]
        self.module.chmod(0o755)
        self.package(fat(), "universal2")
        self.assertEqual(first, [p.read_bytes() for p in files])
        self.package(thin(), "universal2", False)
        self.assertEqual(first, [p.read_bytes() for p in files])

    def test_invalid(self):
        for bad in (b"MZ", thin()[:72], thin()[:-2], thin(kind=2), thin(cpu=(7, 3)),
                    thin(platform=2), thin(flags=1), thin().replace(b"_bundleExit", b"_bad_symbol"),
                    fat()[:-1], fat(ARM, thin()), fat(right=thin()), fat(offset=256),
                    fat(right=thin(INTEL, 8)), fat(right=thin(INTEL, flags=1))):
            self.module.write_bytes(bad)
            with self.assertRaises(ValueError):
                macho.inspect(self.module, plugin=True)
        self.package(thin(INTEL, 8), "x86_64")
        self.package(thin(), "arm64")
        self.notices.write_text("incomplete")
        self.package(thin(), "arm64", False)

    @patch("macho.subprocess.run")
    def test_lipo(self, run):
        arm, intel = self.root / "arm", self.root / "intel"
        arm.write_bytes(thin())
        intel.write_bytes(thin(INTEL))
        with self.assertRaises(ValueError):
            macho.universal(intel, arm, self.module, plugin=True)
        run.assert_not_called()
        run.side_effect = lambda args, check: args[-1].write_bytes(fat())
        macho.universal(arm, intel, self.module, plugin=True)
        run.assert_called_once()
        intel.write_bytes(thin(INTEL, 8))
        with self.assertRaises(ValueError):
            macho.universal(arm, intel, self.module, plugin=True)

    @patch("distribute.run")
    def test_scope(self, run):
        distribute.sign(self.root / "Forge.vst3", "test.id", "-", self.root)
        self.assertNotIn("--timestamp", run.call_args_list[0].args)
        self.assertIn("-", run.call_args_list[0].args)
        self.assertIn("--verify", run.call_args_list[1].args)
        run.reset_mock()
        distribute.sign(self.root / "Studio.app", "test.id", "test", self.root)
        calls = [call.args for call in run.call_args_list if "--sign" in call.args]
        self.assertEqual(calls[0][-1].name, "rizzdaw-cli")
        self.assertNotIn("--entitlements", calls[0])
        self.assertEqual(plistlib.loads(calls[1][-2].read_bytes()), {"com.apple.security.device.audio-input": True})
        run.reset_mock()
        distribute.sign(self.root / "Forge.vst3", "test.id", "test", self.root)
        for call in run.call_args_list:
            self.assertNotIn("--entitlements", call.args)


if __name__ == "__main__":
    unittest.main()
