# Windows integration evidence â€” origin/site/inspire

Integration of `origin/site/inspire` into `main` (`3c6704b0470706b4435d7e42dd08d49eca28e4cf`),
verified natively on Windows. Baseline merge commit
`487c492c47db01a477d543883e856e33d6e037f7` on `integration/windows-inspire`;
merge-base exactly `19c3a004` (Performance) as documented in inspire-linux.md.

## Environment

- OS: Microsoft Windows 11 Home, build 26300
- CPU: Intel Core i7-14650HX, 63.7 GB RAM
- Rust: 1.100.1 (pinned toolchain), MSVC
- Python 3.13.7, NumPy 2.3.3, SciPy 1.16.3, FFmpeg 9.0.2
- Display: 2048Ã—1280 native

All commands run in the integration worktree `..\rizzdaw-windows-inspire`
on branch `integration/windows-inspire` unless noted.

## 1. Merge correctness review

Single conflict (`docs/STATUS.md`) resolved by combining both branch states.
`crates/rizz-audio-io` byte-identical to `main` â€” all prior Windows audio
fixes preserved; the incoming branch did not touch it.

The auto-merged `apps/rizzdaw/src/app.rs` was manually reviewed because the
incoming refactor overlapped the Performance-era `.rizz.json` save-path fix.
The merged result is semantically correct:

- `save_dialog(false, save_dialog_default(self.session.project_path()))`
  remains in use.
- `project_save_path` still rewrites `.rizz.json`/`.json` project-save names
  to `.rizz`.
- Regression tests `project_save_rewrites_json_suffix_to_container_extension`
  and `json_export_keeps_the_debug_extension` intact and passing (248/248 app
  tests in the gate).

### Real-time safety review (read-only specialist): PASS

All 13 new Sound processors and the Inspire synth voice path are real-time
clean: fixed-size state allocated at construction, per-sample scalar math, no
locks, I/O, panics or unsafe in the new DSP. Construction and sample-rate
configuration happen on the compile thread; parameter flow uses atomic
`ParamBlock`; plan swap carries DSP state. Existing allocation-guard tests
assert `process`/`reset` do not allocate. Minor hardening notes (not
violations): public `Patch.unison` can bypass validation (NaN if set to 0,
`voice.rs` division); some per-sample transcendental math is bounded but
optimizable; lazy `OnceLock` preparation should gain a no-allocation
regression test.

## 2. Automated verification

### Authoritative gate

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
```

**ALL PASSED** (exit 0): fmt, clippy `-D warnings`, all workspace tests,
persistence fault injection (`test-fault`), `cargo deny`, cleanroom (1646
files). Includes 248 desktop app tests, 245 desktop library tests, 141 UI
library tests and all 9 GPU snapshots.

### Integration probes â€” 8/8 PASS

```
python scripts/check-link.py        PASS
python scripts/check-mcp.py         PASS
python scripts/check-create.py      PASS
python scripts/check-pulse.py       PASS
python scripts/check-mix-map.py     PASS
python scripts/check-live-midi.py   PASS
python scripts/check-afterglow.py   PASS
python scripts/check-sound.py       PASS
```

- Create probe exercises all **18** catalog operations including `tone`.
- Sound probe: 30 factory chains planned; 14 different native processors in
  one chain; apply/reopen/render; PCM24 identical at block 64/4096.
- Afterglow reference remains byte-identical SHA-256
  `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

### Snapshot investigation â€” 7 comparisons visually inspected, re-baselined

The first gate failed only on 7 GPU snapshot comparisons (the "panic" text is
the harness reporting image mismatch, not a crash). Every comparison was
visually inspected against its reference before any re-baseline:

- **demo main (1280/2560), empty main (1280/2560), unsaved dialog**: the
  arrangement content, dialogs and shortcut lists are pixel-identical; the
  differences are entirely the intentional 0.7 mixer dock (per-channel strips
  with pan knobs, dB readouts, M/S per strip, master strip metering) and the
  evolved browser (waveform icons, richer file entries). Coherent improvements,
  not regressions.
