# Windows Signal integration evidence

Integration of `preview/signal` (Signal UI redesign + Studio Flow + Timeline
Takes on top of the Clip View integration) into `main`, verified on native
Windows.

## Facts

| | |
|---|---|
| Original main SHA | `231d716c3025d7f541ecb0d43c3b98b34a65a923` |
| Candidate SHA | `6cbc6ff5c97500f59ee813f529e1e90731a8ee24` (matched expected exactly) |
| Final integrated SHA | recorded at end of document |
| Integration branch | `integration/windows-signal` |
| Ancestry | `git merge-base --is-ancestor origin/main origin/preview/signal` exit 0 — clean fast-forward, no merge commit needed |
| OS | Windows 11 Home build 26300 (native, no VM) |
| CPU | Intel Core i7-14650HX |
| GPU | NVIDIA GeForce RTX 4070 Laptop GPU |
| Rust | 1.100.1 (pinned, `rust-toolchain.toml`), MSVC backend |
| Audio hardware | Realtek WASAPI speakers + Stereo Mix loopback capture endpoint, built-in microphone array |
| MIDI hardware | none connected (unchanged from previous cycle) |

## Preservation of previous Windows fixes

Verified present in the candidate before building:

- Vendored cpal 0.18.2 WASAPI COM service ownership correction — present in
  `vendor/cpal/src/host/wasapi/stream.rs` / `device.rs`.
- WASAPI capture start-transient suppression (first 100 ms after stream
  start) — present, unmodified.
- cpal `realtime` feature (MMCSS thread priority) still enabled in workspace
  `Cargo.toml`; `audio_thread_priority 0.35.1` in lockfile.
- `capture_probe`, `play_probe`, `duplex_probe` examples still present in
  `crates/rizz-audio-io/examples/` and compile cleanly on Windows (they build
  as part of the workspace test pass).
- The candidate's new platform guards on the three examples do not affect the
  Windows build path.

## Automated verification (all commands actually run on this machine)

| Command | Result |
|---|---|
| `cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` | PASS, 2m12s fresh target |
| `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` | **ALL PASSED** (fmt, clippy `-D warnings`, workspace tests, test-fault, cargo deny, cleanroom) — first run, no fixes needed |
| `cargo test --locked -p rizz-persist --features fault-injection` | PASS (part of gate) |
| `cargo test --locked -p rizz-ui -p rizzdaw --lib --test workspace --no-fail-fast` | PASS (part of gate) |
| `cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui` | **16/16 PASS** including all GUI journeys |
| `py -3 scripts/check-link.py` | PASS — alignment 600 frames late, correction −12.5 ms; silence rejected |
| `py -3 scripts/check-mcp.py` | PASS — discovery, guards, beats, analysis, alignment, new song, plan/apply/reopen |
| `py -3 scripts/check-create.py` | PASS — 14 catalog operations planned, applied, reopened and rendered |
| `py -3 scripts/check-pulse.py` | PASS — four exact bars of drums, bass ducking, full export at 107 BPM |
| `py -3 scripts/check-mix-map.py` | PASS — all paths, mute isolation, layout neutrality, block invariance |
| `py -3 scripts/check-live-midi.py` | PASS — 220 Hz at 93 BPM / 44100 Hz: timing, pitch, block invariance |
| `py -3 scripts/check-afterglow.py` | PASS — 384000 stereo frames at 48 kHz PCM24, identical at 64/512/4096 block sizes |
| GPU snapshot tests (`rizz-ui`) | **19/19 PASS natively** — zero reference changes needed on Windows this cycle |
| `py -3 website/build.py` | PASS — 70 files; 4 stale `preview/signal` references found and corrected to `main` (this commit) |

## GPU snapshot review

All 19 snapshot comparisons pass on the native Windows reference machine
against the existing Windows references. The seven differences reported by the
Linux agent are Linux-renderer-specific and do not reproduce on Windows. No
references were re-baselined in this cycle. Snapshot coverage does not include
every Signal-redesigned surface (the quick-start panel is height-dependent and
falls back gracefully at harness sizes), so the redesigned surfaces were
additionally verified interactively — see below and `windows-signal/*.png`.

## Interactive verification on the real application

Performed on the running desktop application (debug build), occlusion-proof
window capture via PrintWindow, UIA for control inspection, real keyboard
input after attaching input threads. Screenshots in
`docs/evidence/windows-signal/`.

