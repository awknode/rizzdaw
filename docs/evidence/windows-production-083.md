# Windows production integration evidence — v0.8.3

Integration branch: `integration/windows-bus-negotiation`
Base: v0.7.1 release (`54919de`), cumulative merge of
`preview/0.7.2-sync` (`d5b9afc`), `preview/0.8.0-flow` (`855e13a`),
`preview/0.8.1-stretch` (`e8839da`), `preview/0.8.2-groove` (`0e1bdab`),
`preview/0.8.3-rack` (`7c30ea7`), plus the Windows-owned CR-006 VST3 bus
negotiation expansion and CR-007 version adoption (workspace 0.8.3).

## Environment

- Windows 11 x64, Visual Studio 2022 Build Tools, MSVC x64
- Rust pinned by `rust-toolchain.toml`
- Display: 100% scaling (96 DPI), multi-monitor
- No USB audio interface; built-in WASAPI endpoints only
- Installed commercial plugins: Surge XT 1.3.4 (CLAP+VST3), TDR Nova 2.2.3,
  Native Instruments Kontakt 8, Maschine 2, Massive, Reaktor 6

## CR-006 — VST3 bus negotiation expansion (Windows-owned)

Implemented against the Steinberg VST3 specification
(`steinbergmedia/vst3_pluginterfaces`, `ivstaudioprocessor.h`) before
integration, because the 0.7.1 stereo-only gate rejected nearly every
mainstream commercial plugin:

- Bus enumeration classifies main/auxiliary, input/output, audio/event buses.
- Speaker-arrangement negotiation is bounded and validated; plugins that
  reject the proposed stereo arrangement fail distinctly from layout
  mismatches.
- Activation activates exactly the main audio buses (plus event input for
  instruments) and explicitly deactivates every auxiliary bus.
- `ProcessData` carries the complete negotiated topology: preallocated bus
  and channel-pointer storage covers all buses, with null/zeroed entries
  for inactive buses, as Steinberg requires — even though only the main
  stereo pair is rendered.
- Scanner cache format bumped to version 2: previously rejected plugins are
  re-probed automatically, no manual cache deletion.
