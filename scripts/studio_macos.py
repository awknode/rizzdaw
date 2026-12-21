"""Stage a local Studio.app from already built Mac binaries (Python 3.11+).

Run before signing. This does not notarize or produce a release archive.
"""

import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import struct
import tempfile
import tomllib
import zlib


ROOT = Path(__file__).resolve().parents[1]
NAME = "RizzDAW Studio"


def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))


def icon_png(n):
    # The repo's original procedural app icon, re-rasterized at each size.
    # See crates/rizz-ui/src/app_shell/detached.rs::app_icon.
    raw = bytearray()
    coords = [(i + 0.5) / n - 0.5 for i in range(n)]
    for dy in coords:
        raw.append(0)  # PNG filter: None
        red = int(30 + 150 * (0.5 - dy))
        for dx in coords:
            d = (dx * dx + dy * dy) ** 0.5
            alpha = int(255 * min(1, max(0, (0.46 - d) * 20)))
            raw.extend((red, int(185 + 55 * (0.5 - dx)), 225, alpha))
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def icon():
    entries = bytearray()
    for size, tags in [(16, [b"icp4"]), (32, [b"icp5", b"ic11"]), (64, [b"ic12"]),
                       (128, [b"ic07"]), (256, [b"ic08", b"ic13"]),
                       (512, [b"ic09", b"ic14"]), (1024, [b"ic10"])]:
        png = icon_png(size)
        for tag in tags:
            entries.extend(struct.pack(">4sI", tag, len(png) + 8) + png)
    return struct.pack(">4sI", b"icns", len(entries) + 8) + entries


def copy_demo(resources, folder, filename, expected_wavs):
    source = ROOT / "examples" / folder
    dest = resources / "examples" / folder
    dest.mkdir(parents=True)
    # Only the referenced WAVs, never local renders, backups or peak caches.
    project = json.loads((source / filename).read_bytes())
    wavs = {entry["rel_path"] for entry in project["project"]["media"]}
    if len(wavs) != expected_wavs:
        raise ValueError(f"Unexpected media list in {filename}")
    for wav in wavs:
        if Path(wav).name != wav or not wav.endswith(".wav"):
            raise ValueError(f"Invalid demo path {wav!r}")
        with (source / wav).open("rb") as f:
            if f.read(4) != b"RIFF":
                raise ValueError(f"Missing WAV data in {wav}")
        shutil.copyfile(source / wav, dest / wav)
    for file in (filename, "README.md"):
        shutil.copyfile(source / file, dest / file)


def package(studio, cli, output, minimum):
    if output.suffix != ".app" or output.exists() or output.is_symlink():
        raise ValueError(f"Choose a new .app path: {output}")
    version = tomllib.loads((ROOT / "experimental/rune/Cargo.toml").read_text("utf-8"))["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+(\.\d+)?", minimum):
        raise ValueError("Expected a numeric macOS deployment target")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        app = Path(tmp) / output.name
        contents = app / "Contents"
        binaries = contents / "MacOS"
        resources = contents / "Resources"
        binaries.mkdir(parents=True)
        resources.mkdir()
        for src, name in [(studio, "studio"), (cli, "rizzdaw-cli")]:
            with src.open("rb") as f:
                # Catch an accidental host build. Not a Mach-O validator.
                if f.read(4) not in (b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"):
                    raise ValueError(f"Expected Mac binary: {src}")
            shutil.copyfile(src, binaries / name)
            (binaries / name).chmod(0o755)
        plist = {
            "CFBundleDevelopmentRegion": "en",
            "CFBundleDisplayName": NAME,
            "CFBundleName": NAME,
            "CFBundleExecutable": "studio",
            "CFBundleIdentifier": "org.rizzdaw.studio",
            "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version,
            "CFBundleIconFile": "Studio.icns",
            "LSApplicationCategoryType": "public.app-category.music",
            "LSMinimumSystemVersion": minimum,
            "NSHighResolutionCapable": True,
            "NSMicrophoneUsageDescription": "RizzDAW Studio uses your microphone or audio input to record audio tracks.",
        }
        (contents / "Info.plist").write_bytes(plistlib.dumps(plist))
        for file in ("LICENSE-MIT", "LICENSE-APACHE"):
            shutil.copyfile(ROOT / file, resources / file)
        copy_demo(resources, "night-market", "Night Market.rizz.json", 38)
        copy_demo(resources, "afterglow", "Afterglow-Mix.rizz.json", 4)
        (resources / plist["CFBundleIconFile"]).write_bytes(icon())
        app.rename(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=Path(NAME + ".app"))
    parser.add_argument("--minimum", default=os.environ.get("MACOSX_DEPLOYMENT_TARGET", "13.0"),
                        help="match the build's MACOSX_DEPLOYMENT_TARGET (default 13.0)")
    args = parser.parse_args()
    try:
        package(args.studio, args.cli, args.output, args.minimum)
    except (OSError, ValueError, KeyError, TypeError) as exc:
        parser.error(str(exc))
    print(args.output)
