# Windows integration evidence — preview/performance

Integration of `origin/preview/performance` (`19c3a004c3a5e8252267de7d2b8805a873f93e5f`)
into `main` (`169bf1bc47fb6ce0e7cc536c421f17e2ce853699`), verified natively on Windows.

## Environment

- OS: Microsoft Windows 11 Home, build 26300
- CPU: Intel Core i7-14650HX, 63.7 GB RAM
- Rust: 1.100.1 (pinned toolchain), MSVC
- Audio hardware: Realtek speakers (via Nahimic processing chain),
  Microphone Array (`{2ab05b79…}`), Stereo Mix loopback (`{8387565d…}`)
  — both inputs state=1 ACTIVE; outputs Realtek Speakers and ASUS VP28U ACTIVE
- Display: 2048×1280 native

All commands run in the integration worktree `..\rizzdaw-windows-performance`
on branch `integration/windows-performance` unless noted.

## 1. Automated verification — all green

### Authoritative gate

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

PASS (exit 0). Includes `cargo fmt --check`, `clippy -D warnings` workspace-wide,
all workspace tests, `cargo deny` (licenses + advisories + bans), cleanroom
verification (1023 files), repository hygiene.

Two initial gate failures were infrastructure, not code: paging-file
exhaustion (`os error 1455`, 32 GB pagefile saturated by parallel rustc jobs)
corrupted rlib metadata mid-compile. Resolved by cleaning corrupt artifacts
and re-running with `CARGO_BUILD_JOBS=8`.

### Persistence fault injection

```
cargo test --locked -p rizz-persist --features fault-injection
```

PASS — 9/9.

### Standalone GUI journeys

```
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui -- --nocapture
cargo test --manifest-path tests/journeys/Cargo.toml --target-dir target --features gui --locked -- --nocapture
```

PASS — 16/16 in both modes (reproducible `--locked` run confirmed).

### Integration probes — 7/7 PASS

```
python scripts/check-link.py        PASS
python scripts/check-mcp.py         PASS
python scripts/check-create.py      PASS
python scripts/check-pulse.py       PASS
python scripts/check-mix-map.py     PASS
python scripts/check-live-midi.py   PASS
python scripts/check-afterglow.py   PASS
```

The agent catalog probe confirms all 17 recipe operations
(mix, bus, route, automate, tempo, master, loop, clip, trim, crossfade,
uncrossfade, insert, device, compose, notes, audio, rack).
Afterglow reference render remains byte-identical
SHA-256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

### Snapshot investigation

Of the seven Linux-reported snapshot diffs, six pass on Windows unchanged
(they were Linux-font/GPU rasterization differences). One —
`snapshot_palette_and_shortcuts` — differed on Windows too. Visual comparison
showed the difference is **intentional**: the shortcuts panel now documents
the Compose/Performance shortcuts (Ctrl+J consolidate, Ctrl+E studio edit,
nudge arrows) in a two-column layout absent from the old reference. Only that
single reference image (`crates/rizz-ui/tests/snapshots/t15_shortcuts_1280x720.png`)
was re-baselined after visual inspection; no other snapshots were regenerated.

## 2. Glass Ferry CLI verification

```
rizzdaw-cli beat examples/glass-ferry.json ferry.wav --bpm 110
rizzdaw-cli beat examples/glass-ferry.json pad<N>.wav --bpm 110 --pad <N>   (N = 1..6)
```

- Full mix: 418,909 frames at 48 kHz — exactly the Linux reference length
- Peak −1.38 dBFS — matches the Linux reference
- Two consecutive renders byte-identical (deterministic)
- All six individual pad stems: 418,909 frames each, non-silent content

## 3. Recording / WASAPI — interactive, real hardware

Method: dedicated app instance controlled via UIA + DPI-aware coordinate input;
recordings inspected byte-level (float32-extensible WAV parsing).

- **Record panel never activates the mic on open** — verified: opening the panel
  starts no capture; capture begins only when recording starts.
- Device selection dropdown works; destination track auto-created.
- **capture_probe** on Microphone Array and Stereo Mix: xruns=0, errors=0.
- Stereo Mix loopback: WAV finalized correctly (48 kHz float32, exact duration,
  valid container) but silent — expected on this machine because output plays
  through the HDMI/Nahimic chain, bypassing the Realtek tap Stereo Mix listens to.
  Routing limitation of the test hardware, not a capture defect (probe confirms
  the capture path itself is healthy).
