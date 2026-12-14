# RizzDAW — implementation status

## v0.9.0 — core architecture · Windows-verified release

The parallel-core integration: native range review and typed musical edits
from the command line, opt-in paged media and plugin adapters, and a
hardened Agent Link boundary — with serial DSP, resident media and CR-006
VST3 production defaults preserved. `rizzdaw-cli review` measures any
musical range of a saved project (peak, clipping, RMS, gated loudness,
stereo correlation) rendered from the true project origin; `plan`/`apply`
recipes adjust clip gain with revision-checked, never-overwriting
semantics. Opt-in capabilities: `RIZZ_PAGED_EXPORT`/`RIZZ_PAGED_PLAYBACK`
byte-verified paged media and the `RIZZ_MAIN_ONLY` experimental VST3
adapter. Production behavior correction: multi-port CLAP now scans strict
(scanner/runtime agreement); VST3 variants remain fully supported. Agent
Link v1 is status plus optional transport only — proposal verbs are denied
without authenticated v2 pairing, which remains a draft. Full evidence:
[evidence/windows-core-090.md](evidence/windows-core-090.md). Linux
integration evidence: [evidence/T-202-linux.md](evidence/T-202-linux.md)
and the linked T-202 series.

## v0.8.3 — production series · Windows-verified release

The cumulative production milestones — 0.7.2 Sync, 0.8.0 Flow, 0.8.1
Stretch, 0.8.2 Groove and 0.8.3 Rizz Rack — integrated and verified on
native Windows together with the Windows-owned CR-006 VST3 bus negotiation
expansion. Mainstream commercial plugins now host: effects with sidechain
or auxiliary inputs and instruments with multiple outputs load with
main-stereo playback while auxiliary buses are safely deactivated. The
real-plugin matrix passes 8/8 classes (TDR Nova, Surge XT + Effects,
Kontakt 8, Maschine 2, Massive, Reaktor 6 + FX) through instantiate,
processing, state, parameters, editor and removal. The musician's
acceptance test performs a complete production workflow — composition,
stretch printing, rack layering, live multi-output VST3 instrument trust
flow, VST3 effect insertion, freeze/thaw with state, bounce in place,
save/reopen and stereo export — with bit-exact host render determinism
isolated from plugin-inherent variance. Full evidence:
[evidence/windows-production-083.md](evidence/windows-production-083.md).
Read the production guides: [automation](flow-automation.md),
[arrange](flow-arrange.md), [plugins](flow-plugins.md),
[print](flow-print.md), [stretch](stretch.md), [groove](groove.md),
[rack](rizz-rack.md), [sync](plugin-sync.md).

## v0.7.1 — VST3 hosting · Windows-verified release

Native VST3 effect and instrument hosting with Windows editor embedding,
crash-isolated scanning, parameter automation, latency reporting and state
recall — see [docs/vst3.md](vst3.md). Windows gate: 1,127 tests passed, zero
failures, all stages green. Real plugins verified: NI Massive instrument
lifecycle including native editor. Most commercial plugins use sidechain or
multi-output layouts outside the phase-1 stereo scope. Full evidence:
[evidence/windows-vst3-071.md](evidence/windows-vst3-071.md). Dependency
resolution adopted through [CR-005](changes/CR-005.md).

## v0.7.0 — Windows-verified release on main · 2026-12-13

`main` carries Inspire plus the Foundation hardening pass, verified on native
Windows/MSVC and released as **v0.7.0**. The 0.6 Sound and 0.7 Inspire
workflows — instrument tracks, the sound browser, the mixer and the mastering
dialog — ride on the verified Compose/Performance base. Foundation contributes
the WASAPI/CPAL correctness campaign: an upstream-cpal MMCSS task-handle leak
found and fixed, spec-exact punch recording measured on real hardware
(384,000 frames per pass at 4 bars/120 bpm/48 kHz), a zero-xrun ten-minute
performance acceptance and an eight-cell audio matrix, recovery-mode and
unicode-path verification, and a full cross-platform render investigation.
Read the
[Windows Foundation integration evidence](evidence/windows-foundation-integration.md)
and the [Inspire Linux verification](evidence/inspire-linux.md).
Deferred/environment-limited items are listed honestly in the evidence:
the 60-minute soak, a 256-frame endpoint sign-off (needs USB-class hardware),
USB unplug testing, symlink paths and display-scaling inspection. Exact
cross-platform render hashes are machine-dependent at the least-significant
bit; the render-hash policy awaits an owner decision.