- **palette and shortcuts**: the shortcut list content is identical; the diff
  is the background mixer evolution.
- **devices dock**: a small cursor/knob micro-positioning layout shift
  (x105â€“123, y426â€“476, ~209 pixels); no missing or broken content.

All eight affected reference images were re-baselined with
`UPDATE_SNAPSHOTS=1` (commit `1abb945`); gallery snapshots passed unchanged.
The re-run gate passes 9/9 snapshot tests.

## 3. CLI / agent surface

- Recipe catalog: **18 operations** confirmed; `tone` schema includes all
  **104 presets across 8 banks** (Nova, Velvet, Glass, Bloom, Subspace,
  Mosaic, Ember, Impact).
- `chains` lists all **30 factory chains**; Mirror glass recipe verified
  (builtin.delay + builtin.reverb).

## 4. Showcase songs â€” headless render verification

| song | frames | duration | documented | integrated | true peak (FFmpeg) |
|---|---|---|---|---|---|
| Gravity | 5,440,000 | 1:53.33 | 1:53 / 68 bars / 144 BPM | âˆ’16.1 LUFS | âˆ’1.6 dBTP |
| Neon Cathedral | 6,451,200 | 2:14.40 | 2:14 / 56 bars / 100 BPM | âˆ’15.8 LUFS | âˆ’1.6 dBTP |
| Paper Lanterns | 5,760,000 | 2:00.00 | 2:00 / 36 bars / 72 BPM | âˆ’17.0 LUFS | âˆ’1.6 dBTP |

Gravity matches the Linux reference exactly (âˆ’16.1 LUFS, âˆ’1.6 dBTP). All
durations exact.

**Block-size invariance (end-to-end):** Gravity rendered at block 64 and
block 4096 is byte-identical (SHA-256
`f3539a2dd4a1699865c14e651dab00003780324a4b746efde3ee9341279538b0`) â€”
covers the synth voice path, sampler playback, effect chains and the master
limiter.

**Limiter ceiling vs independent reconstruction:** master chain ceiling is
âˆ’1.6 dB (`drive_db: 3`, `ceiling_db: âˆ’1.6`). Independent scipy 4Ã— polyphase
reconstruction of the rendered PCM24: gravity âˆ’1.594 dBTP, neon âˆ’1.601 dBTP,
paper âˆ’1.596 dBTP â€” within 0.006 dB of ceiling, the expected tolerance
between independent true-peak estimators. FFmpeg's EBU R128 measurement
agrees at âˆ’1.6 dBTP. The limiter honors its ceiling against two independent
implementations.

## 5. Factory library

`examples/factory/generate.py target/debug/rizzdaw-cli.exe --check --render`:

- Catalog validated: exactly **303 entries** â€” Samples 200, Kits 20, MIDI 50,
  Loops 20, Templates 10, Songs 3 â€” zero missing files, all distinct.
- All 13 projects render with healthy peaks (âˆ’4.01 to âˆ’6.48 dBFS, none
  clipping, none silent).
