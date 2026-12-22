# Hosted processors and Forge voices

**One mutable owner per processor or voice bank.** A renderer must preserve the
order of calls, event offsets, state handoff and off-thread destruction. `Send`
allows a move; it supplies neither a second checkout nor concurrent processing.
The baseline is `0baab77e` (Studio). The external Forge VST3 section describes
**separate** source at `58928671`, inspected via `git show`, not a plugin in
this checkout. Below, `E/` = `crates/rizz-engine/src/`, `H/` =
`crates/rizz-plugin-clap/src/`, `R/` = `experimental/rune/src/`.

## Host → plan → retirement

1. **Create on the plugin main thread.** `crates/rizz-core/src/plugin_api.rs:PluginInstance`
   is deliberately non-`Send` (CR-001 supersedes the sketch in SPEC §3.6).
   `H/host_service.rs:PluginHostService` owns registry, cache, instances and
   editor servicing. Scan workers/child probes do not isolate runtime code.
   `create_instance` requires one current matching scan descriptor, matching
   path/format and runtime role, supported layout and state capture. `vst3:`
   IDs also use `DeviceKind::Clap`. Instrument approval binds instance UUID,
   plugin ID and current file key (path, size, mtime in ns) for this session;
   clear it on project change (`crates/rizz-plugin/src/cache.rs:FileKey`).
   `restore_instance` loads state **before** activation; missing or rejected
   state stays opaque in a placeholder. Poll each UI frame for callbacks,
   edits, dirty flags and releases. Defer capture of unacknowledged edits.
2. **Compile there too.** `E/plugin_node.rs:ClapPluginProvider` borrows the
   service. `H/host_service.rs:checkout_processor` drains releases, validates
   nonzero rate and block (`<= u32::MAX`), activates for that pair, then takes
   one processor and reads latency. The managed checkout has a nonzero serial.
   `E/plan.rs:Compiler::device` turns busy into a compile error/retry, unavailable
   into a warning and zero-latency pass-through. A hosted instrument must be
   first on a track, never master. Generic providers supply only the processor
   interface; managed effects and instruments receive transport.
3. **Process serially.** CLAP `H/instance.rs:activate` prepares the audio half;
   `H/processor.rs:ClapProcessor::process_chunk` starts processing lazily.
   VST3 `H/vst3/component.rs:Component::activate` configures buses, setup and
   `setActive(1)` before checkout; `H/vst3/audio.rs:VstProcessor::process_audio`
   calls `setProcessing(1)` on first use. `E/engine.rs:Transport::contiguous`
   splits plugin plans at loop end and stop-fade completion for fresh context.
   `E/render.rs:run_chain` adds enabled instrument output, processes effects
   through bypass with separate input scratch, scrubs and counts nonfinites.
   SPEC §§2.1, 4.1, 4.7 apply to host paths: no callback allocation/free,
   locks, waiting, I/O or panic. Third-party code has no such guarantee.
4. **Move, never clone.** `E/plan.rs:recompile` uses the last **submitted**
   plan: working `DeviceId`, `DeviceSig::Plugin { plugin_id, instance }`, rate
   and max block must match. Neither label nor blob is a reload trigger.
   `E/engine.rs:swap_plans, install_staged` fold a bounded queue snapshot;
   `E/render.rs:compatible_owner, can_install, carry_devices` check latency and
   descriptors too. Skipped predecessors fill missing prelinks; the audible
   compatible owner wins at install (processor and bypass move together).
   Reject unresolved links before touching active state. Full retire queue:
   hold the old Arc, count a miss, defer further swaps. After fault, drain and
   compile a complete replacement. `E/prepared.rs:SeekRequest::prepare_observed`
   excludes plugin plans; replay is not a second reader of the live checkout.
5. **Release after the last owner.** Off RT, dropping the inner processor
   stops started processing (`ClapProcessor::drop` / `VstProcessor::drop`)
   **before** `H/host_service.rs:ManagedProcessor::drop` sends `(instance,
   checkout)`. `drain_releases` ignores stale pairs, clears the matching lease,
   removes a pending removal or deactivates and clears config even on ordinary
   release. Removal closes the editor immediately. For busy restart/latency
   change, call `restart_instance`, install `E/plugin_node.rs:without_plugin_instances`
   as a transitional document, retire and poll for `ProcessorReleased` /
   `RestartReady`, then compile the full document. Shutdown: stop audio, release
   **all** plan references, drain collector, poll until `checked_out_instances`
   is empty, then drop service. Premature drop leaks outstanding instances by
   design. Retirement of a queue entry alone does not prove final destruction.

