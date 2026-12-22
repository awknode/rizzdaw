# Render graph: which sample, which control, which output?

Source and regression map at `0baab77e`. The reference is the **serial** graph
shared by playback and offline rendering. [SPEC](../SPEC.md) §§2.1, 4.1,
R-ENG-05/06 and R-P2-03/05 give the requirements; [STATUS](../STATUS.md)
identifies resident media as the default. The older Mix preview's single send
is not the current routing limit. Paths without a repository prefix below
are relative to `crates/rizz-engine/src/`. Test names are reproduction targets,
not results of a run.

Three clocks matter: the transport frame that produced the source, the frame
at a particular processor after upstream technical delays, and the frame
delivered at the master. **An insert reads automation at its input; a channel
reads it at its departure; a stem gains only the remaining delay to master.**
Musical delay and reverb are part of the performance and are never subtracted
as plugin-delay compensation (PDC).

## From document to samples

`plan.rs:compile`, `recompile` and `Compiler::run` resolve a document off the
callback into a `RenderPlan`: schedule and indices, processor ownership or
prelinks, parameters, stereo planes, delays, history and scratch. The audio
thread owns the claimed mutable state, not the document. `engine.rs:Engine::process_inner`
resolves swaps and commands once per callback, then processes chunks bounded
by both engine scratch and the plan's `max_block`. `Transport::run` splits
source work at the exclusive loop end and end of a stop fade. With hosted
plugin sync, `Transport::contiguous` also cuts the **graph** chunk there so
the next process context starts at the jump.

`render.rs:clear_sources`, `render_clips`, `process_graph`, `run_chain`,
`read_input` and `mix_track` define the order within a chunk:

1. Clear source planes and mark unrendered positions `-1`. Stamp actual
   absolute engine samples for rendered segments, including wraps. Later
   scheduled clips overwrite earlier audio except for explicit crossfades.
2. In dependency order, advance applicable control sources, render any Forge
   source, align local audio and add incoming main/send copies. Run devices
   in order, including any detector alignment at the consuming insert.
3. Align the channel duck key and signal. `mix/dsp.rs:Channel::process` runs
   the role effect, cutoff, volume in dB minus duck reduction, then relative
   stereo balance. **Pre-fader** taps copy this result before the track's
   manual volume, audible gate (mute/solo), and pan. Those three stages feed
   the **post-fader** meter, main output, post readers and capture taps.
4. Capture requested post planes before final PDC mutates them. Advance the
   direct-path delays, sum only `to_master` paths, run master inserts, record
   position history, apply master volume and the transport fade, then meter.
   A stopped live monitor can bypass that fade. `engine.rs:final_sample`
   zeroes non-finites and clamps device output to `[-1,1]`; `render.rs:scrub`
   also counts and clears bad processor samples upstream. Internal sums and
   raw track taps do not get the master clamp.

### Nested buses, sends and detectors

`mix.rs:v2::Patch::{validate,validate_for,validate_targets}` and
`mix/graph.rs:Graph::build` resolve **one** main destination (Group or Final
Mix) and up to **eight** distinct send destinations (Group, Return, Echo or
Room, −60 through +6 dB). A group output replaces the direct route. A send
copies its selected tap at `10^(dB/20)` without consuming the main signal.
No self-send or duplicate live main/send destination. Missing main targets
warn and fall back to Final Mix; missing sends/keys warn and disconnect.
Output, send, duck-source and insert-key edges share cycle rejection. Kahn
ordering breaks ties by document order. `modulators/inserts.rs:schedule`
also resolves follower dependencies, pruning feedback routes; edge indices
refer to scheduled predecessors, not UI positions.

- A `Return` uses the dry Group channel stage: insert order creates the
  effect, e.g. reverb **then** gain. Legacy Echo and Room have their own
  wet-only channel stage **after** inserts (`mix/dsp/wet.rs:Effect::step`).
  Buses use unity-centre balance rather than applying track pan law again.
- Solo propagates `through` downstream on audio edges. A reverse pass opens
  `needed` inputs of soloed buses and off-path controls, without opening
  their other dry outputs. A key already on the solo path reads that isolated
  mix. Pre readers can hear a muted source; post readers see its audible
  ramp. A key is never summed as program by virtue of being a key.
