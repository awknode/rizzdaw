# Link wave — Windows integration evidence

Native Windows verification of the consolidated `preview/link` candidate
(waves studio T-44…T-52, live T-53…T-63, mix T-64…T-73, create T-74…T-82,
pulse T-83…T-95, link T-96…T-105), performed on the integration branch
`integration/windows-link` before merging to `main`.

## Environment

- Windows 11 Home build 26300, x64, MSVC (Visual Studio 2022 Build Tools)
- Rust 1.100.1 (pinned by `rust-toolchain.toml`), cargo-deny, cargo-about 0.9.3, Python 3
- GPU: NVIDIA (WASAPI output: ASUS VP28U monitor / Realtek speakers; input: Realtek Microphone Array, Stereo Mix)
- Base candidate: `ad3d509` (`preview/link` tip; `main` `6ea0dac` is a strict ancestor — content audit confirmed all 62 task branches integrated by patch equivalence)

## Windows-specific fixes committed

| Commit | Fix |
|---|---|
| `cad5ba1` | Allow Unix-only `mut` in new-song `DirBuilder` on non-Unix targets (baseline build break) |
| `8ba1051` | Vendor cpal 0.18.2 with WASAPI COM service ownership correction |
| `2400971` | Silence pre-existing upstream `frames_to_duration` warning in vendored cpal |
| `612b3e4` | Make probe scripts survive legacy Windows console code pages |
| `7218844` | Port CLAP instrument print test to Windows |

## WASAPI COM thread ownership (T-52/T-102 blocker) — RESOLVED

Upstream cpal 0.18.2 (including current master) obtains `IAudioRenderClient`/
`IAudioCaptureClient` and `IAudioClock` via `IAudioClient::GetService` on the
stream-builder thread but releases them on the audio worker thread. Microsoft
requires services to be released on the same thread that obtained them. No
upstream fix exists (adjacent open issues #1302/#1402 concern further WASAPI
COM threading hazards; our restructure avoids the cross-thread interface use
they describe by construction).

Resolution: vendored `vendor/cpal` (path dependency, 2 files changed vs
upstream 0.18.2, reviewable diff). Stream creation is restructured so the
worker thread itself initializes COM, activates a fresh `IAudioClient`,
initializes the stream, creates the event handle, acquires render/capture
services and clock, and eventually releases all of them on that same thread.
Only plain initialization data crosses the thread boundary — never COM
interface pointers. COM ownership tracing is available but opt-in via
`CPAL_WASAPI_COM_TRACE`; it fires only at stream setup/teardown, never in
the audio callback.

Harness verification (real devices, `C:\Users\kyle\projects\cpal-wasapi-fix`):

- Default output 48 kHz played 500 ms: 78,912 frames written.
- 20 create/play/drop output cycles: clean.
- Pinned output, unplayed create/drop, input create/drop: clean.
- Trace shows identical worker `ThreadId` for service acquisition and
  release on every stream.
- Duplex monitor (simultaneous mic capture + render pass-through): clean.
- **Loopback content test**: 440 Hz tone played on Realtek speakers output
  captured through Stereo Mix input — peak 1.00 full scale — proving the
  capture path transports real audio content end-to-end, not just frames.

Intermittent buffer-underrun advisories were observed from the Realtek input
driver during capture; frame counts remained exact and loopback content was
bit-consistent. They are driver timing advisories, not data loss, and are
surfaced by the app as "input interrupted" notices per design.