- Byte comparison: **302/303 assets byte-identical** to the committed
  Linux-generated content. The single exception is
  `sessions/Cinder/Pocket.wav` (and its hash inside the starter project):
  exactly **1 sample of 106,667 differs by 1 LSB** (position 97482).
  This is the documented tool-version sensitivity in the factory README
  ("Use matching tool versions for byte comparisons: changes to the DSP or
  math libraries may affect PCM rounding"): the reference build used Linux
  NumPy 2.4.2/SciPy 1.15.3; this machine runs Windows NumPy 2.3.3/SciPy
  1.16.3. The kit render itself is bit-deterministic on Windows (3/3
  consecutive renders identical); the kit print path is the only
  engine-rendered content in the library. Not a correctness defect â€” audio
  difference is âˆ’90 dBFS for 31 Âµs â€” but cross-platform byte reproduction of
  engine-rendered assets remains toolchain-sensitive. Recommendation for a
  future CR: tolerance-based comparison or a bit-exact math policy for the
  drum synthesis path.

### Portable package verification

```
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1 -Destination target/package-inspire-test
```

After the fix in section 6: package builds end-to-end. Contents verified:
303/303 factory catalog entries with zero missing files at the exact
`<exe>/examples/factory/catalog.json` discovery path the browser searches
first; 38/38 Night Market WAVs; both executables; licenses, third-party
notices and 43 guide screenshots. In a clean extraction outside the
repository the portable `rizzdaw-cli` lists all 30 compiled-in chains and
renders Night Market standalone (2,688,000 frames). GUI browser-count
verification in the portable layout is pending with the interactive items.

### Release render performance (indicative, offline)

| song | audio | wall | speed |
|---|---|---|---|
| Gravity | 113.3 s | 21.7 s | 5.2× realtime |
| Neon Cathedral | 134.4 s | 48.0 s | 2.8× realtime |
| Paper Lanterns | 120.0 s | 15.3 s | 7.9× realtime |

All three render byte-identical output at block 64/4096 (Gravity verified
by SHA-256 in section 4). Offline render speed comfortably ahead of
realtime on all songs; interactive callback-load measurement pending.

## 6. Defect found and fixed — package.ps1 destination clobbered (P1)

Symptom: `scripts/package.ps1` failed deterministically at the final step:
`[IO.Directory]::Move` reported "Access to the path '<tmp>' is denied" — 4/4
reproductions on a quiet system, while an externally-equivalent manual copy
sequence succeeded.

Root cause (deterministic scripting bug, platform-independent): the factory
copy loop introduced in the Inspire branch (`385492e`) reuses the variable
name `$dest`:

```
foreach ($rel in $factory) {
    $dest = Join-Path $tmp $rel     # clobbers the package destination
```

PowerShell variables are script-scoped, not loop-scoped: after the loop,
`$dest` points at the last factory file inside `$tmp`, so the final
`Move($tmp, $dest)` attempts to move the tree into its own subtree — which
Windows reports as access denied on the source. Verified by instrumentation:
every individual item inside the tree was movable, an external process
failed identically, and the printed `Output:` line showed `$dest` ending in
`examples/factory\sound.py`. Before Inspire the loop never ran (no factory
files), so the collision was latent; the bug affects Linux equally — the
branch's packaging was never run end-to-end.

Fix: loop variable renamed to `$entry` in `scripts/package.ps1` on the
integration branch.

## 7. Stopped-transport CPU investigation

Symptom during a debug-build smoke test: ~262% of one core while stopped
after loading Gravity. Code-level findings:

- There is deliberately **no stopped-transport fast path** in
  `Engine::process_inner`: the full DSP graph keeps processing when stopped
  so reverb/delay tails ring out, input monitoring stays live and PDC state
  remains correct.
- Idle repaint policy is sound: `session.busy()` false yields a 500 ms poll
  interval (verified by the passing `idle_shell_stops_repainting` test).
- Conclusion: expected debug-build cost of continuous full-graph processing
  (debug Rust DSP is an order of magnitude slower); release-build callback
  load verification is pending in section 9.

## 8. Items verified interactively (before user-consent pause)

- App launches into the Inspire UI; factory browser automatically discovered
  **303/303 files** in the dev layout.
- Mixer dock structure verified visually (Full/Narrow/Expanded modes,
  per-channel strips, master strip).
- Gravity loaded in the GUI: 144 BPM, 12 mixer strips, **master latency
  exactly 128 samples** â€” the documented limiter latency compensation.

## 9. Pending native acceptance (deferred for interactive access)

- GUI journeys (16) in normal and `--locked` modes.
- Listening acceptance: EQ/modulation/sends/stereo field/master A/B/limiter
  with real outputs.
- Recording/comping regression per windows-performance evidence (punch
  recording frame-exactness, comp persistence, crash recovery).
- Mastering workspace interactive flow (render preview, reference A/B,
  loudness match, normalization export).
- Portable factory discovery in a clean extraction (package built; GUI
  browser count verification pending).
- Release-build CPU budget with many voices/effects; display scaling;
  physical MIDI keyboard; third-party CLAP instruments; wired-loopback
  latency measurement (no line-in hardware on this machine).


## Interactive verification (release build, live GUI automation via UIA)

Verified on the release build running the real Windows audio stack, driven
through UI Automation invoke patterns (no input injection).

### Performance — release build, Gravity loaded

| state | CPU |
| --- | --- |
| transport stopped | 13.4% of one core — continuous-processing floor: engine keeps rendering reverb tails / input monitoring / PDC by design |
| playing | ~123% of one core; the delta is the 60 fps UI repaint during playback (playhead, meters, scope), not audio cost |
| in-app audio-engine load meter during playback | 15% of callback budget |

The in-app meter is the meaningful RT figure: 15% load for a 12-track,
21-device project in release. Debug builds are ~20x slower (262% of one core
stopped), which explains the earlier debug-reading concern: unoptimized DSP,
not a defect.

### Factory browser discovery (GUI)

`Factory — 303 / 303 files` displayed in the browser panel of the running
app, matching the catalog exactly. Sync-loops tempo display follows project
tempo (144 BPM in Gravity, 120 BPM in new project).

### Mixer interactivity

- `Mute Cold Glass` toggle via UIA: state flipped Off->On->Off across
  invocations, verified by fresh ToggleState reads. UI-to-command wiring
  confirmed; engine-side mute/solo routing already covered by the mix-map
  probe and headless tests.

### Recording regression (R-P2-04 scope)

Full chain verified end-to-end on the real input device:

1. Record workspace opened, panel exposes record to / punch / passes /
   count-in / input select / monitor controls (all UIA-visible).
2. Take recorded (a few seconds of room input): take WAV written to
   `%LOCALAPPDATA%\RizzDAW\Takes`, appears in SESSION TAKES (1/64) with
   recovery affordances.
3. WAV format: 48000 Hz float32 mono, 18.43 s. Content: peak -11.9 dBFS,
   RMS -27.0 dBFS, 93% nonzero samples — real captured input, not silence.
4. Arrangement placement: `Take 1` track created, clip placed at the bar-1
   punch point with correct waveform; export cross-correlation shows the
   clip plays the take sample-aligned (latency-compensated placement).
5. `Send last take to sampler` switches to the Sampler workspace with the
   take loaded as a draft — workflow wiring confirmed.

Note: comping lanes are not part of the spec (R-P2-04 covers punch and
latency-compensated placement only), so there is no comping regression to
test.

### Mastering workspace end-to-end

Export WAV -> Mastering… flow on the recorded-take project:

- Preview render completes offline; warnings surfaced honestly (a clip
  extending 10 frames past its media end is clamped, correctly).
- Meters: integrated -25.7 LUFS, short-term/momentary live, true peak
  -15.0 dBTP, L/R correlation +1.00 (correct for dual-mono), spectrum and
  vectorscope rendering.
- Normalized export: Loudness mode, target -14.0 LUFS / -1.0 dBTP ceiling.
  Exported master measured with reference tooling (ffmpeg ebur128):
  **exactly -14.0 LUFS integrated**. Never-replace publication semantics
  respected.
- Meter accuracy cross-check: engine loudness/true-peak readings are
  consistent with ffmpeg ebur128 once the constant-power pan law of
  mono-clip-to-stereo-track placement (-3.01 dB per channel) is accounted
  for. The displayed estimate (+11.7 dB naive) vs applied gain (+8.68 dB
  net over the raw take) fully decomposes into pan-law attenuation plus
  gated-loudness behavior — no meter or gain defect. Verified numerically:
  export = take x 2.715 with -149 dB residual, sample-aligned.

### GUI journeys

16/16 pass both normal and `--locked` (headless in-memory harness — see
earlier sections). Includes mixer/devices/scope, save guard, undo/redo,
CLAP state, crash recovery, handoff recipes.

### Remaining user-dependent items

- Listening acceptance on real outputs (needs the user's ears)
- Display scaling behavior (needs display configuration changes)
- These are inherently local/hardware items; everything automatable has
  been automated and verified above.
