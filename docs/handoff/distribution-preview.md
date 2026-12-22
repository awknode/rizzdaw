# Studio and Forge delivery

## Local download-page preview

Run from `task/studio-linux-preview` with a fresh output filename in a private preview directory beside the tutorial:

```sh
gh api repos/mojomast/rizzdaw/releases/491603601 | python3 -B tools/download_preview.py downloads.html
```

This reads the stable GitHub receipt, validates both assets and writes a self-contained page. It has no publishing action. No build-folder scan, automatic latest-tag selection, browser OS sniffing or private links. Keep the existing Windows hero link, `#get`, `#windows` and tutorial links. In a future staged site copy add a “More platforms” link beside the hero and in the installation section; check mobile wrapping, keyboard focus, checksums and download names. Keep Studio and Forge VST3 distinct.

## Independent delivery gates

| Product | Distribution | Required evidence before enabling its own link |
|---|---|---|
| Studio Windows x64 | Stable 0.9.2 ZIP + SHA256SUMS | Existing receipt 491603601. Keep the original assets and tag. |
| Studio Linux x86-64 | Separate preview tar.gz + sums | ELF/glibc inventory, notices, clean-user launch on oldest supported and newer desktops, both demos, CPAL output and recovery, exports and uninstall. |
| Studio macOS | Signed .app plus CLI, stapled DMG | Each architecture, microphone consent, CoreAudio/MIDI, Metal, dialogs, save/quit and offline Gatekeeper on a clean machine. |
| Forge Windows x64 | Separate MSVC ZIP | Native host scan, editing, automation, multi-instance, playback/export, reopen and removal; state runtime prerequisite. |
| Forge Linux x86-64 | Separate tar.gz | Exact module reproducibility, validator, native host, X11/XWayland editor, manual listening and recall. |
| Forge macOS | Complete signed VST3 bundle | Both architectures, AppKit lifecycle, host discovery through removal, independent signed-container and quarantine checks. |

Each new public asset needs a separately authorized release and explicit product/platform, source commit/tree, version, filename, byte count, SHA-256, release ID, runtime minimum, notices and tested scope. Owner-controlled production signing and notarization are separate. For Apple builds hash the **final** stapled distribution. No invitation-only download addresses or private audio in website inputs. Validate downloaded bytes independently before updating the allowlist. Never promote a private package just by renaming it.

Stage under a new versioned directory. Check all previous URLs and hashes plus new links, desktop/mobile layout and the tutorial. A deployment requires separate authorization. Keep the previous complete site and matching manifest for atomic rollback; restore that version and verify downloads if a new link fails. Leave web-server configuration and other applications alone.

## Linux build and smoke

Use an admitted RE slot and a clean source checkout at `0baab77ecffe394c8d6ac7697ab7958d112ef2d9`. The tooling checkout is separate. In the slot, run the capture command once with a fresh private receipt directory **outside** the temporary Cargo target. It builds both release binaries and resolves their actual paths from successful Cargo artifact records. Existing verified receipts can be reused without rebuilding. Set `STUDIO` and `CLI` to the preserved files and copy the two SHA-256 values from `receipt.json`. Use new notice and output directories:

```sh
python3 -B tools/studio_build_receipt.py --source "$SOURCE_092" --output "$RECEIPT"
python3 -B tools/linux_studio.py notices --source "$SOURCE_092" --output "$NOTICES"
python3 -B tools/linux_studio.py package --studio "$STUDIO" --cli "$CLI" --studio-sha256 "$STUDIO_SHA256" --cli-sha256 "$CLI_SHA256" --notices "$NOTICES" --output "$OUT"
python3 -B tools/linux_studio.py smoke --output "$OUT" --sha256 "$ARCHIVE_SHA256" --gui --backends
```

The backend probe uses private ALSA configuration and a virtual PCM. Exercise hardware separately: use a fresh profile without `RIZZ_AUDIO` or `ALSA_CONFIG_PATH`; try default ALSA, then the distribution's PipeWire/Pulse ALSA bridge. Check output selection, transport, live input consent and monitoring at low level, unplug/reconnect and Retry. Compare an offline export with the CLI using identical settings. Preserve demo media by saving beside it or using Collect and save. Remove only the disposable extraction and profile. Record distro, glibc, driver, desktop, audio route and actual outcomes. A null driver or headless frame cannot establish listening quality or interactive launch.
