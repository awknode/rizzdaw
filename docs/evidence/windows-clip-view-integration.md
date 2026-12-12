# Clip View — Windows integration evidence

Native Windows verification of the complete consolidated candidate
`preview/clip-view` (Studio, Live, Mix, Create, Pulse, Link, Website,
Workspace, Sessions, Clip View, all integration fixes through T-135),
performed on `integration/windows-clip-view` before merging to `main`.

## Integration identity

- Original main: `6ea0dac5400bd48840ef666b156ee8a4632e2866` (pre-Link-merge
  handoff state); main had advanced to `c7e1712` (Windows-verified Link
  integration) when this integration began. All legitimate main work is
  preserved in the integration branch.
- Candidate: `da45e901c422f57295dd4a875d902f9d88ce932b` — matches the
  expected handoff commit exactly.
- Integration branch: `integration/windows-clip-view`; merge commit
  `c916b35` combines candidate + main. Conflicts were documentation-only
  (README, docs/STATUS.md, docs/HANDOFF.md); all code merged cleanly.
- Machine: Windows 11 Home build 26300 x64, Intel Core i7-14650HX,
  NVIDIA GeForce RTX 4070 Laptop GPU (wgpu), Realtek WASAPI audio
  (output: monitor/speakers; input: Microphone Array, Stereo Mix).
- Rust 1.100.1 pinned, MSVC 2022 Build Tools, Python 3.13.

## Merge-content verification

- The vendored cpal WASAPI correction from main is byte-identical in the
  merged tree (`vendor/cpal/src/host/wasapi/{stream,device}.rs` diffed
  against the verified main copies).
- The Link subsystem (apps/rizzdaw/src/link*, scripts/rizz-mcp.py,
  check-mcp.py) is byte-identical between the Windows-verified main and
  the merged tree; the Link-cycle live verification (pairing, transport
  semantics, revocation, tamper rejection on a real audio device)
  therefore carries over unchanged.

## Build

`cargo build --locked -p rizzdaw -p rizzdaw-cli -p rizz-test-plugin` —
passed in 2m41s with zero errors.