- A channel duck uses the linked maximum absolute stereo sample, capped at
  full depth, with attack/release smoothing (`mix/dsp.rs:Duck::step`; legacy
  defaults 6/140 ms and exactly 0.5 full-scale threshold). A device key is a
  separate unity-gain input to one supported built-in on its owning track,
  at most one key per device. The device's detector mode still matters.
  This path does not enable external plugin auxiliary buses.

## Compensation and historical tempo

`plan.rs:Compiler::connect` computes longest paths in **frames**, including
bypassed insert latency. At a summing junction with arrival `A`, a predecessor
departing at `D` gets `A − D` delay on **that edge**. Local clips wait for
`A` too; Forge's own latency and input wait are already paid. A fan-out can
therefore use several different delays from one source.

| Point | Alignment and timeline lookup |
| --- | --- |
| Insert | Start with the signal so far, wait for any later follower, then take the maximum with the device key's departure. Delay whichever input is earlier. This is `DeviceInfo.arrival`; add the device's own latency **after** this point. Both key and main delays advance during bypass. |
| Channel | `departure = max(end of chain, channel key departure)`. Align both sides, then use positions delayed by `departure`. Subsequent group or final-mix compensation cannot shift these lane reads. |
| Master | Start at the latest track departure. Each master insert's arrival includes all previous master latencies. `RenderPlan::output_latency()` is maximum departure plus `master_latency()`. The running transport is not advanced to remove it. |
| Raw post tap | `RenderPlan::post_fader_delay(id) = output_latency() − departure(id)`. This is not `track_latency()` (intrinsic devices/source) or `track_compensation()` (wait at the immediate main destination). |

For example, the `listen_tap` fixture has a 41-frame track, 73-frame parent
and 191-frame master. Its impulse is already at 41 in the tap. Add **264**,
not 305, to coincide with master frame 305.

`rt.rs:PositionHistory::{delayed,clocked,record,carry}` use an unprimed `-1`
prefix, retained samples in age order, then this chunk's positions. Subtracting
latency from today's playhead would lose old loop wraps. The compiler keeps
at least the maximum departure even before a lane is added, extending to
required insert arrivals. Clocked built-ins (Pump and AutoFilter;
`crates/rizz-dsp/src/clocked.rs:Effect::requires_time`) and bound rack macro
lanes enable per-frame BPM storage. Engine rate stays fixed. On a tempo edit:

- `engine.rs:Transport::install_plan` maps exact tick anchors through the new
  map, otherwise rounds `sample × old_BPM / new_BPM`, keeping an in-loop
  cursor inside an equivalent half-open loop. Only the installed plan remaps
  the head and stop-return point.
- Pending timed samples retain their own BPM. `automation.rs:clocked` uses
  contiguous same-tempo runs without automation, single valid frames with
  automation/modulation, and skips negative padding without priming the
  processor. `Curve::value_on` and `rack/macro_lanes.rs:Playback::value`
  project the new lane's original tick anchors through the **source** map
  for those old frames. The keyed path uses aligned key slices.
- `rt.rs:History::carry` swaps equal rings or retains the available recent
  suffix on resize, exchanging full 1,024-entry pages and copying boundaries.
  Two untimed plans of different lengths instead reset history. When entering
  timed mode, previously unstamped positions use the predecessor's BPM. This
  cannot reconstruct multiple earlier unstamped tempo edits.
- **Scope:** ordinary built-in effect curves (`override_controls`), plugin
  events and channel lanes use delayed positions against the installed
  sample table. They do not all reproject historical BPM. Plugin transport
  context is the current chunk's transport, offset for subdivisions.

## Parameter precedence

1. **Manual base.** `crates/rizz-core/src/processor.rs:ParamBlock::from_values`
   clamps stored values by descriptor key and fills defaults. `plan.rs:Compiler::device`
   overwrites Delay `bpm` with project tempo. `draft_params` shares the previous
   block only for matching length and values, so a skipped draft cannot publish
   a parameter edit. Fast writes are independent relaxed atomic slots, not a
   multi-parameter transaction; callers clamp, `ParamBlock::set` ignores
   non-finite values.
