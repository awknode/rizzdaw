# Frontend consumption: projections, edits and worker boundaries

Use [rizz-vm](../../crates/rizz-vm/src/lib.rs) for new frontend models.
Its default dependencies are core, DSP, serde and serde_json. The `engine`
feature adds routing and telemetry. Both configurations are headless. The
[desktop facade](../../crates/rizz-ui/src/vm/mod.rs) re-exports the same
types. Private application methods below identify host integration points.

Forge VST3 is also a consumer of the [shared editor and runtime](forge-consumers.md).
Keep controls and edit semantics reusable. Supply host identity, transport,
undo and publication through adapters.

### Live insert markers · T-300 `a7a4c77a`

With `task/T-300-plan-receipt` merged, request the rolling marker from the
same audio handle that submitted the current plan:

```rust
let reading = self.audio.handle.live_modulation(&self.audio.plan, device, key)?;
let plain = reading.target_plain?;
plain.is_finite().then(|| reading.desc.normalize(plain))
```

Keep the editable value and travel arc separate. Re-read each frame; hide
the marker on `None`. The handle counts successfully enqueued transport
commands and compares them to the last rolling block's consumed count.
After a seek, each destination must also publish a new aligned span. This
works across backward seeks and loop wraps without retaining an absolute
seek threshold. The ordinary `modulation_reading` API keeps its previous
last-observed semantics. The live API reports processor targets, not audible
samples, and the manual base A→B→A limitation below still applies.

Use this single call instead of checking `installed_generation()` before
reading a historical value. A prepared plan can contain observations from
worker replay even if the callback installing it had zero output frames.
The handle checks the generation and rolling ticket together, returning
`None` if publication interrupts the read. Try again on the next UI frame.

### Rune integration · `07a0be44`

Rune now uses the shared mixer and routing planner (`bc4b14cd`), macro
capture (`e2e86938`) and generation checks for observed modulation
(`07a0be44`). Keep the following checks in the host:

- A failed capture can be retried only when the merge succeeded and the
  controller refused publication. On a Curved split refusal there is no
  merged lane. Keep the draft for explicit Discard; taking the pass in
  `finish` before checking for a merge loses it.