### Empty project quick starts (`empty-quickstarts.png`)

- Empty arrangement offers all five entries: Import Audio…, Open Project…,
  Make a beat, Write notes, Set up a take. Renders cleanly, correct Signal
  typography and spacing.
- **Make a beat** opens Drums with a populated starting groove — Kick hits at
  steps 1/2&/3/4 (velocities 121/98/114/80), Snare pattern, Swing 18%,
  groove presets, full AUDITION/OUTPUT sections (`make-a-beat-drums.png`).
- **Write notes** opens the piano roll with a starter melody and the complete
  toolbar (`write-notes-pianoroll.png`).
- **Set up a take** opens the recording drawer **without opening the
  microphone**; under `--null-audio` it correctly degrades with "Input
  disabled under null audio" (`set-up-a-take.png`).

### Files browser (`files-browser.png`, `files-search.png`, `files-clear-focus.png`)

- Folder scanning works: night-market folder shows **38 / 38 samples** with
  correct folder name display.
- Search by filename narrows live: typing `arcade` → **1 / 38 samples**, only
  arcade.wav listed, clear-× button appears.
- **Clear search** empties the field and **keyboard focus stays in the search
  field** — verified by typing `tide` immediately after clearing without any
  intervening click; the text landed in the field.
- Per-row Sampler quick-action buttons and add buttons render; drag handles
  present.

### Mixer header

- Master latency readout (`0 samples` under null audio), CLIPPING count in
  green, track channel strips with correct colors, no layout corruption when
  changing selection.

### Drum editor redesign (`drums-redesign.png`, `drums-step-menu.png`)

Verified on the Night Market Arcade clip: musical counting `1 e & a` across
four visually distinct beat groups, exact documented velocities (119/99/112/95)
on the correct steps, velocity gauges inside steps, audition/level controls,
playback highlighting, Signal color language. Right-click step menu offers
Soft 48 / Regular 100 / Accent 127, rotate left/right, correct pad/step
labeling. **Escape closes only the menu, not the editor** — correct
precedence.

### Record panel redesign (`record-panel.png`, `record-live-timeline.png`)

- Temporary "New recording" lane appears with Ready tag.
- Destination defaults to **New track**; NEW TRACK Bar 1·Beat 1 display.
- Three-column INPUT / TIMING / SESSION TAKES layout.
- Input device selection shows real WASAPI endpoints; Stereo Mix selectable.
- No microphone activation on panel open (verified — no input stream until
  explicit Record).

### 1024 px compact layout (`compact-1024.png`)

The previously fixed CPU-meter-over-tempo overlap **remains fixed**: at 1024 px
the transport compacts and the CPU readout has clear separation.

### Night Market in the Signal design (`night-market-clips.png`)

All nine tracks load; clip miniatures render correctly — drum grids with
steps, piano-roll note miniatures, audio waveforms — mixer channel strips
with correct colors, no missing media.

### Ideas (`ideas-empty.png`)

Clean Signal-styled empty state with correct guidance copy and a working
"Back to arrangement" action when no track is selected.

### Export WAV (`export-dialog.png`, `export-levels.png`)

- Redesigned dialog: STEREO MASTER tag, DESTINATION section with "Existing
  files are never replaced" policy, RENDER SETTINGS with Match engine
  · 48000 Hz, full sample-rate (44100–192000) and block-size rows,
  Float32 / PCM24 · TPDF dither formats. All controls accessible at this
  window size.
- Real export executed: progress bar with percentage and Cancel export during
  render.
- Result verified independently by parsing the written WAV: **56.00 s stereo,
  48000 Hz, 32-bit float, 2688000 frames** — exactly matching the dialog's
  EXPORTED report. Real audio content throughout.
- Level report verified in-dialog: LEVEL CHECK 56.00 s, Sample peak
  −2.0 dBFS, RMS −17.0 dBFS, Integrated −15.5 LUFS, L/R correlation +0.94,
  0 samples at or beyond the limit.

### Keyboard

- Alt+2 opens Drums, verified with real keystrokes (Velocity/Swing appear in
  the accessibility tree). Escape precedence verified in the drum editor.

### Recording onto the timeline — partial, explicitly deferred

At the user's request the remaining interactive recording tests were
**deferred** mid-session. What was verified before deferral:

- Recording starts onto the timeline from the panel; the take lane grows
  live; playback reports xruns=0 with real WASAPI hardware.
- On stop, the take lands as a clip named **"Take 1"** on a new track at the
  correct position (Bar 1), and SESSION TAKES shows the take with Copy path /
  Send last take to sampler actions.
- The underlying capture pipeline (WASAPI fixes from the previous cycle) is
  unchanged and still verified by the link probe's 600-frame/−12.5 ms
  alignment check.

Not verified this cycle (deferred): overdub-onto-existing-track workflow,
click-position alignment measurement through the app, count-in variants,
punch passes, session-take review interactions, device-disconnect recovery.

## Problems found and fixed in this cycle

1. **Website builder referenced the preview branch** — `website/build.py`
   pointed source links at `preview/signal` (tree URL, raw screenshot URLs).
   Corrected to `main` and rebuilt; zero remaining preview references in the
   output. This is the only code change in the integration.

No other defects were found: the gate, probes, journeys and snapshots all
passed on first run.

## Remaining limitations (unchanged unless noted)

- Interactive recording/overdub verification deferred per user request (above).
- Spoken-word mic content at adequate level (mechanism proven via full-scale
  Stereo Mix loopback in the previous cycle).
- Physical MIDI hardware — none connected.
- R-PERF-04 formal 10-minute measurement — still deferred.
- Windows Explorer drag-drop and scaled-display walkthroughs — covered by
  automated tests, not repeated by hand this cycle.
- Narrator/screen-reader walkthrough — UIA accessibility tree verified for
  labels and controls, but no full Narrator session.

## Final integration record

- Gate-verified pre-merge SHA: `5b7bd7a567234ce6f544f761179ee86dccfd5f28`
  (fast-forward of candidate `6cbc6ff` plus the verification commit; the
  mandatory gate passed both on the integration branch before merge and on
  the resulting main after merge)
- Final local main SHA: `5b7bd7a567234ce6f544f761179ee86dccfd5f28`
- Confirmed remote main SHA: `5b7bd7a567234ce6f544f761179ee86dccfd5f28`
  (`git rev-parse origin/main` matches local exactly, zero diff; verified
  tree identical)
- The desktop application builds and launches on the resulting main
  (verified: process starts with valid window handle).
- Integration branch `integration/windows-signal` is pushed as a recoverable
  checkpoint.

## 0.1.0 release packaging (same day, authorized)

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1`
run on main after the merge. The packaging recipe was extended (integrator
change, committed) to ship the Night Market flagship project — project file,
README and all 38 WAVs, count-verified by the script — plus the
signal/studio/flow/workspace guides, and to derive the shipped screenshots
from the packaged guides' actual references (a missing reference now fails
the packaging build).

Package: `target/rizzdaw-0.1.0-windows-x64` (99 files, 65 MB unpacked) and
`target/rizzdaw-0.1.0-windows-x64.zip` (34 MB, sha256
`93E8E29080AE0E4171F2B6A0F30E532BC9798F54D1BCDB1F9A7D4BC1F87C37FD`):

- `rizzdaw.exe` + `rizzdaw-cli.exe` (release profile, optimized)
- `THIRD_PARTY_LICENSES.md` (6088 lines; includes vendored cpal 0.18.2,
  audio_thread_priority 0.35.1, Inter/JetBrains Mono/Lucide asset licenses)
- LICENSE-MIT, LICENSE-APACHE
- 10 guides + 35 referenced screenshots, `scripts/rizz-mcp.py`
- `examples/afterglow` and `examples/night-market` with all media

Verification actually performed on the packaged artifacts:

- `check-afterglow.py --cli target/package-rizzdaw/rizzdaw-cli.exe`:
  byte-identical render, sha256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`
  — same as the workspace build and the previous cycle.
- Copied to a path with spaces (`C:/Windows/Temp/rizzdaw 0.1.0 test/package copy`):
  CLI validates both example projects `valid`; renders Night Market to
  2688000 frames at 48000 Hz — exactly matching the GUI export.
- Packaged GUI launched from the spaced path with Night Market: all nine
  tracks, clip miniatures and mixer render correctly in release mode.
- Zip integrity: 100 entries, zero corrupt, contents verified.
- Mandatory gate re-run and ALL PASSED after the package.ps1 change.

Not done (not authorized as part of packaging): publishing a GitHub release,
code-signing the binaries, building an installer.
