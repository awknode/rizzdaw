# macOS release tools

Run from the repository root with Python 3.11+. Use trusted, reviewed release
inputs from one commit per product. The [bootstrap](../../docs/handoff/forge-macos-bootstrap.md)
builds Rust; the distribution tool only signs copies of prebuilt bundles.

## Forge packaging

```sh
export PATH="$HOME/.cargo/bin:$PATH"
python3 -B plugins/forge-vst3/scripts/macos-test.py -v
P=plugins/forge-vst3
python3 -B "$P/package.py" \
  --macos-arm64 "$P/target/aarch64-apple-darwin/release/libforge_vst3.dylib" \
  --macos-x86_64 "$P/target/x86_64-apple-darwin/release/libforge_vst3.dylib" \
  --macos-arch universal2 --output target/forge-mac
```

Two inputs require Apple's `lipo`. For a premerged or thin module use
`--macos PATH --macos-arch universal2` (or `arm64` / `x86_64`) in place of
the three architecture arguments. The packager generates notices via
`cargo about` or accepts `--third-party-notices PATH` for a reviewed, complete
Forge cargo-about document. Use a dedicated package directory: reruns replace it.

The staging manifest records the original module, slice hashes, Cargo version,
Info.plist and Resources hashes. ZIP and tar.gz are repeatable with identical
inputs, commit, epoch (`SOURCE_DATE_EPOCH` defaults to commit time), logical
paths and tools. These are development packages; a linker ad hoc signature is
not a distribution identity. The stable Forge ID is
`io.github.mojomast.rizzdaw.forge.vst3` (independent of the VST3 CID).

`macho.py` checks generic CPU subtypes, macOS platform commands, MH_DYLIB
(Rust cdylib) or MH_BUNDLE, and external defined `_GetPluginFactory`,
`_bundleEntry`, `_bundleExit` in each slice's symbol table. Keep these symbols.
Synthetic tests exercise structure only. Verify actual loading, scanning,
editor lifecycle, audio and state on each host architecture separately.

Quit hosts and copy **Forge.vst3** intact to `~/Library/Audio/Plug-Ins/VST3/`
or `/Library/Audio/Plug-Ins/VST3/` (administrator), then rescan. To remove,
quit hosts, trash just that bundle and rescan. See `Resources/INSTALL.txt`.

For local smoke testing use `python3 -B tools/macos/distribute.py "$BUNDLE" --adhoc --output target/local-test`
with a fresh destination. The local copy has no Developer ID or ticket.

## Native distribution (authorized release operator only)

Use macOS with current Xcode command-line tools, network access, a Developer ID
Application identity in the keychain and a preconfigured `notarytool` keychain
profile. Set `IDENTITY` to the **full certificate name including (TEAMID)**,
`PROFILE` to the profile name and `STUDIO_APP` to the staged `.app` path.
Never put passwords, keys or credential files in the source or payload.

```sh
python3 -B tools/macos/distribute.py target/forge-mac/staging/Forge.vst3 \
  --identity "$IDENTITY" --format zip --output target/forge-release --notarize "$PROFILE"
python3 -B tools/macos/distribute.py "$STUDIO_APP" \
  --identity "$IDENTITY" --format dmg --output target/studio-release --notarize "$PROFILE"
```

Either product accepts `zip` or `dmg`. Both commands sign a private copy with
secure timestamps. **`--notarize PROFILE` uploads to Apple**; omit for signed-only
testing. Use a fresh output directory outside staging for each run. Never ship
failed or signed-only runs. Retain `distribution.json` (identity, original and
signed hashes, final artifact SHA-256 and submission ID) and `notary.json`
separately from unsigned evidence. Signed archives are not reproducible.

Supply simple macOS-only bundles without symlinks or nested frameworks. Studio
must already include licenses and notices, an APPL plist with microphone usage
description, and matching MH_EXECUTE slices for the GUI and `Contents/MacOS/rizzdaw-cli`.
Signatures are applied inside out with hardened runtime; only Studio's GUI gets
`com.apple.security.device.audio-input`. Library validation remains enabled:
test any cross-team plug-in requirements before release. Install Studio by
dragging the intact app to Applications; quit and trash that app to remove.

Notarization requires `Accepted`. ZIP submission is followed by stapling the
bundle and rebuilding the ZIP; DMG submission staples the signed image itself.
The script verifies signatures, validates staples and assesses apps or disk
images with `spctl`. A plugin is loaded by a host, not assessed as a standalone app.
Check status with `xcrun notarytool info ID --keychain-profile "$PROFILE"`.
For failures inspect `xcrun notarytool log ID --keychain-profile "$PROFILE"`.
Test the actual downloaded container on a clean Mac, including offline launch
or plug-in load, microphone allow/deny and helper execution.

References: [VST3 layout](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical+Documentation/Locations+Format/Plugin+Format.html),
[locations](https://steinbergmedia.github.io/vst3_dev_portal/pages/Technical+Documentation/Locations+Format/Plugin+Locations.html),
[universal binaries](https://developer.apple.com/documentation/apple-silicon/building-a-universal-macos-binary),
[signing](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac),
[containers](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution),
[notarization](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow).
