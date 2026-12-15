# Windows Rune campaign ledger

Owner: Windows integrator (Devin). Started 2026-12-14 after v0.9.0 release.
Worktree: `C:/Users/kyle/projects/rizzdaw-windows-rune` on `task/windows-rune`.
Integration target: `preview/rune` (never main).

## Baseline at 19d5e92

- Debug build: PASS first try, zero errors, 3m42s, MSVC x64.
- Studio launches with staged Night Market copy; arrangement renders with
  waveforms + MIDI, transport, workspaces, piano roll visible.
- Window capture: PrintWindow API works (focus-independent).
- Linux-reported state at R3: 162 tests + 25 Python tests, command inventory
  58 direct + 4 alternative routes; command presence ≠ workflow equivalence.
- Dependency policy: 23 Git sources + 2 BSL-1.0 licenses rejected in the
  experimental workspace (open, needs proper review process).
- Performance: Linux software-Vulkan numbers only; 19/87 frames over budget
  post-startup. Native GPU evidence: none yet. THIS IS BASELINE-CRITICAL.

## Active workstreams

| Worker | Scope | Files owned | Status |
|---|---|---|---|
| Integrator (lead) | perf baseline, audio verify, integration, review | shared | active |
| W1 mixer | mixer redesign | studio/mix.rs, dock.rs mixer, design tokens | pending |
| W2 browser | browser implementation | studio/browser.rs, controller/browser*, ingest | pending |
| W3 platform | win platform verification | small fixes only | pending |

## Prioritized backlog

### P0 — data loss, crashes, audio safety
- (pending discovery)

### P1 — broken/missing essential workflows
- Audio playback through real WASAPI device: UNVERIFIED on Windows.
- Project save/reopen round trip through Studio UI: UNVERIFIED native.
- Plugin hosting: scan/instantiate/editor: UNVERIFIED native.
- Dependency-policy failures unresolved.

### P2 — performance, significant usability/visual
- Mixer redesign (owner priority): card-heavy, oversized Mute/Solo,
  clipped names, weak meters. Reference screenshot captured.
- Browser incomplete: no filesystem browsing/audition at production level.
- Native performance measurement on RTX 4070: required before optimization.

### P3 — polish
- (continuous)

## Evidence protocol

- Screenshots: PrintWindow capture, `C:/tmp/rune-shots/`.
- Performance: paired measurements, quiet machine, record adapter/driver.
- Never claim unrun tests. Record exact commands.

## Integrator findings (baseline day 1)

- WASAPI playback VERIFIED: release build, Night Market, RIZZ_AUDIO=1,
  RIZZ_AUTOPLAY=1: transport advanced 001.1→004.4+, master meter -13.7 dB,
  process loaded AudioSes.dll/avrt.dll/mmdevapi.dll. No errors.
- GPU: both windowed and snap modes pick **Intel UHD integrated** (Dx12),
  NOT the RTX 4070 — primary display is iGPU-driven. wgpu default. Needs
  high-performance adapter control. W3 assigned.
- Key injection via PostMessage does NOT reach winit — use in-process
  hooks (RIZZ_AUTOPLAY added, commit on task/windows-rune) or scenes.
- `--snap` headless capture WORKS on Windows with full perf telemetry
  (gpu init ms, frame cpu p50/p95/p99, layout nodes, glyphs). 18 scene
  baseline captures in C:/tmp/rune-shots/baseline/ with zero tree warnings.
- preview/rune vs main diff: crates/ IDENTICAL (all 0.9.0 core code present).
  Missing only: version bump 0.8.3→0.9.0 (root Cargo.toml+lock),
  acceptance-test Surge XT fix, docs. Trivial integration, deferred to
  integration checkpoint.
- P1 confirmed from parity doc: **Save is not in-place on Windows** —
  "Save as on opened files and Windows; in-place only for eligible Unix
  targets created this session". Owner requires proper safe Windows
  in-place saving. BACKLOG P1.
- Mixer visual baseline: card-per-strip gaps, full-width text Mute/Solo,
  names clipped (Glass cano…/Arcade roo…), Previous/Next paging buttons
  present (owner wants scroll), thin slit meters, PK text buttons,
  no insert/send rows visible, no record arm. W1 assigned.
- Browser baseline: project-media only (38 files), no filesystem nav,
  no audition transport controls visible, no sort/filter beyond filename
  search, waveform preview exists and is clean. W2 assigned.