## Performance — Windows-verified, included in v0.7.0

`preview/performance` includes Compose, the proposed 0.4 Rhythm tools and 0.5
Performance workflows. Try the [illustrated guide](performance.md) and
[Glass Ferry](../examples/glass-ferry.json). See the
[Windows integration evidence](evidence/windows-performance-integration.md)
(gate, probes, journeys, interactive recording/punch/comping verification,
screenshots, honest unverified list) and the
[Linux integration results](evidence/performance-linux.md). One defect found
and fixed during Windows integration: `.rizz.json` save-path normalization
(regression-tested).

## Compose · included in v0.7.0

`preview/compose` combines the proposed 0.1.1 recording and keyboard fixes,
0.2 arrangement tools and 0.3 instrument workflows. Read the [Compose guide](compose.md)
for the editing, monitoring and plugin limits. Windows verification of these
workflows rides along with the Performance integration above.
See the [Linux integration results](evidence/compose-linux.md).

## Signal — Windows-verified on main · 2026-12-12

The complete consolidated candidate (Signal UI redesign, Studio Flow,
Timeline Takes, Clip View, Sessions, Workspace, Website, Link, Pulse,
Create, Mix, Live, Studio) is integrated and verified on native Windows.
Try the [illustrated workflow](signal.md) for the quick starts, file search,
generator, Sampler, recording, Ideas and export. See the
[Windows integration evidence](evidence/windows-signal-integration.md)
(gate, probes, journeys, interactive verification, screenshots) and the
[Linux verification](evidence/signal-linux.md). Interactive
recording/overdub verification was explicitly deferred this cycle; the
capture pipeline itself remains verified by the link probe.

## Signal preview · 2026-12-12 (superseded)

`preview/signal` builds on Timeline Takes `3dac88d`. Try the [illustrated
workflow](signal.md) for the quick starts, file search, generator, Sampler,
recording, Ideas and export. See [Linux verification](evidence/signal-linux.md).
Native Windows verification of this preview is pending.

## Timeline Takes preview · 2026-12-12