## Mandatory Windows gate — ALL PASSED

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`
(exit code 0):

```
fmt PASS  clippy PASS  test PASS  test-fault PASS  deny PASS  cleanroom PASS
```

Cleanroom scanned all 866 files including the vendored cpal tree.
The test step includes the workspace suite (138 library + 6 workspace
tests covering clip switching, drafts, undo ownership, modal drop guards,
nudge grouping) and the drum-pane accessibility test with AccessKit
assertions (T-133).

## GPU snapshots — 1 justified re-baseline, all others unmodified

First gate run: `snapshot_palette_and_shortcuts` FAILED; all other
comparisons passed natively on Windows (the Linux-reported differences
are platform-renderer artifacts, as in the Link cycle). Visual review
of reference vs new render vs diff confirmed the sole difference is the
documented intentional addition of "Open selected clip in Studio (Ctrl+E)"
to the EDIT column, shifting subsequent rows without clipping or overlap.
Re-baselined exactly one reference (`t15_shortcuts_1280x720.png`) via
`UPDATE_SNAPSHOTS=1`; the test then passed and the full gate is green.
No thresholds were weakened; no other references were modified.

## Probes — 7/7 PASS

- `check-link.py` — Radio Walk editable rack, four clips, unchanged PCM,
  −2.52 dBFS peak.
- `check-mcp.py` — Agent Link guards, loopback status/transport, redaction,
  deadline.
- `check-create.py` — Moonrise identical at 64/4096 frames; catalog ops.
- `check-pulse.py` — analysis −19.37 LUFS/−4.91 dBFS, slices, export.
- `check-mix-map.py` — group mute/echo/room/sidechain/level/pan peak
  differences, mute isolation, layout neutrality, block invariance.
- `check-live-midi.py` — timing/pitch/block invariance at both rate pairs.
- `check-afterglow.py` — byte-identical 384000-frame renders across block
  sizes (sha256 90629d6c…).

Note: an early mix-map failure ("mute all paths" render exit 4) was
root-caused to the system disk being 100% full (os error 112), not a
software defect. After freeing 48 GB of stale build artifacts the probe
passed repeatedly; renders were also verified manually with spaced paths.

## Clip View interactive verification (native Windows, real mouse/UIA)

With `examples/night-market/Night Market.rizz.json` in the debug build:

- Timeline shows miniature piano rolls (Lanterns, Midnight sub, Electric
  silk — visible chord stacks), four-row drum grids (Night bus) and
  waveforms (Glass canopy, Silver rain) simultaneously.
- Single-click on **Lantern call** opens the piano roll in the docked
  Studio drawer, header "Lantern call · Lanterns · Bar 5 · Beat 1" with
  Update MIDI clip / Return to draft; MIDI Studio strip highlight follows.
- Single-click on **Arcade** opens Drums, header "Arcade · Night bus ·
  Bar 5 · Beat 1"; kick hits on exactly steps 1, 7, 9, 12 with velocities
  119/99/112/95 as documented, swing 11%, labelled accessible pad/level
  controls.
- Single-click on **Glass tide** opens Sampler with Clip range, header
  "Glass tide · Glass canopy · Bar 1 · Beat 1", glass-tide.wav 8.00s/48k.
- Clip center clicks switch editors; trim-zone edge clicks select without
  switching (per design).
- **Clip previews: Musical/Waveforms** toggle switches all clips between
  musical and waveform rendering; the drawer honestly labels
  "Selected: No clip" when selection clears.
- **Ctrl+E** reopens the closed editor on the selected clip; keyboard
  ownership indicator switches Arrangement keys ↔ Studio keys correctly.
- **Ctrl+=** zooms (bar spacing doubled with arrangement ownership);
  zoom keys correctly do not fire while Studio owns keys.
- **Float** moves Studio to a floating window and returns the mixer;
  **Dock** returns it. Piano roll pitch rows and notes render in float.
- **Ctrl+K** opens the command palette even while Studio owns keyboard
  focus; **Escape** closes only the palette (correct overlay precedence).
- Clips appear in the accessibility tree as labelled images
  ("clip Lantern call" etc.); track channels expose labelled
  pan/volume/mute/solo controls.

## Website — build PASS, links corrected

`py -3 website/build.py` exit 0: 70 generated files including homepage,
feature catalog, ten tutorials, interactive player, four demo tracks
(mp3+json+zip archives), Night Market listening tour, 31 screenshots.
Fixed two `preview/clip-view` references in build.py (source tree link
and zip screenshot base URL) to point at `main`; rebuilt clean with zero
remaining preview references.

## Not verified / limitations

- Physical MIDI hardware: none connected to the test machine.
- Wired loopback recording offset at two buffer sizes: pending.
- Spoken-word mic take: pending user participation.
- R-PERF-04 formal 10-minute measurement remains deferred from the Link
  cycle (see link-windows.md); engine load measured at avg 11.5%.
- Windows Explorer drag-and-drop, scaled-display (125/150/200%) and
  screen-reader walkthroughs are covered by automated tests
  (T-131 drop guards, T-133 AccessKit labels) but not manual Windows
  pointer/AT verification in this pass.

## WASAPI capture investigation — root cause found and fixed

Live recording attempts on the merged tree aborted within seconds with
"Input interrupted: A buffer underrun or overrun occurred" — first during
compile load, then reproducibly on an idle machine. Investigation with a
new diagnostic probe (crates/rizz-audio-io/examples/capture_probe.rs)
established:

- The xrun fires at +27 ms after stream start, deterministically (3/3
  runs), independent of system load. It is the WASAPI audio-engine
  startup transient: AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY is set on the
  first packets after IAudioClient::Start, which cpal's
  device_position != 0 guard does not cover because device position is
  already non-zero by then.
- After the transient, capture is flawless: 800/800 packets in 8 s at
  40% background CPU load, zero further errors.

Corrections implemented (integration branch):

1. Vendored cpal: suppress capture-discontinuity xrun reporting for the
   first 100 ms after each stream (re)start — a discontinuity is only
   meaningful relative to data the client has already captured. Genuine
   mid-stream overruns past the window are still reported. After the fix:
   0 errors in 4/4 probe runs with complete frame delivery.
2. Enabled cpal's `realtime` feature: MMCSS priority boost on WASAPI
   worker threads (audio_thread_priority 0.35.1, MPL-2.0 — same license
   family as the already-accepted symphonia; cargo deny passes) with a
   THREAD_PRIORITY_TIME_CRITICAL fallback. alsa-sys is target-gated and
   not pulled on Windows.

Post-fix app verification: a 25.09 s microphone take completed with no
interruption, was written to disk, and added as a new arrangement track.
A 9 s Stereo Mix take captured full-scale click content (peak 1.000).
The interrupted-take UX was exercised live in the earlier attempts: the
notice appears, no corrupt data is written, and SESSION TAKES guidance
is accurate.

## Recording alignment — digital loopback measurement (Stereo Mix)

No wired loopback is available; measured with the Realtek Stereo Mix
digital loopback using a purpose-built full-duplex probe
(crates/rizz-audio-io/examples/duplex_probe.rs) that timestamps both
streams with the shared WASAPI QPC clock in one process:

- Round-trip latency: **+116.15 / +116.17 / +116.17 ms** across three
  independent clicks — constant within 0.02 ms. The delay is fixed and
  positive (recording late), validating the negative correction sign the
  Measure delay tool applies.
- Inter-click gaps exactly 48000 frames (1 s) — **zero clock drift**;
  input and output are synchronized within the same device, so the
  fixed-delay correction model is correct and no clock-skew compensation
  is needed.
- Zero xruns in both directions during the measurement.
- Through the app's own recording path: clicks captured at full scale
  with inter-click gap exactly 72000 frames over 1.5 s (zero drift).
- Caveat: 116 ms is a digital-loopback upper bound (includes the Stereo
  Mix engine path); wired-loopback latency at two hardware buffer sizes
  remains release-acceptance work. The device negotiates a fixed
  480-frame period in shared mode, so "two buffer sizes" could not be
  varied at the WASAPI level on this machine regardless.

Mic speech content: the take mechanism is proven end-to-end (continuous
capture, correct file, auto-track), but the spoken-word take recorded
only very low level audio (mic gain or distance); spoken content at
adequate level remains a user-hardware acceptance item. Content fidelity
of the capture pipeline itself is objectively proven by the full-scale
loopback clicks through the same pipeline.

## Final integration record

- Integration branch final commit: `2f5f22e` (`integration/windows-clip-view`, pushed as checkpoint)
- Pre-merge gate on integration branch: ALL PASSED
- Fast-forward merge: `main` advanced `c7e1712` → `2f5f22e`; zero divergent commits
- Post-merge gate on main: ALL PASSED (fmt, clippy, test, test-fault, deny, cleanroom — 870 files)
- `git merge-base --is-ancestor da45e901… origin/main` verified after push
- Remote main SHA after push: `2f5f22e7df5e8d6b664c61ee914ed814fea9c1d0` — matches the verified local main exactly
- 317 commits integrated since handoff main `6ea0dac`