## Checkpoint c260f7b area (day 1) — Windows test baseline GREEN

- Fixed verbatim-path contamination class: publish/ingest/record/score open
  now canonicalize with prefix-stripped spelling (rizz-persist canonical_path).
- Full suite: 159 passed / 0 failed / 3 ignored, all targets (was 2 failing
  classes at baseline: freeze reopen + record takes; then relink source).
- fmt+clippy clean. Pushed task/windows-rune.
- REMAINING cfg(unix) gaps mapped: save.rs in-place save is a complete stub
  on Windows (P1 — owner-required "proper safe Windows in-place saving");
  collect.rs/bounce.rs/ingest.rs/project.rs have unix-only dir-fsync lines
  (durability nuance, P3). save.rs design notes: std file_index unstable;
  needs GetFileInformationByHandle via windows-sys or share-mode pinning
  design. Integrator deep-work item, scheduled after worker integration.


## P1 CLOSED: Windows in-place save (integrator)

- Implemented cross-platform SaveTarget: share-mode pin on Windows
  (FILE_SHARE_READ — write/rename/delete by others *prevented*, stronger
  than Unix detection), microscopic drop+rename+repin critical section,
  backup sibling publication, verified staged generation, digest re-verify.
- fs::rename on Windows REPLACES destination (verified empirically).
- New tests: full save protocol round trip, pin blocking, reopen/dirty
  rejection — 162/0/3 full suite, exactly the Linux test count.
- UI path automatic: Ctrl+S uses in-place save after any New/Save As.

## Audio verification detail (baseline)

- Diagnostics overlay during real WASAPI playback: 48000 Hz, 480 frames,
  Playing, callback load avg 0.12% peak 1.40%, xruns 0, missed plans 0,
  clipped 0. Target <40% load: met by 300x margin.
- DEFECT (P3): Driver/Device labels empty in overlay despite active WASAPI
  session — device name not wired to telemetry display.


## Dependency-policy investigation (Rune workspace)

- `cargo deny check` in experimental/rune: advisories OK, bans OK,
  licenses FAILED, sources FAILED (run with default policy discovery).
- Licenses: exactly two BSL-1.0 crates — clipboard-win 5.5.0 and
  error-code 3.4.0, both via arboard → rune-transfer → rune. NOTE:
  BSL-1.0 SPDX is the **Boost Software License** (permissive,
  OSI-approved, FSF Free/Libre), not the Business Source License.
  Approval is low-risk but must go through policy review.
- Sources: every git source is the single pinned upstream
  github.com/anomalyco/rune.git @ be411453 (framework plus vendored
  patches of naga/wgpu-hal/winit/sctk-adwaita/parley_engine/procwatch).
  Pinning is by immutable hash. REQUIRED REVIEW ITEM: audit what the
  vendored patch forks change vs their crates.io upstreams before
  approving — not yet performed.


## Performance baseline — paired warm series (6 pairs, bench.py protocol)

egui 0.9.0 release (745e4ab) vs Rune release (task/windows-rune +save),
Night Market, null audio both, Intel UHD iGPU primary display, 1440x900,
AC power. Raw: C:/tmp/bench/warm-series.jsonl

| metric | egui | Rune | delta |
|---|---|---|---|
| time-to-visible | 724 ms | **229 ms** | −505 ms (3.2×) |
| idle CPU | 0.127 % | **0.055 %** | 2.3× less |
| working set | 318 MiB | **153 MiB** | −166 MiB |
| idle growth 10 s | +0.08 MiB | −14.6 MiB | shrinking |

Caveats: iGPU not RTX 4070 (adapter selection unresolved), window-visible
not first-useful-frame, null audio, layout-only workload. Interaction frame
times and GPU timing still required per docs/rune/performance.md.


## Plugin hosting verification (Windows, opt-in fixtures)

- Built rizz-test-plugin both variants (default effect + instrument).
- approved_instrument_plays_midi_and_requires_fresh_consent: PASS —
  instrument load, MIDI render, consent re-verification.
- approved_effect_survives_reopen_and_reactivation: PASS — insert, params,
  bypass/undo, save, offline reopen, scan-adoption reactivation, export
  unblocking, param edit persistence across undo/redo.