- **Microphone Array acoustic capture: real signal recorded** — speaker→mic
  loopback captured test tones at sensible level (−26 dBFS peak).
  AGC/noise-suppression in the Realtek driver smears transients, making acoustic
  measurement unsuitable for precision timing — as expected.
- **"Check timing" automatic loopback measurement**: explicitly verified that
  compensation is applied only after confirmation; measurement correctly
  **rejected** too-quiet acoustic readings twice with "Too quiet. Check the
  levels…" — the ambiguity/quiet rejection safeguard works. Precise wired-loopback
  measurement at two buffer sizes remains untested: no wired loopback hardware
  on this laptop (no line-in).

### Punch recording — the core 0.5.0 workflow

Four-pass punch recording, Bars 1–5, count-in on, backing playing:

- All 4 passes auto-completed without intervention; passes counter advanced
  live ("Pass 2/4") with correct punch boundaries displayed.
- Byte-level analysis: **every pass exactly 384,000 frames (8.0000 s at 48 kHz)
  — frame-exact punch-in/out edges.**
- Passes stacked at identical timeline position on the destination track,
  exact bar lengths (15,360 ticks each) in the saved project.
- Original takes intact in the Takes folder (`Take-<uuid>.wav`).

### Take lanes and comping

- Take lanes render with per-pass waveforms; expand/collapse and lane
  highlighting verified visually.
- **Drag-to-comp**: dragging across a lane region embeds a comp segment
  (verified visually — `T2`/`T1` segments inside the base clip).
- Comp persisted to disk correctly: overlay clip with `start 3840`,
  media reference to pass 2 (`d1b34f2e`), `srcoff 96000` — exact source offsets.
- **Undo and redo of comp selections both correct** (overlay removed/restored).
- Comp structure (overlay, lanes, lane-highlight) survived **project close/reopen**
  and **crash recovery** (killed mid-work; Restore prompt on relaunch restored
  the full comp structure from autosave).
- Exported-audio-comp-match, use-all/revert, snap/Alt-bypass, and click-free
  comp boundary auditioning: partially covered by journeys/unit tests; not all
  re-exercised manually this session (see limitations).

### Crash recovery

Killed the app mid-session; relaunch presented the Restore prompt; restored
project contained the complete comp structure. Note: the recovery prompt blocks
CLI-argument project loading until answered (Restore/Discard required first).

## 4. Defect found and fixed — `.rizz.json` save-path cluster (P1)

Symptom: using Save As with a `.rizz.json`-suffixed name wrote the binary
RIZZPROJ container under the `.json` name; project identity was never adopted
("Untitled · Unsaved changes" persisted); every Ctrl+S re-opened the dialog.

Root cause (deterministic design bug, not a race):

- `FileFormat::from_path` classifies any `.json` suffix as debug-JSON export.
- `Session::save_target()` filters non-Rizz sources out of save adoption.
- `SaveKind::Project` wrote the binary container regardless of the extension
  the user typed.

Result: a binary file wearing a `.json` name that the session would never
adopt — silent mis-save from the user's perspective.

Fix in `apps/rizzdaw/src/app.rs` (save dialog):

- Project saves normalize `.rizz.json`/`.json` suffixes to the canonical
  `.rizz` name instead of writing binary under a misleading extension.
- The default save name now derives from the project title instead of always
  "Untitled".

Regression tests added (both passing, `mix_tests` module):

- `.json` suffix in the save dialog is normalized to `.rizz`
- default save name uses the project title

`cargo fmt --check` clean; `cargo clippy --locked -p rizzdaw --tests` clean.

## 5. Drum sequencer — interactive verification

`examples/glass-ferry.json` imported via Drums → Import JSON at 110 BPM:

- Swing 9% correctly applied; step velocities correct; 4-page (64-step)
  structure present.
- **Pad bank navigation correct**: switching to bank 2 shows "Pads 5-6" with
  Clap at −6 dB — edits beyond the first four pads visible and addressable.
- Print stems created 6 clips — one per pad — in the arrangement.
- Remaining deep-feature matrix (polyrhythm lane lengths, ratchets, probability,
  microtiming, per-step pitch/pan, humanization seeds, groove presets, fill lane,
  drag-drop sample replacement, JSON round-trip, v1 compatibility) is covered by
  the drum unit/integration tests and CLI verification; not every permutation
  re-exercised interactively.