### Hosted notes and parameter clocks

- `E/instrument.rs:Score::{allocate,steps,finish}, Player::{segment,attack,keyboard,play}`:
  32 score lanes plus 128 keyboard keys share a wrapping 31-bit attack serial.
  Release uses the saved ID, never lane number or pitch alone. Keyboard changes
  occur at offset zero; monitoring allows a two-second tail. Reconcile held
  lanes against the new score; on jump release/re-attack and chase latest steps.
  Interior equal-time edges sort step → off → on. On 4,096-event exhaustion,
  reserve releases, cut score notes on the last sample and chase next block.
  `H/processor.rs:InstrumentEvents::note` uses port/channel zero, velocity/127,
  zero = off. This API does not carry arbitrary per-note expression.
- Authored `org.rizzdaw.live-params` v1 is **steps**, matching instance, up to
  1,024 strictly ordered `(tick,id)` points, filtered by automation metadata,
  range and discreteness. VST3 preserves holds by splitting and inserting a
  preceding hold point (`H/vst3/audio.rs:step_end`, `H/vst3/audio/params.rs:Changes::step`).
  Effects instead bind device + plugin ID + visible editable continuous
  automatable parameter ID (managed path), at most eight curves/device.
  `E/automation.rs:bind, plugin` emits offset-major values per running sample
  on arrival-delayed history, subdividing and rebasing time within half the
  wrapper event budget. CLAP queued UI writes precede timeline events at zero
  on the first chunk; successful processing acknowledges the FIFO prefix.

## Native Forge: three different identities

**Score and print.** `E/plan.rs:Compiler::run`, `E/forge_score.rs:Schedule::finish`
and `E/forge_node.rs:ForgeNode::prepare` select one source. Enabled direct MIDI
must compile or fail; disabled direct MIDI is silent. A print-backed node must
pass the provider's verification or retain compatibility audio with a warning.
`E/forge_print.rs:PrintPlan::{prepare,verify_track}` binds owner/slot, one wrapper,
media/span and content hash; the BLAKE3 render key covers sorted JSON of
`org.rizzdaw.forge-print/1`, score without `renderKey`, inputs, tempo bits and
rate. A preset name alone cannot authorize replacement.

Globally stable-sort starts before assigning nonoverlapping lanes. Up to 4,096
notes/node, 32 lanes, 44,100–192,000 Hz. Preserve original `note_tick` and key
as oscillator seed; equal-frame edges sort off before on then lane. On score
discontinuity `ForgeNode::chase` rebuilds only `start < T < off` in start/lane
order, settles survivors, then handles real T edges once. This bounded chase
cannot reproduce a full prefix or released tails. Negative score positions
silence; live gates continue through jumps. Exact offline ranges need the prefix.

**Transfer.** `E/render.rs:hand_over` pairs track ID, Forge slot ID and input
delay. `E/forge_node.rs:transfer_from` swaps boxed state only for equal tempo
map and process-local compatibility hash (lane contents + `Patch::hash_topology`,
including table content, voice modes, oscillator/filter/envelope constants,
LFO patterns, macros and routes). The seven smooth bases can change. Mismatch
within a paired node carries the last output and forces chase; no pairing means
fresh state. `controls_at` applies plain automation before hook offsets and
matrix processing; `sample_at` starts new voices at current targets while
existing ramps continue. Hook-owned state needs its own compatibility check.

**Gate vs voice.** `E/forge_live.rs:Lanes, RenderState::{note_on,note_off,sustain}`
map `(channel,pitch,nonnegative ID)` to one of 32 held lanes. Unknown exact off
is ignored; negative IDs here use current same-key fallback. An exact retrigger
emits off then on. Pedal takes ownership on key-up, allowing immediate ID reuse
on a fresh lane; pedal lift releases deferred lanes. Allocate first free else
oldest lane. Separately, `crates/rizz-dsp/src/forge/voice.rs:Voices, VoiceId, Fade`
uses `(slot,generation)` for DSP feedback. Poly picks free → oldest released →
quietest held, ties by slot. Mono/legato retarget the latest held note, only
mono retriggers. A release survives until finished feedback or steal. Keep the
last mixed sample for the `ceil(rate/1000)`-frame steal/transition fade.