2. **Effect lane or monitor.** `automation.rs:Lanes::validate`, `bind` and
   `evaluate_at` resolve device ID plus kind/key or plugin ID/parameter ID.
   Built-ins exclude discrete controls and `bpm`; the native plugin service
   checks supported editable, visible, non-stepped parameters. A custom
   provider without that service lacks those descriptor checks. The plan
   collects up to 64 lanes, eight per device, 1–4,096 finite points per lane
   at strictly increasing nonnegative ticks. Malformed or over-budget track
   data can warn and be skipped; invalid bindings/ranges can warn and skip
   individual lanes. Missing instances and instruments do not bind here.
   The **outgoing** point selects Step, Linear or Curved (`t²(3−2t)`);
   endpoints hold, and at a rounded sample tie the last point there wins.
   `RenderPlan::preview_lane` replaces the lane value for `sample_rate / 4`
   evaluations, renewable; invalid/cleared values cancel and a new plan starts
   in Read. This is not wall-clock expiry.
3. **Modulation then processor.** `automation.rs:process_builtin` copies manual
   controls to private scratch once per call; valid frames overwrite lane
   slots. `modulators/inserts.rs:Controls::apply` uses that lane/preview base
   or reads the unmodified manual slot, never the prior modulated result.
   `modulators.rs:Plan::write` checks history timestamps, accounts for the
   remaining chunk suffix and follower delay, sums signed depth contributions,
   then `Destination::compose` clamps once in normalized space and converts
   back to plain units. Missing contributions leave the base. The processor
   retains its own smoothing and coefficient cadence. Ordinary built-ins can
   still process padding; a negative position does not evaluate a new lane.
   Rack mappings take manual macro or lane/preview, modulate and clamp the
   macro, then resolve each target range at its own stage clock. Forge instead
   carries the plain base and unclamped track offset into the voice matrix
   (`forge_node.rs:ForgeNode::render_with`), combining voice offsets before
   smoothing.
4. **Plugin events.** `automation.rs:plugin` emits one event per curve per
   valid delayed sample, offset-major, with local offsets in spans of at most
   `floor(256 / curve_count)` frames. The 256-event array uses half the host
   limit. `crates/rizz-plugin-clap/src/processor.rs:ClapProcessor::process_chunk`
   queues host edits at offset zero before supplied events. This orders equal
   offsets; it does not guarantee the plugin's response or reserve space
   against an arbitrarily full FIFO (512 total; excess supplied events can drop).
5. **Channel lanes are relative.** `mix/dsp.rs:Lane::at` linearly interpolates
   sample anchors, holding endpoints; empty/negative positions contribute
   zero volume offset and centred balance. `mix/dsp/filter.rs:LowPass::step`
   interpolates log2 Hz, limits jumps to a full-range sweep in 30 ms and
   holds the last cutoff without a timestamp. These stages precede, rather
   than replace, `render.rs:mix_track`'s smoothed manual fader/pan (20 ms)
   and audible ramp (5 ms).

## Swaps and callback ownership

`handle.rs:EngineHandle::{submit_plan,transport}` use bounded `rtrb` SPSC
queues. Rejected plans drop on the caller. `engine.rs:Engine::swap_plans`
folds a bounded snapshot, not an open-ended drain. The callback snapshots
commands before counting plans but applies commands after ordinary swaps.
Wrong-rate and already-claimed entries retire. `plan.rs:RenderPlan::claim`
is a one-shot atomic exchange; only the exclusive claimant may use `rt_mut`.

- `render.rs:carry_devices` lets skipped plans supply missing prelinks.
  `can_install` rejects an incomplete winner before disturbing the active
  graph. `hand_over` gives the audible owner priority, even across remove/undo.
  `compatible_owner` requires device ID, signature, Crush owner, block size,
  latency and descriptors to agree. Processor and bypass state move by swap;
  displaced instances leave with the old graph.
- Track ID matches preserve smoothers, compatible meters and eligible delay
  lines. Routed delays require matching lengths and source/tap identity;
  insert keys also check destination ownership and both delay lengths.
  Rebinding or re-enabling a keyed processor resets detector state; matching
  pending audio can survive bypass. `Channel::carry` checks rate/role, duck
  source/tap and, for Echo, compatible line length. A newly connected silent
  path must not inherit a hidden reader's dry impulse. Seek or completed Stop
  requests `reset_mix` on the next chunk (history, routing delays, channel,
  modulation and keyed state), not a blanket reset of plugin internals.