## 6. Arrangement, Studio, UI review

- Night Market (9 tracks) renders fully at 1280×720 — dense but coherent;
  arm/mute/solo on track headers, clip miniatures crisp, overview navigator
  functional. Missing-media dialog verified incidentally (correct appearance
  when media absent).
- 1440×900, 1920×1080, 2560×1440 captured; layout scales sanely.
- **P3 anomaly**: CPU readout in the toolbar clips at some widths (1920 px
  capture, though the desktop here is 2048 wide so the window fits) —
  cosmetic, logged, unfixed this round.
- **P3**: the record panel device dropdown can clip at the window bottom in
  small windows; enlarging the window reveals it — cosmetic, logged.
- Piano roll / MIDI Studio panel verified visually: record MIDI, live CLAP,
  monitor keys, typing-key input (Keys A–K), velocity/octave/grid controls,
  add/update MIDI clip, print audio — all present and laid out correctly.
- Mix Map verified visually: full node-graph routing with per-track color
  coding, buses (ECHO 08 Afterimage, ROOM 09 Arcade room), sends, M/S per node,
  STEREO OUT Final mix at 3.5 dB, drag-to-connect hints.

## 7. Playback performance — Night Market, real hardware

- Playback advances with correct transport readout; CPU readout ~16% during
  full-mix playback, ~11% idle (debug-influenced build semantics; release
  engine load lower).
- **Memory flat at 339 MB over 30+ s of sustained playback — no growth.**
- No dropout/underrun warnings surfaced during playback or recording.
- User confirmed audio audibility during the session.

## 8. Observations to resolve in future work

- Transport position display appeared frozen at the punch anchor *during punch
  recording passes* while playback advanced normally otherwise — needs a design
  check whether intentional (punch-centric readout) or a display defect. Audio
  itself was correct (frame-exact edges prove the engine side).
- See limitations below for unverified matrix entries.

## 9. What was NOT verified this round (honest list)

Automated coverage exists for much of the below; this list is about
*interactive native-Windows* verification specifically:

- Count-in variants (off / one bar / two bars) beyond the default used.
- Overdub-here (right-click) destination recording.
- One-shot (non-punch) destination semantics beyond the basic track creation.
- Monitor-this-take / input monitoring audible path (AGC hardware made
  judgement unreliable).
- Wired-loopback latency measurement at two buffer sizes — no line-in hardware.
- Physical MIDI keyboard input — none connected. Typing-key input present in UI.
- Third-party CLAP instruments — only the in-tree test plugin exists here;
  journey coverage passed.
- Freeze/unfreeze roundtrip interactively (journey-covered).
- Sampler slicing deep workflow (journey/unit-covered).
- Automation lane editing gestures beyond visual presence.
- Manual crossfade edge cases, stretch/pitch-shift extremes — unit/journey-covered.
- Exported-audio-comp bit-exactness against audible comp on Windows
  (Linux evidence covers the semantics).
- 125%/150% display scaling — display is fixed at native scaling here.
- Long-session memory behavior beyond the 30 s playback window.

None of these are known-broken; they are untested-interactively items where
automated evidence exists but human confirmation is still valuable.

## 10. Screenshots

`docs/evidence/windows-performance/` — 18 native captures:

- `nm-1280.png` / `nm-1920.png` — Night Market arrangement at two sizes
- `nm-open3-full.png` — full arrangement with media
- `nm-playing.png` — playback in progress (transport advancing)
- `punch-setup-crop.png` — punch range/pass setup
- `punch-pass1.png` / `after-punch.png` — punch recording and completed passes
- `rec-active-view.png` / `rec-stopped-view.png` — record panel states
- `lanes-fitted.png` — take lanes expanded
- `comp-drag.png` — comp overlay embedded in base take
- `compUndo-arr.png` / `compRedo-arr.png` — comp undo/redo
- `restored-tl.png` — crash-recovered project with comp intact
- `gf-import-crop.png` / `gf-bank2-crop.png` — Glass Ferry import and pad bank 2
- `panel-midi.png` — MIDI Studio / piano roll
- `panel-mixmap.png` — Mix Map routing graph