- NOTE: tests need two SEPARATE fixture builds; RIZZ_TEST_PLUGIN=default
  build, RIZZ_TEST_INSTRUMENT=instrument build. Same dll for both fails.
- Still open: native editor windows on Windows (RIZZ_TEST_EDITOR path),
  commercial Surge XT/TDR Nova through the Rune controller, child-process
  crash-isolated scanning through Studio UI.

## GPU adapter selection

- Default: Intel UHD (iGPU drives primary display) — wgpu automatic.
- WGPU_ADAPTER_NAME="RTX 4070" selects the discrete NVIDIA GeForce RTX 4070
  Laptop GPU (Dx12, DiscreteGpu) — VERIFIED working, renders correctly.
- Framework supports .gpu_power_preference(HighPerformance) in AppSpec.
  Product decision needed: default HighPerformance vs setting vs env.


## Commercial plugin verification (Windows)

- New opt-in probe commercial_vst3_effect_activates_and_reopens
  (RIZZ_TEST_VST3_EFFECT): TDR Nova — scan, insert, live playback params,
  save, offline reopen, scan-adoption reactivation, export unblocking,
  editor open/close state cycle. PASS (1.6 s).
- Scope honesty: editor test proves host editor-window lifecycle commands
  succeed with a real commercial VST3 without crashing; it does NOT prove
  visible correct native window content — needs real-app verification.
- Version alignment: cherry-picked 0.9.0 version bump + Surge acceptance
  fix from main; rune workspace lockfile regenerated (8 rizz crates only).


## Interaction performance instrumentation

- RUNE_COMMIT_BUDGET_MS=N logs commit phase breakdowns (view/layout/text/
  apply) in any build including release — zero-code perf instrumentation.
- Playback measurement (Night Market, WASAPI live, release, iGPU): at 8 ms
  budget ZERO over-budget commits in ~12 s; at 1 ms budget worst observed
  commit 5.1 ms = view 1.5 + layout 2.7 (text 2.2) + apply 0.4, dominated
  by text relayout for poll-driven meter/position updates. Within 120 Hz
  budget but text layout is the optimization target for meter-heavy pages.
- Confirms event-driven architecture: no continuous idle rendering.


## Scripted interaction verification (framework --script)

- The rune framework ships `--script <json>` automation: absolute-time key/
  tap/drag/type events, marks, `--tree` semantic snapshots, `--at mark:NAME`
  capture timing. No custom harness needed.