- `Engine::retire_plan` parks a failed enqueue in one holding slot and counts
  a missed plan. Further installs wait for space; the active graph can still
  render. Pending seeks stay musical, Play can wait, Stop still reaches the
  audible graph. `handle.rs:RetireQueue::drain` or `Collector::spawn` releases
  retired owners off RT. Full meter/scope queues lose observations, not audio.
- Prepared seek is different: `prepared.rs:SeekRequest::prepare_observed` and
  `engine.rs:Engine::replay` build a fresh warning-free resident native graph
  and run from zero without looping, at most 600 seconds. Revision, engine
  and epoch must match. `install_prepared` can supersede an ordinary install
  after commands; it preserves replay state without `hand_over` or seek reset.
  Ordinary submissions invalidate pending work. `handle.rs:BlockReceipt`
  publishes the final healthy generation at callback completion. Live readings
  also require a rolling command ticket and a stable sequence, in one bounded
  read attempt. A queued or stopped plan is not evidence of live modulation.

R-RT-01 applies through processor wrappers: no heap traffic (including final
drops), locks, blocking waits, logging, I/O or thread lifecycle on the callback.
Borrow predecessor planes directly or use master scratch for delayed reads;
the second pre-fader plane is shared by readers. `Engine::process_callback`
contains unwinds, forgets the payload and faults to silence. This is recovery,
not permission to panic; a panic hook itself may allocate or perform I/O.
`alloc_guard.rs:CountingAllocator` counts alloc/zeroed/realloc/dealloc on the
guarded thread. It cannot prove lock freedom, absence of foreign allocations,
deadline compliance or safety of every plugin.

## Paged audio: live degradation versus checked export

`crates/rizz-media/src/stream/wav.rs:scan` indexes supported same-rate WAVs
longer than one 8,192-frame page, hashing the whole file and individual audio
pages. `Source::read` verifies page bytes. A resident selection is not proof of
verification. `apps/rizzdaw/src/audio/pages.rs:Pages::new` opts into live
paging with `RIZZ_PAGED_PLAYBACK=1` (32 pages per prepared worker, seven
worker slots); CLI export uses `RIZZ_PAGED_EXPORT=1`.

| Driver | Admission, synchronization and failure |
| --- | --- |
| `stream_source.rs:StreamWorker::{prepare,step,publish}` | Live: 2–256 shared pages, at most half per window. Prime the full next plan block before speculative lookahead. Worker services latest demand, loads and retires leases. Refill can publish a partial window and report failure. |
| `stream_source.rs:StreamRt::{begin,page,finish}` | Callback takes at most one ready window, rejects stale seek epochs, searches by media ID/page and returns windows via SPSC with a holding slot. It never reads files or frees leases. Missing contributions are zero **sources** under the same overwrite/crossfade rules, not skipped layers. Count missing source frames, pressure and recovery; `failed` is sticky, not a global mute. |
| `offline.rs:PagedRenderer::{new,render}` | Fresh paged plan, no live preparation or missing-media warning; 1–256 shared pages, full pool available. `StreamWorker::offline` synchronously prepares the exact upcoming block, respecting loops. Budget/read errors fail the pass. Check fault, linear clock progress outside loops, missing frames and optional tap ID. Discard renderer and outputs on error. One simultaneous track tap is supported, not resident multi-tap delivery. |

## Offline outputs and admission

`offline.rs:OfflineRenderer::new` rejects paged media, starts without a live
fade and uses the same callback core. `render_into` uses the shorter channel
length and cannot report read errors; do not swap in a paged plan. Checked
`render_with_track_into` requires equal nonempty lengths. `render_taps_block`
and `render_measured_block` require one nonempty block within driver capacity,
equal master lengths and sufficient tap space. Discard invalid/faulted captures.
`MasterWindow::observe` skips only the requested prefix for measurement,
across internal chunks, never for DSP. It measures the maximum absolute finite
sample and counts individual **channel samples** strictly above unity in
magnitude, post-master-fader and pre-clamp. This is not encoded true peak.