- A rolling seek can keep both `playing` and the installed generation.
  Re-reading the plan every frame can still return the pre-seek target.
  In [the padding regression](../../crates/rizz-engine/tests/modulation_inserts.rs#L729),
  seek to tick 4 after observing pan +0.75. The next 64 frames are silent
  while the stored target stays +0.75. Show no observed marker during that
  gap. The next aligned span reports +0.25. Test this separately from the
  [two pending edits](../../crates/rizz-engine/tests/plan_receipt.rs#L23).
  The 64-frame gap belongs to this fixture; a fixed UI delay is unreliable.

### Earlier Rune wave 3 · `e6e51f4a`

The Windows [wave 3 report](https://github.com/mojomast/rizzdaw/blob/e6e51f4af7eaf31c0ea4d3143bda26d58e1cbae6/docs/rune/windows-campaign.md)
supersedes the earlier surface inventory. Keep the existing pedal, macro
lane and preset UI. The shared controller migration points are now:

- `controller/fx.rs`: `builtin_modulation_range` supplies the travel arc.
  Use the acknowledged plan for an observed marker. Test two successive
  edits before one callback and a seek within the same generation.
- `controller/macro_lanes.rs`: replace `merge_pass` and the local recorder
  state machine with the shared capture flow below. Verify that the guard
  ticks of a punch inside a changing Curved segment cannot reshape the
  untouched part of that curve. Keep the original lane on refusal.
- `controller/forge.rs`: attach the deep editor to the existing asynchronous
  publication path. Test a stale worker after undo and a replacement draft.
- `controller/browser_preview.rs`: lines 493–506 decode before hashing the
  path. Replacing A with B in between can cache A's peaks under B's hash.
  Bind the bytes and digest to the same immutable source, or keep the peaks
  in memory. Inject the replacement between decode and hash in a regression.

The only textual conflict with `51553838` is `crates/rizz-media/src/decode.rs`.
Windows owns the resolution and the separate Rune lockfile. Run the native
focus-budget check separately from the controller tests.

**Reproduce the 101/24 focus failure.** `capture.py` inherits the caller's
profile. `Studio::new` loads `RizzDAW-Rune/layout.json` from `LOCALAPPDATA`
outside unit tests, including captures. `--scene precision` sets the style;
it does not reset the layout. Run `127a1e9c` and `e6e51f4a` against the same
Night Market project, size 1280×720, scale 1, audio off, with fresh private
`LOCALAPPDATA` directories for each Studio child. Then repeat with only a
copy of the failing layout. Keep paired `--tree` and `--snap` outputs outside
the screenshot directory. Run `tools/tree_check.py` from the Rune project
with its default budget. Count `focusable && !inert` by path: exactly one
arrangement stop and zero descendants are required. The global total also
includes browser and bottom-dock controls. Report the first added keys and
their paths; the global count alone cannot identify a per-clip regression.

### Shared crate migration

Merge the matching engine and VM history together: `InsertRoute` and
`RenderPlan::modulation_reading` require `720e8c06` or later. Add the following
to `[dependencies]` in `experimental/rune/Cargo.toml` and resolve its separate
lockfile with Rune's existing patches:

```toml
rizz-vm = { path = "../../crates/rizz-vm", features = ["engine"] }
```

Replace the local `mod mixer;` with `pub(crate) use rizz_vm::mixer;` and
remove Rune's duplicate module. The old layout import has a temporary
forwarder. In `controller/routing.rs` use [routing](../../crates/rizz-vm/src/mixer/routing.rs)
`strips(document, revision)` for the displayed snapshot and `map_fields` for
the legacy canvas. On a strip event, finish plugin preparation, then call
`plan(document, current_revision, intent)` against the current project epoch.
For `Replace`, check `editable_route_track` and stage the returned track;
validate the **completed graph** before one history entry. Retain lock,
metadata, failed-swap and Undo/Redo guards. For `Add`, let Rune assign IDs
and create its modern dry return with the explicit wet insert. Preserve old
Echo/Room roles on legacy actions. Never rebuild v2 from `map_fields`.

On the T-297 combined branch enable `rizz-dsp/nl2-effects` for all 24
devices. Standard builds expose 21. Reject inserts with empty descriptors
in `insert_builtin` as well as the menu. Test retained read-only slots in
the standard configuration and live pedals, layout, parameter changes and
compressed recall with the feature. Squash key support is independent of it.

### Forge deep editing

Open `forge::Draft::new` against the exact track, slot and revision. Read
oscillator, warp, table and filter controls by `rizz_dsp::forge::params::V1`
key. Use `set` for typed JSON, `set_plain` for numeric edits, `pattern` and
`route` for modulation. `Frames::build` and `Response::read` feed local
visuals. Keep the patch and the host's per-project draft alive through a
failed apply. Recheck the target at `request()` and at completion, verify
the shadow print and publish the audio and patch together. Ordinary Open
still plays the compatibility backing; native playback requires trust.

**Rune interaction contract.** A patch gesture changes the draft. Apply sends
one `Request` to the print worker, even when the edit spans oscillator,
table, filter, matrix and performance controls. Direct rack macros are a
separate performance surface. While editing, route a same-track browser
selection through `Draft::select` only on a clean draft; require Apply or
Cancel before replacing a dirty draft. Never infer a new owner from the
current track selection. If undo removes the owner, keep Cancel reachable.
An active print or dirty draft must also survive a project-switch request.

**Applying a prepared Forge edit.** Follow the [worker](../../apps/rizzdaw-cli/src/forge.rs)
and [completion handler](../../apps/rizzdaw/src/media/forge.rs) when adapting
`controller/forge.rs`:

1. Capture the project path, document snapshot, edit generation, view ticket
   and media cache identity. Resolve the verified original, then render to
   a fresh path on a worker. Keep the score, render key, new media ID, WAV
   hash and decoded audio from **one** publication. Use
   `VerifiedSnapshot::capture(...).import(...)` to hash and decode one set
   of immutable bytes on that worker. A matching filename,
   duration or hash alone cannot bind audio to an edited score.
2. Keep the wrapper clip ID, name, color and unrelated extensions. When
   the worker finishes, wait for the active undo gesture to end. Reject
   a closed ticket, a changed binding or cache, or a stale input/output
   [receipt](../../apps/rizzdaw-cli/src/forge/receipt.rs). Cancellation can
   invalidate a result immediately even while a file read is in progress.
3. Commit the track and media together as one history entry. Only a successful
   commit takes ownership of the WAV and its cache entry. Keep the old media
   available for undo. On failure keep the user's draft and prior playback.

Test a missing new WAV between worker completion and save, an edit during
render, a cancelled ticket and an existing destination. Check the previous
project bytes and backing, then retry and reopen through both trust modes.
The [current receipt limitations](../evidence/T-284-review-linux.md#scope)
matter for cleanup: an error acquiring a receipt can leave an orphan, and
the identity check and unlink are separate. Use a trusted project folder
and never delete a path solely because its name resembles a generated print.

| Feature | Existing projection | Semantic actions and identity | Desktop controller path | Status, coupling and integration dependencies |
|---|---|---|---|---|
| Forge editor and presets | [forge](../../crates/rizz-vm/src/forge.rs): `Draft`, `Inputs`, `Preset`, `Mapping`; [analysis](../../crates/rizz-vm/src/forge/analysis.rs) `Frames`, `Response` | `Draft::select`, `set_plain`, `performance`, `wobble_rate` edit a draft. `Action::Apply(Request)` carries `Target { track: TrackId, slot: DeviceId, revision }`, body, replace flag, last touch and optional grit; `Cancel` discards work before publication. | [Panel](../../apps/rizzdaw/src/windows/forge.rs) `choose_preset` / `resolve_apply` → [Session::commit_forge_patch](../../apps/rizzdaw/src/session.rs) → [print_forge_patch / poll_forge](../../apps/rizzdaw/src/media/forge.rs) | **Draft reusable.** Window binding, preview cache and replacement guards are app-owned. Requires registry/patch validation, saved editable project, verified media and `PatchTicket`; retain draft on failure, Undo after publication. |
| Browser, audition and welcome | [browser](../../crates/rizz-vm/src/browser.rs) exports `SoundKind` and drop planning. [Sample](../../crates/rizz-vm/src/browser/catalog.rs) is shared; [LibraryView](../../crates/rizz-ui/src/app_shell/docks/library.rs) is a shell type. [welcome](../../crates/rizz-ui/src/vm/welcome.rs) has `Page`, `STEPS`, `start`. | `LibraryAction` pairs kind with `LibraryTarget`: selected, explicit track, `Slot(DeviceTarget, index, adjacent DeviceId?)` or new song. `QueuedActivation` binds a projected revision. [MidiPlacement](../../crates/rizz-ui/src/app_shell/docks.rs) pins path, weak catalog, epoch and generation; resolve lane `TrackId` and tick on drop. | [RizzApp::library_actions / dispatch_library](../../apps/rizzdaw/src/app/library/actions.rs) → [Session::apply_browser_insert](../../apps/rizzdaw/src/session/library.rs) or delayed preset. [Library](../../apps/rizzdaw/src/app/library.rs) `preview` / `stop` / `poll` uses [audition::forge / effect](../../apps/rizzdaw/src/app/library/audition.rs). | **Partial.** egui per-pass mailboxes, tour `replay` / `take_replay`, preference I/O and [Welcome](../../apps/rizzdaw/src/welcome.rs) style jobs need adapters. Preserve latest-request cancellation, bounded decoding, private preview audio, stale-target checks and Recents only on successful delivery. |
| Modulation, automation and parameter display | [FilterCard](../../crates/rizz-ui/src/vm/filter.rs), [help::card / hover](../../crates/rizz-ui/src/vm/help.rs), [Forge draft modulation](../../crates/rizz-vm/src/forge/modulation.rs) | `FilterCard::commands(Intent::Drag / Set)` yields `EditCommand`s for a `DeviceId`. `Draft::pattern` / `route` use key / matrix slot. Persist effect lanes by device and `Parameter` (builtin kind/key or plugin ID/parameter ID); Forge by owner, slot and registry key; rack macro by owner and target. | [Session::arm_lane / commit_lane](../../apps/rizzdaw/src/session/lanes.rs), [touch_forge_control / commit_forge_lane](../../apps/rizzdaw/src/session/lanes/forge.rs), [rack lanes::commit](../../apps/rizzdaw/src/session/rack/lanes.rs) | **Partial.** Graph gestures are host-owned; macro passes use shared capture. Preserve point validation, direct vs mapped ownership, discard/preview reset and Forge reprint guards. Forge matrix editing does not provide a general track modulation editor. |
| Mixer, sends, returns and sidechains | [mixer::Strip, SendSlot, Duck](../../crates/rizz-vm/src/mixer.rs); [Layout::arrange](../../crates/rizz-vm/src/mixer/layout.rs) folds by `TrackId` | `Intent { revision, track, action }`: `Send` index plus optional target/dB/pre, `Duck` source and tap, `Key` device and optional source track, `Add(ReturnKind)`. Index valid only for the checked strip revision. | [Session::mixer_strips / apply_mixer_intent](../../apps/rizzdaw/src/session/mix.rs) → `routing::plan`, `commit_prepared_mix` / `add_prepared_return`; `apply_routing_recipe` and `set_mix_patch` are separate paths. | **Routing VM available.** Host resolves selection, output edits, recipes and window placement. Revalidate device/key capability and graph before history; retain all sends and tap modes. Never reconstruct v2 from a single displayed send. |
| MIDI editing and composition | [music::pattern](../../crates/rizz-engine/src/music/pattern.rs) supplies the shared v1 draft. [MidiStudio](../../apps/rizzdaw/src/midi.rs) owns `revision`, `save` / `restore`; [Generator::pattern](../../apps/rizzdaw/src/midi/generate.rs) uses [compose::generate](../../crates/rizz-engine/src/compose.rs). | Edit pitch, start/duration ticks and velocity in the draft. Bind updates to `ClipId` and original `Source(Arc<Clip>)`, destination to `TrackId`; note indices are local to one draft revision. | [Studio::open_selected_midi / submit_midi / add_midi_to_track / poll_pattern](../../apps/rizzdaw/src/studio/pattern.rs) → `Session::import_pattern` | **Draft reusable.** [Roll](../../apps/rizzdaw/src/midi/roll.rs) hit tests and draft history are desktop-owned. Retain linked-source checks, timeline rebase, freeze protection and asynchronous backing publication in the controller. |
| Agent proposals and review | [GainReview](../../crates/rizz-vm/src/proposal.rs) projects `clip_gain.v1` from the local document. [Review](../../apps/rizzdaw/src/link/proposals/mod.rs) owns receipts; [ClipGain](../../apps/rizzdaw-cli/src/clip_gain.rs) supplies the planned change. | `Request::parse` / `Review::execute`: page, submit or poll. Local `Intent` carries `Decision::Accept` or `Reject` and a `Target` bound to pairing, operation, generation and clip. | `Review::show` / `refresh` / `decide` → `ClipGain::command` → `Session::edit_clip_properties`; [preview](../../apps/rizzdaw/src/link/proposals/preview.rs) has separate cancellation. | **Local projection available.** Production pairing still disables proposal review. The test host enforces four pending, 128 receipts and a 120 s review window. |

## Proposed frontend-independent controller contract

1. **Project.** A UI-thread controller returns immutable snapshots tagged with
   `Session::studio_epoch()` and `edit_generation()`. Reopening changes epoch;
   Save As can retain it, so file jobs also pin path and source. An open
   gesture has no stable edit generation. Display names and list positions
   are not persistent selectors.
2. **Dispatch.** Use typed `rizz_vm` intents with core IDs and DSP descriptors.
   Wrap validated v1 payloads at the boundary;
   keep `egui::Context`, focus, viewport, file dialogs and network tokens out.
   A host adapter can translate to [UiModel::apply / ModelAction](../../crates/rizz-ui/src/model/mod.rs)
   or the specialized entry points above. Recheck generation, target and
   permissions at dispatch and completion. Return typed outcomes such as
   unchanged, pending(job ID), committed(new generation), stale or failed.
3. **Undo.** Keep one document history in [DocumentController](../../crates/rizz-ui/src/model/controller.rs).
   Pair `BeginGesture` / `EndGesture` around continuous edits; use `edit_batch`
   for an atomic command group. Cancel an uncommitted draft by dropping the
   draft, not by undoing someone else's edit. Workers return private results;
   the owning controller publishes once (`replace_forge_print` checks both
   snapshot and generation). Route `Undo` / `Redo` through the host, refresh
   projections and reject stale completions even if Undo restored the same Arc.

## Browser drop integration

Use `rizz_vm::browser`. The desktop-only `LibraryAction::send/take` mailbox
moved to `LibraryMailbox` and `SoundKind::audition_key` to `LibraryView`.
Use [catalog](../../crates/rizz-vm/src/browser/catalog.rs) `file` with a
host-verified kit flag, or `Sample::forge` with a factory preset. `Filter::search`
combines category, tags, tonic, shelf and sort. Row indices expire with that
catalogue. Keep exact paths or full preset identities, including slashes.

Pass the scan-relative name to `file` and reuse that item for audition.
An absolute parent named `Loops` outside the scan root must not turn an
indexed one-shot into a loop. Refresh derived rows after metadata or root
changes even if the file size and mtime match. Preserve user preferences.

Pass scoped search text directly to `Filter::search`: `genre:hip-hop` and
`character:half-time` each denote one term. Use `type:audio` for samples
and loops together, `type:project` for both songs and templates. For Forge,
`key:F#m` asks whether the playable range includes an F♯, while `key:F♯3`
requires MIDI note 54. A file tagged `F#m` still differs from one tagged `F#`.

Build [audition::Plan](../../crates/rizz-vm/src/browser/audition.rs) from
the selected item, tonic, tempo and sync flag. Cancel keyed requests on tonic
changes. Only collect the latest request, validate PCM and call `remember`
after successful delivery. Preserve one 64-item Recent list across surfaces.

For [Rune waveform previews](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7792189107),
use `rizz_media::decode_file_bounded_verified(path, limit, snapshot_bytes, progress)`
on the worker. Keep the 1,411,200-frame / 2,048-packet limit and choose a
separate encoded-byte budget. The returned `(prefix, identity)` binds the
audio to a content hash only when the same immutable bytes supplied both
the decoder and the hasher, with an exact complete source declaration.

- `Some(hash)`: `peak_cache.get_or_build(&hash, &audio).0` for that buffer only.
- `None`: `Arc::new(PeakPyramid::from_buffer(&audio))` without persistence.
  This includes streams above the snapshot budget, unknown lengths and
  exact-limit prefixes. A zero budget always streams. `truncated == false`
  alone does not establish identity.

Remove both pathname hashes used at Rune `6652a42a`: A → B → A can satisfy
both comparisons while B supplies the samples. Keep cancellation during
capture and decode and check the generation before delivering the result.
The encoded-byte budget does not bound all codec allocations or interrupt
a blocked OS read. Never import preview PCM. Desktop `decode_preview` keeps
its separate one-shot and whole-loop policy.

Bind `QueuedActivation::new` to the
epoch and stable generation of the **displayed** target. Pass the current
epoch and optional generation to `resolve` when draining the action. Discard
stale actions, including an equal-length reorder at the end of the chain.
The desktop uses the same pre-paint stamp as MIDI (`LibraryView::midi_context`).

Resolve `Selected` on dispatch. For a device or chain call
`kind.plan_insert(document, target, slot)` immediately before committing.
`None` appends, `Some((i, next))` checks both index and right neighbor. A
missing owner, stale anchor or unavailable stage rejects the entire plan.
Present a read-only placeholder for existing unavailable slots. Preserve
the host's edit guards, stage all commands through one `edit_batch` and
rebuild audio only after success. Presets, styles, files and MIDI use their
own handlers. `insert_at` by itself does not validate a document.

`nl1-browser-27303f5b63` ran the unmodified VM file as an isolated DSP
integration test in a disposable archive: three tests and strict Clippy
passed. Desktop regression coverage includes the real Slate Punch drag and
Undo (`browser_actual_chain_drag_to_slot_and_favorite_survive_native_undo`).

## MIDI draft integration

Use `rizz_engine::music::pattern::Pattern::decode` on the inner v1 MIDI
object after checking the owner and wrapper. Preserve original bytes when
an unsupported shape is encountered. The editor now refuses positional
note arrays and object-form scale variants, matching the synth compiler.
Derived deserialization alone skips the size and validity checks. A parsed
JSON value cannot prove unique raw keys. Keep the original Tone field on a
note-only edit: serializing a resolved patch can expand a partial override.

Rune `a7c2bc47` uses signed ticks and a 16-bar admission limit in
`src/controller/notes.rs`. Check signed values before conversion to `u32`.
Use `music::MAX_PATTERN_BARS` (64) for editing once the adapter, timeline
and import paths support the full length. The live take limit stays 16.
Quantize snaps half steps forward, preserves source order and clips gates
at the end. `transpose` checks every pitch first. `conform` uses K1 pitch
sets with downward ties, mapping v1 Minor to NaturalMinor and Pentatonic
to MajorPentatonic. Recheck `valid()` after direct draft edits. Compare
against the original before publishing in the guarded history transaction.

## Local gain review

Use the full pairing and operation UUIDs as `u128` values. Bind controls to
the complete `proposal::Target`. `GainReview::project` resolves bounded local
labels and the half-open tick range; it hides missing clips, changed gain
baselines and no-ops. Keep action text and audio state in the host. The local
intent carries no transport credentials and has no wire representation.

Before cancelling comparison playback, match the active pending receipt.
Recheck the deadline after teardown, then permissions, selection, generation
and the exact re-planned gain before one history edit. Report audio submission
separately from edit acceptance. A submitted plan does not prove playback.
The existing production Agent Link and Rune paths continue to deny proposals.

## Live macro capture (T-299)

Use `rizz_engine::rack::macro_lanes::capture` in either frontend. Keep an
`Option<Pass>` per project epoch and owner on the control thread. Call
`Pass::update(&mut slot, owner, generation, &lane, action)` with a stable
edit generation and the current lane. `Action::Frame` carries `mode`,
`point` (tick and normalized **base** value), `playing` and `touched`.
Write starts on playback. Touch records until release; Latch continues
with the held value supplied by the controller. Stop, Read, valid rewind
and `Action::Finish` end the pass before sampling the terminating point.

`Outcome::Idle` makes no edit. On `Preview`, renew the mapped
`RenderPlan::preview_macro` override. On `Commit`, clear monitoring,
checkpoint plugins, recheck generation and owner, then use `Lanes::apply`
and publish one undoable change. Clear the pass after success. Invalid
samples discard the pass. Stale or unmergeable passes stay available for
discard, including a punch that would split a changing Curved segment.
Clear the override on failure or discard. Never carry a pass through
closing, reloading or replacing an editor. Offline edits still use the
same validation and project guards.

## What can be displayed today

With T-300, use `EngineHandle::installed_generation()` from the playback
engine to supply [telemetry](../../crates/rizz-vm/src/parameter/telemetry.rs)
`ring(plan, installed, id)` and `key_peak(plan, installed, device)`.
Hide readings on `None`, a mismatch, bypass or transport discontinuity.
Submission is insufficient. A stopped block may acknowledge a graph and a
seek can retain its generation. Never infer transport freshness from it.
`Ring` exposes descriptor units, signed depth and polarity for each source,
the active base, normalized travel and an optional last processor target.

**NL1 metering decision:** display aligned device detector level from
`RenderPlan::device_key_peak` with its source ID. Zero is a valid linear
reading; the held peak decays 20 dB per 300 ms. Leave missing readings
blank. General duck or device gain reduction is deferred; never derive
attenuation from key level or the configured duck amount.

- [parameter::project](../../crates/rizz-vm/src/parameter.rs) resolves
  `(DeviceId, descriptor key)` within a device frame. `Snapshot` separates
  the editable value, plan base and optional observed effective value, with
  normalized and plain units. `normalized_range` is travel, not a reading.
  Auto Filter exposes signed depths for its bipolar LFO and unipolar follower.
  Only supply live data from that device and active plan, never for bypass.
  A missing or invalid cutoff trace leaves `effective` absent. Knobs, EQ and
  Auto Filter share the span or bounded trace validation. Existing desktop
  imports of `DeviceParamData` and `BassReading` remain re-exported.
  `nl1-vm-f7d3d84a2e` tested `parameter.rs` unchanged as an isolated
  `rizz-dsp` integration test in a disposable source archive. All three
  behavioral tests and strict Clippy passed with no frontend dependency.
  In the workspace, run `cargo test --locked -p rizz-vm --features engine -- parameter::`.
- Track-level modulation authoring has a separate recipe path:
  [modulate::append](../../apps/rizzdaw-cli/src/agent/edit/modulate.rs) resolves
  targets and validates the graph. A shared editor would need typed source,
  slot and destination edits plus those checks before committing a change.
- [EngineHandle](../../crates/rizz-engine/src/handle.rs) exposes `status`,
  `pop_meter`, `pop_scope` and `read_scope`. [Default capacities](../../crates/rizz-engine/src/config.rs)
  are 4,096 meter frames and 65,536 scope samples. [MeterFrame](../../crates/rizz-core/src/engine_api.rs)
  gives stereo peak/RMS for post-fader `TrackId` or master; scope is mono
  master. Full queues lose updates. Have one [host drain](../../apps/rizzdaw/src/audio.rs)
  and fan out snapshots, not competing consumers per window.
- [RenderPlan::modulation_reading](../../crates/rizz-engine/src/modulators/inserts.rs)
  returns an [InsertReading](../../crates/rizz-engine/src/modulators.rs) for
  a directly modulated built-in. Resolve by `DeviceId` and descriptor key.
  On the control thread, check the installed plan generation, device and
  descriptor against the selected frame. Pass `normalized_span` as the
  parameter VM's `modulation`. Keep the editable knob value separate from
  `base_plain` (possibly automated) and `target_plain` (optional, before
  processor smoothing). The descriptor supplies units, taper and plain
  range. A processor's internal modulation can change the result again:
  keep Auto Filter's measured cutoff distinct from its input target.
  Read each route's `(TrackId, slot)`, signed depth and destination polarity
  directly. Up to eight compiled routes survive resolution; a windowed route
  can be present even when inactive. Copy them before releasing the plan.
- The last nonnegative span end supplies the base and target in one packed
  atomic store. A manual knob change hides a target with different base
  bits; returning to the same bits can reveal an older reading. A fresh
  automated destination waits for a rendered base. A seek can leave old
  observations visible during compensation padding, and prepared replay can
  populate observations before installation. Clear cached UI readings on
  seek, stop and replacement. Treat the API as **last observed**, never as
  proof of current audible playback. No history queue or UI polling on RT.
- [RenderPlan::modulation_range / rack_macro_ranges](../../crates/rizz-engine/src/modulators/inserts.rs)
  give optional normalized low/base/high travel for supported built-ins and
  eight macro slots. [Desktop binding](../../apps/rizzdaw/src/app.rs) uses live
  parameters. Bounds are not measured extrema; draft waveforms and filter
  responses are local simulations. No general per-voice Forge trace or
  sample-by-sample modulation stream follows from these APIs. If needed,
  propose fixed-capacity, decimated, generation-tagged observations with
  drop-on-full behavior; no callback allocation, locks or UI calls ([SPEC §4.1](../SPEC.md)).

## Rune source coupling and staged extraction (proposal)

Read-only comparison: `a7c2bc47f977505c674e70aefbac37e58607f305`. Paths here
are relative to that tree's `experimental/rune/`, a separate Cargo workspace.
`src/controller/record/native.rs` uses `#[path]` for six desktop capture files:
[device](../../apps/rizzdaw/src/capture/device.rs), [guide](../../apps/rizzdaw/src/capture/guide.rs),
[input](../../apps/rizzdaw/src/capture/input.rs), [metronome](../../apps/rizzdaw/src/capture/metronome.rs),
[progress](../../apps/rizzdaw/src/capture/progress.rs) and [worker](../../apps/rizzdaw/src/capture/worker.rs)
(links show desktop counterparts at this baseline). These compile against the
importer's `super::` names. The adapter mirrors [desktop capture](../../apps/rizzdaw/src/capture.rs)
types including `Preferences`, `Live`, `Recorder`, `Saved`, `Part`, `Batch`
and the WAITING/TAKING/CANCELLED race. `record.rs` excludes `native` under
`cfg(test)` and injects input, so its unit tests alone cannot catch adapter drift.
Also inventory `src/controller/ideas.rs` → `coach/{load,plan}.rs` and
`src/studio/link.rs` → `link/{pairing,server}.rs` separately from audio.

1. Pin parity cases before moving code: device ID, count-in and punch,
   stop vs first sample, loss/split files, final drain, verified WAVs and
   retained failure paths. Exercise both normal configurations as well as
   injected tests; isolate desktop journey fixtures and test-only imports.
2. Move capture types, atomics, queue ownership, device selection and writer
   together behind a headless capture library (or dedicated `rizz-audio-io`
   boundary). Expose typed settings, progress, stop/cancel and joined batch
   results. Keep CPAL backend/patch versions aligned in both workspaces.
   Preserve desktop recovery and Rune's stricter `Batch::delivery` rejection
   of partial/split passes. Keep `Capture::start_configured`, `poll`, `commit`
   and desktop `Recorder` as adapters; document insertion stays host-owned.
3. Replace cross-tree includes one consumer at a time after parity checks;
   keep compatibility facades until both compile. Extract coach planning and
   authenticated link transport separately, retaining local approval policy.

## Score-wire compatibility

`414268d83b98b4a82b89373b98ffdaf90b95b492` introduced
[rizz-score-wire](../../crates/rizz-score-wire/src/lib.rs) for [CR-014](../changes/CR-014.md).
Rune `a7c2bc47` already includes the crate. Keep its workspace declaration,
consumer manifests and lock resolution together; a frontend should consume
the matching engine and persistence stack rather than parse scores itself.

`field` compares decoded names and rejects repeats of the requested field;
`elements` visits original JSON token slices. `entries` bounds the encoded
`org.rizzdaw.forge-score` to 1 MiB, 256 object entries, 128 KiB each. Byte
offsets preserve internal whitespace and escapes without globally enabling
`raw_value`. This is worker-side admission, not full score validation.
[Persistence](../../crates/rizz-persist/src/project/score_bounds.rs) protects
rejected bytes against promotion by compaction; [engine score reading](../../crates/rizz-engine/src/forge_score.rs)
checks source semantics. Keep the v1 single backing clip, opaque inactive
unknown data and verified print fallback. Test exact/over limits, escaped
duplicates, unrelated save/reopen and vendor passthrough from original bytes;
a parsed JSON map cannot recover lost duplicates or token lengths.
