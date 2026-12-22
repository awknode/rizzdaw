#!/usr/bin/env python3
"""Developer ID release copy of a staged .app or .vst3. Never publishes."""

import argparse
import hashlib
import json
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile

import macho


def run(*args):
    subprocess.run(args, check=True)


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def preflight(bundle):
    plugin = bundle.suffix == ".vst3"
    if bundle.suffix not in {".app", ".vst3"} or not bundle.is_dir():
        raise ValueError("expected staged Studio .app or Forge.vst3 directory")
    for path in bundle.rglob("*"):
        if path.is_symlink() or not (path.is_file() or path.is_dir()):
            raise ValueError(f"unsupported link or special file: {path}")
    contents = bundle / "Contents"
    with (contents / "Info.plist").open("rb") as f:
        info = plistlib.load(f)
    identifier = info["CFBundleIdentifier"]
    main = info["CFBundleExecutable"]
    version = info["CFBundleShortVersionString"]
    if not re.fullmatch(r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+", identifier):
        raise ValueError("invalid bundle ID")
    if info["CFBundlePackageType"] != ("BNDL" if plugin else "APPL"):
        raise ValueError("wrong CFBundlePackageType")
    if not plugin and not info.get("NSMicrophoneUsageDescription", "").strip():
        raise ValueError("Studio requires NSMicrophoneUsageDescription")
    if plugin and (main != "Forge" or identifier != "io.github.mojomast.rizzdaw.forge.vst3"):
        raise ValueError("unexpected Forge identity")
    if not plugin and (main != "studio" or identifier != "org.rizzdaw.studio"):
        raise ValueError("unexpected Studio identity")
    if not re.fullmatch(r"\d+\.\d+\.\d+", version) or info.get("CFBundleVersion") != version:
        raise ValueError("inconsistent product version")
    expected = {main} if plugin else {main, "rizzdaw-cli"}
    binaries = contents / "MacOS"
    if main == "rizzdaw-cli" or {p.name for p in binaries.iterdir()} != expected:
        raise ValueError("unexpected or missing bundle executables")
    architecture = macho.inspect(binaries / main, plugin=plugin)["architecture"]
    for name in expected:
        if not (binaries / name).stat().st_mode & 0o111:
            raise ValueError(f"missing executable mode: {name}")
    resources = contents / "Resources"
    for name in ("LICENSE-MIT", "LICENSE-APACHE", "THIRD_PARTY_LICENSES.md") + (
            ("moduleinfo.json", "INSTALL.txt") if plugin else ("THIRD_PARTY_LICENSES_RUNE.md", "Studio.icns")):
        if not (resources / name).is_file() or not (resources / name).stat().st_size:
            raise ValueError(f"missing resource: {name}")
    if plugin:
        module = json.loads((resources / "moduleinfo.json").read_bytes())
        if module['Version'] != version or len(module['Classes']) != 1 or module['Classes'][0]['CID'] != '52495A5A464F52474553594E00000001':
            raise ValueError("unexpected module version or class identity")
    elif macho.inspect(binaries / "rizzdaw-cli", plugin=False)["architecture"] != architecture:
        raise ValueError("helper architecture mismatch")
    return {"bundle_identifier": identifier, "version": version, "architecture": architecture,
            "input_sha256": {name: digest(binaries / name) for name in sorted(expected)}}


def verify(path):
    run("/usr/bin/codesign", "--verify", "--deep", "--strict", "--verbose=2", path)


def sign(bundle, identifier, identity, work):
    command = ["/usr/bin/codesign", "--force", "--sign", identity]
    if identity != "-":
        command.extend(["--timestamp", "--options", "runtime"])
    if bundle.suffix == ".app":
        helper = bundle / "Contents/MacOS/rizzdaw-cli"
        run(*command, "--identifier", identifier + ".cli", helper)
        verify(helper)
        entitlements = work / "studio.plist"
        entitlements.write_bytes(plistlib.dumps({"com.apple.security.device.audio-input": True}))
        command.extend(["--entitlements", entitlements])
    run(*command, bundle)
    verify(bundle)


def notarize(container, staple_target, profile, evidence):
    with evidence.open("wb") as log:
        subprocess.run(["/usr/bin/xcrun", "notarytool", "submit", container, "--keychain-profile",
                        profile, "--wait", "--output-format", "json"], stdout=log, check=True)
    result = json.loads(evidence.read_bytes())
    if result.get("status") != "Accepted" or not result.get("id"):
        raise ValueError(f"notarization not accepted; review {evidence}")
    for action in ("staple", "validate"):
        run("/usr/bin/xcrun", "stapler", action, staple_target)
    verify(staple_target)
    if staple_target.suffix == ".app":
        run("/usr/sbin/spctl", "--assess", "--type", "execute", "--verbose=4", staple_target)
    elif staple_target.suffix == ".dmg":
        run("/usr/sbin/spctl", "--assess", "--type", "open", "--context", "context:primary-signature",
            "--verbose=4", staple_target)
    return result["id"]


def distribute(args):
    source = args.bundle.resolve(strict=True)
    if args.output.resolve().is_relative_to(source):
        raise ValueError("output must be outside the source bundle")
    manifest = preflight(source)
    identifier = manifest["bundle_identifier"]
    args.output.mkdir(parents=True, exist_ok=False)
    out = args.output.resolve()
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        bundle = work / "payload" / source.name
        shutil.copytree(source, bundle, copy_function=shutil.copy)
        sign(bundle, identifier, args.identity, work)
        if args.identity == "-":
            # Development copy only. Never submit or label it Developer ID.
            bundle.rename(out / source.name)
            return
        if bundle.suffix == ".vst3":
            shutil.copyfile(bundle / "Contents/Resources/INSTALL.txt", bundle.parent / "INSTALL.txt")
        status = "notarized" if args.notarize else "signed-only"
        artifact = work / f"{source.name}-{manifest['architecture']}-{status}.{args.format}"
        if args.format == "zip":
            archive = ["/usr/bin/ditto", "-c", "-k", "--sequesterRsrc", bundle.parent]
            if args.notarize:
                submitted = work / "submission.zip"
                run(*archive, submitted)
                manifest["submission_id"] = notarize(submitted, bundle, args.notarize, out / "notary.json")
            run(*archive, artifact)
            extracted = work / "extracted"
            run("/usr/bin/ditto", "-x", "-k", artifact, extracted)
            verify(extracted / source.name)
        else:
            run("/usr/bin/hdiutil", "create", "-volname", source.stem, "-format", "UDZO",
                "-srcfolder", bundle.parent, artifact)
            run("/usr/bin/codesign", "--sign", args.identity, "--timestamp", "--identifier",
                identifier + ".dmg", artifact)
            verify(artifact)
            if args.notarize:
                manifest["submission_id"] = notarize(artifact, artifact, args.notarize, out / "notary.json")
            run("/usr/bin/hdiutil", "verify", artifact)
        manifest.update(status=status, identity=args.identity, artifact=artifact.name,
                        sha256=digest(artifact), signed_sha256={
                            name: digest(bundle / "Contents/MacOS" / name) for name in manifest["input_sha256"]})
        artifact.rename(out / artifact.name)
        (out / "distribution.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("bundle", type=Path)
    parser.add_argument("--output", required=True, type=Path, help="new directory outside staging")
    parser.add_argument("--format", choices=("zip", "dmg"))
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--identity", help="full Developer ID Application identity")
    mode.add_argument("--adhoc", action="store_true", help="private local test copy; no distribution container")
    parser.add_argument("--notarize", metavar="KEYCHAIN_PROFILE", help="upload to Apple, wait and staple")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("requires native macOS tools")
    if args.adhoc:
        if args.format or args.notarize is not None:
            parser.error("ad-hoc signing cannot distribute or notarize")
        args.identity = "-"
    elif not args.format or not re.fullmatch(r"Developer ID Application: .+ \([A-Z0-9]{10}\)", args.identity):
        parser.error("provide full Developer ID Application identity including (TEAMID)")
    if args.notarize is not None and not args.notarize.strip():
        parser.error("empty keychain profile")
    try:
        distribute(args)
    except (ValueError, OSError, KeyError, plistlib.InvalidFileException, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