## Mandatory Windows gate — PASSED (twice)

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1`

- Baseline gate (candidate + build fix): fmt, clippy, test, test-fault,
  deny, cleanroom — all PASS.
- Post-vendored-cpal gate: all PASS again, cleanroom scanned all 722 files
  including the vendored tree.
- GPU snapshot comparisons: the 7 comparisons that fail on Linux against
  Windows references **pass natively on Windows** — they are
  platform-renderer differences, exactly as documented in the Linux
  evidence. No re-baselining was needed or performed. Visual review of
  references (demo 1280x720/2560x1440, gallery, palette, devices, empty)
  confirmed intentional current UI, no clipping/overlap defects.

## Journeys — 16/16 PASS

`cargo test --locked --manifest-path tests/journeys/Cargo.toml --features gui`

All 16 end-to-end journeys pass on Windows in ~32 s, including arrange/
playback, save/reopen, undo/redo, plugin scan/insert/state, recovery/crash,
GUI journeys, null-output comparison and the Link handoff journeys. Journey
harness clippy `-D warnings` and rustfmt clean.

## CLI/audio probes — 7/7 PASS

- `check-link.py` — Radio Walk editable rack, four clips, unchanged PCM
  after draft edit, −2.52 dBFS peak; alignment 600 frames late, −12.5 ms
  correction; silence rejected.
- `check-mcp.py` — Agent Link guards, loopback status/transport, redaction,
  deadlines, discovery, beats, analysis, alignment, new-song,
  plan/apply/reopen.
- `check-create.py` — 32 agent-edited notes, four cutoff points, safe plan,
  rollback, reopen; Moonrise byte-identical at 64/4096 frames; 14 catalog
  operations planned/applied/reopened/rendered.
- `check-pulse.py` — slices, −19.37 LUFS/−4.91 dBFS analysis, four exact
  bars with bass ducking, full export at 107 BPM.
- `check-mix-map.py` — group mute/echo/room/sidechain/level/pan automation
  peak differences, mute isolation, layout neutrality, block invariance.
- `check-live-midi.py` — timing, pitch and block invariance at 120 BPM/48 kHz
  and 93 BPM/44.1 kHz.
- `check-afterglow.py` — 384,000 stereo frames PCM24 byte-identical at
  64/512/4096 block sizes.

## CLAP instrument print — PASS (newly ported)

`cargo test --locked -p rizzdaw -p rizz-test-plugin --features rizz-test-plugin/instrument --test instrument_print`

The test was Linux-only (`#![cfg(target_os = "linux")]`), so previous
Windows gates silently ran zero tests. The port required two genuine
platform fixes (see commit `7218844`): LOCALAPPDATA-based profile isolation
in `AppPaths::system()` consistent with the scan cache, and canonicalized
snapshot paths (Windows `canonicalize` yields `\?\` verbatim paths).
Verified on Windows: instrument discovery in the isolated child, parameter
metadata (Level id 73, 0–128), state capture/recall, stepped parameter
automation with correct per-segment audio, stale/mismatched selection
rejection, non-overwrite protection. 1.87 s.

## Agent Link live verification — PASS (real desktop, real audio device)

Tested against the running Windows desktop app playing `Afterglow-Mix`
(real output device, `null_audio:false` in status) with the real Python MCP
bridge (`scripts/rizz-mcp.py`):

- No listener exists without user activation (paired port shows 0 listeners
  before pairing and after disconnect).
- Status reflects the actual session: playing state, position ticks/samples,
  7 tracks, 48 kHz, 120 BPM.
- `play` accepted; playback audible; position advanced.
- `pause` holds the observed musical tick exactly (4954 frozen across 1.5 s).
- `seek` to tick 3840 lands exactly on bar 2 (960 PPQ).
- Resume continues from the held/seek point (3840 → 6758), never rewinds.
- `stop` returns to the playback start — the resume point 3840, per T-105.
- Without `--allow-transport`, `rizz_transport` is not exposed even with a
  transport-enabled pairing; direct calls fail "Unknown or disabled tool".
- Ctrl+Alt+D disconnects immediately: subsequent status/transport fail with
  structured `timeout` errors; the bridge never retries automatically.
- Tampered pairing file copy: `invalid_pairing` with correct guidance.
- Pairing file discarded after the test per protocol.

## Recording — PASS with documented environment note

- Record panel drives the real input device: three takes written to
  `%LOCALAPPDATA%\RizzDAW\Takes` as mono 32-bit float 48 kHz WAV (WAVE
  extensible), each producing a new arrangement track.
- Capture content path proven end-to-end by the Stereo Mix loopback test
  above.
- Microphone content verification was environmental: the test room was
  silent, so mic takes contain only the noise floor (-75 dBFS). The
  mechanism is proven; a spoken-word take remains a one-minute manual check
  for a release machine.

## Packaging — PASS

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1`
completed a clean release build (~2 min 23 s) and staged
`target/package-rizzdaw` (~36 MB): `rizzdaw.exe`, `rizzdaw-cli.exe`,
`THIRD_PARTY_LICENSES.md` (includes vendored cpal 0.18.2 notice), both
licenses, docs, `scripts/rizz-mcp.py`, and the `examples/afterglow` project
with media/recipes/rack.

Verified from a copied path containing spaces
(`...\clean folder with spaces`):

- Packaged GUI launches and runs (it was the R-PERF test instance).
- Packaged CLI validates `Afterglow-Mix` and runs the beat/analysis
  workflow successfully.
- `check-afterglow.py --cli target/package-rizzdaw/rizzdaw-cli.exe`
  renders byte-identical output to the workspace build:
  sha256 `90629d6cf3f8682c27274705f4c2d896eb5d26df45f05e369c6f42494844d6af`.

## R-PERF-04 — partial measurement, full run deferred

Partial data was collected with the release build playing the R-PERF-01
project (32 tracks, 256 clips, 97 devices) on the real output device:

- One uninterrupted playback run of 14+ minutes (14:38:45–14:52+) and a
  second of 10+ minutes were completed with continuous position advancement
  confirmed throughout; no device-loss events, no faults, audio clean to
  the listener.
- Dev overlay (`--dev-gallery`, release build): engine load avg 11.5%,
  max 21.5% — far below the 40% target. cpu frame p50 4.57 ms,
  ui build p50 1.64 ms.
- **Buffer-size caveat**: the test could not be run at 256 frames. The
  Realtek WASAPI shared-mode device rejects a fixed 256-frame buffer, so
  cpal falls back to the device default of 480 frames (10 ms at 48 kHz).
  This is a hardware/driver constraint, not an application defect; the
  engine ran well within budget at either size.
- **xrun investigation**: the counter was observed climbing ~3–4/minute
  while the machine was under active interactive use (browser, window
  manipulation, screen captures). In a controlled window with the machine
  idle the count stayed flat (zero accumulation over 4+ minutes of
  continuous playback). No glitches were audible at any time. In cpal's
  WASAPI backend the only xrun emission is capture-side data discontinuity;
  the engine-side counter fires when a callback exceeds 100% of its budget,
  which under interactive system load can happen without audible artifacts
  because the 10 ms shared-mode buffer absorbs a late callback. A rigorous
  10-minute zero-xrun measurement on a quiet machine remains to be done;
  the user deferred it as non-blocking given the clean load figures and
  glitch-free audible result.

## Not verified / limitations

- 30-minute pairing expiry and project-change revocation are covered by
  unit/integration tests in `apps/rizzdaw/src/link/tests.rs` rather than
  live waiting; the revocation mechanism itself was proven live.
- Spoken-word microphone content (environmental, see above).
- MIDI hardware devices: none connected to the test machine.
- R-PERF-04 formal 10-minute zero-xrun measurement at 256 frames:
  deferred (see the R-PERF-04 section for partial data and the 480-frame
  hardware constraint).
- Upstream cpal issues #1302/#1402 were assessed against the vendored
  restructure. #1302 (process-wide cached IMMDeviceEnumerator whose STA
  owner thread exits): the vendored worker creates its own fresh enumerator
  per stream and re-acquires endpoints by ID, so stream paths never share
  the cached instance; app-side enumeration happens on the main UI thread,
  which lives for the process lifetime. #1402 (RPC_E_CHANGED_MODE when COM
  thread-pool threads enter an STA via notification callbacks): the app
  performs all stream COM work on dedicated worker threads with per-thread
  COM initialization, never on COM pool threads. Both tickets remain open
  upstream; the vendored fork and the app's threading pattern avoid the
  affected sequences by construction.
