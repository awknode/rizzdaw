# RizzDAW — Execution Specification (Prototype + Roadmap)

Status: **Approved (G-0). Phase 1 in progress.**
Spec version: 0.2 (2026-12-11)
This is the authoritative specification for RizzDAW. It lives in the repository
(`docs/SPEC.md`) so that any contributor or agent can pick up development.

---

## 0. Context, clean-room rules, and readiness

### 0.1 What we are building

RizzDAW is an open-source (MIT-style) digital audio workstation written in Rust, with a modern, GPU-rendered user interface. This spec covers:

- **Phase 1 (Prototype):** fully specified, with requirements, contracts, task packets, and acceptance evidence. A user can arrange audio clips on tracks, mix them through built-in effects and CLAP plugins, hear the result in real time, render it to a WAV file, and save or reopen the project in RizzDAW's own file format, with undo.
- **Phases 2–5 (Roadmap):** outcome-level requirements and architectural hooks that Phase 1 must not block. Each phase gets its own detailed task packets when it starts.

Spec depth: **feature/application plus coordination-heavy**, because multiple subagents build in parallel and share contracts. Real-time audio safety and file durability are treated as high-consequence.

### 0.2 Originality policy (binding on every builder, reviewer, and integrator)

RizzDAW is original work. Its behaviour is defined only by this spec, public
standards and specifications (CLAP, VST3, WAV, and so on), public library
documentation, and general audio-engineering knowledge.

**R-CR-01 — Forbidden sources.** Builders and reviewers must not copy from, or
reference, any other DAW's binaries, decompiled or disassembled material,
extracted assets, presets, samples, models, strings, or proprietary file
formats. If a builder thinks they need such information, they stop and record
a question (`Q-n`) for the owner instead.

**R-CR-02 — No foreign identifiers.** The repository must not contain the names
of other commercial DAW products, their internal identifiers, or their file
extensions. `scripts/cleanroom-check.ps1` enforces a denylist in every check
run.

**R-CR-03 — Implementation authorship.** Implementation code is written only by
contributors or agents whose context consists of this spec, the repository,
and public documentation.

**R-CR-04 — Own formats.** Every file format, schema, field name, wire
protocol, and identifier in RizzDAW is designed fresh in this spec or by the
builders. Public plugin and audio standards are used as published.

Verification: inspection at each merge, the automated denylist check, and a
review checklist item in G-3.

### 0.3 Decision log

**Owner decisions (K)**

| ID | Decision |
|---|---|
| K-1 | Product name: **RizzDAW**. Repository/crate prefix: `rizz`. |
| K-2 | Implementation language: **Rust**. |
| K-3 | License: **MIT or similar permissive license**. |
| K-4 | RizzDAW uses **its own file extensions and formats** (§5). |
| K-5 | Phase 1 scope: audio I/O, transport, audio tracks with clips, built-in devices (gain/pan, filter, compressor), timeline and mixer UI, own project format with atomic saves and snapshot undo, in-process CLAP hosting. The remaining features are planned (§9) and must not be blocked. |
| K-6 | **Cutting-edge UI** (§6). |
| K-7 | The spec is structured to be **built by parallel subagents** (§10). |
| K-8 | Clean-room rules in §0.2. |

**Reversible defaults (D).** Each default lists its rationale and the impact if it turns out to be wrong.

| ID | Default | Rationale | Impact if wrong |
|---|---|---|---|
| D-1 | License `MIT OR Apache-2.0` (dual), the Rust ecosystem norm. | Satisfies K-3 and adds Apache's patent grant. | Relicensing to MIT-only is trivial early on. |
| D-2 | Windows 10/11 x64 is the primary target. Only cross-platform crates are used, so macOS and Linux remain possible later. | Matches the owner's machine. | Platform-specific code must stay behind traits (`rizz-audio-io`, plugin GUI windows). |
| D-3 | UI stack: **egui + eframe on the wgpu backend**, with custom wgpu paint callbacks for waveforms, meters, and the visualizer. | Mature, fast to iterate, AccessKit accessibility built in, headless UI testing via `egui_kittest`, GPU rendering. Immediate mode suits fast-changing DAW views. | If spike T-15a shows the visual target cannot be met, switch the UI crate only. The engine and document are UI-agnostic by contract. |
| D-4 | Audio I/O through **cpal** (WASAPI shared mode in Phase 1). ASIO is excluded from Phase 1 because Steinberg's ASIO SDK licensing is incompatible with D-1 unless separately resolved. | Permissive license and maintained. | Exclusive-mode WASAPI is possible later through cpal or a custom backend. |
| D-5 | CLAP hosting through **clack-host / clack-extensions** (MIT OR Apache-2.0). Fallback: raw `clap-sys`. | Safe wrappers and an actively maintained host library. | Spike T-16 verifies this before integration. |
| D-6 | Audio decoding through **symphonia** (MPL-2.0, used unmodified). | Pure Rust; covers WAV, FLAC, MP3, OGG. MPL is file-level copyleft and compatible with distributing an MIT project when the library is unmodified. | If the owner rejects MPL, use `hound` (WAV only) plus `claxon` (FLAC). |
| D-7 | Allowed dependency licenses: MIT, Apache-2.0 (including the LLVM exception), BSD-2/3-Clause, ISC, Zlib, CC0-1.0, Unicode-3.0, Unlicense, MPL-2.0 (unmodified dependencies only), OFL-1.1 (fonts only). **Denied:** GPL, LGPL, AGPL, SSPL, and proprietary SDKs. | Keeps the project permissive. | Changing the list requires an owner decision. |
| D-8 | Internal audio format: 32-bit float, non-interleaved (planar), engine sample rate equal to the device rate (44.1 or 48 kHz), maximum block size 4096 frames. | Standard and simple. | Changing to f64 internally is a contained change in `rizz-engine` and `rizz-dsp`. |
| D-9 | Musical time is stored as integer **ticks at 960 PPQ**. Phase 1 has a single project tempo and a 4/4 meter; the tempo map arrives in Phase 2. | Deterministic arithmetic and a common resolution. | The tempo-map design is planned in R-P2-03. |
| D-10 | Dependency versions: the latest release published at least 7 days before adoption, pinned through `Cargo.lock`. Toolchain pinned with `rust-toolchain.toml`. egui 0.38 requires Rust ≥ 1.95. | Supply-chain hygiene. | — |

**Open questions (Q).** None of these block Phase 1.