## Studio monitor is a separate live owner

`E/forge_studio.rs:StudioInstrument::{prepare_for_track,prepare_following,process_block,segment}`
prepares manual rack bases or tempo-bound rack and plain lanes off RT, without
scheduling clips. Follow mode uses rolling positions; stopped automation holds
the cursor while the voice clock advances. Accept ≤4,096 prepared frames and
≤256 sorted in-block events, channels 0–15, pitches 0–127, IDs ≥0, unit velocity
(zero off), wheel/pressure 0…1 and bend −1…1 (±2 semitones). Split at offsets;
equal-offset controls are steps, last value wins before the sample. Invalid or
overflowing events reject the whole batch and panic. `AllNotesOff` respects
pedal; `release_all` lifts it and keeps tails. `panic` clears gates, sustain and
expression, centers bend and fades. `is_idle` requires no pending gates, held
lanes, node tails or fades; downstream effects still need their own drain.

`R/controller/monitor.rs:install_track_monitor, Control::publish, Control::inputs,
Output::begin, Output::process` checks device rate, exact Track Arc and enabled
direct slot; the callback resolves `(TrackId, DeviceId)` against the winning
plan. The 128-message queue accepts whole next-block (offset zero) batches.
Cancellation epoch silences stale attacks independently of queue space. Install
replaces the voice by value; a pending return stalls further consumption when
the two-slot return queue fills. Control reclaims old voices. Missing target
panics the voice rather than replaying it on undo. `R/studio/forge/keybed.rs:band`
separates typing `0x10000+` and pointer `0x30000+` from MIDI `0x20000 + 128 ×
channel + pitch`. `R/midi_input.rs:Input, Monitor::{gate,reset_controllers}`
resolves pedal per MIDI channel before projection. Expression is instrument-wide;
each of wheel, pressure and bend resets only for its own last writer.

## External Forge VST3 — `58928671` only

Read `git show 58928671:plugins/forge-vst3/src/processor.rs` and siblings below
(`V/` = `plugins/forge-vst3/src/`; `E/` in this section is also at that pin).

- `V/lib.rs:CLASS_ID, PARAM_IDS` and `V/controller.rs:getParameterInfo`:
  `vst3:52495a5a464f52474553594e00000001`; stable `0x46470001…07` = filter
  1/2 cutoff, osc 1/2 position, osc 1/2 level, glide time. `0x46470101…07`
  = wheel, pressure, bend, sustain, all notes off, panic, program. Only the
  first ten controls automate. Dense indices are private. CLAP IDs in
  `docs/forge-parameter-id-mapping.md` are proposed only.
- `V/controller.rs:activateBus, setActive`, `V/processor.rs:setupProcessing,
  setProcessing, process`: bus 0 event in and stereo out change while inactive;
  float32, positive max block, integral rate 44,100–192,000 (0.001 tolerance).
  Reports zero latency and a 20-second tail after setup. Process applies
  publication/reset first. Zero frames flush parameters/actions
  without audio buffers or note input. Positive blocks need active + processing
  + output or return silence; event input separately gates host notes. Bus off,
  inactive or processing off requests live reset; inactive also clears processing.
  `E/forge_live.rs:apply_reset_generation` clears lane bindings and resets node
  once per observed generation, without resetting the parameter bank.
- `E/forge_live.rs:ControlState::prepare_generation, GenerationExchange`:
  serialized control binds even before setup (renderless bank), prepares and
  publishes latest, dropping superseded unpublished state there. One serialized
  audio lane swaps at block entry; old storage goes to two atomic retirement
  slots for control reclamation before republish (overflow leaks, never frees
  on RT). Fresh structural generations do not inherit sounding voices. Opt-in
  writeback carry checks per-control epochs; preset replacement isolates its
  own bank. `V/lib.rs:terminate` stops/joins program worker, closes gestures,
  detaches handler and reclaims retired/pending generations.
