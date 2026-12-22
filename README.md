# RizzDAW Studio 0.9.2

**A free, open-source music workstation for Windows and Linux, written in Rust.** Record a take, draw a melody, build a rhythm and mix a song. The editor and command-line renderer share the same project model and audio engine.

**[Download RizzDAW 0.9.2 for Windows x64](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/rizzdaw-0.9.2-windows-x64.zip)** · [SHA-256](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/SHA256SUMS.txt) · [Release notes](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.2)

[Website](https://daw.rizz.click/) · [Listen to Gravity](https://daw.rizz.click/#listen) · [First song in Studio](https://daw.rizz.click/tutorial.html) · [Build from source](#build-and-run) · [Contribute](#contribute)

![Night Market in RizzDAW Studio: nine tracks arranged over 28 bars, the Forge browser on the left and a mixer below the timeline](website/preview-092/shots/approved_night_market_arrangement_mix.png)

*Night Market · Rune Studio 0.9.2. Select any screenshot to see it at full size.*

| Choose your starting point | What to open |
| --- | --- |
| **Play a finished session** | [Install Studio](#install-studio-on-windows), launch `studio.exe` and choose **Enter Studio →** for Night Market. |
| **Write your first track** | Select **Empty project** and follow [Paper Satellites](https://daw.rizz.click/tutorial.html). |
| **Upgrade from 0.9.0** | [Move a project safely](https://daw.rizz.click/release.html#upgrade). The Classic editor is still available as `rizzdaw.exe`. |

## Downloads and compatibility

Studio includes Forge. Install the separate Forge VST3 instrument only to use it in a compatible plug-in host. **Studio for Windows is the only public binary download.** The other entries describe engineering targets and installation layouts for testers.

<!-- platform-matrix -->
| Product | Platform | System requirement | Distribution and signing | Installation and limitations |
| --- | --- | --- | --- | --- |
| Studio | Windows x64 | Windows 10 or 11, WASAPI and a working GPU driver | 0.9.2 stable · unsigned | Extract the full ZIP to a new writable folder. Run studio.exe. Keep the CLI and examples beside it. Physical MIDI and device reconnection were not verified for this release. |
| Studio | Linux x86-64 | The private preview requires glibc 2.35 or newer, X11, ALSA and graphics drivers. Supported distributions are still being tested. | Private preview · public source build | Build from source below. If you received the preview, extract the whole tar.gz under your home directory, verify SHA256SUMS and run ./studio. Keep rizzdaw-cli and examples together. Both demo exports, GUI snapshots and virtual audio checks passed. Hardware playback remains unverified. |
| Studio | macOS Universal 2 | Apple silicon and Intel. macOS 13 is the deployment target; minimum tested OS pending. | Engineering build · Developer ID and notarization unverified | For a verified distribution, copy the complete RizzDAW Studio.app into Applications. Allow microphone access for recording. Both architectures still need runtime qualification. |
| Forge VST3 | Windows x64 | 64-bit VST3 host. Minimum Windows version unverified. May need the Microsoft Visual C++ x64 runtime. | Private alpha · signing unverified | Close the host. Copy the whole Forge.vst3 folder to %LOCALAPPDATA%\Programs\Common\VST3 and rescan that folder. Interactive host testing remains open. |
| Forge VST3 | Linux x86-64 | 64-bit VST3 host and X11 or XWayland for the editor. Minimum glibc unverified. | Private alpha · checksum supplied, signing unverified | Close the host. Copy the complete Forge.vst3 directory to ~/.vst3 and rescan. Automated host checks used offline audio. |
| Forge VST3 | macOS Universal 2 | Apple silicon and Intel VST3 hosts. macOS 13 is the deployment target; minimum tested OS pending. | Engineering build · Developer ID and notarization unverified | For a verified distribution, close the host, copy Forge.vst3 into ~/Library/Audio/Plug-Ins/VST3 and rescan. Cross-platform render comparison and host qualification are open. |
<!-- /platform-matrix -->

Before installing an update, verify its checksum and back up your projects with their media. Keep only one version of the Forge plug-in in scanned folders. To uninstall it, close the host, remove the bundle you installed and rescan. On macOS, keep system security checks enabled.

## Make a song in Studio 0.9.2

Start with **[Paper Satellites](docs/paper-satellites.md)**. In eight bars, turn four chords into a call and response between a bass and a flute. Add three drum variations, move the melody across the stereo field and export a 16-second mix with four aligned stems. All you need is Studio and a mouse.

![Paper Satellites in Arrange with Pad, Bass, Flute and Drum Rack clips above their four mixer channels](website/preview-092/shots/approved_arrangement_mix.png)

### Choose a sound, keep the notes

- **Forge** is Studio’s wavetable synthesizer. Audition 128 factory presets, shape the oscillator, filter and envelopes, or bring in a user preset. Choose **View → Browser → Forge**, check the destination and click **Apply to track**. The patch lives with the project.
- **Piano Roll** lets you draw notes, stamp chords, invert voicings and adjust timing and velocity. Rehearse a selection, copy a phrase between clips or record a MIDI keyboard. Live expression affects monitoring; the take records notes.
- **Drum Rack** gives each hit its own step and velocity. Duplicate a groove, change the last bar and arrange the variations alongside MIDI and recorded audio.

### Record, arrange and mix

Choose an input in **View → Record**, arm a track, record a take, listen back and commit it. In Arrange, split and trim clips, shape fades and loop a section while you work. Fixed recordings keep their duration when the tempo changes.

Balance the channels with faders, pan, mute and solo. Add effects in **Devices**, compare with bypass, route sends and groups in **Mix Map**, then draw automation for a filter sweep or a moving melody.

| Automate a phrase | Deliver the mix |
| --- | --- |
| [![Flute pan automation with four points moving from center to left, right and back to center](website/preview-092/shots/approved_automation_flute_pan.png)](website/preview-092/shots/approved_automation_flute_pan.png) | [![Studio export view with full song, loop and clip ranges, WAV formats and Mix + stems](website/preview-092/shots/approved_export_mix_stems_clean.png)](website/preview-092/shots/approved_export_mix_stems_clean.png) |
| Four pan points after closing and reopening the project. | The screen shows the 32-bit float default. The tutorial uses 24-bit PCM. |

**File → Export / output… → Mix + stems** writes the stereo master and synchronized track WAVs. To remix, align the stems at the start and leave the master muted. Stems include track level and pan but bypass groups, returns and master processing. Use native devices for this workflow; external plugin slots can block stem export.

**Keep a restorable copy.** Use **Collect and save…** to put the project and its media together. Reopen the collection before moving it. If Studio offers a recovery snapshot, save it under a new name and compare it with your last manual save. When upgrading, keep the previous application and untouched projects, including earlier drum WAVs.

## Install Studio on Windows

1. On Windows 10 or 11 x64, download [rizzdaw-0.9.2-windows-x64.zip](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/rizzdaw-0.9.2-windows-x64.zip) and [SHA256SUMS.txt](https://github.com/mojomast/rizzdaw/releases/download/v0.9.2/SHA256SUMS.txt).
2. Run `Get-FileHash .\rizzdaw-0.9.2-windows-x64.zip -Algorithm SHA256` in PowerShell. Compare the full digest with the downloaded checksum and stop if it differs.
3. Extract the **whole ZIP** to a new writable folder. Launch **`studio.exe`**. Keep the examples, `rizzdaw.exe` and `rizzdaw-cli.exe` beside it.
4. Start at low volume. Check the output in Settings. On Welcome choose **Enter Studio →** and press **Space** to play. To open the demo manually, choose `examples/night-market/Night Market.rizz.json`. Save a copy before editing.

Prefer the Classic editor? See the [Classic production guide](docs/flow.md), [plugin workflow](docs/flow-plugins.md) and [recording tools](docs/compose.md).

## Work from the command line

Validate a saved song, inspect its tracks and render an eight-second stereo WAV from the bundled Afterglow project. From the source tree:

```sh
cargo run --locked -p rizzdaw-cli -- validate examples/afterglow/Afterglow.rizz.json
cargo run --locked -p rizzdaw-cli -- info examples/afterglow/Afterglow.rizz.json
cargo run --locked -p rizzdaw-cli -- render examples/afterglow/Afterglow.rizz.json mix.wav --rate 48000 --block 512 --pcm24
```

`review` measures a range of the song, including clipping, loudness and stereo correlation. Use `plan` and `apply` for revision-checked clip gain edits that write a new project. A local [MCP client](docs/mcp.md) can use these tools too. [Agent Link](docs/agent-guide.md) is optional; live transport control requires separate permission.

## Build and run

Install [Git](https://git-scm.com/) and [Rustup](https://rustup.rs/). The repository pins Rust 1.100.1. On Windows, install Visual Studio 2022 Build Tools with **Desktop development with C++** and the Windows SDK. Use x64 Developer PowerShell. On Linux, see the [ALSA, display and GPU prerequisites](docs/linux-development.md).

Check out the [0.9.2 release source](https://github.com/mojomast/rizzdaw/tree/v0.9.2). Studio uses a separate Cargo workspace:

```sh
git clone https://github.com/mojomast/rizzdaw.git
cd rizzdaw
git switch --detach v0.9.2
cargo build --locked --release -p rizzdaw-cli
cargo build --locked --release --manifest-path experimental/rune/Cargo.toml --bin studio
cargo run --locked --release --manifest-path experimental/rune/Cargo.toml --bin studio
```

The Studio binary is `studio.exe` on Windows and `studio` on Linux. Building the root `rizzdaw` package starts the Classic editor instead.

## Contribute

- **Musicians:** [report a problem](https://github.com/mojomast/rizzdaw/issues) with the version, platform, steps, what you heard and what you expected. For audio problems include the device, sample rate and buffer size. Share only material you have permission to publish.
- **Developers:** read the [working rules](AGENTS.md), [architecture](docs/SPEC.md) and [project status](docs/STATUS.md). Branch from current `main`, keep changes focused, add a regression test for a bug and open a pull request with your verification results.
- **Testing:** run `bash scripts/check-linux.sh` on Linux or `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` on native Windows. See the [musical journeys](tests/journeys/README.md) for end-to-end checks.

## License

Choose [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT). Unless explicitly stated otherwise, contributions are offered under both licenses without additional terms. [Bundled assets](crates/rizz-ui/assets/README.md) include Inter and JetBrains Mono (SIL OFL) and Lucide icons (ISC).