**Rune delivery** (`experimental/rune/src/controller/export.rs:DocumentController::wav_snapshot`,
`Snapshot::{frames,plan,write_pass}` and `export/stems.rs:Snapshot::write_set`)
pins resident buffers and compiles a fresh graph with transport looping off.
Song ends at the last clip; Loop uses the stored bounds even if disabled;
explicit ticks are half-open. Process from frame zero in 512-frame blocks to
the absolute end, including the prefix, without automatically appending tails.
For `[start,end)`, emit tap frame `t − post_fader_delay(id)` at delivered frame
`t`, or silence if negative. Master delay here is zero: its own latency is
already present. Apply this alignment **before** trimming, including leading
silence and independent per-file dither state for integer WAVs.

One graph pass feeds every clip-bearing `Role::Track` in original track-number
order and optionally `Master.wav`. No solo rewrites. Stems include the source's
inserts, duck, fader and pan, excluding downstream buses, other return paths and
master processing. **Their sum need not equal the master.** Check device health,
flush and sync staged files, then publish by one directory rename
(`export/stems.rs:publish_set`). Async sets and async stereo require native
devices; synchronous `export_wav_to` has a separate owner-thread plugin path.

**CLI outputs differ.** `apps/rizzdaw-cli/src/render.rs:Output::pass` renders
the master from the supplied document, choosing `PagedRenderer` (32 pages)
only if the plan uses pages. Missing media/devices and resident faults fail;
restart/changed latency can invalidate even a finished pass. `render` allows
three fresh-host attempts. `apps/rizzdaw-cli/src/review/render.rs:Selection::render`
instead compares a full master with independent default-track clip passes
delayed by **full** master latency. Those dry references are not stems.
`apps/rizzdaw-cli/src/review/listen.rs:project` captures a processed track
alongside master in one pass, adding only the remaining post-fader delay.

### Separate resource checks

These are independent limits, **not** a single bound on process memory or CPU.

| Boundary | What is admitted |
| --- | --- |
| `config.rs:EngineConfig::is_valid`; `plan.rs:Compiler::{device,reserve_delay,connect,run}` | 3–768,000 Hz, block/queue sizes 1–1,048,576. Checked 2²³ stereo-f32 frame equivalents (64 MiB) per plan for delay storage: twice reported device latency for bypass, routing/key/follower waits, wet storage, extra pre planes, delayed Forge clock scratch and history. Each retained position costs one; timed history costs two including BPM. Exhaustion fails compilation. |
| `modulators/inserts.rs:prepare` | Separate 64 MiB aggregate control history: required arrival plus block ≤65,536 frames, charged per live source at `size_of::<Sample>()`. |
| `apps/rizzdaw-cli/src/project.rs:render_command`, `import_export_media`; `project/fallback.rs:Budget` | CLI rate ≤384,000 Hz, block ≤65,536, nonzero frames ≤`floor((u32::MAX−68)/frame_bytes)` (6 PCM24, 8 float). Paged mode verifies hash and geometry. Only Short/Resample fallback is admitted for bounded resident decode: cumulative 256 MiB including 8 MiB scratch, encoded bytes, native planes and twice the converted planes when resampling. |
| `experimental/rune/src/controller/project.rs:snapshot_limit`, `admission` | Resident import/edit check: 512 MiB less 8 MiB scratch, all native and required converted planes, enough remaining for largest conversion workspace. Checked arithmetic, rate ratio ≤96× upward; sequential verified snapshots capped at the lesser of remaining space and 256 MiB each. Export pins existing buffers; this is not an additional export allocation allowance. |
| Rune `export.rs:Snapshot::frames`, `export/stems.rs:DocumentController::export_set` | Nonempty after tick conversion, absolute end ≤`floor((u32::MAX−50)/frame_bytes)`. Sets: ≤64 tracks **including buses**, ≥1 eligible source, `end × file_count ≤ 512,000,000` including prefix and optional master. `Snapshot::plan` rejects unavailable media/devices and synth-budget fallback. |
| CLI `review/render.rs:Selection::new` | Native linear graph, no layered racks, ≤64 tracks/128 devices/256 media/1,024 clips, 8–96 kHz. ≤300 s from origin, ≤9 passes, ≤32M prefix-inclusive rendered frames, ≤4.8M selected per tap and ≤24M selected total. Review rejects compile warnings; its media/analysis budgets are separate from CLI WAV export. |

## Regression map and reproduction

