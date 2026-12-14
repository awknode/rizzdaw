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