- Validation scope corrected through measurement of real plugins:
  instruments may carry audio inputs (Maschine, Reaktor, Surge XT all do),
  instrument input types are irrelevant because instrument inputs are never
  activated (Surge XT's aux-typed input), and event input plus audio inputs
  is a valid instrument topology.
- Host parameter cap raised 4096 → 8192: Kontakt 8 exposes 4,145 parameters.
  Internal bound, not a frozen contract.
- `MAX_HOST_BUSES = 32`, `MAX_BUS_CHANNELS = 16` sanity bounds reject unsound
  or corrupt topologies.

## Real-plugin compatibility matrix — 8/8 full lifecycle

Each row passed: scan → instantiate → activate → 512-frame audio processing
→ state save/restore round-trip → parameter read/write → editor open/close
→ repeated insertion/removal. Measured on native Windows, null-audio render
path plus editor windows on the real desktop.

| Plugin | Version | Topology (in/out buses) | Result |
|--------|---------|------------------------|--------|
| TDR Nova | 2.2.3 | [2,1]/[2] — stereo in + mono sidechain aux | PASS all stages |
| Surge XT Effects | 1.3.4 | [2,2]/[2] — stereo in + aux in | PASS all stages |
| Surge XT | 1.3.4 | [2]/[2,2,2] — multi-out instrument | PASS all stages |
| Kontakt 8 | 8.x | []/[2×32] — 32 stereo outputs, 4,145 params | PASS all stages |
| Maschine 2 | 2.x | [2,2,2,2]/[2×16] — audio-ins + 16 stereo outs | PASS all stages |
| Massive | 1.x | []/[2] — plain stereo instrument | PASS all stages (0.7.1 baseline regression check) |
| Reaktor 6 | 6.x | [2]/[2×8] — instrument with audio input | PASS all stages |
| Reaktor 6 FX | 6.x | [2×8]/[2×8] — eight-in/eight-out effect | PASS all stages |

Native editor evidence: Surge XT Effects editor embedded and rendering with
live controls (`acceptance-gui-studio.png`). Editor open/close exercised
programmatically for all eight classes.

Honest scope of "supported": the main stereo pair is what you hear.
Auxiliary buses are deactivated — TDR Nova's sidechain receives no audio,
Kontakt outputs 3–64 are silent, Reaktor FX inputs 3–16 are unfed.
User-routable sidechain/multi-out is documented future work, not a defect.

## Fixture coverage added (CR-006)

The `rizz-test-plugin` VST3 fixture gained topology variants exercised in
`vst3_matrix_probe` and `vst3_host` integration tests: sidechain effect,
multi-output instrument (3 stereo outs), multiple inactive aux buses,
rejected arrangement negotiation, invalid/excessive bus counts, mono main
layout, repeated init/shutdown cycling, state restoration. Existing CLAP
fixture behavior preserved (4/4 suites green throughout).

## Integration

Cumulative merges in order: 0.7.2-sync (transport/ProcessContext wiring —
orthogonal to bus entries, auto-merge verified semantically), 0.8.0-flow,
0.8.1-stretch, 0.8.2-groove, 0.8.3-rack. One textual conflict total
(`docs/vst3.md`), resolved by combining the Linux compatibility notes with
the expanded-bus reality. CR-007 accepted: workspace version 0.8.3,
`Cargo.lock` exactly the 13 expected version entries. The T-164 typed-core
experiment was not integrated, per instructions.

## Verification gate

`scripts/check.ps1` on the consolidated tree:

| Stage | Result |
|-------|--------|
| fmt | PASS |
| clippy | PASS (`--locked --workspace --all-targets -D warnings`) |
| test | PASS — 1,220 passed, 0 failed, 30 ignored across 109 suites |
| test-fault | PASS — 76 persistence fault-injection tests |
| deny | PASS — advisories, bans, licenses |
| cleanroom | PASS — repository hygiene |

Re-run after the final acceptance/picker commits: see gate log summary at
the end of this document.

Focused and opt-in suites (fresh `rizzdaw-cli` + fixtures required — a
stale pre-automation CLI binary caused one false failure during integration,
documented below):

- `session::library` 6/6, `session::arrange` 5/5, `session::stretch` 6/6,
  `session::groove` 8/8, `session::rack` 4/4, `session::lanes` 2/2
- engine transport suites PASS (0.7.2 sync verification)
- GUI journeys 5/5 including plugin scan-insert-save-restore
- real-plugin matrix 8/8 re-verified on the consolidated tree

## Regression verification

- Block-size invariant: identical PCM at 512 and 4096 frames on the
  NightDrive acceptance render.
- Every bundled example project validates and renders.
- 0.7.1-era projects load in 0.8.3 (persistence migration paths exercised
  by the workspace suite).

## Phase 6 — musician's production acceptance test

`apps/rizzdaw/src/acceptance_tests.rs::nightdrive_production_acceptance`
(crate-internal, ignored by default; run explicitly). One automated run
performs the entire workflow against the real session object — no mocks —
in a temporary project:

1. Composes an original 8-bar project: programmed drum pattern, bass,
   chord progression, lead melody, two automation lanes (cutoff step
   points, volume), echo send bus.
2. Saves, closes, reopens: all tracks and lanes restored.
3. Baseline stereo export RMS 0.1412.
4. Imports a plain audio loop; Stretch print at 150%/+2 semitones commits,
   undo restores original media, redo reuses the print (managed-WAV
   non-destructive semantics verified).
5. Crosswind Rizz Rack on the chord track: base RMS 0.1412 → racked RMS
   0.1155, mean-abs-diff 0.0676 — the rack audibly changes the render.
6. Inserts live Surge XT as a second bass-layer instrument through the
   real trust flow (authorize → insert → render rms 0.116 — audible).
   Exercises CR-006 end-to-end: a three-stereo-output instrument playing
   in a real project.
7. Inserts TDR Nova on Lead; full-chain render mean-abs-diff vs baseline
   0.145.
8. Freeze chain → save → close → reopen → freeze intact → re-authorize
   Surge XT (trust flow after restore) → thaw restores the live chain
   including TDR Nova state bytes.
9. Bounce in place consolidates 8 repeated drum clips to one editable
   print (non-freeze path stays editable).
10. Final stereo export RMS 0.116. **Render determinism isolation:**
    with the instrument muted, repeat renders are bit-exact
    (mean-abs-diff 0.000000) — host, native DSP, rack, and the TDR Nova
    VST3 effect path are deterministic. With Surge XT live, runs differ by
    ~0.03–0.04 mean abs: this is the plugin's own free-running
    analog-modelled voice behavior, isolated and documented, not host
    nondeterminism.

Total runtime ~85–95 s. Result: ALL STAGES PASS.

GUI visual evidence: `acceptance-gui-arrange.png` (NightDrive project in
Studio view with plugin browser listing the commercial plugins),
`acceptance-gui-studio.png` (Surge XT Effects native editor embedded).

## Bugs found and fixed during this integration

1. **Live-instrument picker hard-required exactly `[2]` outputs**
   (`studio/live_clap.rs`) even after CR-006 made multi-output instruments
   hostable — the scanner predicate and the UI disagreed, hiding Surge XT,
   Kontakt, Maschine and Reaktor from the picker. Fixed to use the CR-006
   `is_supported()` predicate; verified end-to-end by the acceptance test.
2. **False lanes-test failure traced to stale binary**: the ignored lanes
   tests spawn `rizzdaw-cli.exe` as a child process; a pre-automation build
   produced a deterministic-looking total automation loss. Manual CLI render
   of the same project was correct. Not a product defect; documented as a
   test-operational requirement (rebuild CLI + fixtures first, point
   `RIZZ_FLOW_BIN` at the current tree).
3. Kit clips carry editable patterns and correctly refuse Stretch — the
   acceptance workflow imports plain audio for stretching (product guard
   working as designed, test corrected).
4. (CR-006 phase) instrument validation rejected audio inputs on
   instruments, aux-typed instrument inputs, and miscounted event-input
   topologies — each root-caused against real plugins and fixed at the
   validation layer, never by relaxing the processor invariants.
5. Kontakt enumeration failed on the 4,096 parameter cap — cap raised to
   8,192 after verifying it is an internal bound, not a frozen contract.

## Environment incidents (not product defects)

- Windows linker/paging-file exhaustion (`OS error 1455`, `LNK1106`) when
  compiling the workspace at full parallelism with a nearly full system
  disk: corrupt rlib artifacts produced cascading `E0463` errors. Recovery:
  free disk space, rebuild with reduced parallelism (`CARGO_BUILD_JOBS=4`),
  `CARGO_INCREMENTAL=0`. No source changes involved.

## Not verified (honest list)

- No physical-audio listening tests; all render verification is numerical
  (RMS, mean-abs-diff, spectral content) plus GUI screenshot evidence.
- No USB audio interface endpoint testing; null-audio and WASAPI built-ins
  only.
- Interactive editor resize/DPI behavior beyond programmatic open/close;
  egui automation limits.
- Write-mode automation recording is covered by lane write/punch unit
  tests; no physical control-surface pass was performed.
- High-DPI display scaling beyond 100%.
- 60-minute soak not rerun on the consolidated tree.

## Final gate re-run

`scripts/check.ps1` re-run on the final tree (after the acceptance-test,
picker-fix and bounce commits) — **ALL PASSED**:

| Stage | Result |
|-------|--------|
| fmt | PASS |
| clippy | PASS |
| test | PASS — 1,220 passed, 0 failed, 31 ignored across 109 suites |
| test-fault | PASS |
| deny | PASS |
| cleanroom | PASS (1,763 files) |

The ignored count includes the crate-internal acceptance test, which is
run explicitly with `--include-ignored` and passes all stages (above).

## Packaging and publication

- Release binaries built fresh from the tagged tree in the main checkout
  (`scripts/package.ps1`, release profile, `--locked`): `rizzdaw.exe` and
  `rizzdaw-cli.exe` both report 0.8.3.
- Archive `rizzdaw-0.8.3-windows-x64.zip`: 60,907,095 bytes,
  SHA-256 `442bd03489fcb9d3b239c08545080bd01e958469f206a3e6a87ed0be3c95369c`.
- Pre-publication clean-directory verification: CLI version/validate/render
  (384,000 frames, no clipping), scan-plugins 10 classes, GUI launch and
  clean exit — all pass.
- Post-publication independent verification: the archive was downloaded
  from the published GitHub release, checksum matched exactly, extracted
  into a second fresh directory; CLI validates and renders Night Market
  (2,688,000 frames), scan finds all 10 plugin classes, GUI launches
  responding and exits cleanly.
- Main: merge `f89ea81`, website copy update `e4dadca` (content-only,
  no Rust source difference; binaries exact for the tag).
- Tag: `v0.8.3` (annotated) → `f89ea81`. Published release:
  https://github.com/mojomast/rizzdaw/releases/tag/v0.8.3