Run from the repository root with the pinned toolchain and dependencies
available. Each `target` below names `crates/rizz-engine/tests/target.rs`;
the following identifiers are exact top-level tests. To isolate one, use
`cargo test -p rizz-engine --test routing_keys align_both_directions_before_automation_and_keep_pending_audio_on_swap -- --exact`.

| Target | Existing checks |
| --- | --- |
| `effect_lanes` | `builtin_track_is_sample_accurate_across_swap_seek_and_loop_without_mutating_knobs`, `write_monitor_expires_and_rejects_out_of_range_values`, `master_plugin_dense_events_follow_track_and_prior_master_latency` (probe, 37 vs 4,096 frames) |
| `modulation_inserts` | `delayed_lanes_sum_before_clamping_across_loops_and_swaps`, `follower_reads_post_fader_right_only_and_aligns_both_latency_directions`, `forge_combines_unclamped_track_and_voice_offsets_before_smoothing`, `prepared_filter_matches_linear_pcm_including_delay_and_subsequent_edit`, `prepared_prefix_bound_and_hosted_slots_fail_closed` |
| `macro_lanes`, `forge_wobble` | `macro_base_before_m2_and_independent_monitor_leases`; `forge_plain_lane_precedes_modulation_and_matches_manual_bases_across_wrap` |
| `clocked_effects` | `padding_does_not_prime_keyed_pump_or_its_depth_control`, `pending_pump_phase_and_depth_keep_the_tempo_that_generated_the_audio`, `tempo_edit_and_history_resize_keep_pending_phase_and_depth_together`, `entering_and_leaving_timed_plans_preserves_wrapped_legacy_automation`, `legacy_delay_budget_admits_exactly_two_bypass_buffers_and_one_history` (2,796,202 accepted; next rejected) |
| `routing_time`, `cutoff` | `group_lane_follows_actual_wraps_in_flight_across_swap_and_seek`, `detector_alignment_delays_pan_but_final_master_compensation_does_not`; `sweep_crosses_geometric_midpoint_and_follows_delayed_audio` |
| `routing`, `routing_v2` | `parallel_paths_align_before_group_devices_and_again_at_master`, `solo_detector_cannot_open_other_inputs_of_an_audible_group`, `wet_history_survives_plan_swap_and_resets_on_seek_and_stop`; `pre_fader_send_ignores_fader`, `device_key_edges_join_the_cycle_check`, `return_insert_runs_after_its_effect` |
| `routing_keys`, `routing_compat` | `align_both_directions_before_automation_and_keep_pending_audio_on_swap`, `gate_reentry_rejects_stale_dc_but_keeps_the_pending_key_pulse`; `v1_and_v2_default_ducks_match_bit_for_bit`, `duck_swap_resets_envelope_on_tap_change` |
| `routing_sends`, `mixing` | `eight_sends_align_at_master_under_allocation_guard`, `solo_return_preserves_pending_pre_send_across_swap_without_dry_leak`; `volume_step_is_smoothed`, `live_bypass_keeps_every_frame_across_short_and_long_toggles`, `final_hard_clip_and_counter` |
| `plan_queue`, `plan_receipt` | `remove_and_undo_in_one_block_preserves_the_audible_release`, `skipped_add_supplies_processor_through_edits_and_retirement_backpressure`, `seek_and_play_wait_for_staged_tempo_under_pressure`, `concurrent_refills_cannot_exceed_the_boundary_snapshot`; `prepared_install_supersedes_ordinary_swap_in_the_same_block`, `fault_hides_even_a_retained_graph_until_recovery` |
| `rt_safety`, `transport` | `guard_detects_allocations`, `plan_swaps_under_allocation_guard`, `impossible_latency_fails_before_allocating_a_delay_or_summing`, `panic_in_device_faults_to_silence`; `block_size_independence`, `determinism` |
| `stream_source` | `offline_requires_checked_driver_and_matches_resident`, `live_large_block_refuses_insufficient_prime_and_reports_partial_refill`, `live_stall_hides_earlier_layer_then_recovers_without_rt_frees`, `rejects_wrong_identity_short_reads_and_over_budget_before_output`, `scan_and_index_parity_with_offsets_crossfades_seeks_and_wraps` |
| `listen_tap` | `live_key_pan_and_fader_survive_capture_at_every_partition`, `post_fader_alignment_includes_the_parent_and_master_but_not_the_tracks_own_delay`, `reject_missing_track_instead_of_substituting_the_master` |