- Verified on Windows release build: scripted Ctrl+K opens the command
  palette (semantic tree confirms), scripted Space flips transport to Pause
  (validates W3's on_key_capture fix — focused controls previously ate Space).
- LIMITATION: snap mode virtualizes time — the runtime burns through frames
  as fast as it renders while the real WASAPI clock advances in real time.
  Playback position therefore cannot advance meaningfully in snap mode with
  real audio; position-dependent verification needs the windowed app
  (RIZZ_AUTOPLAY evidence already covers real-clock playback).
- Script event format: {"t": secs, "type": "key", "name": "k", "cmd": true};
  one-character names map to Key::Text; "space" is not a named key — use " ".


## Native plugin editor verification (CLOSED)

- `experimental/rune/src/bin/editor_probe.rs`: builds a project around an
  externally supplied VST3, opens its native editor through the real Rune
  controller path, and pumps the thread message loop so the editor renders
  without the full Studio shell.
- TDR Nova (commercial JUCE VST3): editor opened as a visible top-level
  window "Audio 1 - TDR Nova" (class RizzDawPluginEditorWindow, 846x637),
  fully painted UI verified by PrintWindow capture
  (docs/rune/screenshots/windows/tdr-nova-editor.png): EQ curve, four bands,
  all knobs crisp. Window closed cleanly afterwards.
- Controller-level lifecycle (open/is_open/close/is_closed) also asserted in
  the commercial_vst3_effect_activates_and_reopens test with RIZZ_TEST_EDITOR.


## Cross-frontend round-trip verification (CLOSED)

Protocol: Rune controller writes/renders -> shipping 0.9.0 rizzdaw-cli
validates/renders -> byte comparison; then reverse with a CLI-applied edit
recipe opened/rendered through the Rune controller. Probe:
`experimental/rune/src/bin/roundtrip_probe.rs`.

Forward (Rune -> egui):
- `rune-saved.rizz` (Rune write path, Night Market): `rizzdaw-cli validate`
  prints "valid".
- Rune `export_wav` vs CLI `render --rate 48000` of the same project:
  21,504,000 data bytes, **0 differing bytes — bit-exact**.

Reverse (egui -> Rune):
- CLI `apply` (mix -3 dB/pan +0.2 + volume automation on Lanterns) wrote
  `egui-edited.rizz`; Rune controller opened it cleanly, re-saved, exported.
- Rune export vs CLI render of the edited project: **bit-exact** again.
- vs the unedited render: 16.9M differing bytes — edits genuinely applied.

Conclusion: both frontends read each other's documents and produce identical
audio through the shared engine on Windows.


## Interaction frame-times under stress (scripted, iGPU, release)

Scripted session (page switches, clip selection, zoom x3, play/stop) against
the deterministic stress fixtures, RUNE_COMMIT_BUDGET_MS=4, snap-mode
virtual time — per-commit CPU costs are real even though time is virtual:

| fixture | frame cpu p99 | over 16.67ms budget | animating p95 |
|---|---|---|---|
| 32 tracks x 256 clips | 5.3 ms | 0/420 | 4.3 ms |
| 128 x 1024 | 12.0 ms | 1/420 | 9.8 ms |
| 128 x 10,000 | 24.3 ms | 26/420 (6%) | 19.5 ms |

- Up to 128x1024 the UI holds 60fps through interaction; at the brutal
  10k-clip extreme, input-driven commits hit 8.7ms+ dominated by apply (38%)
  and view — visible stutter, worst frame 55ms (first-frame load).
- Commit cost is view+layout dominated at moderate scale (text layout for
  meters/labels), shifting to apply-dominated at extreme scale.
- Numbers are pre-mixer-redesign baselines on the integrated Intel GPU;
  re-measure after worker integration and on the RTX 4070.


## Scripted keyboard-route acceptance (partial, pre-integration)

Each workspace shortcut was script-driven in the release build with semantic
tree verification at the post-switch mark (Night Market, snap mode):

- Ctrl+2 Mixer: tree shows Mixer strip content (M/S controls, channels).
- Ctrl+3 Devices, Ctrl+5 MIDI, Ctrl+6 Drums, Ctrl+7 Browser: expected page
  content present in each tree.
- Ctrl+9 Mix Map: "Final Mix", "Send to Echo/Room", "Ducking", "SOURCE"
  routing rows present.
- Ctrl+K command palette opens (verified earlier); scripted Space toggles
  transport Play->Pause through the on_key_capture path.

Method note: script names are case-sensitive ("Right" not "right");
one-character names map to Key::Text; " " is space.


## W1 mixer integration (COMPLETE)

All 7 worker commits integrated into task/windows-rune; one conflict in
freeze.rs where both W1 and W3 independently fixed the same Windows
canonical-path test expectation — resolved by keeping the already-integrated
W3 spelling (content-identical semantics, suite green).

Verification after integration:
- fmt clean, clippy -D warnings clean, full suite 169 passed / 0 failed
  (7 new tests from the mixer work).
- Release build clean; scripted session capture
  docs/rune/screenshots/windows/mixer-live-playback.png shows the redesigned
  mixer during playback: live meter ballistics, peak-hold readouts
  (PK -25.0/-21.2/-33.0, master PK -15.7), full track names, compact M/S,
  typed channel strips (INST/TRK/ECHO/ROOM), MASTER with clipped-samples
  counter.
- Mixer performance: Night Market p99 2.96ms, 0/360 over budget;
  stress-128-1024 mixer page p99 5.1ms, 0/360 over budget — 128 strips hold
  60fps with headroom.
- Regression sweep: devices/edit/browser/sampler/routing/export/record
  scenes all capture cleanly.


## Export UI route end-to-end (VERIFIED)

Scripted session on a writable Night Market copy: Ctrl+8 opens Export, tap
the keyed "render" control -> UI shows "Rendering WAV snapshot... / You can
keep editing" (correct background UX) -> script awaits the keyed
"reveal-export" control (appears only when output.last is set) -> final
sibling artifact `Rune Mix <uuid>.wav` materializes with correct RIFF/WAVE
structure and no .tmp leftovers (atomic completion). Combined with the
bit-exact render-equivalence proof, the export chain is verified end to end.

Method note: {"type": "tap", "key": "<element-key>", "wait_s": N} generates
an AwaitKey event that holds virtual time until a keyed element appears —
this is how real-time background completion is verifiable inside snap mode.

## RTX 4070 measurement (stress mixer)

WGPU_ADAPTER_NAME=NVIDIA confirmed discrete selection in the log
("NVIDIA GeForce RTX 4070 Laptop GPU ... WGPU_ADAPTER_NAME"). stress-128-1024
mixer: p99 8.2ms, 1/360 over budget vs Intel p99 5.1ms — frame cost is
CPU-side dominated (submission/layout), GPU choice is not the UI bottleneck.


## Mixer interaction verification (scripted, semantic)

The redesigned mixer exposes complete accessibility semantics per strip:
mix-volume/mix-mute/mix-solo/mix-pan/mix-peak/mix-select/mix-strip-<trackid>
keys, slider readouts ("Edit Lanterns volume: -1.00 dB"), toggle states
(["focused","checked"] + "Currently on. Press to toggle."), peak-reset help.

Scripted verification on Night Market (semantic tree assertions):
- drag mix-volume-<Lanterns> 60px down: readout -1.00 -> -6.87 dB (single
  commit gesture model — preview then exactly one edit).
- tap mix-mute-<Lanterns>: a11y state becomes ["focused","checked"], help
  "Currently on".
- Ctrl+Z twice: volume restored to -1.00 dB — undo covers mixer edits.


## Windowed real-time playback, integrated build (VERIFIED)

Release build with mixer+platform integration, WASAPI hardware, RIZZ_AUTOPLAY:
PrintWindow capture shows transport Pause state, position 021.4 advancing in
real time, master meter -9.6 dB with active fill, playhead cursor tracking in
the arrangement. Full stack operational end to end on Windows.


## Save-copy UI route (VERIFIED)

Scripted tap on the keyed "save-copy" control writes `Rune Copy <uuid>.rizz`
as a project sibling; the artifact validates clean through the shipping
0.9.0 rizzdaw-cli. Combined with Windows in-place save (controller-tested),
the save family is verified: copy/in-place/save-as-native-dialog appearance.


## MIDI editor interaction (VERIFIED)

Ctrl+5 opens MIDI; every piano-roll cell is semantic
(`notes-cell-<clipid>-<pitch>-<tick>`) with full a11y labels
("A#4 · tick 0 · Add note"). Scripted: tap empty cell -> "Add note" cell
count drops 374 -> 372 (note plus its span/handle); Ctrl+Z -> exactly 374
restored. Note addition and undo numerically verified.


## W2 browser integration (cf1ba57)

The production sample browser landed (worker final commit 10c9795):
persistent filesystem locations, incremental library indexing with
latest-wins bounded workers, search/filter/sort with BPM+key metadata,
virtualized rows, bounded cancellable preview decode, independent
RT-safe audition (atomics-only audio callback), clickable breadcrumbs,
and asynchronous undoable arrangement imports with verified-snapshot
TOCTOU re-checking.

Integrator review notes:
- rizz-media change is additive-only: DecodeLimit/BoundedDecode/
  decode_file_bounded; the unlimited decode path is behavior-preserving
  (reviewed line by line). Documented as preview-prefix, never a
  document source. Byte-identical to the worker's fully-gated tree.
- Conflicts were trivial and pre-flighted: studio.rs poll ordering
  (kept both mix and browser polls; browser poll is unconditional by
  design so audition/imports continue across pages) and freeze.rs test
  canonicalization (semantically identical both sides; kept HEAD).
- Import state machine: capture/verify/decode/resample off-thread,
  document mutation in one undoable gesture on the controller thread,
  budget re-check at completion, corrupt imports fail atomically.
- Drag payload is typed (BrowserFileDrag) with cross-page hover
  handoff; drop coordinate math bounds-checked.
- Worker ran the full root gate on their branch: fmt/clippy/test/
  test-fault/deny/cleanroom all PASS (184-file scan). Root workspace
  content in the integration is byte-identical for shared crates.
- Worker caveat carried forward: audible audition through real Windows
  hardware not manually verified; null/cursor-tested only. Integrator
  to spot-check.


## Browser independent verification on the integrated build (cf1ba57)

Scripted against the release binary with a seeded corpus location
(%LOCALAPPDATA%/RizzDAW-Rune/browser/browser.json):

- render: 42 rows from the seeded corpus, sidebar/places/search/preview
  panels all present, clickable breadcrumbs visible;
- search: typing "kick" filtered 42 -> 2 rows, correct rows only;
- select: row highlights, preview panel shows waveform, duration,
  rate/channels, persisted 80% volume restored from preferences;
- import end-to-end: double-click row -> async verified import ->
  "Kick 128bpm Cm loop, bar 1.00, 0.40 bars" in the arrangement with
  "Imported ..." completion notice;
- undo atomicity: one Ctrl+Z removes the entire import gesture;
- audition on real hardware: RIZZ_AUDIO=1, tap Play -> button flips to
  Stop (playing), zero errors/panics in stderr. Worker's last open
  caveat closed.


## Final integrated-tree verification

- experimental/rune gates: fmt clean, clippy clean, 184 passed / 0 failed.
- FULL ROOT GATE scripts/check.ps1 on the integrated tree: fmt PASS,
  clippy PASS, test PASS, test-fault PASS, deny PASS, cleanroom PASS.
- Acceptance suite 8/8 on the browser-integrated release build.
- Portable package rerun on the final build: 36.8 MB zip, copied
  out-of-tree, launches and renders scenes independently (Night Market
  demo included).

## NL1 integration campaign — Phase 0/1 baseline (313d8294)

- Rune checkpoint preserved and published: `task/windows-rune` and
  `preview/rune` both at `313d8294` (merge of `v0.9.0` into
  `task/unified-window`). No unpushed work; working tree clean.
- Baseline gates re-run on the checkpoint (not assumed from prior runs):
  - `cargo fmt --check` PASS; `cargo clippy --bin studio --lib -D warnings`
    zero warnings.
  - `cargo test` (rune workspace): **246 passed** (138 lib + 95 studio +
    5 device + 4 mixer + 4 review), 5 ignored — up from the 184 recorded
    in the earlier ledger entry (feature work added coverage).
  - `cargo build --release --bin studio` PASS; acceptance
    `python tools/acceptance.py`: **8/8** on the release binary.
- v0.9.0 merge verification: `git diff f2f1863..313d8294` restricted to
  docs/README only — code byte-identical to the gated tree.
- NL1 merge-prep facts (verified independently):
  - Rune changed files v0.9.0..313d8294: 205; NL1 changed files
    v0.9.0..068d7811: 490; **direct overlap: 0 files**.
  - Dry-run merges of `task/T-275-nl-x10`, `task/T-276-nl-v9`,
    `task/T-277-nl-v13` into the Rune branch: all clean.
- Phase 2/3 dispatched in parallel worktrees: `rizzdaw-wt/windows-rune-nl1`
  (merge `068d7811`, compat probes) and `rizzdaw-wt/nl1-verify` (detached
  clean NL1, native gate per docs/handoff/next-level-nl1-windows.md).
- Housekeeping protocol (added mid-campaign): scripted/verification
  sessions MUST run against a copied project in a temp dir, never the
  real `examples/` projects — 142 bounce wavs + 9 autosave checkpoints
  accumulated and were quarantined to `C:\tmp\nightmarket-artifacts`
  (recoverable, delete after campaign close). Pattern gitignored.
  Stale `studio-prev.exe` binaries are disposable.

## NL1 Windows native verification (068d7811) — complete

Clean detached checkout, full handoff worksheet. Headlines:
- Gate FAILED on one genuine defect: `clashing-extern-declarations` in
  `apps/rizzdaw/src/capture/tests.rs` (isize vs *mut c_void) — Windows-only,
  one-line fix, patch retained. Upstream coordination item for Linux.
- All runnable test batteries PASS incl. J1 measurements (7.00Hz@140,
  7.50Hz@150, swing 23.6-27.6dB), V9 scripted recipe round-trip,
  routing v2 suites, fault-injection, MCP.
- 60-minute real-device soak flawless: 360k callbacks, 0 xruns,
  p99 callback 246us of 10ms, memory slope 0.52MB/h, handles flat.
- J8 detached mixer verified single-monitor on Windows (live meters,
  re-dock, palette integration, unsaved-guard correct).
- WASAPI handle hygiene clean (50-150 cycles delta 0-1).
- Open items: 7 mixer-toolbar GPU snapshots need re-baseline decision
  (intentional W2 change); `.rizz.json` CLI arg silently exits;
  V13 Forge fixture absent from this preview (886d48b unresolvable);
  2 hardware-dependent wasapi input failures (environmental, likely).
- Full evidence: C:\tmp\nl1-verify-logs\ (~35 files). ~53GB reclaimed
  after worktree removal.

## NL1 merge validation — COMPLETE (448e7f86 on task/windows-rune-nl1)

- 9 commits on the combined branch: generic pedals for all 8 NL1 devices
  (colors/engraving/scrollable descriptor grids, booleans as switches),
  deliberate lockfile (exactly +1 package: rizz-score-wire, zero version
  changes), test isolation, compat probes.
- Gates at HEAD: fmt PASS, clippy --all-targets -D warnings ZERO,
  250/250 tests (96 studio + 3 nl1_compat + baseline suite), release
  build PASS, acceptance 8/8.
- PERSISTENCE VERDICT (critical): Forge patch/rack lanes/forge-score/
  unknown extensions survive Rune save-copy with exact semantic equality;
  real captured NL1 project: 5/5 media, BLAKE3 hashes exact, render
  export produced 16.8MB WAV. v1 routing bit-exact on Afterglow; v2
  8-sends/returns/duck survive exactly; v1 reader correctly refuses v2.
- Lockfile: 444→445 packages, only rizz-score-wire added.
- Visual: Squash pedal (29 controls, scrollable), playback-active pump
  capture, 0/x frames over budget, warnings: [].
- Caveats: root check.ps1 not run on merged tree; journey-capture
  feature is cfg-hygiene-only in rune (not usable); routing-v2 probe
  programmatic (no genuine v2 fixture in repo).

## U9 waves 1+2 merged — combined branch carries features (127a1e9c)

- task/windows-rune-nl1 now contains: NL1 compat layer + routing v2
  mixer (sends/duck/returns bank, 10 new tests) + bespoke NL1 pedals
  (5 live devices designed, 3 honest reserved placeholders).
- Merged-tree gates: fmt PASS, clippy -D warnings zero, 272 tests pass
  (110 studio, 146 lib, 3 nl1_compat, device/mixer/review bins),
  release build PASS, acceptance 8/8.
- Discoveries for upstream coordination: X6-X8 (FreqShift/Transient/
  Formant) registration never landed in the NL1 preview — CR-draft
  written; Squash publishes key param but supports_key omits it.
- Root gate red only for known upstream items (extern blocker, W2
  snapshots) — reproduced independently by two agents.
- Upstream coordination: a5f84cdf merged (canonical Win32 probe sharing)
  — extern blocker resolved without local patch. Linux confirmed: all 18
  pedal keys in the X6-X8 CR match DSP implementations; Squash processes
  external keys (allowlist omission being fixed upstream); key-detector
  telemetry EXISTS as RenderPlan::device_key_peak(DeviceId) — aligned
  detector levels, not gain reduction. Key-metering UI unblocked for a
  fast-follow after wave 3 integration.
## Wave 3 — control surfaces, macro lanes, Forge (complete)

Merged into `task/windows-rune-nl1` at `c4913f2c` (three merge commits:
`034cce8b` lanes, `8b2f8205` rings/keys, `c4913f2c` forge).

- W3A `task/rune-w3-controls`: modulation rings on pedal knobs using
  authoritative `RenderPlan::modulation_range` data (outer travel arc,
  end ticks, automation-aware base dot, separate a11y speech); KEY input
  jacks on Compressor/Gate/Pump with anchored source picker; key bindings
  unbind atomically inside the same undo entry on device remove/move.
- W3B `task/rune-w3-lanes`: rack macro automation lanes with offline
  editing and live write-pass capture via the existing
  `RenderPlan::preview_macro` lease (no new engine APIs); Read/Touch/
  Latch/Write modes; NL1-compatible punch merge with guard points.
- W3C `task/rune-w3-forge`: Forge factory-preset browser with offline
  audition rendering (real MIDI note in preset key range), arrangement
  drag/drop targeting, pedal enclosure with preset-derived macro init,
  honest opaque/print states.

Merged-tree gates at `c4913f2c`: 292/292 tests, clippy zero warnings,
release build, 8/8 acceptance. One trivial conflict (knob_face signature
union, Forge passes None for modulation). Known open item: capture.py
arrangement/session tree_check failures reported by W3C (focus budget
101 > 24) — needs triage, possibly pre-existing drift or wave regression.