| ID | Question | Blocks |
|---|---|---|
| Q-1 | Public repository hosting (GitHub or similar) and when to publish. | Nothing in Phase 1. A local git repository with no remote is used until the owner decides. |
| Q-2 | Should MPL-2.0 (D-6) remain allowed? | Only T-11 if the answer is no. |
| Q-3 | ASIO support path (GPLv3 is incompatible; Steinberg's proprietary agreement is the alternative). | R-P2-09 only. |

### 0.4 Readiness verdict

- **Spec readiness:** Phase 1 is execution-ready **after owner sign-off (G-0)**. Phases 2–5 are roadmap-ready only.
- **Environment:** the Rust toolchain is **not installed** on the build machine (verified 2026-12-11; `cargo` and `rustc` are missing). MSVC Build Tools 2022 (14.44) and Windows SDK 10.0.26100 are present. Task T-00 installs and verifies the toolchain.
- **First ready task after G-0:** T-00.

---

## 1. Outcomes and primary journeys

### 1.1 Users

Music producers and hobbyists on Windows who want a fast, good-looking DAW, and developers who want a hackable, permissively licensed Rust DAW.

### 1.2 Phase 1 primary journeys (acceptance is defined in §11)

- **J-1 Arrange and play.** Launch RizzDAW, create a new project, drag two WAV files from the file browser (or Windows Explorer) onto the timeline, move and trim the clips, press Space, and hear them in time with a moving playhead.
- **J-2 Mix.** Adjust track volume and pan, add a Filter and a Compressor to a track, tweak their parameters during playback without clicks, and watch the meters and the master visualizer respond.
- **J-3 Save, quit, reopen.** Save the project as `MySong.rizz`, quit, relaunch, and open it. Everything is restored identically: clips, positions, devices, parameters, and plugin state.
- **J-4 Undo.** Perform ten edits, undo all of them, redo five, and confirm the document matches the expected states.
- **J-5 Plugin.** Scan for CLAP plugins, insert one on a track, change a parameter, open its editor window, save, reopen, and confirm the plugin state is restored.
- **J-6 Render.** Render the project to a WAV file. The rendered file matches real-time playback, and offline rendering produces the same result across block sizes.
- **J-7 Crash safety.** Kill the process during an autosave or save. On relaunch, no project file is corrupted, and the newest recoverable state is offered.

### 1.3 Non-goals for Phase 1

MIDI, instruments, and the piano roll; audio recording; sends and group buses; tempo automation; parameter automation lanes; the out-of-process plugin sandbox; VST3 and LV2; render-ahead and multithreaded graph processing; time-stretching; MP3 export; project history browsing; extensions; macOS and Linux packaging. Each of these is planned in §9.

---

## 2. Architecture

### 2.1 Process and thread model (Phase 1)

```
┌──────────────────────── rizzdaw.exe ───────────────────────────┐
│ UI thread (eframe)                                              │
│   owns: Document (immutable Arc tree), UndoStack, UI state      │
│   on edit: Document' = command(Document); push undo snapshot    │
│            plan = compile(Document') ──► PlanQueue (SPSC)        │
│   writes:  ParamBlock atomics (fast parameter path)             │
│   reads:   EngineStatus atomics, MeterQueue, ScopeQueue         │
│                                                                 │
│ Audio thread (cpal callback)          ── real-time; no alloc,   │
│   swaps in the newest RenderPlan at a block boundary  locks, IO │
│   sends retired plans ──► RetireQueue (SPSC)                    │
│   renders: clips → device chains → fader/pan → master → device  │
│                                                                 │
│ Collector thread: drops retired plans (deallocation off RT)     │
│ Worker threads (non-RT): media decode/resample, peak building,  │
│   plugin scanning, autosave serialization                       │
└─────────────────────────────────────────────────────────────────┘
```

**Rules**

- The **document** is the single source of truth. It is immutable: edits produce a new version through structural sharing (`Arc` plus `Arc::make_mut`). The engine never reads the document. It reads only a compiled **RenderPlan**.
- A **RenderPlan** is an immutable, preallocated description of everything the audio thread needs: tracks, clip schedules, references to decoded audio buffers, device instances, routing, and latency compensation. Building a plan may allocate. Executing one must not.
- **Device instances carry state**, such as filter memories and compressor envelopes. When a plan is recompiled, unchanged devices keep their instances, matched by `DeviceId`, so editing one track never resets the DSP state of another or causes clicks.
- **Fast parameter path:** each device parameter has an atomic slot in a shared `ParamBlock`. The UI writes to it, and the audio thread reads it and smooths it. Moving a knob does not trigger a plan recompile. Structural edits (adding, removing, or moving clips, devices, or tracks) do.

### 2.2 Crate workspace (proposed paths; T-01 creates them)

Repository: <https://github.com/mojomast/rizzdaw> (public). Clone it anywhere; docs use `<repo>` for the clone root.

| Crate | Kind | Responsibility | Depends on |
|---|---|---|---|
| `crates/rizz-core` | lib | Document model, IDs, time units, parameter descriptors, the edit-command API, the undo stack, and engine message contracts. Pure Rust with no I/O. | serde |
| `crates/rizz-dsp` | lib | Built-in DSP processors. Pure, allocation-free processing, unit-testable in isolation. | rizz-core (parameter descriptors only) |
| `crates/rizz-media` | lib | Audio file decoding, resampling to the engine rate, the decoded-buffer cache, waveform peak pyramids, and the peak cache. | rizz-core, symphonia, rubato, blake3 |
| `crates/rizz-engine` | lib | Plan compiler, real-time renderer, transport, latency compensation, metering taps, offline render, and the engine status contract. | rizz-core, rizz-dsp, rizz-media (buffer handles), rizz-plugin (trait) |
| `crates/rizz-audio-io` | lib | Device enumeration, opening and closing streams, the device-change and error policy, and the bridge from the cpal callback to the engine. | rizz-engine, cpal |
| `crates/rizz-persist` | lib | `.rizz` container, schema, migrations, atomic save, autosave and recovery, preset files. | rizz-core, serde_json, zstd, blake3 |
| `crates/rizz-plugin` | lib | Plugin-host abstraction trait (format-agnostic) and the plugin registry and scan cache. | rizz-core |
| `crates/rizz-plugin-clap` | lib | In-process CLAP implementation of the `rizz-plugin` traits. | rizz-plugin, clack-host, clack-extensions |
| `crates/rizz-ui` | lib | All egui UI: design system, views, widgets, wgpu paint callbacks. | rizz-core, rizz-engine (status types), rizz-media (peaks), rizz-plugin |
| `apps/rizzdaw` | bin | The shipped GUI application. Wires everything together. | all |
| `apps/rizzdaw-cli` | bin | Headless tools: `render`, `info`, `validate`, `scan-plugins`. Used heavily for automated verification. | core, engine, media, persist, plugin(-clap) |
| `test-support/rizz-test-plugin` | cdylib | A tiny CLAP test plugin (gain plus a state blob) built with `clack-plugin`, used by automated tests. | clack-plugin |
| `test-support/rizz-fixtures` | lib | Generators for synthetic test audio (sines, impulses, noise, DC) and fixture projects. No third-party audio content. | rizz-core |

**Dependency direction is enforced.** The UI may not depend on `rizz-audio-io` internals. Only `apps/*` wire the concrete implementations together. `rizz-engine` must compile and test without cpal or egui.

### 2.3 Shipped entrypoint and real execution path

- The shipped entrypoint is `apps/rizzdaw` → `eframe::run_native` → `RizzApp`. `RizzApp` owns `EditorState` (document plus undo), `EngineHandle` (plan and parameter queues), `AudioIo` (cpal stream), and `PluginRegistry`.
- **Test substitutes:** `NullAudioIo` (drives the engine from a timer thread with no device) and `OfflineRenderer` (drives the engine as fast as possible into a buffer). Both call **the same** `Engine::process_block` as the real callback. They are enabled only by CLI flags or `#[cfg(test)]`. `rizzdaw.exe --null-audio` exists for automated UI journeys on machines without audio devices and is clearly labelled in the UI ("Null audio device").
- The developer style gallery (§6.6) is reachable only with `--dev-gallery` or a debug build.

---

## 3. Shared contracts (owned by T-02; frozen before Wave 1)

These are the authoritative interfaces. Each is defined as Rust types in `rizz-core` (T-02) with doc comments. Signatures below are the required shape. T-02 may refine names but must keep the semantics.

### 3.1 Identity and time

- `TrackId`, `ClipId`, `DeviceId`, `MediaId`, `PluginInstanceId`: 128-bit random IDs (UUID v4 in the serialized form), unique within a project, never reused, stable across save and load.
- `Ticks(i64)`: musical time at 960 PPQ (D-9). `Samples(i64)`: time in samples at the engine rate.
- `TempoBpm(f64)`, range [20.0, 999.0], default 120.0. Phase 1 conversion: `samples = ticks * 60 * sample_rate / (bpm * 960)`. The result is rounded to the nearest sample, with half rounding away from zero, and is always computed from absolute positions, never accumulated.
- Grid: bar = 4 beats = 3840 ticks in Phase 1.

### 3.2 Document model (Phase 1 subset; extensible)

```text
Document {
  meta: ProjectMeta { title, created_utc, modified_utc, app_version }
  tempo: TempoBpm
  sample_rate_hint: u32           // last engine rate, informational only
  loop_range: Option<(Ticks, Ticks)>, loop_enabled: bool
  tracks: Vec<Arc<Track>>         // order = display order
  master: Arc<MasterBus>
  media: Map<MediaId, MediaRef>   // a project-level pool of referenced files
}
Track { id, name, color: Rgb, kind: Audio,
        clips: Vec<Arc<Clip>> (sorted by start, overlaps allowed; later clip wins),
        devices: Vec<Arc<DeviceSlot>>, volume_db: f32 [-inf..+6], pan: f32 [-1..1],
        mute, solo: bool }
Clip  { id, media: MediaId, start: Ticks, length: Ticks,
        source_offset: Samples (at the media's native rate), gain_db: f32 [-inf..+24],
        fade_in: Ticks, fade_out: Ticks, fade_shape: Linear|EqualPower, name, color? }
MasterBus { devices: Vec<Arc<DeviceSlot>>, volume_db: f32 }
DeviceSlot { id: DeviceId, enabled: bool, kind: DeviceKind, params: ParamValues }
DeviceKind = Builtin(BuiltinKind: GainPan|Filter|Compressor)
           | Clap { plugin_id: String, instance: PluginInstanceId, state: Option<Blob> }
MediaRef { id, path_relative: Option<String>, path_absolute: String,
           content_hash: Blake3Hex, channels, native_rate, length_frames }
```

Invariants, which T-02 enforces with constructor and validation functions and unit tests:

- Clip `length > 0`.
- `fade_in + fade_out ≤ length`.
- `source_offset ≥ 0`, and `source_offset` plus the clip's sample length never exceeds the media length. This is clamped at plan compile time and reported as a validation warning.
- IDs are unique.
- Every `MediaId` referenced by a clip exists in `media`.

### 3.3 Parameter descriptors

Each built-in device publishes `&'static [ParamDesc]`:

```text
ParamDesc { key: &'static str (stable, snake_case; persisted), name, unit: Db|Hz|Ratio|Ms|Percent|Pan|None,
            min, max, default, scale: Linear|Log|Db, smoothing_ms: f32 }
```

Parameter keys are part of the file format and must never be renamed without a migration.

### 3.4 Edit commands and undo (API owned by T-02; implemented by T-17)

- `fn apply(doc: &Arc<Document>, cmd: &EditCommand) -> Result<Arc<Document>, EditError>`. Commands are pure. Examples: `AddTrack`, `RemoveTrack`, `MoveTrack`, `AddClip`, `MoveClip{dx, to_track}`, `TrimClip{edge, delta}`, `SplitClip{at}`, `DeleteClips`, `SetClipGain`, `SetFade`, `AddDevice{track|master, index, kind}`, `RemoveDevice`, `MoveDevice`, `SetParam{device, key, value}`, `SetTrackMix{volume|pan|mute|solo}`, `SetTempo`, `SetLoop`, `SetPluginState`.
- `UndoStack`: snapshots of `Arc<Document>`. These are cheap because of structural sharing.
  - `push(label, doc)`, `undo() -> Option<Arc<Document>>`, `redo()`.
  - A new push clears the redo stack.
  - Capacity is 256 entries (oldest dropped).
- **Gestures:** `begin_gesture(label)` / `end_gesture()`. Continuous drags (moving clips, dragging knobs) produce **one** undo entry per gesture, not one per frame.
- A `dirty` flag tracks whether the current document differs from the last-saved document (pointer identity of the saved snapshot).

### 3.5 Engine contracts

```text
trait EngineCommandSink { fn submit_plan(Arc<RenderPlan>); fn transport(TransportCmd); }
TransportCmd = Play | Stop | Seek(Ticks) | SetLoop(Option<(Ticks,Ticks)>, bool)
EngineStatus (atomics, read by UI each frame):
  playing: bool, position_samples: i64, xrun_count: u64, missed_plan_count: u64,
  callback_load_pct_avg: f32, callback_load_pct_max_recent: f32, sample_rate: u32, block_size: u32
MeterFrame { target: Track(TrackId)|Master, peak_l, peak_r, rms_l, rms_r }  // via MeterQueue (SPSC)
ScopeQueue: SPSC ring of master output samples (mono sum), for the visualizer
fn Engine::process_block(&mut self, out: &mut [&mut [f32]], frames: usize)  // the one real-time entry point
```

`RenderPlan` is opaque to the UI. It is produced by `rizz_engine::compile(&Document, &MediaCache, &PluginRegistry, EngineConfig) -> Result<RenderPlan, CompileReport>`.

### 3.6 Plugin host abstraction (owned by T-02; CLAP implementation in T-16/T-23)

```text
trait PluginFormat { fn scan(&self, paths) -> Vec<PluginDescriptor>; fn instantiate(&self, id, cfg) -> Result<Box<dyn PluginInstance>> }
PluginDescriptor { format: Clap, id: String, name, vendor, version, path, features: Vec<String>, is_instrument: bool, is_effect: bool }
trait PluginInstance: Send {
  fn activate(&mut self, sample_rate, max_block) -> Result<()>; fn deactivate(&mut self);
  fn audio_processor(&mut self) -> Box<dyn PluginProcessor>;   // moved into the RenderPlan; RT-safe
  fn params(&self) -> Vec<PluginParamInfo>; fn set_param(&self, id, value);  // via event queue to processor
  fn latency_samples(&self) -> u32;
  fn save_state(&mut self) -> Result<Vec<u8>>; fn load_state(&mut self, &[u8]) -> Result<()>;
  fn has_editor(&self) -> bool; fn open_editor(&mut self, parent: EditorParent) -> Result<()>; fn close_editor(&mut self);
}
trait PluginProcessor: Send { fn process(&mut self, inputs, outputs, frames, events) ; }  // RT-safe
```

This trait is the seam that Phase 2's out-of-process sandbox will implement transparently (R-P2-01).

### 3.7 Contract change procedure

After the freeze, any change to `rizz-core` public types or §3 contracts requires a change record at `docs/changes/CR-nnn.md` covering: the reason, the old and new behaviour, the affected crates and tasks, the compatibility impact, and the checks to rerun. Only the contract owner (the integrator) merges CRs, and affected tasks are notified in their handoff.

---

## 4. Requirements — Phase 1

Priority: **M** = must for the prototype, **S** = should (finish if time allows; otherwise move to Phase 2 explicitly).

### 4.1 Real-time safety (R-RT) — high consequence

**R-RT-01 (M) — No blocking in the audio callback.**
- Scope: `Engine::process_block` and everything it calls, including `PluginProcessor::process` wrappers on the host side.
- Rules: no heap allocation or deallocation, no locks (`Mutex`, `RwLock`, or blocking channels), no file or console I/O, no logging, and no thread spawning or joining.
- Allowed: atomics, wait-free SPSC queues (`rtrb`), and preallocated memory.
- Verification:
  1. Tests run `OfflineRenderer` on fixture projects under `assert_no_alloc` (or an equivalent global-allocator guard), with the allocation check enabled for the duration of every `process_block` call. Any allocation fails the test.
  2. Reviewers check for `Mutex` usage reachable from `process_block` (inspection in G-3).
- Plausible wrong implementation this catches: a `Vec::push` into a meter buffer, a `String` format in an error path, or dropping an `Arc<RenderPlan>` on the audio thread.

**R-RT-02 (M) — Plan swap and retirement.**
- Trigger: a new plan arrives in `PlanQueue`.
- Behaviour: at the start of the next block, the audio thread installs the **newest** queued plan and discards intermediate ones by forwarding them to `RetireQueue` without dropping them. It also forwards the previously active plan to `RetireQueue`. The collector thread drops retired plans.
- State continuity: device instances whose `DeviceId` exists in both the old and new plan are **moved** into the new plan with their state intact (the compile step pre-links them and the handover happens on the audio thread without allocation).
- Failure: if `RetireQueue` is full, the audio thread keeps the retired plan in a fixed-size local holding slot and increments `missed_plan_count`. It never drops a plan on the audio thread. While the holding slot is occupied, new plans are not installed.
- Example A: the UI submits plans P1, P2, and P3 within one block → the engine installs P3. P1, P2, and the old P0 arrive in `RetireQueue`.
- Example B: a compressor on track A is mid-release while a clip is moved on track B → after the swap, track A's compressor envelope is unchanged (the output is continuous: max sample delta across the swap ≤ the max delta in the surrounding 1 ms).
- Verification: unit tests in `rizz-engine` for A and B, plus the allocation guard (R-RT-01).

**R-RT-03 (M) — Never-stall fallback.**
- If no plan is installed, the engine is starting, or the engine was reset, the callback writes silence, advances nothing, and returns.
- Non-finite samples (NaN or ±Inf) produced by any device or plugin are replaced with 0.0 at that device's output. A per-device `nonfinite_count` is incremented and surfaced in the UI as a warning badge on the device.
- Output is hard-clipped to [-1.0, 1.0] only at the final device write, never inside the mix. The clip counter is shown on the master meter.
- Verification:
  - a test device that emits NaN → the master output contains no NaN and the count increments;
  - a no-plan test → output is all zeros;
  - both run under the allocation guard.

**R-RT-04 (M) — Load and xrun visibility.**
- For each callback, the engine measures elapsed time (monotonic clock read via `std::time::Instant`, which is allowed) against the block deadline `frames / sample_rate`.
- It maintains `callback_load_pct_avg` (an exponential moving average with a time constant of about 1 s) and `callback_load_pct_max_recent` (maximum over the last 2 s).
- `xrun_count` increments when cpal reports an xrun or when load exceeds 100%.
- The UI shows a load meter in the transport bar. It turns amber above 70% and red above 90%, and xruns flash the meter.
- Verification: a unit test with an injected fake clock; UI inspection.

### 4.2 Engine and transport (R-ENG)

**R-ENG-01 (M) — Clip playback.**
- During playback, each clip whose `[start, start+length)` overlaps the current block contributes its media samples. The sample used is `source_offset + (t - clip_start_samples)`, read from the media buffer resampled to the engine rate (resampling happens in `rizz-media` at load time, never on the audio thread).
- Sample accuracy: a clip starting at tick T begins at exactly `ticks_to_samples(T)` within the block, not at the block boundary.
- Overlapping clips on one track: the later clip in sort order replaces the earlier one for the overlap region (no summing). This is "latest wins" and is documented in the UI tooltip.
- Mono media plays on both channels. Stereo media plays L to L and R to R. More than two channels: channels 1 and 2 only, with a warning in the media info.
- Example: tempo 120 BPM at 48 kHz gives 1 beat = 24,000 samples. A clip at tick 960 starts at sample 24,000. With block size 512, the clip's first non-zero sample lands at block 46 (starting at sample 23,552), at offset 448.
- Verification: offline render of a fixture with a unit impulse at media sample 0 → the impulse appears at output sample 24,000 exactly.

**R-ENG-02 (M) — Fades and clip gain.**
- Fades apply over the fade length within the clip.
  - Linear: g(x) = x.
  - Equal power: g(x) = sin(x·π/2) for fade in and cos(x·π/2) for fade out, with x running from 0 to 1 across the fade.
- Clip gain is applied as a linear multiplier `10^(gain_db/20)`; `-inf` dB means 0.
- Verification: render DC = 1.0 media with fade in = 1 beat (linear) → the output at the midpoint of the fade is 0.5 ± 1e-4.

**R-ENG-03 (M) — Track signal flow.**
- Per track: clip sum → device chain (in order, skipping disabled devices) → volume (dB to linear) → pan → master sum → master device chain → master volume → output.
- Pan law: constant power, -3 dB at centre. For stereo input, pan is a balance control: L·gL and R·gR, with gL = cos((p+1)·π/4) and gR = sin((p+1)·π/4), normalised so that centre gives 0.7071 on each channel.
- Volume and pan are smoothed (R-DSP-05).
- Mute silences the track. Solo: if any track is soloed, non-soloed tracks are silenced. Mute takes precedence over solo on the same track.
- Examples:
  - pan 0 → gains (0.7071, 0.7071);
  - pan -1 → (1, 0);
  - pan +1 → (0, 1);
  - tracks A (solo) and B → only A is audible;
  - A (solo and mute) and B → silence.
- Verification: offline render tests for each example.

**R-ENG-04 (M) — Transport.**
- Play starts from the current position. Stop halts playback and returns the position to where playback started. A Seek while stopped sets the position. A Seek while playing jumps at the next block boundary.
- Loop: when enabled and playback crosses the loop end, playback continues from the loop start **sample-accurately within the block**. The block is split at the loop point.
- Starting playback from silence and stopping playback apply a 5 ms linear fade to avoid clicks.
- `position_samples` is published every block.
- Examples:
  - loop [bar 1, bar 2) at 120 BPM/48 kHz is samples [0, 96,000). With block size 1000, the block starting at 95,500 renders 500 frames from 95,500 and 500 frames from 0.
  - A render of a looping impulse at sample 0 over 3 loops → impulses at output samples 0, 96,000, and 192,000.
- Verification: offline tests.

**R-ENG-05 (M) — Latency compensation.**
- Each device and plugin reports a latency in samples. Phase 1 built-in devices report 0. Plugins report their latency, and the test plugin can be configured to report a fixed latency.
- A track's latency is the sum of its device latencies. The plan delays each track by `max_track_latency - track_latency` before the master sum (a preallocated delay line), so all tracks align. Master-chain latency is not compensated against the transport in Phase 1, and the UI displays it.
- Changing a latency triggers a recompile.
- Example: track A has a 0-sample device and track B has a test plugin with 64 samples of latency, and both play the same impulse at sample 0 → in the master output both impulses coincide at sample 64.
- Verification: offline test with the test plugin (requires T-16).

**R-ENG-06 (M) — Offline render equivalence.**
- `rizzdaw-cli render <project.rizz> <out.wav> [--block N] [--rate R] [--range bars]` renders through the same `process_block` path.
- Block-size independence: renders with block sizes 64, 512, and 4096 must match sample-for-sample within an absolute tolerance of 1e-6. This requires per-sample smoothing and block splitting at events.
- Determinism: two renders with the same settings produce bit-identical output.
- Output: 32-bit float WAV by default; `--pcm24` writes 24-bit PCM with TPDF dither.
- Verification: CLI integration tests on fixture projects (including a compressor and a plugin).

**R-ENG-07 (S) — Engine prepared for parallelism.** The `RenderPlan` represents tracks as independent nodes with explicit dependencies, so Phase 2 can schedule them on worker threads without changing the plan format. Verification: inspection in review G-3.

### 4.3 Built-in DSP (R-DSP)

All processors live in `rizz-dsp`. They are `Send`, allocation-free in `process`, and processed per sample (or with sub-block parameter interpolation that yields identical results; see R-ENG-06). They must be stable for any parameter value within the declared ranges.

**R-DSP-01 (M) — Gain/Pan device.** Parameters: `gain_db` [-60, +24] (default 0), `pan` [-1, 1] (default 0), `phase_invert_l` and `phase_invert_r` (bool), `mono` (bool, sums L+R × 0.5 before panning). Uses the pan law from R-ENG-03.

**R-DSP-02 (M) — Filter device.**
- A second-order biquad using the public RBJ "Audio EQ Cookbook" formulas.
- Modes: low-pass, high-pass, band-pass (constant 0 dB peak gain), notch, peak, low shelf, high shelf.
- Parameters:
  - `mode`;
  - `freq_hz` [20, 20000], log scale, default 1000;
  - `q` [0.1, 18], default 0.7071;
  - `gain_db` [-24, +24], for peak and shelf modes only.
- Optional `slope`: 12 or 24 dB/oct, where 24 is two cascaded identical sections.
- Topology: transposed direct form II, with coefficients recomputed on smoothed parameter changes at most every 16 samples, interpolating parameters (not coefficients) to stay stable.
- Acceptance at 48 kHz, low-pass, 1 kHz, Q 0.7071, 12 dB/oct, measured with steady-state sines:
  - 100 Hz: 0 ± 0.1 dB;
  - 1 kHz: -3.01 ± 0.1 dB;
  - 10 kHz: ≤ -35 dB.
- Peak mode, 1 kHz, Q 1, +6 dB: 1 kHz measures +6 ± 0.1 dB, and 100 Hz measures 0 ± 0.2 dB.
- Stability: sweeping `freq_hz` from 20 Hz to 20 kHz over 100 ms with Q 18 on white noise produces finite output bounded by 100× the input RMS.
- Verification: unit tests in `rizz-dsp`.

**R-DSP-03 (M) — Compressor device.**
- Feed-forward, stereo-linked design (the detector uses max(|L|, |R|)). The gain computer runs in the dB domain with a soft knee, using the standard formulation from the public literature (for example Giannoulis, Massberg & Reiss, JAES 2012).
- Parameters:
  - `threshold_db` [-60, 0], default -18;
  - `ratio` [1, 20], default 4;
  - `knee_db` [0, 24], default 6;
  - `attack_ms` [0.1, 200], default 10;
  - `release_ms` [5, 2000], default 120;
  - `makeup_db` [-12, +24], default 0;
  - `mix` [0, 100]%, default 100 (parallel compression);
  - `detector`: peak or RMS (RMS uses a 10 ms window).
- Static curve, where x is the detector level in dB, T the threshold, R the ratio, and W the knee width, and y is the output level in dB before makeup:
  - if 2(x−T) < −W: y = x;
  - if |2(x−T)| ≤ W: y = x + (1/R − 1)(x − T + W/2)² / (2W);
  - otherwise: y = T + (x − T)/R.
- Ballistics: a smoothed gain-reduction signal in dB, using one-pole smoothing with separate attack and release coefficients, `coef = exp(-1 / (time_s · sample_rate))`.
- Gain reduction is metered and exposed to the UI through a per-device meter slot.
- Examples (steady state, peak detector):
  - T = -20, R = 4, W = 0, input sine with peak -10 dBFS → output peak -17.5 ± 0.1 dBFS;
  - same with W = 6 and input peak -20 dBFS → gain reduction 0.5625 ± 0.05 dB;
  - R = 1 → output equals input within 1e-6 (an identity check);
  - mix = 0 → output equals input.
- Timing: with attack 10 ms, a step from -40 to -10 dBFS (T = -20, R = 4, so 7.5 dB of target gain reduction) reaches 63% ± 5% of the target gain reduction after 10 ms.
- Verification: unit tests in `rizz-dsp`.

**R-DSP-04 (M) — Device latency reporting.** Every processor implements `latency_samples()`. Built-in devices return 0 in Phase 1. Bypassing a device (setting `enabled=false`) keeps its reported latency constant: a bypassed device with latency L delays the signal by L. This is the universal "fixed latency on bypass" rule, so toggling a device never shifts the timeline. Verification: a unit test using a test device with latency 32, comparing output alignment for enabled and bypassed states.

**R-DSP-05 (M) — Parameter smoothing.**
- All continuous parameters are smoothed on the audio thread: linear ramps over `smoothing_ms` (default 20 ms for gain-type parameters and 30 ms for frequency, which is smoothed in the log domain).
- Steps never produce discontinuities: for a DC input of 1.0 and a gain step from 0 to 1 dB, the maximum per-sample output delta ≤ (Δlinear / (0.020·sr)) × 1.05.
- Verification: unit tests.

**R-DSP-06 (M) — Metering.**
- Per track and master: sample peak (instant attack, 20 dB/s decay applied in the UI), RMS (300 ms window), and a clip indicator (any |sample| ≥ 1.0, latched until clicked).
- Meter data reaches the UI through `MeterQueue` at least 30 times per second while playing.
- Verification: unit test (a known sine produces the expected RMS of -3.01 dBFS for a full-scale sine) plus UI inspection.

### 4.4 Media (R-MEDIA)

**R-MEDIA-01 (M) — Import.**
- Supported formats: WAV (16/24/32-bit integer and 32/64-bit float), FLAC, MP3, OGG Vorbis, decoded with symphonia (D-6).
- Import runs on worker threads. The UI shows a progress indicator on the placeholder clip. Clips are playable only when decoding is finished. Until then they show a "decoding" shimmer and the engine treats them as silent.
- Decoded audio is resampled to the engine rate with a high-quality resampler (`rubato`, sinc). The resampled buffer is cached in memory per `(MediaId, engine_rate)`.
- A changed engine rate triggers background re-resampling and a plan recompile.
- Failure: unsupported or corrupt files produce a toast with the file name and reason, and no clip is created.
- Verification: decoding tests with fixture files generated by `rizz-fixtures` (written as WAV and FLAC by test code) plus a corrupt-file test.

**R-MEDIA-02 (M) — Content identity.** Each imported file is hashed with BLAKE3 and recorded in `MediaRef.content_hash`. On project load, a missing file at both the relative and absolute paths triggers a "Locate missing media" dialog. A relocated file is accepted only if its hash matches, unless the user overrides with a confirmation. Verification: persistence integration test (move a file, reload, locate it).

**R-MEDIA-03 (M) — Waveform peaks.**
- A min/max peak pyramid is computed in the background. Level 0 holds 1 min/max pair per 64 samples, and each higher level halves the resolution until a level fits in at most 1024 pairs.
- Peaks are cached on disk in `%LOCALAPPDATA%\RizzDAW\cache\peaks\<blake3>.rizzpeaks` (§5.4) and reused on later loads.
- The UI picks the pyramid level whose resolution is closest to (and not coarser than) the current pixels-per-sample.
- Verification:
  - a unit test with a known signal checks pyramid min/max values;
  - a cache hit avoids recomputation (instrumented counter);
  - the timeline draws a 10-minute stereo file at any zoom level within the UI frame budget (R-PERF-02).

### 4.5 Document, editing, undo (R-DOC)

**R-DOC-01 (M) — Pure edit commands.** Every user edit goes through `EditCommand` and `apply` (§3.4). The UI never mutates document data directly. Verification: inspection (`Document` has no public mutable accessors) plus unit tests for every command, including invalid inputs (for example, trimming a clip to zero length returns `EditError::InvalidLength` and leaves the document unchanged).

**R-DOC-02 (M) — Undo and redo.**
- Ctrl+Z and Ctrl+Y (also Ctrl+Shift+Z) undo and redo. Gestures coalesce. Undo labels are shown in the Edit menu ("Undo Move Clip").
- Undo restores the exact previous document (pointer-equal snapshot). Undo and redo trigger a plan recompile and preserve the DSP state of unchanged devices.
- Plugin state edits made inside a plugin's own editor are captured as undo entries with a 500 ms quiet debounce, using the host's state-dirty notification where the format provides it.
- Example: ten edits, then undo × 10 → the document is pointer-equal to the original. Then redo × 5 → equal to the state after edit 5. Then a new edit → redo is unavailable.
- Verification: unit tests in `rizz-core` (T-17) plus UI journey J-4.

**R-DOC-03 (M) — Selection and clipboard.** Multi-select clips (click, Shift-click, and marquee). Copy, cut, and paste place clips at the playhead on the selected track while preserving relative positions. Duplicate (Ctrl+D) places a copy immediately after the selection. Verification: command unit tests plus a UI journey.

### 4.6 Persistence (R-FILE) — high consequence

**R-FILE-01 (M) — Project format.** Defined in §5.2. Save writes `.rizz`. Open accepts `.rizz`. Developer export `File → Export JSON (debug)` writes an uncompressed `.rizz.json` that `validate` and `open` also accept.

**R-FILE-02 (M) — Atomic, verified save.**
- Steps:
  1. Serialize the document.
  2. Compress it.
  3. Write to `<target>.tmp-<random>` in the **same directory**.
  4. Flush and `sync_all`.
  5. Re-open the temp file, decompress and parse it fully, and compare it to the in-memory document (semantic equality).
  6. Atomically replace the target with the temp file (`std::fs::rename`, which replaces existing files on Windows).
  7. Sync the directory where the OS supports it.
- On any failure: the target is untouched, the temp file is deleted, and an error dialog names the step that failed.
- Saving never blocks the UI thread for more than one frame: serialization of the immutable snapshot happens on a worker thread, and the UI shows "Saving…" until it finishes.
- Examples:
  - a fault injected after step 4 (simulated by a test hook) → the old file is byte-identical, and no `.tmp-*` remains after cleanup;
  - a corrupted temp file (fault hook flips a byte) → verification fails and the old file stays intact.
- Verification: persistence tests with fault-injection hooks (compiled only in tests) plus journey J-7.

**R-FILE-03 (M) — Autosave and recovery.**
- Every 120 s while the document is dirty (configurable, 30–600 s), an autosave writes `%LOCALAPPDATA%\RizzDAW\recovery\<project-uuid>\autosave-<utc>.rizz` atomically (same procedure as R-FILE-02). The newest 5 autosaves per project are kept.
- On launch, if an autosave is newer than the saved project file (or the project was never saved), a recovery dialog offers to restore, discard, or open the folder.
- A clean exit with no unsaved changes deletes that project's recovery folder.
- Verification: integration test (kill during an autosave loop, relaunch in test mode, recovery offered) plus journey J-7.

**R-FILE-04 (M) — Versioning and migration.**
- The container stores `format_version` (u32) and the JSON root stores `schema_version` (u32). Phase 1 writes `schema_version = 1`.
- A migration pipeline `migrate(json, from, to)` applies ordered, pure steps. Every step has fixture tests (input → expected output).
- Files with `schema_version` higher than the app supports open read-only, with a banner: "Created with a newer RizzDAW; saving is disabled."
- Unknown JSON fields at a known version are preserved on re-save in an `extensions` passthrough map, so newer files survive older apps.
- Verification:
  - a synthetic v0 → v1 migration fixture (T-12 defines a deliberately different v0 shape to prove the pipeline);
  - a newer-version read-only test;
  - an unknown-field preservation test.

**R-FILE-05 (M) — Media references.** Projects store both a relative path (relative to the project file) and an absolute path. `File → Collect and Save` copies all referenced media into `<ProjectName> Media\` next to the project and rewrites the references. Verification: integration test.

**R-FILE-06 (S) — Device presets.** Save and load built-in device or plugin settings as `.rizzpreset` (§5.3) from the device header menu. Verification: round-trip test.

### 4.7 CLAP plugin hosting, in-process (R-PLUG)

**R-PLUG-01 (M) — Scanning.**
- Search paths per the CLAP specification on Windows: `%COMMONPROGRAMFILES%\CLAP`, `%LOCALAPPDATA%\Programs\Common\CLAP`, the entries of `CLAP_PATH`, and user-added folders (Settings).
- Folders are scanned recursively up to depth 8 for `*.clap`.
- Scanning runs on a worker thread and never blocks the UI. Results are cached in `%LOCALAPPDATA%\RizzDAW\plugins\clap-cache.json`, keyed by path plus file size plus modification time. Unchanged files are not reloaded.
- **Crash isolation for scanning only:** each candidate is probed in a child process (`rizzdaw-cli scan-plugins --one <path> --out <json>`) with a 20 s timeout. A crash, timeout, or error marks that file "failed" with a reason, and it is skipped on future scans until the user clicks "Retry". This keeps one bad plugin from killing the app at startup. Full runtime sandboxing comes in Phase 2.
- Verification:
  - a scan test with `rizz-test-plugin` → a descriptor is found;
  - a test with a deliberately crashing fixture (the test plugin built with a `crash_on_scan` feature) → it is marked failed and the host process survives.

**R-PLUG-02 (M) — Insert and process.**
- A plugin can be inserted into any device chain (track or master) from the browser or the device chain "+" menu. Instantiation and activation happen off the audio thread. The processor moves into the next plan.
- Only stereo effect plugins are supported in Phase 1 (1 stereo in, 1 stereo out). Plugins with other layouts are listed but disabled, with the tooltip "Not supported yet".
- The plugin's audio processing runs inside `process_block` under the R-RT-01 rules on the host side. The plugin's own behaviour is outside our control and is documented as such.
- Verification: offline render with the test plugin at gain 0.5 → output equals input × 0.5 ± 1e-6.

**R-PLUG-03 (M) — Parameters.**
- Plugin parameters are listed in the device panel (generic UI): name, value text from the plugin, and a knob or slider.
- Host-side changes are sent as parameter events with sample offset 0 at the next block. Changes made inside the plugin's own editor are reflected in the generic UI within 100 ms.
- Gesture begin and end map to undo gestures.
- Verification: test-plugin tests (set parameter → state reflects it; a plugin-initiated change → the host is notified).

**R-PLUG-04 (M) — State.** On save, every plugin instance's state is fetched through the format's state extension (on the plugin's main thread) and stored as a blob (§5.2, base64 in JSON). On load, the state is restored before activation. A plugin missing at load time keeps its saved blob untouched and shows a "missing plugin" placeholder that passes audio through. The blob survives a re-save. Verification: round-trip test with the test plugin's state blob; a missing-plugin test.

**R-PLUG-05 (M) — Editor windows.** Plugins with a GUI open in a separate floating native window owned by RizzDAW, using the format's GUI extension (embedded into a host-created top-level window, or floating if that is the plugin's only mode). The window title is "<Track> — <Plugin>". Closing the window or removing the device closes the GUI cleanly. Verification: manual demonstration with at least one real free CLAP plugin chosen by the owner, plus a smoke test that opening and closing the test plugin's editor (if implemented as a simple window) leaks no windows.

**R-PLUG-06 (M) — Main-thread callbacks.** Plugin requests for host callbacks (request restart, request process, latency changed, parameters rescan) are queued and serviced on the UI thread at least every frame. A latency change triggers a recompile (R-ENG-05). Verification: test-plugin tests that trigger each callback.

### 4.8 Audio device I/O (R-IO)

**R-IO-01 (M)** — Settings → Audio lists output devices (cpal WASAPI host), the sample rates the device supports (44.1 and 48 kHz minimum where available), and buffer sizes (requested 64–2048, honoured where the device allows; the UI shows the actual size). The selection persists in app settings.

**R-IO-02 (M)** — If the device disappears or fails, or the default device changes, the stream is closed off the audio thread, the transport stops, a non-modal banner appears ("Audio device lost — Reconnect / Choose device"), and the app keeps working in `NullAudioIo` mode until a device is available.

**R-IO-03 (M)** — If the device rate changes, media is re-resampled, the plan is recompiled, plugins are reactivated at the new rate, and the playback position is preserved musically (in ticks).

Verification: manual demonstration (unplug a USB headset) plus unit tests of the state machine with a fake device backend.

### 4.9 Licensing and repository hygiene (R-LIC)

- **R-LIC-01 (M)** — `cargo deny check licenses bans advisories` passes with the allowlist from D-7. This runs as part of `scripts/check.ps1`.
- **R-LIC-02 (M)** — `THIRD_PARTY_LICENSES.md` is generated by `cargo about` (or an equivalent) and shipped with the binary. Bundled fonts and icons are listed with their licenses.
- **R-LIC-03 (M)** — The repository root contains `LICENSE-MIT` and `LICENSE-APACHE` (D-1), and each crate declares `license = "MIT OR Apache-2.0"`.
- **R-LIC-04 (M)** — The clean-room denylist check (R-CR-02) passes.

### 4.10 Performance (R-PERF) — proposed targets; T-31 baselines them

The reference machine is the owner's laptop: RTX 4070 Laptop GPU, Windows 11, release build. Targets are **proposed** and may be revised by owner decision after the T-31 baseline.

| ID | Metric | Workload | Target |
|---|---|---|---|
| R-PERF-01 | Offline render speed, single thread | 32 tracks × 8 clips (stereo 48 kHz), each track with Filter + Compressor + Gain/Pan, master Compressor, block 256 | ≥ 8× real time |
| R-PERF-02 | UI frame time p95 | Same project with the arrange view fully zoomed out, then zoomed in, while playing with a 1440p window | ≤ 7 ms CPU frame time (enough for 144 Hz) |
| R-PERF-03 | Idle CPU | App open, transport stopped, no input for 10 s | ≤ 2% of total CPU (reactive repaint: no continuous redraw when idle, except while playing or animating) |
| R-PERF-04 | Real-time stability | R-PERF-01 project playing at 48 kHz / 256 frames for 10 minutes | 0 xruns, average callback load ≤ 40% |
| R-PERF-05 | Cold start to interactive | Release build, empty project | ≤ 1.5 s |

Evidence: `cargo bench` / CLI benchmark reports plus a frame-time capture from the dev overlay (§6.6).

---

## 5. RizzDAW file formats (designed for RizzDAW)

### 5.1 Extensions

| Extension | Purpose |
|---|---|
| `.rizz` | Project (compressed container) |
| `.rizz.json` | Project, uncompressed debug export (same JSON schema) |
| `.rizzpreset` | Device or plugin preset |
| `.rizzpeaks` | Waveform peak cache (cache directory only; never user-facing) |

Windows file association for `.rizz` (installer or first-run prompt) is S priority.

### 5.2 `.rizz` container (format_version 1)

```
offset  size  field
0       8     magic   = ASCII "RIZZPROJ"
8       4     format_version (u32 LE) = 1
12      4     flags (u32 LE): bit0 = zstd-compressed payload (always 1 in v1)
16      32    payload BLAKE3 hash (of the uncompressed JSON bytes)
48      8     uncompressed length (u64 LE)
56      ...   payload: zstd frame (level 9 default) containing UTF-8 JSON
```

Readers verify magic, version, uncompressed length, and hash. A mismatch produces an "Invalid or damaged project" error that names which check failed. The file is never partially loaded.

JSON root (schema_version 1; T-12 owns the full JSON Schema at `docs/schema/rizz-project-v1.schema.json`):

```json
{
  "rizz": "project",
  "schema_version": 1,
  "app_version": "0.1.0",
  "project": {
    "id": "uuid", "title": "My Song", "created_utc": "RFC3339", "modified_utc": "RFC3339",
    "tempo_bpm": 120.0, "ppq": 960,
    "loop": { "enabled": false, "start_ticks": 0, "end_ticks": 15360 },
    "media": [ { "id": "uuid", "rel_path": "kick.wav", "abs_path": "C:\\...", "blake3": "hex",
                 "channels": 2, "rate": 48000, "frames": 123456 } ],
    "tracks": [ { "id": "uuid", "name": "Drums", "color": "#FF4D8D", "kind": "audio",
                  "volume_db": 0.0, "pan": 0.0, "mute": false, "solo": false,
                  "clips": [ { "id": "uuid", "media": "uuid", "start_ticks": 0, "length_ticks": 3840,
                               "source_offset_frames": 0, "gain_db": 0.0,
                               "fade_in_ticks": 0, "fade_out_ticks": 0, "fade_shape": "equal_power" } ],
                  "devices": [ { "id": "uuid", "enabled": true, "type": "builtin.filter",
                                 "params": { "mode": "low_pass", "freq_hz": 1000.0, "q": 0.7071 } },
                               { "id": "uuid", "enabled": true, "type": "clap",
                                 "plugin_id": "com.example.gain", "plugin_name": "Example Gain",
                                 "state_b64": "..." } ] } ],
    "master": { "volume_db": 0.0, "devices": [] },
    "extensions": {}
  }
}
```

Built-in device type strings are `builtin.gain_pan`, `builtin.filter`, and `builtin.compressor`. Parameter keys come from §3.3 descriptors.

### 5.3 `.rizzpreset`

UTF-8 JSON (uncompressed): `{"rizz":"preset","schema_version":1,"device_type":"builtin.compressor"|"clap","plugin_id"?:..., "name":..., "params"?:{...}, "state_b64"?:...}`. Loading a preset is one undoable edit.

### 5.4 `.rizzpeaks`

Magic `RIZZPEAK`, a version, the source BLAKE3 hash, channel count, base samples per pair (64), and level count, followed by levels of interleaved `i16` min/max pairs per channel (scaled from float). The file is regenerated whenever any field mismatches.

---

## 6. UI specification — "cutting edge" (D-3)

### 6.1 Design principles

1. **Fast and fluid.** GPU-rendered, at the display refresh rate up to 144 Hz while interacting or playing; no repaint when idle (R-PERF-03). Zoom and scroll are inertial and smooth, and the zoom anchors at the cursor.
2. **Content first.** Waveforms and clip colours are the visual hero. Chrome is quiet, dark, and minimal.
3. **Keyboard-first.** Every action is reachable from the command palette (Ctrl+K), and shortcuts are discoverable in the palette and in tooltips.
4. **Alive.** Meters, the playhead, and the visualizer animate smoothly. Micro-interactions (hover glow, press feedback, panel transitions of 120–180 ms ease-out) honour a "Reduce motion" setting, which disables non-essential animation.
5. **Accessible.** AccessKit (built into eframe) is enabled. All controls have accessible names and values, focus order follows the visual order, everything except clip dragging is keyboard-operable (clip moves also have keyboard nudges), and contrast is ≥ 4.5:1 for text.

### 6.2 Design tokens (owned by T-15; `crates/rizz-ui/src/theme/`)

- Palette (dark, the default): background `#0B0D12`, panel `#12151C`, raised `#1A1E27`, stroke `#262B36`, text `#E6E9EF`, text-dim `#8A93A6`. Accent gradient `#7C5CFF → #FF4D8D` ("rizz gradient"); success `#3DDC97`, warning `#FFB547`, danger `#FF5470`.
- Track colours: a 12-colour vivid palette auto-assigned in rotation.
- Shape: 8 px corner radius on panels, 6 px on controls, 1 px strokes, and soft shadows (two-layer blur approximation).
- Typography: Inter (OFL-1.1) for UI and JetBrains Mono (OFL-1.1) for numeric readouts (tabular). Bundle the fonts in the binary.
- Icons: Lucide (ISC), bundled as SVG and rasterized to an atlas at the DPI scale.
- High-DPI: everything scales with the OS scale factor. Pixel-snapped 1 px lines.

### 6.3 Layout (main window)

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ Transport bar: [◀◀][▶/■][⟲ loop]  BAR.BEAT.TICK  |  120.0 BPM  4/4  | grid ▾ │
│   CPU-load meter  xrun dot   [  oscilloscope / spectrum visualizer  ]  ⌘K   │
├───────────┬──────────────────────────────────────────────────────────────────┤
│ Browser   │ Ruler (bars/beats; loop region; playhead)                        │
│ (Files /  │──────────────────────────────────────────────────────────────────│
│ Devices / │ Track headers │ Arrange timeline (clips with waveforms, fades,   │
│ Plugins)  │ (name, M/S,   │  gain line, selection, snap ghost, playhead)     │
│ search ⌕  │  mini meter)  │                                                  │
├───────────┴──────────────────────────────────────────────────────────────────┤
│ Bottom dock (resizable; Tab toggles): [Mixer] [Devices]                       │
│  Mixer: channel strips with fader, pan knob, M/S, stereo meters, device list  │
│  Devices: horizontal device chain for selected track: cards with knobs, GR   │
│           meter (compressor), filter response curve (filter), bypass, menu   │
└──────────────────────────────────────────────────────────────────────────────┘
Status line: project name • saved/unsaved dot • sample rate/buffer • toasts
```

Panels are resizable and collapsible, and their sizes persist in app settings.

### 6.4 Required UI behaviours (R-UI)

- **R-UI-01 (M) — Arrange timeline.**
  - Horizontal zoom from 1 px per bar up to 1 px per 4 samples. Vertical track heights from 32 to 240 px.
  - Ctrl+wheel zooms at the cursor, the wheel scrolls vertically, and Shift+wheel scrolls horizontally. Touchpad pinch zooms.
  - Clips:
    - drag to move (snaps to grid when snap is enabled; Alt disables snap temporarily);
    - drag edges to trim;
    - drag top corners to fade;
    - drag the top-centre handle vertically for clip gain;
    - S splits at the playhead (or at the mouse with Ctrl+click);
    - Delete removes.
  - The snap ghost shows the drop position. Clicking the ruler seeks, and dragging in the ruler sets the loop.
  - Waveforms are drawn from peaks (R-MEDIA-03) through a custom wgpu callback, filled with a vertical gradient of the clip colour. Clip names render in a header strip.
- **R-UI-02 (M) — Drag-and-drop import** from the Files browser and from Windows Explorer. Dropping on an empty area creates a new track. Multiple files dropped together go onto consecutive new tracks at the same position.
- **R-UI-03 (M) — Mixer.** A strip per track plus master: fader (dB scale, with Ctrl+click to reset to 0 dB), pan knob (double-click resets), M/S buttons, stereo peak and RMS meter with peak-hold and clip latch, name, and colour. Meter animation runs at the frame rate with interpolation.
- **R-UI-04 (M) — Device chain panel.**
  - Each device card has a title, a bypass toggle, a menu (presets, remove, move), knobs for each parameter with value readouts in units, and double-click to type an exact value.
  - Device-specific visuals:
    - Filter: a live magnitude response curve, computed from the coefficients and drawn on a log-frequency axis, with draggable frequency/gain handles;
    - Compressor: a static transfer-curve graph with the live operating-point dot, plus a gain-reduction meter.
  - Devices are added from the "+" picker and reordered by drag.
- **R-UI-05 (M) — Command palette (Ctrl+K).** Fuzzy search across all commands (with their shortcut hints), recent files, and devices and plugins (inserted on the selected track).
- **R-UI-06 (M) — Visualizer** in the transport bar: switchable between oscilloscope and a log-frequency spectrum (FFT size 4096, Hann window, smoothed 0.8). Computed on the UI thread from `ScopeQueue`; GPU-drawn with the rizz gradient. Paused when stopped (it freezes the last frame, then fades out).
- **R-UI-07 (M) — Feedback states.**
  - Toasts for errors and confirmations; "Saving…" and "Decoding…" indicators.
  - Empty-project onboarding hint ("Drop audio files here or press Ctrl+O").
  - Missing-media and missing-plugin placeholders.
  - Audio-device-lost banner; read-only-newer-version banner.
- **R-UI-08 (M) — Keyboard shortcuts.**
  - Transport: Space play/stop; Enter return to start; L toggle loop; Home/End.
  - Edit: Ctrl+Z/Y; Ctrl+C/X/V/D; Delete; S split; arrow keys nudge clip by a grid step; Ctrl+A select all.
  - File: Ctrl+S save, Ctrl+Shift+S save as, Ctrl+O open, Ctrl+N new.
  - View: Ctrl+K palette; Tab toggle bottom dock; Ctrl+±/0 zoom.
  - The bindings are defined in one table (`keymap.rs`) shown in Help → Shortcuts.
- **R-UI-09 (M) — Unsaved-changes guard** on close, new, and open: Save / Don't save / Cancel.
- **R-UI-10 (S) — Theming.** A light theme variant and a user-selectable accent. Not required for Phase 1 acceptance.

### 6.5 Visual quality acceptance (rubric; evidence via `egui_kittest` snapshots and manual review)

**Standalone display support — owner amendment, 2026-12-18, effective for 0.9.1.**
The recommended minimum display resolution is **1920×1080**. It is not a launch
requirement. Design for the primary desktop first; adapt to available workspace.

| Tier | Display or equivalent workspace | Expected experience |
|---|---|---|
| 1 · Primary | 1920×1080 and above; **2560×1440** preferred design reference, also 3840×2160 | Full production functionality, polished layouts, readable controls, appropriate scaling and comprehensive interaction coverage. |
| 2 · Supported compact | 1600×900 | All essential functions, with reasonable scrolling, collapsible panels and compact layouts. |
| 3 · Compatibility | 1366×768 and 1280×720 | Essential workflows, readable controls and reachable actions; allow scrolling, modals and fewer simultaneous details. |
| 4 · Best effort | Below 1280×720 or exceptionally constrained by combined scaling | Keep the app usable where possible. Cosmetic clipping, reduced density, extra scrolling and nonessential layout flaws alone do not block release. |

At every tier, protect against crashes, data loss, trapped modals and inaccessible
recovery, dismissal or essential save actions. Embedded **Forge VST3** windows
follow their host's resizing and compact editor requirements independently.

Record physical display pixels, OS DPI scale, app zoom and effective logical
viewport separately. Exercise the primary desktop comprehensively; sample
compact layouts, retain inexpensive small-window automation and repeat manual
extremes only for relevant changes. Avoid crossing every scale with every size.

Score these items on the primary reference machine at representative scales
(including 100% and 150%); apply the tier expectations above to smaller layouts:

1. Hierarchy: the timeline is visually dominant, and chrome recedes.
2. No clipped or overlapping text in primary layouts; compact and compatibility layouts keep essential labels readable.
3. Consistent spacing (4 px base grid), radii, and stroke widths across panels.
4. Waveforms are crisp at all zoom levels (no aliasing shimmer when scrolling).
5. Motion is smooth: no stutter at 144 Hz while scrolling a 32-track project, and Reduce Motion removes non-essential animation.
6. Every interactive element has hover, active, focus, and disabled states.
7. Contrast ≥ 4.5:1 for text (checked with a contrast tool on screenshots).
8. Overall impression: "modern, premium, distinctive", judged by the owner. Owner sign-off is required for G-4.

### 6.6 Developer tooling in the UI (debug or `--dev-gallery` only)

- A style gallery window showing every widget in every state, the snapshot source for rubric items 3 and 6.
- A dev overlay (F12): frame time graph, repaint reason, engine load, plan compile time, and queue depths.

---

## 7. Dependencies (candidates; versions chosen per D-10; T-01 adds them to the workspace)

| Purpose | Crate | License (verify in T-01 via cargo-deny) |
|---|---|---|
| UI | `eframe`, `egui`, `egui-wgpu`, `egui_extras` | MIT OR Apache-2.0 |
| UI tests and snapshots | `egui_kittest` | MIT OR Apache-2.0 |
| GPU | `wgpu` (via egui-wgpu) | MIT OR Apache-2.0 |
| Audio I/O | `cpal` | Apache-2.0 |
| RT queues | `rtrb` | MIT OR Apache-2.0 |
| Non-RT channels | `crossbeam-channel` | MIT OR Apache-2.0 |
| RT allocation guard (tests) | `assert_no_alloc` | verify (expected BSD-2-Clause) |
| Decoding | `symphonia` | MPL-2.0 (D-6) |
| Resampling | `rubato` | MIT |
| FFT | `realfft` / `rustfft` | MIT OR Apache-2.0 |
| WAV writing | `hound` | Apache-2.0 |
| Serialization | `serde`, `serde_json` | MIT OR Apache-2.0 |
| Compression | `zstd` | MIT (bundled libzstd BSD-3) |
| Hashing | `blake3` | CC0-1.0 OR Apache-2.0 |
| IDs | `uuid` | MIT OR Apache-2.0 |
| CLAP host | `clack-host`, `clack-extensions` | MIT OR Apache-2.0 |
| CLAP test plugin | `clack-plugin` | MIT OR Apache-2.0 |
| File dialogs | `rfd` | MIT |
| Paths | `directories` | MIT OR Apache-2.0 |
| Logging | `tracing`, `tracing-subscriber` | MIT |
| Errors | `thiserror`, `anyhow` | MIT OR Apache-2.0 |
| Property tests | `proptest` | MIT OR Apache-2.0 |
| Fonts and icons | Inter, JetBrains Mono (OFL-1.1); Lucide (ISC) | — |

Roadmap candidates: `nam-rs` (MIT; NAM inference), `vst3` (MIT OR Apache-2.0; VST3 bindings), `midir` (MIT; MIDI I/O), `wasmtime` (Apache-2.0 with LLVM exception; extension sandbox), and `lilv` via FFI (ISC).

---

## 8. Error handling and logging

- No panics in the audio thread: it is wrapped so that a panic in host code switches the engine to silence-and-reset (setting a flag the UI reads) instead of aborting. Panics in plugin code cannot be caught in-process, so the Phase 2 sandbox addresses them.
- Logging uses `tracing`, writing to `%LOCALAPPDATA%\RizzDAW\logs\rizzdaw-<date>.log`, rotated daily with 7 days kept. The audio thread never logs. Instead it increments counters, which the UI logs periodically.
- Every user-facing error has a message that states what happened, why (if known), and what to do next.

---

## 9. Roadmap (Phases 2–5) — requirements to plan for; detailed packets later

Phase 1 must keep these hooks open. Reviewers check them in G-3.

### Phase 2 — Robustness and core production

- **R-P2-01 Out-of-process plugin sandbox.**
  - Plugins run in `rizzdaw-plugin-host.exe` worker processes, grouped by the user's choice (per plugin, per vendor, or shared).
  - Shared-memory audio buffers with a lock-free handshake carry audio; a small, versioned binary RPC over named pipes carries control (instantiate, parameters, state, editor show/hide/resize/title, latency, render mode); the child pushes change notifications asynchronously.
  - A crashed worker turns its devices into bypassed "crashed — reload" placeholders without stopping the engine.
  - The hook is the `PluginInstance`/`PluginProcessor` trait (§3.6).
- **R-P2-02 MIDI and instruments.** MIDI tracks, a piano roll editor, a MIDI input device (`midir`), note events in the plan, instrument plugins (CLAP), and a built-in sampler/synth instrument. Hook: `TrackKind` enum and an event list in the plan (events are already block-split per R-ENG-06).
- **R-P2-03 Tempo and meter map** plus parameter automation lanes with sample-accurate ramps. Hook: all time conversion goes through one `TimeMap` service in `rizz-core` (Phase 1 has a constant-tempo implementation).
- **R-P2-04 Audio recording** with input monitoring, punch in/out, and latency-compensated placement.
- **R-P2-05 Sends, group/return buses, sidechain.** Becomes a full DAG with PDC across buses. Hook: plan nodes with explicit dependencies (R-ENG-07).
- **R-P2-06 Multithreaded graph processing.** A worker pool executes independent nodes; the audio thread participates instead of idling. The worker count is a user setting (default: physical cores minus one).
- **R-P2-07 Render-ahead.** Tracks with no live input (no armed recording, no monitored input, no live MIDI) are pre-rendered into a ring of blocks ahead of the playhead on worker threads, while live tracks stay on the deadline path. A per-track "always live" override exists. This needs a design spike: how the deadline path consumes ahead-rendered blocks, and invalidation when edits happen.
- **R-P2-08 Project history.** Automatic versioned snapshots with large binary state (plugin blobs) stored content-addressed by BLAKE3 in a `history` folder next to the project, an index file, integrity verification on open, retention by age and budget with user-pinned versions, and a timeline browser to restore or compare versions.
- **R-P2-09 Exclusive-mode WASAPI**, plus a decision on ASIO (Q-3).

### Phase 3 — Sound

- **R-P3-01 Neural amp device** using `nam-rs` (MIT): model loading off the real-time thread, a hash-keyed model cache, input/output gain, and a fixed reported latency that stays the same when no model is loaded (passthrough), per R-DSP-04.
- **R-P3-02 Convolution reverb/cabinet IR:** uniformly partitioned FFT convolution (zero-latency head plus partitioned tail), IR loading and resampling off the real-time thread, and wet/dry, pre-delay, and EQ.
- **R-P3-03 Multiband compressor:** Linkwitz–Riley crossovers (3–4 bands) that sum flat when bypassed, with per-band compressors and solo/bypass.
- **R-P3-04** EQ (8-band parametric with a spectrum overlay), delay, chorus, saturation, and a limiter with true-peak detection.

### Phase 4 — Ecosystem

- **R-P4-01 VST3 hosting** via the `vst3` crate (MIT OR Apache-2.0; the VST3 SDK is MIT since 3.8). No "VST" in product naming, per Steinberg's trademark rules.
- **R-P4-02 LV2 hosting** via lilv (ISC) FFI.
- **R-P4-03 Export:** WAV/FLAC/OGG; MP3 via a runtime-loaded LAME DLL (LGPL, kept separate and never linked statically); stems export.
- **R-P4-04 Plugin editor embedding** inside RizzDAW panels (egui `EmbeddedView` or a native child window) as an option alongside floating windows.

### Phase 5 — Extensibility and platform

- **R-P5-01 Extensions:** WebAssembly extensions (`wasmtime`) with a capability-based host API. Extensions register contributions (devices, exporters, themes, visualizers) only during their `init` call. They receive read-only project snapshots plus a bounded diagnostics sink, and never get mutable project access. Sandboxed by construction.
- **R-P5-02** macOS and Linux builds (cpal backends, CLAP and VST3 GUI hosting per platform).
- **R-P5-03** An installer, `.rizz` file association, and auto-update (with signature verification).

---

## 10. Execution plan for subagents

### 10.1 Roles

- **Owner (mojomast):** approves the spec (G-0), approves the UI visual quality (G-4), decides the Q items, and accepts residual limitations.
- **Integrator/coordinator (lead agent):** owns the workspace `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `deny.toml`, `scripts/`, the `rizz-core` contracts after the freeze, and merges. Reviews every handoff against this spec. Writes no product code (R-CR-03).
- **Builder subagents:** one per task packet, each working in its own git worktree at `<repo-parent>/rizzdaw-wt/<TASK-ID>` on branch `task/<TASK-ID>`. Each builder receives: this spec path, its packet ID, and the instruction to obey §0.2.
- **Reviewer subagent:** a fresh agent (not a builder of the reviewed code) for G-3.

### 10.2 Standard instructions every builder receives (copy verbatim into each subagent prompt)

> You are building part of RizzDAW, an original Rust DAW. Read `docs/SPEC.md` §0.2 (binding), §2, §3, and the sections listed in your task packet. NEVER copy from or reference any other DAW's binaries, decompiled material, or extracted assets. Work only in your assigned git worktree. Modify only the paths your packet owns. Do not edit the workspace root `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `deny.toml`, `scripts/`, or `rizz-core` public contracts. If you need a change there, write `docs/changes/CR-draft-<TASK-ID>.md` and continue with a local stub. Run the verification commands in your packet and report the real outcomes. Never claim a check passed that you did not run. Finish with the handoff format in SPEC §10.5.

### 10.3 Verification commands (created by T-01; until then proposed)

Run from the worktree root in PowerShell:

- `./scripts/check.ps1` runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo deny check licenses bans advisories`, and `./scripts/cleanroom-check.ps1`.
- Per crate: `cargo test -p <crate>` and `cargo clippy -p <crate> --all-targets -- -D warnings`.
- CLI journeys: `cargo run -p rizzdaw-cli --release -- render tests/fixtures/<name>.rizz target/out.wav`.

### 10.4 Dependency graph and waves

```
G-0 owner sign-off
  └─ T-00 toolchain ── T-01 workspace skeleton ── T-02 core contracts (FREEZE)
        ┌──────────────┬─────────────┬──────────────┬──────────────┬─────────────┬──────────────┬─────────────┐
Wave 1: T-10 DSP     T-11 media    T-12 persist   T-13 engine    T-14 audio-io  T-15 UI shell   T-16 CLAP     T-17 edit/undo
        │              │             │              │ (uses T-10   │              │ + design sys   spike+test   (rizz-core
        │              │             │              │  via trait    │              │ (+T-15a spike) plugin        edit module)
        │              │             │              │  stubs)       │              │
        └──────────────┴──────┬──────┴──────────────┴──────────────┴──────────────┴──────────────┴─────────────┘
Wave 2: T-20 arrange view (needs T-11,T-13,T-15,T-17)   T-21 mixer+device panel (T-10,T-13,T-15,T-17)
        T-22 app wiring + transport + settings (T-12,T-13,T-14,T-15,T-17)   T-23 CLAP integration (T-13,T-16,T-12)
        T-24 CLI render/validate/info (T-11,T-12,T-13)
Wave 3: T-30 end-to-end journeys  T-31 performance baseline  T-32 independent review (G-3)  T-33 visual review (G-4)
```

Parallelism rules:
- Wave 1 tasks run concurrently, each in its own worktree. They depend only on the frozen T-02 contracts.
- Where a Wave 1 task needs another Wave 1 crate (for example, the engine needs DSP processors), it codes against the `rizz-core` trait and uses a local test double. The integrator merges in this order: T-17, T-10, T-11, T-12, T-16, T-13, T-14, T-15. After each merge, `scripts/check.ps1` runs on `main`.
- Wave 2 tasks start only after their listed Wave 1 tasks are merged and green on `main`.

### 10.5 Handoff format (every task)

```
TASK: T-xx  STATUS: done | partial | blocked
REQUIREMENTS COMPLETED: R-...
ARTIFACTS: paths created/changed
CHECKS RUN (command → outcome, exact): ...
NOT RUN / BLOCKED (why): ...
CONTRACT CHANGE REQUESTS: docs/changes/CR-draft-... or none
DEPENDENCIES REQUESTED: crate@version (license) or none
OPEN FINDINGS / RISKS: ...
CLEAN-ROOM ATTESTATION: "I did not access forbidden sources (§0.2)."
NEXT READY TASK SUGGESTION: ...
```

---

## 11. Task packets

Each packet lists: **Outcome · Requirements · Read · Depends on · Owns · Deliverables · Excludes · Acceptance/Verify**.

### T-00 — Toolchain and environment feasibility (integrator)

- **Outcome:** a working Rust build environment on the reference machine.
- **Read:** §0.4, D-10.
- **Depends on:** G-0.
- **Deliverables:**
  - install `rustup` (stable ≥ 1.95, MSVC host);
  - install `cargo-deny`, `cargo-about`, and `cargo-nextest` (optional);
  - verify that `cargo new` builds against MSVC 14.44 and the Windows SDK;
  - record the exact versions in `docs/environment.md`.
- **Acceptance:** `rustc --version` reports ≥ 1.95, `cargo deny --version` works, and a hello-world eframe window opens on the reference machine with the wgpu backend (screenshot saved to `docs/evidence/T-00-eframe.png`).
- **Blocker rule:** installation needs network access and possibly owner approval for installers. If refused, everything else is blocked; record it.

### T-01 — Workspace skeleton, policy, CI scripts (integrator)

- **Outcome:** an empty but compiling workspace matching §2.2, with license and clean-room guards.
- **Requirements:** R-LIC-01..04, R-CR-02.
- **Read:** §2.2, §7, §10.
- **Depends on:** T-00.
- **Owns:** repository root, `Cargo.toml` (workspace), `rust-toolchain.toml`, `deny.toml`, `scripts/check.ps1`, `scripts/cleanroom-check.ps1`, `LICENSE-*`, `README.md`, `.gitignore`, the crate stubs (`lib.rs` containing only a module doc), `docs/`.
- **Deliverables:**
  - `[workspace.dependencies]` with pinned candidate crates (§7) whose licenses pass;
  - `cleanroom-check.ps1` fails on case-insensitive matches of the configured denylist patterns (see the script) and on reference-material path references;
  - `git init`, first commit, no remote.
- **Acceptance:** `./scripts/check.ps1` passes on the skeleton. Adding a test file containing a denylisted word makes the clean-room check fail (demonstrate it, then remove the file).

### T-02 — Core contracts (integrator or a designated contract builder; frozen at the end)

- **Outcome:** `rizz-core` public types and traits for §3 compile, with docs and invariant tests.
- **Requirements:** §3.1–3.6; the validation part of R-DOC-01.
- **Read:** §3 and §5.2 (to keep the field mapping obvious).
- **Depends on:** T-01.
- **Owns:** `crates/rizz-core/src/{ids,time,document,params,engine_api,plugin_api,validate}.rs`.
- **Deliverables:**
  - the types, `serde` derives (the persistence mapping itself lives in T-12), `validate(&Document) -> Vec<Issue>`, and `TimeMap` (constant tempo);
  - unit tests for every invariant and for the time-conversion examples in §3.1 / R-ENG-01;
  - doc comments citing the requirement IDs.
- **Excludes:** edit commands and undo (T-17).
- **Acceptance:** `cargo test -p rizz-core` passes. Tick-to-sample test: 960 ticks at 120 BPM/48 kHz = 24,000 samples, and 1 tick at 120 BPM/44.1 kHz rounds to 23 samples (22.97). The integrator tags `contracts-v1`.

### T-10 — Built-in DSP (`rizz-dsp`)

- **Requirements:** R-DSP-01..06; the per-sample determinism part of R-ENG-06.
- **Read:** §4.3, §3.3.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-dsp/**`.
- **Deliverables:**
  - `GainPan`, `Biquad` (all modes, 12 and 24 dB/oct), `Compressor`, `Smoother`, and meter helpers;
  - a `Processor` trait implementation per `rizz-core` (process planar stereo in place, `latency_samples`, `reset`, `set_sample_rate`);
  - a magnitude-response function for the Filter UI curve (`fn magnitude_db(freq) -> f32`).
- **Excludes:** UI and engine integration.
- **Acceptance:** all numeric examples in R-DSP-02/03/05 are tests that pass; there is an allocation-guard test for every `process`; and a property test (proptest) shows random parameters within range on noise never produce non-finite output.
- **Verify:** `cargo test -p rizz-dsp`, `cargo clippy -p rizz-dsp --all-targets -- -D warnings`.

### T-11 — Media (`rizz-media`)

- **Requirements:** R-MEDIA-01..03.
- **Read:** §4.4, §5.4.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-media/**`, `test-support/rizz-fixtures/src/audio.rs`.
- **Deliverables:**
  - decode into planar f32; resample to a target rate;
  - `MediaCache` (thread-safe; returns `Arc<DecodedBuffer>` handles that the engine stores in plans);
  - BLAKE3 hashing; a peak pyramid builder plus the `.rizzpeaks` reader/writer;
  - an async import API (`import(path) -> ImportHandle` with progress);
  - fixture generators (sine, impulse, DC, noise) written as WAV and FLAC by tests.
- **Acceptance:** decode tests for every WAV variant; a FLAC round trip; resampling 44.1 → 48 kHz of a 1 kHz sine keeps the frequency within 0.1 Hz and the amplitude within 0.1 dB; peaks are correct on known signals; a cache-hit counter test; a corrupt-file error test.

### T-12 — Persistence (`rizz-persist`)

- **Requirements:** R-FILE-01..05 (06 is S), the `.rizz` and `.rizz.json` parts of §5, and the persistence part of R-PLUG-04 (blob passthrough).
- **Read:** §4.6, §5.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-persist/**`, `docs/schema/**`, `tests/fixtures/projects/**` (generated by test code).
- **Deliverables:**
  - container reader/writer; the JSON mapping (explicit, versioned DTO structs separate from `rizz-core` types so the schema is stable);
  - the migration pipeline with the synthetic v0 fixture;
  - atomic verified save with fault-injection hooks (`#[cfg(test)]` or the `fault-injection` feature, never in release);
  - autosave scheduler primitives (the policy object; the app wires the timer);
  - recovery discovery, unknown-field passthrough, and Collect and Save.
- **Acceptance:** round-trip property test (random valid documents → save → load → equal); every R-FILE example as a test; tests that a damaged header, hash, or length is rejected with the specific error.

### T-13 — Engine (`rizz-engine`)

- **Requirements:** R-RT-01..04, R-ENG-01..07.
- **Read:** §2.1, §3.5, §4.1, §4.2.
- **Depends on:** `contracts-v1`. Uses test-double processors until T-10 is merged, and test-double buffers until T-11 is merged.
- **Owns:** `crates/rizz-engine/**`.
- **Deliverables:**
  - the plan compiler (with device-instance carry-over by `DeviceId`);
  - `Engine::process_block`, transport with sample-accurate loop splitting, PDC delay lines, meters and scope taps, `EngineStatus`;
  - `OfflineRenderer`; `NullAudioIo` driver; the collector thread;
  - the allocation-guard test harness, reusable by other crates.
- **Acceptance:** every example in R-RT and R-ENG as tests; the block-size independence test (64/512/4096) on a fixture with fades, a compressor, and a filter; the impulse-timing tests.
- **Verify:** `cargo test -p rizz-engine` (including `--release` for the timing-sensitive tests).

### T-14 — Audio I/O (`rizz-audio-io`)

- **Requirements:** R-IO-01..03.
- **Read:** §4.8, §2.3.
- **Depends on:** `contracts-v1` and the T-13 public API (a stub is acceptable until it is merged).
- **Owns:** `crates/rizz-audio-io/**`.
- **Deliverables:**
  - device enumeration; stream open/close; conversion from cpal's interleaved buffers to the engine's planar buffers using preallocated scratch space;
  - the device state machine (Running / Lost / Null) with a fake backend for tests;
  - xrun reporting into `EngineStatus`.
- **Acceptance:** state-machine unit tests; a manual demonstration log (play a 1 kHz test tone through the default device; unplug and replug the device) saved to `docs/evidence/T-14.md`.

### T-15 — UI shell and design system (`rizz-ui`), including T-15a spike

- **Requirements:** §6.1–6.3, §6.6, R-UI-05, R-UI-07, R-UI-08 framework, R-UI-09, R-PERF-03.
- **Read:** §6.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-ui/src/{app_shell,theme,widgets,palette,keymap,toasts,dev}/**`, bundled `assets/fonts`, `assets/icons`.
- **T-15a spike (first, time-boxed):** build the transport bar plus a fake arrange view with 32 tracks of synthetic waveform peaks through a wgpu paint callback, and smooth zoom. Produce a short screen recording or screenshots and frame-time numbers to validate D-3. If the spike fails the visual or performance bar, stop and report to the integrator before continuing.
- **Deliverables:**
  - theme tokens; the widget kit (knob, fader, meter, toggle, button, value field, card, panel headers, toasts) with hover/active/focus/disabled states and AccessKit names;
  - the main layout with resizable docks; command palette; keymap table; dev overlay; style gallery;
  - reactive repaint policy (repaint only on input, animation, or playback);
  - a mock `UiModel` so views can be built without the engine.
- **Excludes:** the real arrange and mixer behaviour (T-20/T-21).
- **Acceptance:** `egui_kittest` snapshot tests of the style gallery and empty main window at 1280×720 and 2560×1440; keyboard-navigation tests (Tab order reaches all controls); the idle-CPU measurement (R-PERF-03) recorded in `docs/evidence/T-15.md`.

### T-16 — CLAP host spike and test plugin (`rizz-plugin`, `rizz-plugin-clap`, `rizz-test-plugin`)

- **Requirements:** the foundations of R-PLUG-01..06.
- **Read:** §3.6, §4.7, public CLAP documentation, and the clack-host docs and examples.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-plugin/**`, `crates/rizz-plugin-clap/**`, `test-support/rizz-test-plugin/**`.
- **Deliverables:**
  - the test plugin: stereo gain parameter; configurable reported latency (a parameter or env var at build time); a state blob containing a counter; features `crash_on_scan`; requests restart, process, and latency change when triggered by a parameter;
  - CLAP scanning (in-process function plus the child-process `--one` mode entry point used by the CLI);
  - instance lifecycle, a parameter event bridge, state save/load, and GUI open/close in a floating window;
  - main-thread callback queue.
- **Acceptance:** integration tests: scan finds the test plugin; process gain 0.5; latency is reported; the state round trip works; the crash-on-scan child is isolated (the parent survives). Report clack-host's suitability (D-5) in the handoff.

### T-17 — Edit commands and undo (`rizz-core::edit`)

- **Requirements:** R-DOC-01..03, §3.4.
- **Read:** §3.2, §3.4, §4.5.
- **Depends on:** `contracts-v1`.
- **Owns:** `crates/rizz-core/src/edit/**`, `crates/rizz-core/src/undo.rs`.
- **Deliverables:** every command listed in §3.4 plus clipboard operations; the undo stack with gestures and the dirty tracking.
- **Acceptance:**
  - a unit test per command (valid and invalid input);
  - the R-DOC-02 example sequence;
  - a property test: random command sequences followed by undoing everything → pointer-equal to the start;
  - structural-sharing test: editing one clip leaves the other tracks' `Arc`s pointer-equal.

### T-20 — Arrange view

- **Requirements:** R-UI-01, R-UI-02, the selection UI of R-DOC-03, and the UI half of R-MEDIA-03.
- **Read:** §6.3–6.5, §4.4, §4.5.
- **Depends on:** T-11, T-13, T-15, and T-17 merged.
- **Owns:** `crates/rizz-ui/src/views/arrange/**`.
- **Deliverables:** ruler, track headers, clip rendering with GPU waveforms, fades and gain handles, all drag interactions as undo gestures, the snap ghost, the playhead, loop region editing, and drag-and-drop import.
- **Acceptance:** `egui_kittest` interaction tests (drag a clip by one bar with snap → the document has the clip start moved by 3840 ticks, and one undo entry exists); the R-PERF-02 frame-time evidence on the 32-track fixture.

### T-21 — Mixer and device panel

- **Requirements:** R-UI-03, R-UI-04, R-UI-06, R-DSP-06 (display).
- **Depends on:** T-10, T-13, T-15, and T-17 merged.
- **Owns:** `crates/rizz-ui/src/views/{mixer,devices,visualizer}/**`.
- **Acceptance:** interaction tests (knob drag → `SetParam` gesture; Ctrl+click resets the fader); the filter curve matches `rizz_dsp::magnitude_db` at 5 sampled points; screenshots for the rubric.

### T-22 — Application wiring, transport, settings (`apps/rizzdaw`)

- **Requirements:** §2.3, R-ENG-04 (UI), R-FILE-02/03 wiring, R-IO wiring, R-UI-08, R-UI-09, R-PLUG-06 servicing loop.
- **Depends on:** T-12, T-13, T-14, T-15, and T-17 merged.
- **Owns:** `apps/rizzdaw/**`, `crates/rizz-ui/src/views/{transport,settings,dialogs}/**`.
- **Deliverables:** the startup sequence; plan compile on every document change (debounced to at most once per frame); the autosave timer; the recovery dialog; the menus; the `--null-audio` and `--dev-gallery` flags; persisted app settings (`%APPDATA%\RizzDAW\settings.json`).
- **Acceptance:** journeys J-1, J-3, and J-7 pass with `--null-audio` in an automated harness; J-1 is also demonstrated with a real device.

### T-23 — CLAP integration into engine, UI, persistence

- **Requirements:** R-PLUG-01..06 end to end; R-ENG-05 with real plugins.
- **Depends on:** T-12, T-13, T-16 merged (and T-21 for the generic parameter UI).
- **Owns:** `crates/rizz-ui/src/views/plugins/**`, glue in `rizz-engine/src/plugin_node.rs` (by CR if `rizz-engine` is already merged).
- **Acceptance:** J-5 with the test plugin automated (offline) and with one real free CLAP plugin demonstrated manually; the PDC test from R-ENG-05.

### T-24 — CLI (`apps/rizzdaw-cli`)

- **Requirements:** R-ENG-06; `validate` and `info` commands; `scan-plugins` (including `--one`).
- **Depends on:** T-11, T-12, T-13 merged.
- **Owns:** `apps/rizzdaw-cli/**`.
- **Deliverables and acceptance:**
  - `render` (flags per R-ENG-06), `validate` (exit code 0 for valid, 2 for invalid, issues on stderr), `info` (JSON summary on stdout);
  - integration tests for exit codes and the render equivalence tests.

### T-30 — End-to-end journeys (builder distinct from T-20..T-24 where possible)

- **Outcome:** an automated journey suite for J-1..J-7 through the real `rizzdaw.exe` entrypoint (egui_kittest harness on the real `RizzApp` with `--null-audio`, plus CLI renders), and a manual script for the device-dependent parts.
- **Acceptance:** all journeys pass, with results recorded in `docs/evidence/T-30.md` including the commit hash.

### T-31 — Performance baseline

- **Outcome:** R-PERF-01..05 measured on the reference machine with reproducible commands and fixture generators.
- **Deliverables:** report `docs/evidence/T-31.md`, plus proposed target adjustments for owner decision.

### T-32 — Independent review (G-3)

- **Outcome:** a fresh reviewer agent checks the code against this spec. Focus: R-RT (inspect every path from `process_block`), R-FILE atomicity and recovery, R-CR (clean-room), contract adherence, roadmap hooks (§9), and the license policy.
- **Finding format:** requirement · expected · observed · evidence · affected task. Findings are fixed by the owning task's builder, and affected checks are rerun.

### T-33 — Visual quality review (G-4)

- **Outcome:** the §6.5 rubric scored with screenshots at 100% and 150% scale, plus a screen recording of J-1/J-2. The owner signs off or files findings.

---

## 12. Gates and traceability

### 12.1 Gates

| Gate | When | Evidence | Approver |
|---|---|---|---|
| G-0 | Before T-00 | This spec, reviewed | Owner |
| G-1 | After T-02 | `contracts-v1` tag; `check.ps1` green | Integrator |
| G-2 | After each Wave merge | `check.ps1` green on `main`; handoffs filed | Integrator |
| G-3 | After Wave 2 | T-32 review report; all critical findings closed | Reviewer + integrator |
| G-4 | After T-33 | Rubric passed; owner impression sign-off | Owner |
| G-5 | Phase 1 done | Traceability table fully evidenced; residual limitations accepted by owner | Owner |

### 12.2 Traceability (status: all Not run)

| Requirement(s) | Task(s) | Planned evidence |
|---|---|---|
| R-CR-01..04 | All; T-01 guard; T-32 | cleanroom-check output; handoff attestations; review |
| R-RT-01..04 | T-13 (+T-10, T-16) | allocation-guard tests; NaN/no-plan tests; review of RT paths |
| R-ENG-01..05 | T-13, T-23 | offline impulse/fade/pan/loop/PDC tests |
| R-ENG-06 | T-13, T-24 | CLI multi-block-size equivalence and determinism tests |
| R-ENG-07 | T-13 | review inspection |
| R-DSP-01..06 | T-10, T-21 | numeric unit tests; UI meter inspection |
| R-MEDIA-01..03 | T-11, T-20 | decode/resample/peaks tests; frame-time evidence |
| R-DOC-01..03 | T-17, T-20 | command/undo/property tests; UI interaction tests; J-4 |
| R-FILE-01..06 | T-12, T-22 | round-trip, fault-injection, migration, recovery tests; J-3, J-7 |
| R-PLUG-01..06 | T-16, T-23 | test-plugin integration tests; J-5; manual demonstration with a real plugin |
| R-IO-01..03 | T-14, T-22 | state-machine tests; manual unplug demonstration |
| R-UI-01..09 | T-15, T-20, T-21, T-22 | kittest interaction and snapshot tests; rubric G-4 |
| R-LIC-01..04 | T-01, all | cargo-deny output; THIRD_PARTY_LICENSES.md |
| R-PERF-01..05 | T-31 | benchmark report |
| J-1..J-7 | T-30 | journey suite report |

### 12.3 Residual risks to watch

- clack-host maturity for GUI hosting on Windows. Mitigated by T-16; fallback is `clap-sys`.
- egui visual ceiling for the "cutting edge" bar. Mitigated by spike T-15a and custom wgpu callbacks; fallback is to replace only the UI crate.
- WASAPI shared-mode latency is higher than exclusive mode or ASIO. Accepted for Phase 1 (R-P2-09).
- In-process plugins can crash the app. Accepted for Phase 1; only scanning is isolated (R-PLUG-01). Fixed by R-P2-01.

---

## 13. First ready task and blockers

- **First ready task:** **T-00** (toolchain), once the owner signs off G-0.
- **Blockers:** owner sign-off of this spec; network access and approval to install the Rust toolchain.
- **Non-blocking questions:** Q-1 (public hosting), Q-2 (MPL-2.0 acceptance), Q-3 (ASIO path).