```sh
cargo test -p rizz-engine --test effect_lanes --test modulation_inserts --test macro_lanes --test forge_wobble --test clocked_effects
cargo test -p rizz-engine --test routing --test routing_v2 --test routing_keys --test routing_compat --test routing_sends --test routing_time --test cutoff --test mixing
cargo test -p rizz-engine --test plan_queue --test plan_receipt --test rt_safety --test transport
cargo test -p rizz-engine --test stream_source --test listen_tap
cargo test -p rizz-engine --lib handle::tests::live_receipt_rejects_interrupted_publications_and_reads -- --exact
cargo test -p rizz-engine --lib offline::master_trim_counts_channel_overs_across_internal_chunks -- --exact
cargo test -p rizz-media --lib stream::tests::short_read_and_wrong_bytes_fail_even_with_matching_metadata -- --exact
```

CLI integration targets are in `apps/rizzdaw-cli/tests/`; binary unit tests
are in `apps/rizzdaw-cli/src/`. Rune has its **own workspace**. The commands
below select the named tests or the module containing the listed checks.

```sh
cargo test -p rizzdaw-cli --test cli verified_paged_export_matches_resident_and_refuses_changed_input -- --exact
cargo test -p rizzdaw-cli --test cli render_is_sample_accurate_block_independent_and_deterministic_with_real_dsp -- --exact
cargo test -p rizzdaw-cli --test listen large_score_pages_mix_with_unpadded_odd_pcm24_without_changing_the_tap -- --exact
cargo test -p rizzdaw-cli --test review saved_revision_non_aligned_half_open_range_and_independent_taps -- --exact
cargo test -p rizzdaw-cli --bin rizzdaw-cli project::fallback::cumulative_limit_includes_scratch_and_resampling_before_decode -- --exact
cargo test -p rizzdaw-cli --bin rizzdaw-cli render::tests::late_restart_and_latency_invalidate_the_finished_wav -- --exact
cargo test --manifest-path experimental/rune/Cargo.toml --lib controller::export::tests::
cargo test --manifest-path experimental/rune/Cargo.toml --lib controller::export::stems::tests::failed_second_file_discards_the_entire_stage_and_keeps_existing_files -- --exact
cargo test --manifest-path experimental/rune/Cargo.toml --lib controller::tests::resident_budget_checks_aggregate_conversion_and_overflow_before_decode -- --exact
```

High-value `experimental/rune/src/controller/export.rs:tests` oracles:

- `nested_group_pdc_preserves_parallel_duck_and_delayed_range_edges` compares
  a nested keyed mix and two stems to an independent 120-frame shift and two
  trims. `fanout_pdc_aligns_dry_stem_and_keeps_two_wet_clocks_after_reopen`
  checks delays 240/120/120/0 for source/group/left/right after save/reopen.
- `fanout_pdc_return_envelopes_follow_wet_time_across_block_edges` checks
  opposite dB ramps across processing and delivery boundaries against signed
  impulses: the left return has another 120 frames to master; the right has
  none. The dry stem must stay unchanged.
- `single_pass_matches_independent_graphs_with_pdc_duck_trim_and_dither`
  compares WAV bytes against separate full-graph passes at float32/PCM24/PCM16.
  `master_gain_after_limiter_reports_only_delivered_samples`,
  `stem_limits_include_pre_roll_and_failures_leave_no_set` and
  `cancelled_mix_and_set_never_publish_even_after_flush` cover reporting,
  late-range rejection and staged failure/cancellation.

**Coverage limits.** The dense-event fixture uses a probe, not a saturated
real plugin UI queue. The historical-tempo audio oracle exercises Pump; it
does not establish equivalent behavior for all effects. The fan-out fixtures
exercise resident native delivery, not paged multi-stem export. The cited
budget tests do not exhaust all combined graph-width, timed-history and
control-storage boundaries. Guarded correctness tests are not performance
measurements. The separate ignored Rune scale diagnostic runs serially with
`cargo test --release --manifest-path experimental/rune/Cargo.toml --lib controller::export::session_probe::studio_graph_scale -- --exact --ignored --nocapture --test-threads=1`.
