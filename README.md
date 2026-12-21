![RizzDAW — open-source music production in Rust for Windows and Linux](docs/screenshots/studio-cover.png)

# RizzDAW

**Make a loop, turn it into a song, and take the mix with you.** RizzDAW is a
desktop audio workstation built in Rust. Arrange clips on a GPU-drawn timeline,
shape the sound with native effects and VST3 or CLAP plugins, and export the
same project from the app or the command line.

[Build and run](#build-and-run) · [First beat](#make-a-beat) · [Classic Studio](docs/studio.md) · [Agent guide](docs/agent-guide.md) · [MCP setup](docs/mcp.md) · [Shortcuts](#keyboard-controls)

**0.9.2 evaluation: launch Rune Studio (`studio.exe`).** See [First run](docs/first-run.md).
In Rune’s editor, **File → Export / output…** offers **Mix + stems**.
The download, screenshots and classic workflows below describe the earlier
`rizzdaw.exe` interface. The public 0.9.0 package does not include Rune Studio.

> **[Download RizzDAW 0.9.0 for Windows x64](https://github.com/mojomast/rizzdaw/releases/download/v0.9.0/rizzdaw-0.9.0-windows-x64.zip)**
> — portable ZIP, no installer and no administrator rights needed. Verify it
> against [SHA256SUMS.txt](https://github.com/mojomast/rizzdaw/releases/download/v0.9.0/SHA256SUMS.txt)
> and read the [release notes](https://github.com/mojomast/rizzdaw/releases/tag/v0.9.0).
> New in 0.9.0: **native range review** — measure peak, loudness and stereo
> correlation over any musical range of a saved project from the command
> line, then **plan and apply typed musical edits** (clip gain first) with
> revision-checked recipes that write a new project file instead of
> overwriting your work.
> Opt-in capabilities for advanced users: paged media export and playback
> (`RIZZ_PAGED_EXPORT` / `RIZZ_PAGED_PLAYBACK`) with byte-verified source
> integrity, and an experimental main-only VST3 adapter (`RIZZ_MAIN_ONLY`).
> Agent Link is hardened to a strict status-plus-transport boundary.
> Rendering remains serial and bit-exact with 0.8.3. See the
> [Windows verification evidence](docs/evidence/windows-core-090.md).

## Install the Windows release

1. [Download `rizzdaw-0.9.0-windows-x64.zip`](https://github.com/mojomast/rizzdaw/releases/download/v0.9.0/rizzdaw-0.9.0-windows-x64.zip).
2. Optionally verify the download: `certutil -hashfile rizzdaw-0.9.0-windows-x64.zip SHA256`
   and compare with [SHA256SUMS.txt](https://github.com/mojomast/rizzdaw/releases/download/v0.9.0/SHA256SUMS.txt).
3. Extract the entire folder anywhere — paths with spaces are fine.
4. For this 0.9.0 package, run `rizzdaw.exe`. Keep `rizzdaw-cli.exe` beside it: the app uses it for
   plugin scanning and WAV export.
5. The binaries are not code-signed, so Windows SmartScreen may warn on first
   launch. Choose **More info → Run anyway** if you trust the verified checksum.

Requires Windows 10/11 x64, any standard WASAPI audio device and a working
GPU driver. No other dependencies. Linux x86-64 users can
[build from source](#build-and-run); Linux is tested but not yet a packaged,
verified target. macOS is unsupported.

## Use VST3 and CLAP plugins

1. Install a trusted 64-bit plugin normally, or copy its bundle into
   `%LOCALAPPDATA%\Programs\Common\VST3` (VST3) or the matching `CLAP`
   folder — no administrator rights needed for the per-user locations.
2. In RizzDAW open the **Plugins** browser and scan. Scanning runs each
   module in a separate process, so a defective plugin cannot take down the
   session — though process isolation is crash containment, not a security
   sandbox.
3. **Effects** insert onto audio tracks or the master from the device chain,
   marked `· VST3` or `· CLAP`. **Instruments** load from the piano roll with
   **Live plugins…** and play from notes, the computer keyboard or MIDI input.
   Plugins with a compatible editor open their own native window on Windows;
   every plugin also has host-generated parameter controls.
4. Plugin state saves inside the project. If a plugin is missing on another
   machine, its bytes are preserved untouched in a placeholder until it is
   installed again. See [docs/vst3.md](docs/vst3.md) for the supported scope:
   stereo float32 processing, note on/off, normalized parameters, latency
   reporting and state recall. Effects with optional sidechain inputs and
   instruments with multiple outputs load and play through the stereo main
   buses — auxiliary buses are safely deactivated but not yet routable.
   No VST2, no 32-bit bridging.

## Produce with the 0.8 series

The production series adds the tools a finished track needs, all verified
end-to-end on Windows in the
[musician's acceptance workflow](docs/evidence/windows-production-083.md):

- **[Automation lanes](docs/flow-automation.md)** — draw step, linear or
  curved automation for mixer and plugin parameters on tracks and the
  master, with Read/Touch/Latch/Write modes and last-touched parameter
  picking.
- **[Arrange tools](docs/flow-arrange.md)** — ripple editing, audio slip,
  multi-clip gain and fades, crossfades, markers and sections.
- **[Plugin library](docs/flow-plugins.md)** — browser with search,
  favourites, vendor and category filters, presets, A/B comparison,
  quarantine and retry, and effect-chain reuse.
- **[Freeze and bounce](docs/flow-print.md)** — freeze a chain into a print
  to save CPU and thaw it back with full plugin state, or bounce clips in
  place.
- **[Stretch](docs/stretch.md)** — independent time stretch and pitch shift
  with beats/balanced/tonal modes, warp markers, reversal, BPM matching and
  non-destructive managed printing.
- **[Groove](docs/groove.md)** — velocity painting and ramps, swing,
  humanize, timing nudge, deterministic probability, ghost notes, scales,
  chords, inversions, strum and arpeggiation in the piano roll.
- **[Rizz Rack](docs/rizz-rack.md)** — layer up to four parallel instrument
  chains with key and velocity splits, transposition, gain/pan, mute,
  auto-pan and eight assignable macros; save racks as presets.
- **[Plugin sync](docs/plugin-sync.md)** — tempo-locked plugins receive the
  project clock: tempo, position, playback state and loop points.

## Start with a song

**[Inspire sessions](examples/showcase/README.md)** · Open the project JSON in
its folder with an Inspire build. Try [Gravity](examples/showcase/gravity/README.md)
for bass and drums, [Neon Cathedral](examples/showcase/neon-cathedral/README.md)
for synthwave, or [Paper Lanterns](examples/showcase/paper-lanterns/README.md)
for a chamber score.

**[Night Market](examples/night-market/README.md)** · 56 seconds, 120 BPM, F♯ minor.
Open `examples/night-market/Night Market.rizz.json`, press **Space** and listen
for the three-note call at bar 5. Click **Lantern call** to edit the melody,
**Arcade** to open its beat or **Glass tide** to try a sample. All sounds are
included. No plugins required.

![Night Market playing through seven source tracks and two returns](docs/screenshots/night-market.png)

| If you want to… | First step |
|---|---|
| Hear a finished arrangement | Open [Afterglow Mix](#follow-a-sound) and press **Space**. |
| Edit what you hear | Read notes, drum steps and waveforms directly on the timeline. [Click a clip](docs/workspace.md) to open its editor below. |
| Make a drum groove | Press **Alt+2** → **Import JSON…** and open [Glass Ferry](examples/glass-ferry.json). Try **Rhythm** and [print the stems](docs/performance.md#make-a-four-bar-beat). |
| Combine takes | Set a loop, press **Alt+4**, enable **Punch loop range** and set two passes. [Drag across a waveform](docs/performance.md#pick-the-best-phrases) to keep a phrase. |
| Layer a performance | Press **Alt+4** for a new track, or right-click a lane and choose **Overdub here**. Check the start marker and press [Record](docs/studio.md#record-a-take). |
| Write something together | Build [Radio Walk](docs/link.md), a four-bar song with an editable drum grid, bass ducking and a moving filter. |
| Shape a sound | Select a track, open **Ideas**, and compare changes before you apply one. |
| Let an agent follow playback | Search for **Agent Link** with **Ctrl+K**. Start with status only. [Connect a local client](docs/mcp.md). |

## Make a beat

![The native Drums tab with an editable four-part groove](docs/screenshots/learn-drums.png)

Open **Drums**, choose a groove and press **Preview**.
Each square is one sixteenth note. Click to play a hit, tap it again to
remove it, or turn a quiet note into an accent. **Print audio** adds
the bar to the song. Export the grid as JSON to hand it to an agent.

To print and measure the same groove from a terminal after building:

```sh
./target/debug/rizzdaw-cli beat pulse Beat.wav --bpm 120
./target/debug/rizzdaw-cli analyze Beat.wav
```

The [Side Street walkthrough](docs/pulse.md) shows how to use a sample,
repeat a beat beneath a melody, and check a finished WAV for clipping.
In an agent recipe, `rack` sets the editable pattern; `audio` adds the
printed WAV to the arrangement. Changing the draft leaves the mix intact.

## Follow playback with an agent

![Afterglow playing with the Agent Link indicator and Disconnect button](docs/screenshots/link-active.png)

Open **File → Agent Link…** or find it with **Ctrl+K**. The default shares
playback status with a paired local tool. To let an agent play, pause,
stop or seek, enable **Allow transport** and configure the [MCP bridge](docs/mcp.md)
with `--allow-transport`. Use **Disconnect** or **Ctrl+Alt+D** to end the
session. A link expires after 30 minutes. Keep the pairing file private.

Project edits still use a saved copy. The [agent guide](docs/agent-guide.md)
shows how to review a proposal and open the result.

## Create a phrase

![Arpeggio preview with the third bar selected](docs/screenshots/create-generator.png)

In **MIDI Studio → Generate**, choose Chords, Arpeggio or Bass. Try a
progression, audition each bar, then change one chord. When you're happy,
put the notes in the piano roll and edit them individually.

**Working with an agent?** Use the same generator from the CLI. Run
`rizzdaw-cli actions` for the catalog and `rizzdaw-cli inspect <song>`
for the project's tracks, clips, notes and mix. Preview edits with `plan`,
then use `apply` to write a separate project. The [Moonrise walkthrough](docs/agent-guide.md)
turns Afterglow into a new four-bar arrangement with a swung lead and a
filter sweep. Open the result in the app to keep playing.

To create a song from scratch, run `rizzdaw-cli new-song FirstSong --bpm 105`
and open `FirstSong/Song.rizz`. The new folder includes editable Chords,
Bass and Lead tracks and their audio files. For local tool discovery and
recipe previews from an agent client, see [MCP setup](docs/mcp.md).

## Follow a sound

For a first mix change, select a track and choose **Ideas → Open filter**.
Press **F1**, **F2** or **F3** to compare a one-, two- or four-bar sweep.
Apply your choice in one undo step or save the recipe for an agent.
The [agent guide](docs/agent-guide.md#from-a-suggestion-to-a-recipe)
lists all eight local suggestions.

![Comparing a two-bar filter sweep on Lead](docs/screenshots/link-ideas.png)

![Mix Map showing Afterglow's drum and bass group, shared effects and final output](docs/screenshots/mix-map.png)

Open **Mix Map** or start with this playable example:

```sh
cargo run --locked -p rizzdaw -- --mix-map examples/afterglow/Afterglow-Mix.rizz.json
```

Press **Space**. Follow the lines from Drums and Bass to Rhythm. Lower
Rhythm's volume to turn down both parts together. Now mute Echo: listen for
the repeats to disappear while the lead keeps playing.

Drag a cable or choose a destination by name. To make one part dip when
another plays, select the quieter part and choose **Make space for**.
The [Mix Map guide](docs/mix-map.md) walks through each connection and
shows how to draw a fade.

## Play Afterglow

Start with [Afterglow](examples/afterglow/README.md), an original four-bar
song in A minor. It comes with a drum break, sub bass, chords, glassy lead
and the lead's MIDI file. No plugins or controller required.

After building, run this from the repository root:

```sh
cargo run --locked -p rizzdaw -- examples/afterglow/Afterglow-Live.rizz.json
```

Press **Space**. Solo the break, bring the bass back in and listen to where
the octave jumps land. Toggle looping with **L**. To keep your changes,
use **Ctrl+Shift+S** and choose a new `.rizz` filename.

## Explore Studio

Click a clip once to open the [matching editor](docs/workspace.md). Drag the
divider for more room, or choose **Float** to keep the mixer in view.

![Glass keys selected above the docked piano roll](docs/screenshots/workspace-midi.png)

| Start here | Try this |
|---|---|
| [Record a take](docs/studio.md#record-a-take) | Start with an accented metronome and one or two bars of count-in. Record for a fixed number of bars or until you stop. |
| [Check recording timing](docs/studio.md#check-the-timing-of-a-recording) | Compare a recorded cue with the original WAV. Review the measured delay before changing the offset for future takes. |
| [Find a sample](docs/studio.md#find-a-sample) | Search across subfolders, audition a hit and add it at the playhead. |
| [Fit a loop](docs/studio.md#fit-a-loop-to-your-tempo) | Check the detected BPM and fit a sample to a musical duration with independent pitch control. |
| [Chop a break](docs/studio.md#chop-the-drums) | Detect transients or set your own cuts, play 16 pads, then rearrange the hits on a one-bar sequencer. |
| [Write a melody](docs/studio.md#make-a-melody) | Draw notes in the piano roll, overdub from MIDI or the computer keyboard, and play the synth or your own sampled sound. |
| [Print a VST3 or CLAP instrument](docs/studio.md#print-a-clap-instrument) | Recall a saved patch or change one named parameter in up to 16 musical steps during a print. |
| [Loop the song](docs/studio.md#three-things-you-can-loop) | Select clips or pick a 1/2/4/8-bar range from the Studio strip. |

**Edit a timeline melody:** click the **MIDI · Glass keys** clip and move
a note in the piano roll that opens below. Choose **Update MIDI
clip** to hear the change in the arrangement. For a second part, use **Add
MIDI clip**. Each clip keeps its own notes and synth tone. [How playback
works](docs/live-design.md).

![The live Afterglow lead open for editing in the piano roll](docs/screenshots/live-roll.png)

## Build and run

Use a desktop with a working GPU driver. Install [Git](https://git-scm.com/)
and [Rustup](https://rustup.rs/). The repository pins Rust 1.100.1.

| Platform | Prerequisites |
|---|---|
| Windows 10/11 x64 | Visual Studio 2022 Build Tools, **Desktop development with C++**, Windows SDK. Use a Developer PowerShell with x64 MSVC. |
| Linux x86-64 | ALSA headers, X11/Wayland development files and a Vulkan driver. [Debian package list and device setup](docs/linux-development.md). |

**Rune Studio (0.9.2 evaluation checkout):** from the repository root at your
assigned revision, use the separate Rune workspace. Cargo launches the binary
it just built, including when a custom target directory is configured.

```sh
cargo run --locked --release --manifest-path experimental/rune/Cargo.toml --bin studio
```

**Classic app and CLI (public main):**

```sh
git clone https://github.com/mojomast/rizzdaw.git
cd rizzdaw
cargo build --locked -p rizzdaw -p rizzdaw-cli
cargo run --locked -p rizzdaw
```

Keep `rizzdaw` and `rizzdaw-cli` in the same directory. The desktop app
starts the CLI for plugin scanning and WAV export. Use `--release` on both
Cargo commands for a performance build. To explore the timeline without
an output device, use `cargo run --locked -p rizzdaw -- --null-audio`.

## From arrangement to a finished mix

![Afterglow playing in the Studio preview with the mixer open](docs/screenshots/studio-afterglow.png)

- **Arrange.** Import WAV, FLAC, MP3 or Ogg audio. Move and trim clips,
  draw a loop on the ruler, and zoom into transients. Peak data is cached
  separately, so zooming does not change your original files.
- **Mix.** Shape tracks with gain and pan, a seven-mode filter and a
  soft-knee compressor. Plugin delay compensation aligns tracks with
  different processing latencies.
- **Add a plugin.** Scan trusted VST3 and CLAP folders — including the
  standard system locations. Scanning runs in a separate process. Active
  plugins run in the app; on Windows, plugins with a compatible editor open
  their own native window. Missing plugins retain their saved state.
  [VST3 hosting scope and limits](docs/vst3.md) ·
  [Linux discovery and editors](docs/linux-development.md#clap-on-linux).
- **Move a project.** A `.rizz` project references media. Use **Project →
  Collect and Save…** to gather the audio before transferring the project.
  Keep the collected project and its media together.
- **Export.** **Project → Export WAV…** captures current arrangement edits.
  Choose Float32 for further work or dithered PCM24 for a 24-bit delivery.
  Use a new filename on a filesystem supporting hard links. A failed or
  cancelled export leaves any previous mix alone.

## Keyboard controls

| Key | Arrangement action | Key | Arrangement action |
|---|---|---|---|
| Space | Play / stop | Enter | Return to start |
| L | Toggle loop | Tab | Show / hide bottom dock |
| Ctrl+K | Find a command | Ctrl+0 | Zoom to fit |
| Ctrl+E | Open the selected clip in Studio | Ctrl+wheel | Zoom at the pointer |
| Ctrl+D | Duplicate selection | Arrow keys | Nudge or move between tracks |
| Ctrl+Z / Ctrl+Y | Undo / redo | Ctrl+S | Save |

See **Help → Keyboard Shortcuts** for the complete list.

## Render without opening a window

```sh
cargo run --locked -p rizzdaw-cli -- validate examples/afterglow/Afterglow.rizz.json
cargo run --locked -p rizzdaw-cli -- info examples/afterglow/Afterglow.rizz.json
cargo run --locked -p rizzdaw-cli -- render examples/afterglow/Afterglow.rizz.json mix.wav --rate 48000 --block 512 --pcm24
```

The last command renders 384,000 stereo frames: exactly eight seconds.
For projects with plugins, run `cargo run --locked -p rizzdaw-cli -- scan-plugins`
first. The renderer checks the scan cache and reports missing or changed
plugins instead of silently omitting their effect.

## Contribute

The editor passes immutable documents to the plan compiler. The callback
processes prepared buffers and returns retired plans for cleanup elsewhere.
The CLI shares the renderer and project reader. This keeps the same timing
and persistence rules in the interactive and offline paths.

| I want to… | Start here |
|---|---|
| Understand musical timing, MIDI and slicing | [Studio design notes](docs/studio-design.md) |
| Understand transport permissions, timing comparisons and CLAP events | [Link design notes](docs/link-design.md) |
| Test input, device loss or a packaged CLI | [Studio acceptance session](docs/studio-acceptance.md) |
| Change an editor, DSP or engine component | [Working rules](AGENTS.md) and [architecture](docs/SPEC.md) |
| Reproduce an end-to-end bug | [Journey tests](tests/journeys/README.md) and [manual scenarios](tests/journeys/MANUAL.md) |
| Understand `.rizz` or contribute a migration | [Schema](docs/schema/rizz-project-v1.schema.json) and [contract changes](docs/changes/README.md) |
| Check what was tested | [Status](docs/STATUS.md) and [Windows integration evidence](docs/evidence/windows-integration.md) |
| Stage both binaries with licenses | [Packaging](docs/packaging.md) |

On Linux, run `bash scripts/check-linux.sh`. The merge gate runs on native
Windows with `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`.
The [journeys](tests/journeys/README.md) and [performance harness](docs/evidence/T-31.md)
are separate Cargo packages. For a bug report, include the commit, platform,
audio backend, sample rate, block size and a minimal project you can share.

## License

Open **Help → About RizzDAW** for the build version, design credits and a
direct link to report an issue.

![About RizzDAW with layered waveform artwork](docs/screenshots/studio-about.png)

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your
option. Unless explicitly stated otherwise, contributions are offered under
both licenses without additional terms. [Bundled assets](crates/rizz-ui/assets/README.md)
include Inter and JetBrains Mono (SIL OFL) and Lucide icons (ISC).