`preview/takes` builds on Windows-verified `main` at `231d716` and includes
Studio Flow. Try [timeline recording and overdubs](studio.md#record-a-take)
or [the adaptive drum grid](pulse.md#make-the-beat-your-own). See
[Linux verification and remaining device checks](evidence/takes-linux.md).
Windows verification of Flow and Takes is pending.

## Studio Flow preview · 2026-12-12

`preview/flow` combines Clip View `da45e90` with the Windows corrections from
`main` through `c7e1712`. Try the [Studio workflow](flow.md) or see
[Linux verification](evidence/flow-linux.md). The new desktop
candidate still requires native Windows integration.

## Clip View — Windows-verified on main · 2026-12-12

The complete consolidated candidate (Studio, Live, Mix, Create, Pulse, Link,
Website, Workspace, Sessions, Clip View) is integrated and verified on native
Windows. The arrangement shows notes, drum patterns and waveforms at the same
time. See [how to read a clip](workspace.md),
[usability research and priorities](clip-view-design.md), [input review](evidence/T-127.md),
[Linux verification](evidence/clip-view-linux.md) and the
[Windows integration evidence](evidence/windows-clip-view-integration.md).

## Sessions preview · 2026-12-12

`preview/sessions` builds on Workspace `60f3aea`. Open [Night Market](../examples/night-market/README.md)
for a 56-second arrangement with editable synth phrases, drum grids and
original sample layers. The [website](../website/README.md) includes ten
illustrated lessons and two downloadable project packs. See [verification](evidence/sessions-linux.md).

## Workspace preview · 2026-12-12

`preview/workspace` includes Link and the website. Start with the
[clip editing walkthrough](workspace.md), [design references](workspace-design.md)
and [Linux evidence](evidence/workspace-linux.md).

| Area | Evidence |
|---|---|
| Drawer, floating tools, shortcuts and browser handoffs | [T-106](evidence/T-106.md), [T-107](evidence/T-107.md), [T-108](evidence/T-108.md) |
| Adaptive piano roll and sampler, floating Mix Map | [T-109](evidence/T-109.md), [T-110](evidence/T-110.md), [T-111](evidence/T-111.md) |
| Recipe review and interrupted take history | [T-112](evidence/T-112.md), [T-113](evidence/T-113.md) |
| Single-click editing, native trims and drum recipes | [T-115](evidence/T-115.md), [integration](evidence/workspace-linux.md) |

Native Windows verification of Workspace is pending.

## Link · Windows-verified on main · 2026-12-12

`main` now carries the complete Link consolidation (Link over Pulse, Create,
Studio, Live and Mix Map), verified natively on Windows 11 x64 MSVC. Follow
[Radio Walk](link.md), read the [design references](link-design.md) or see
the [Windows evidence](evidence/link-windows.md) and
[Linux evidence](evidence/link-linux.md).

| Area | Evidence |
|---|---|
| Desktop pairing, MCP live status and optional transport | [T-96](evidence/T-96.md), [T-97](evidence/T-97.md), [pause fix T-105](evidence/T-105.md) |
| Fixed recording delay comparison | [T-98](evidence/T-98.md) |
| Trusted CLAP print parameter steps | [T-99](evidence/T-99.md), [Studio T-104](evidence/T-104.md) |
| Three variations for each of eight Ideas | [T-100](evidence/T-100.md) |
| Editable rack recipe and repeated beat timing | [T-101](evidence/T-101.md), [T-103](evidence/T-103.md) |
| Windows recording and backend review | [T-102](evidence/T-102.md) |

Windows Link uses a vendored CPAL service ownership correction. See the
[native checks and remaining limitations](evidence/link-windows.md). Also open: real device
clock drift, backing synchronization, live instrument tracks and persistent
plugin parameter lanes. The following entries describe earlier candidates.

## Pulse preview · 2026-12-12

`preview/pulse` builds on Create `1b81eae`. See [the walkthrough](pulse.md),
[research](pulse-design.md), [agent guide](agent-guide.md) and
[Linux integration evidence](evidence/pulse-linux.md).

| Area | Evidence |
|---|---|
| Shared drum engine, CLI and Studio grid | [T-83](evidence/T-83.md), [T-84](evidence/T-84.md) |
| WAV export measurements and MCP tools | [T-85](evidence/T-85.md), [T-87](evidence/T-87.md) |
| Consecutive passes and take picker | [T-86](evidence/T-86.md), [T-91](evidence/T-91.md) |
| Local Ideas assistant and shareable recipes | [T-88](evidence/T-88.md), [T-95](evidence/T-95.md) |
| CLAP instrument patch recall for printing | [T-89](evidence/T-89.md), [T-92](evidence/T-92.md) |
| Attaching audio, review and corrections | [T-90](evidence/T-90.md), [T-93](evidence/T-93.md), [T-94](evidence/T-94.md) |

Remaining: live CLAP tracks and parameter lanes, calibrated device latency,
synchronized backing loops, agent control of transport and native Windows
acceptance. Earlier preview sections describe their respective builds.

## Create preview · 2026-12-12

`preview/create` builds on `preview/mix` (`f0c33b6`). See the
[agent workflow](agent-guide.md), [musical controls](studio.md#start-with-an-idea),
[research notes](create-design.md) and [Linux evidence](evidence/create-linux.md).

| Area | Evidence |
|---|---|
| Discover, inspect, plan and apply project edits | [T-74](evidence/T-74.md), [T-77](evidence/T-77.md) |
| Sample-timed low-pass sweeps in Mix Map | [T-75](evidence/T-75.md) |
| Shared chord, bass and arpeggio generation with swing | [T-76](evidence/T-76.md) |
| Local MCP tools and portable starter songs | [T-78](evidence/T-78.md), [T-79](evidence/T-79.md), [T-82](evidence/T-82.md) |
| Independent CLI review and fixes for MIDI selectors and synth limits | [T-80](evidence/T-80.md), [T-81](evidence/T-81.md) |

The command interface operates on saved projects. Hardware recording,
sampler editing, plugin editors and live transport remain desktop workflows.
Still open: persistent live plugin instruments, plugin parameter lanes,
automatic recording alignment, loop takes and native Windows acceptance.

## Mix preview · 2026-12-12

`preview/mix` builds on `preview/live` (`8f7350b`). Start with the
[Mix Map guide](mix-map.md), [design notes](mix-map-design.md) and
[integration evidence](evidence/mix-linux.md). Native Windows acceptance is pending.

| Area | Evidence |
|---|---|
| Acyclic groups, post-fader sends, ducking, effect returns and sample-timed volume/pan | [T-64](evidence/T-64.md), [T-65](evidence/T-65.md) |
| Canvas, named connections, undo, persistence, automation editor | [T-66](evidence/T-66.md), [T-67](evidence/T-67.md) |
| Review, solo isolation, delayed automation and transport fade | [T-68](evidence/T-68.md), [T-70](evidence/T-70.md), [T-71](evidence/T-71.md) |
| Direct launch, editable track names and large-project framing | [T-69](evidence/mix-linux.md), [T-72](evidence/T-72.md), [T-73](evidence/T-73.md) |

Each track has a main output, one optional post-fader copy and one optional
ducking source. Automation covers volume and stereo balance at constant tempo.
Filter and plugin lanes, tempo maps, more sends per track, live CLAP
instrument tracks and device-clock calibration remain open.

## Live preview · 2026-12-12

`preview/live` builds on Studio `4482953`. See [Linux results](evidence/live-linux.md),
[user guide](studio.md) and [engineering decisions](live-design.md).

| Area | Evidence |
|---|---|
| Editable timeline synth and backing WAV | [T-53](evidence/T-53.md), [T-56](evidence/T-56.md) |
| CLAP instrument rendering and isolated Print CLAP | [T-54](evidence/T-54.md), [T-59](evidence/T-59.md) |
| Record metronome and input-frame count-in | [T-55](evidence/T-55.md) |
| BPM estimation and stereo region fitting | [T-57](evidence/T-57.md) |
| Recursive library, search, audition and import | [T-58](evidence/T-58.md) |
| Independent review and follow-up | [T-60](evidence/T-60.md), [T-61](evidence/T-61.md), [T-62](evidence/T-62.md), [T-63](evidence/T-63.md) |

Live playback in this earlier build covers built-in synth clips. CLAP instruments print
to audio. The entries below
describe earlier baselines.

## Studio preview · 2026-12-12

The [Studio guide](studio.md) covers the Linux development candidate.
Its starting point is `6ea0dac`. Windows verification below applies to that
baseline only. See [Linux results and native screenshots](evidence/studio-linux.md)
and [Studio acceptance](studio-acceptance.md) for the pending
Windows, hardware and listening checks.

| Area | Implementation and evidence |
|---|---|
| MIDI and synthesis | [T-44](evidence/T-44.md): piano roll, computer keys, MIDI input, SMF, loop overdub and a built-in synth |
| Sampling | [T-45](evidence/T-45.md): pitched and slice mapping, transient and manual cuts, waveform editor and 16 steps |
| Capture and preview | [T-46](evidence/T-46.md): device and channel selection, WAV writer, monitor, punch duration and manual offset |
| Navigation | [T-47](evidence/T-47.md): Studio strip, About, loop selection and bar presets |
| Host | [T-48](evidence/T-48.md): Studio tabs, audition, arrangement prints and take imports |
| Persistence | [T-49](evidence/T-49.md): project-scoped Studio extension with save, autosave, recovery and edit-during-save protection |
| Fixture tests | [T-50](evidence/T-50.md): MIDI and sampler interoperability with the original demo song |
| Loop regression | [T-51](evidence/T-51.md): live editor, save/reopen, undo and null-driver wrap |
| Independent review | [T-52](evidence/T-52.md): audio callback ownership and MIDI take boundaries. See the T-44 and T-46 follow-ups for fixes. WASAPI service lifetime remains open. |

This covers parts of R-P2-02 and R-P2-04. One editable draft per instrument
is stored under `project.extensions["org.rizzdaw.studio"]`. The sequencer
prints ordinary audio clips. MIDI tracks in the real-time render plan, CLAP
instrument input, tempo maps, automatic latency measurement and sample-locked
punch recording remain open. See [design notes](studio-design.md).

## Windows baseline

2026-12-12 (Windows integration). **All Wave 2 and Wave 3
work is merged into `main` and verified on native Windows** (Windows 11
x64, MSVC, Rust 1.100.1, RTX 4070 Laptop reference machine). The six-stage
gate passed on the original baseline, on every integration candidate, on
main after every merge and on the final integrated main; all 14 end-to-end
journeys pass; release binaries build, package and launch. Full evidence:
[evidence/windows-integration.md](evidence/windows-integration.md).
See [HANDOFF.md](HANDOFF.md) for what is next. For requirements and task
definitions see `docs/SPEC.md`; for how to work here see `AGENTS.md`.

## What works today

- **Headless DAW.** `rizzdaw-cli` can validate a `.rizz` project, print its
  structure as JSON, and render it offline to WAV — with real decoding,
  resampling, gain/pan, filter, compressor, plugin-delay compensation, and
  bit-identical determinism across block sizes.
- **CLAP plugins end to end** (in-process): crash-isolated scanning with a
  persistent cache, instantiation, parameter metadata + generic control
  model, state capture/restore into `.rizz` state blobs, editors (Win32),
  latency reporting with the restart workflow, missing-plugin placeholders
  that preserve state.
- **Persistence**: atomic verified `.rizz` saves (temp file → verify by
  re-reading → replace), autosave/recovery, schema migrations, presets,
  content-defined unknown-field preservation (via `Extensions`, see CR-002).
- **UI kit**: full design system (theme, Inter/JetBrains Mono fonts, icons),
  widget kit, command palette, keymap, toasts, dockable app shell, GPU
  waveform rendering — frame p95 ≈ 2.3 ms at 2560×1440 in the 32-track
  stress harness, idle CPU ≈ 0%.
- **Editing**: `EditCommand` set, structural-sharing undo/redo with gestures
  and coalescing, clipboard copy/paste/duplicate.

## Wave / task state

| Task | Scope | State |
|---|---|---|
| T-01/T-02 | workspace + frozen contracts (`contracts-v1`) | merged |
| T-10 | `rizz-dsp` built-in processors | merged, 49 tests |
| T-11 | `rizz-media` decode/resample/peaks | merged, 36 tests |
| T-12 | `rizz-persist` `.rizz` format | merged, 61 tests |
| T-13 | `rizz-engine` render core | merged, 54 tests |
| T-14 | `rizz-audio-io` device layer | merged, 43 tests |
| T-15 | `rizz-ui` design system + shell | merged, 63 tests |
| T-16 | `rizz-plugin-clap` CLAP spike | merged, 31 tests |
| T-17 | edit commands + undo | merged, 83 tests |
| T-20 | arrange view interactions + stable-ID UI model | merged, 91 rizz-ui tests, frame p95 1.43 ms |
| T-21 | mixer/device/visualizer views | merged, device curves verified against real DSP |
| T-23 | CLAP host service + engine glue | merged, engine integration 7/7 |
| T-24 | engine adapters + `rizzdaw-cli` | merged, CLI integration 7/7 |
| T-22 | native GUI application | merged, Windows-verified: 30 app tests incl. real CLAP restart/save/retire |
| T-30 | end-to-end journeys | merged: 14/14 journeys pass on Windows (locked and unlocked); manual checks pending |
| T-31 | performance baseline/profiling | merged; reference runbook executed here — R-PERF-01/02/03/05 pass, see [windows-integration](evidence/windows-integration.md) |
| T-32 | independent review | merged: [review](evidence/T-32.md) + [RT follow-up](evidence/T-32-rt-followup.md); remediation merged via T-35..T-43; G-3 acceptance remains with owner |
| T-33 | visual/UI quality review | merged: compact mixer, device contrast and CPU/scope clearance fixed; clip handles and G-4 visual acceptance remain with owner |
| T-34 | implement CR-002 passthrough fields | merged first; passthrough verified through every save path |
| T-35 | offline audio export | merged, Windows-verified incl. one Windows clippy correction (`b1fe989`) |
| T-36 | Linux/Windows portability | merged: Win32 editor hosting preserved, portability layer green on Windows |
| T-37 | engine remediation | merged: callback bounds, bypass ownership, plan continuity, queued tempo, ProcessorBusy API |
| T-38 | persistence remediation | merged: recovery ownership, verified media identity, unknown-field precision |
| T-39 | application plugin state | merged with T-43: saves deferred until CLAP state acknowledged, rejected restores quarantined |
| T-40 | J-6 capture | merged: full-bar capture; 14/14 journeys pass on Windows |
| T-41 | recovery in the application | merged: editor-owned autosave generations, scoped cleanup, verified media |
| T-42 | audio fault recovery | merged: fresh graph after faults, bounded busy retry, explicit Play retry |
| T-43 | J-5 state comparison | merged: exact saved/reopened equality verified on Windows |
| L-PRE | Linux checks and plugin portability | merged: cross-platform fixtures and preflight green on Windows |

See [Wave 3](WAVE3.md) for the exact input revisions, task ownership and
the checks required after these changes come together.

## Contract changes

- **CR-001** (accepted, implemented): `PluginInstance` is not `Send`;
  `PluginDescriptor` gained `audio_ports`; plugin parameter-change events
  exist. See `docs/changes/CR-001.md`.
- **CR-002** (accepted; implemented, merged): the six persisted entity types
  carry opaque data. The save API still accepts `rizz_persist::Extensions`;
  the snapshot wins over stale side data and either read-only marker blocks
  saving. Keep `Extensions` on **every** app save path. See the record and
  tests on `task/T-34`.

## Known caveats and open work (carried from handoffs)

- **Manual/hardware acceptance remains with the owner.** The automated
  suite passes fully on Windows, but listening tests, physical device
  unplug/replug, native third-party CLAP editor interaction and the
  strict-condition R-PERF-04 device run need a human on a quiet machine —
  see the list in [windows-integration](evidence/windows-integration.md).
  The T-32 review counterexamples are remediated in code and covered by
  the passing journeys; G-3/G-4/G-5 sign-off itself is the owner's.
- No manual end-to-end test with a third-party commercial CLAP plugin yet —
  only the in-tree test plugin. Editor embedding (DPI/resize) is incomplete.
- `rizz-engine` uses unsafe `RtCell`; needs independent review (T-32).
- T-22 uses stable IDs. `046dbaa` restored the T-21 demo device chain; its
  Linux dock image matches the baseline byte-for-byte. Live compressor
  detector/gain-reduction values need an engine
  accessor. T-41 retains the controller across Collect and Save and tests
  undo continuity; check the integrated Windows build before acceptance.
- T-37 makes the engine the sole bypass owner. Check wet re-entry and latency
  compensation on the integrated graph before accepting the transition.
- Extreme filter settings can exceed the simple stability bound (documented
  in `rizz-dsp`); filter mode/slope changes are not crossfaded.
- MP3/OGG decode paths have no real-file fixture tests (encoder licensing);
  compile/decoder-presence tested only.
- `ProcessRequested` CLAP events are surfaced but idle processing is not
  wired; T-22 may log/ignore.
- The T-21 production adapter shims were replaced on T-22. T-30 compares
  host output with a plugin-free CLI reference. T-35 separately verifies wet
  CLAP export through the shipped CLI and GUI.
- egui menus don't open inside egui_kittest (harness limitation, documented);
  Edit-menu undo-label coverage verifies the data path instead.
- Pre-existing warning noise: several workspace dependencies are intentionally
  declared but not yet consumed (they are for T-22).
- MPL-2.0 (symphonia) is currently in the dependency tree — accepted during
  build; re-confirm before any distribution decision.

## Verification gate

See [Linux integration evidence](evidence/linux-integration.md) for exact
branch inputs, results and the outstanding snapshot differences.

`powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` runs
fmt, clippy `-D warnings`, workspace tests, `rizz-persist` fault-injection
tests, cargo-deny (licenses/bans/advisories), and the repository hygiene
guard. `main` is green whenever this file says a task is merged.