- `V/processor.rs:parse_automation, collect_events` and `E/forge_live.rs:AutomationBlock,
  ControlHook, merge_and_convert`: inspect ≤32 queues, ≤128 points/queue. Valid
  normalized continuous points interpolate from the saved value at frame −1;
  include ramp endpoints across splits. Denormalize seven bases through f32;
  wheel and pressure are global, bend maps to bipolar. Only explicitly queued
  controls write back. Sustain thresholds at 0.5; every explicit release/panic
  point triggers even at zero. Controls precede equal-time notes, panic last
  among controls. Program takes the latest valid offset and posts an atomic
  worker request, with no sample-accurate switch guarantee. When playing, use
  project samples and valid musical/tempo anchors, including cycle wraps;
  otherwise continue the internal frame clock. Neither is score chase.
- Audition precedes host collection; stable sample sort retains tie order.
  Combined overflow reserves a final-frame panic within 256 events. Only note
  on/off on bus zero are collected. Unlike Studio's shared runtime, this pin's
  `E/forge_live.rs:plugin_generated_note_id, Lanes::lane_for` also matches
  `-10000…-1000` exactly; other negatives retain key fallback. Host sustain
  cannot capture those generated notes. `E/forge_node.rs:set_live_pressure_override_lane`
  scopes audition pressure to marked lanes, without host writeback.
- `E/forge_live.rs:decode_session_state, validate_recipe_identities`: v1 envelope
  ≤192 KiB, patch ≤128 KiB, ≤14 normalized values with missing suffix from patch.
  Exact requires both oscillators' patch-matching recipe names, current revisions
  and catalog version. Absent `recipes` stays legacy; malformed, partial or
  mismatched identities reject. This differs from the print and transfer keys.

## Regression entry points and evidence limits

Commands below are **source-checked, not run**. From `0baab77e` root (fixture
tests may build native helpers; Rune has its own workspace):

```sh
cargo test --locked -p rizz-plugin-clap --test host_service --test instance --test vst3
cargo test --locked -p rizz-engine --test plugins --test live_instrument --test effect_lanes --test plan_queue
cargo test --locked -p rizz-engine --test forge_score --test forge_print --test forge_wobble --test rt_safety
cargo test --locked -p rizz-dsp --lib forge::voice::
cargo test --locked -p rizz-engine --lib forge_node::
cargo test --locked -p rizz-engine --lib forge_studio::
cargo test --locked -p rizz-engine --lib forge_live::control_probe::
cargo test --locked --manifest-path experimental/rune/Cargo.toml controller::monitor::
cargo test --locked --manifest-path experimental/rune/Cargo.toml monitor_pressure_bend_and_wheel_reset_only_their_last_writer
cargo test --locked --manifest-path experimental/rune/Cargo.toml mixed_pointer_and_physical_releases_retire_only_their_own_owner
```

From a **separate `58928671` checkout root**, `V/tests.rs` filters (last one
Linux native loader; allow nested fixture builds):

```sh
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib golden_lane_trace_ -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib matched_live_schedule_ids_pressure_sustain_and_peer_fingerprints -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib generation_ -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib recipe_identity_ -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib pressure_bend_manual_glide_processing_reset_matches_clean_instance -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib irregular_block_automation_matches_shared_runtime_bit_exactly -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib host_event_overflow_panic_is_pedal_safe_and_next_attack_recovers_without_allocation -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib rizzdaw_native_host_first_attack_expression_last_writer_reset_matches_warm_studio -- --test-threads=1
```

`E/forge_studio/tests/voicebound.rs:voicebound_retrigger_pedal_and_release_first_steals`
pins ten gates, including the older released slot 1 stolen at frame 623.
`E/forge_studio/tests/parity.rs:lab_pedal_and_stepped_pressure_match_vst3_host_neutral_stereo_bits`
checks both planes at 48 kHz/120 BPM across 128/127/511/64, not COM or an
installed module. At `58928671`, `V/tests.rs:matched_live_schedule_ids_pressure_sustain_and_peer_fingerprints`
pins pitch 60, sustained ID 11 reused on lane 3 at frame 12, ignored ID 99 at
14, retrigger at 20, pedal releases lanes 0–3 at 32 and final ID 13 off at 240.
The Linux first-attack test compares cold duplicate writes and owner resets to
warm wheel 1 / pressure 0 / centered bend at offsets 0 and 1. It projects Studio
inputs without running this checkout's GUI. Historical hashes in
[Forge live capacity](../evidence/forge-live-capacity.md) belong to their cited
pins. These tests do not establish cross-build identity, arbitrary plugin
thread migration, parallel execution safety, device deadlines or release approval.
