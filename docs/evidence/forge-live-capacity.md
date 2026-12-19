# Forge live capacity: diagnosing the fourth track

**No three-synth-track ceiling appears in the Studio creation or engine
admission paths at `0b91a25b01ec93a4d83bce4cce0e9ddd8d27798f`.** Baba's
reported symptom needs the failing operation, exact notice or compile report,
project and device settings to identify its cause. An edit rejection, playback
of backing audio, and a callback missing its deadline have different remedies.
This is source analysis and a proposed measurement protocol. The new worker
has not been built or timed here. No 4/8/16-track tier is certified.

## Trace at the Studio pin

Paths below are relative to `experimental/rune/src` and `crates/rizz-engine/src`
unless qualified. Inspect the pin, e.g. `git show 0b91a25b:crates/rizz-engine/src/synth.rs`.

1. **Existing synth pattern.** `studio/edit.rs` → `controller/arrange.rs::add_track`
   submits `AddTrack`. `studio/notes.rs` → `controller/notes.rs::append_midi`
   or `import_midi` → `append_phrase` appends at the next bar on the selected
   track, creates a silent mono WAV and a v1 `org.rizzdaw.pattern` synth clip
   (Silk). `publish_midi` precompiles the **whole candidate document** with
   `DspProcessorFactory`, `NoPlugins` and max block 4096. Any
   `SynthBudgetExceeded`, even on another clip, gives “Synth voice limit reached
   · reduce overlapping notes” before rebuild/history. 4096 here is a frame
   capacity, not the endpoint buffer size. Inspect the actual clip ID and reason
   in `plan.rs::schedule_clip`: the engine warns and falls back to fixed audio,
   which can be silence. Unknown/malformed recipes can stay media without that
   warning. This path doesn't instantiate Forge.
2. **Forge conversion and print.** `studio/browser_forge.rs::apply` selects
   an editor draft or requests `controller/forge.rs::start_forge_edit`.
   Only one print job can be pending. `render_forge` stages conversion/reprint
   through `apps/rizzdaw-cli/src/forge.rs::ProjectForge`; `finish_forge_edit`
   checks revision, media admission and receipt before committing. One backing
   wrapper replaces the source clips; the embedded score retains the sources.
   `set_forge_enabled(false)` selects the compatibility print, not mute.
   Opaque, unverified sources cannot be reprinted as verified instruments.
3. **Enabled, verified Forge score.** Rune's `controller/project.rs::read_session`
   passes `ProjectForge` to `decode_any`. `controller/audio.rs::{configured,submit}`
   compiles/recompiles using that factory; `forge_patch` verifies the backing.
   `plan.rs:938–1045` prepares one `ForgeNode` per eligible track and skips clip
   scheduling on success. Failed preparation warns `Validation` (“using Forge
   compatibility print”); a hosted instrument conflicts. `synth.rs::parse`
   excludes Forge wrappers. `render.rs::process_graph` iterates tracks serially,
   calling `render`/`render_with` for compiled scores, then processing the graph.
   Muting isn't a reliable way to remove source work. Check the installed plan,
   not just the preset label or presence of a WAV.
4. **Streaming Forge.** At `6fabb945c3eec84633e748f14f521bc725bd1d6c`,
   `forge_live.rs` prepares generations with an empty score; per-block adapter
   events and controls drive `ForgeNode::render_live`. A transport jump alone
   doesn't chase or retire those voices. This is the worker's boundary. It
   doesn't measure the Studio score graph above or a VST3 host.

### Admission arithmetic (source limits, not speed measurements)

| Resource | Limit and consequence |
|---|---|
| Synth (`synth.rs::SynthBudget`) | 4,096 notes/pattern; 65,536 synth notes/plan. At most 32 lanes/clip; 256 shared over overlapping **clip spans**. Each reserves at least one, even empty. Releases can occupy lanes; only eligible releases can be stolen. Eight simultaneous 32-lane reservations fit, a ninth fails; adjacent clips reuse lanes. Muted tracks count in `tests/synth.rs::overlap_replaces_media_even_during_rests_and_releases_lanes_at_end`. |
| Forge score (`forge_score.rs`, `instrument.rs::Score::allocate`, `rizz-score-wire`) | 256 source clips, 128 KiB/entry, 1 MiB/score, 4,096 encoded notes before trimming, 32 simultaneous placed notes per track. A separate plan pool of 65,536 placed instrument notes is shared with hosted patterns. Sixteen full 4,096-note scores alone would exhaust it. This isn't the synth lane pool. |
| Streaming generation (`forge_live.rs`, `forge_node.rs`) | 32 routing lanes per instance, patch polyphony 1–32, 14 parameter slots × 128 points, 256 adapter events, 387 control and 673 converted live event slots per block. These buffers bound work/storage, not audio throughput. 4/8/16 instances provide 128/256/512 routing lanes; unison and decaying voices add DSP cost beyond held-key counts. |

**A concrete way to hit a fourth-track failure:** `controller/project.rs::snapshot_limit`
starts at 512 MiB less 8 MiB scratch, subtracts resident native and any resampled
float planes, checks conversion workspace and caps the return at 256 MiB.
`controller.rs` initializes `import_remaining` from it. `admission` also checks
existing file sizes against the new limit. `append_phrase` charges `4 × frames`
bytes (≤64 MiB, requires twice the charge + 44 bytes available). A same-rate
stereo Forge print charges `8 × frames` on completion, including reprints.
`forge_print.rs::Span::preflight` spans frame zero through **last note-off + 30 s**,
rounded up to a tick. Studio's `check_budget` requires `8 × frames + 4096 ≤ 64 MiB`:
at 48 kHz at most 8,388,096 frames (174.752 s including the tail).

Example only: start with 256 MiB available, 48 kHz, 120 BPM, import five
10-bar mono-backed phrases per track, last off at 100 s. Each track costs
19,200,000 bytes for new patterns plus 49,920,000 for a 130 s print. Three
cost 207,360,000; the fourth would reach 276,480,000 > 268,435,456 bytes.
Look for “Resident audio budget exhausted”. This arithmetic doesn't establish
that Baba used these lengths or that the fourth track failed for this reason.

## Capacity probe and decision rule

Use the integrated tree **after** importing the public `rizz_engine::forge_live`
API and matching engine/DSP from the plugin pin. Requires the pinned Rust
1.100.1 toolchain, cached locked sources including Rune git dependencies,
platform build libraries and a writable target. Run in an authorized build
slot from the repo root. No device or project file is needed for the example.

```sh
export CARGO_NET_OFFLINE=true
cargo test --locked -p rizz-engine --test synth --test forge_score --test rt_safety
cargo test --locked -p rizz-engine --lib live_stream_is_sample_accurate_block_independent_and_jump_safe
cargo test --locked --manifest-path experimental/rune/Cargo.toml native_notes_survive_history_and_reopen
cargo test --locked --manifest-path experimental/rune/Cargo.toml preset_conversion_macro_patch_enabled_and_undo_are_one_entry_each
cargo run --locked --release --manifest-path experimental/rune/Cargo.toml --example forge_capacity -- 256
```

Confirm each filter actually selects tests. Repeat the last command three times
each at 64, 128, 256, 480 and 512 frames (also 127 for non-divisor offsets).
Record revision, lock, target/CPU, power mode, profile and every CSV row. The
Rune dev profile at the Studio pin optimizes media and rubato specifically;
don't extrapolate dev playback to release.

[`forge_capacity.rs`](../../experimental/rune/examples/forge_capacity.rs)
prepares independent generations and stereo outputs, reusing the recipe cache.
Tracks alternate Wobble 1/8T and Parade Float (one vs seven oscillator-one
copies). At 48 kHz the cases are silent but still processed, synchronized
four-note chords every 12,000 frames with key-up at +9,000, and one such chord
held by the sustain parameter after key-up. The latter requests 16/32/64 held
notes across 4/8/16 tracks. The probe verifies four deferred lanes per track
and lifts the pedal after timing. It checks finite output, idle silence, recent
per-track signal otherwise, event drops and the DSP invalid-sample counter.

After ≥1 s warmup it times ≥6 s of full blocks, one wall timer around **all**
serial tracks per block including event conversion, automation and writeback.
CSV reports nearest-rank percentiles, mean and max µs, mean deadline percentage
and blocks strictly over deadline. These are unpaced elapsed times including
scheduling noise. Checks and setup are outside timing. No allocation guard,
mix, device I/O, inserts, GUI, publication races, print verification or full
tail drain is measured here. An elapsed miss is not a driver xrun.

At 48 kHz the following are **derived ceilings**. `D = frames / rate`;
`0.4D` borrows the whole-graph average target from SPEC R-PERF-04, originally
for another project. The last columns divide it evenly assuming *zero* other
work. Subtract measured non-Forge cost before dividing in a real session.

| Frames | D µs | 40% µs | µs each, 4 | 8 | 16 |
|---:|---:|---:|---:|---:|---:|
| 64 | 1333.3 | 533.3 | 133.3 | 66.7 | 33.3 |
| 128 | 2666.7 | 1066.7 | 266.7 | 133.3 | 66.7 |
| 256 | 5333.3 | 2133.3 | 533.3 | 266.7 | 133.3 |
| 480 | 10000 | 4000 | 1000 | 500 | 250 |
| 512 | 10666.7 | 4266.7 | 1066.7 | 533.3 | 266.7 |

Historical warning: [T-277 fifth pass](T-277-forge-cost-linux.md) at
`3ef940e5d06e1076f18e52618a837dcbea98b8ff` reports Linux 48 kHz/480-frame
median mean 11.288370 ms for eight heavy score tracks with inserts vs 5.649235 ms
dry. Neither is a measurement of this import or Baba's device.

**Recommendation:** test 4 first, then 8 and 16. Keep verified prints available
for inactive parts; explicitly choose print playback if the session lacks
headroom. Preserve live input, sustain, release tails, modulation and deterministic
state; don't skip a node merely because a block has no new notes. Before
claiming capacity, exercise the same tier in Studio with the actual inserts,
automation, edits/swaps and endpoint. Inspect `controller/audio.rs::telemetry`,
actual block size, mean, p99, worst block, xruns and fallback notices. Require
guarded callback safety and a ten-minute 48 kHz/256 run with zero xruns and
≤40% average total load as a proposed minimum; investigate any deadline misses.
Repeat on the target buffer/device. Don't promote tiers by linear extrapolation.

## Cross-consumer evidence and limits

Historical reports below come from `git show 50250b8ee2e909fc63e7914f246b3860330e8ae3:docs/evidence/forge-lab.md`
and its sibling `forge-lab-portable.json`. The plugin test contracts come from
`git show 6fabb945:plugins/forge-vst3/src/tests.rs` and `docs/forge-plugin-integration.md`
at that same plugin revision. None were rerun here.

* **Score ↔ live:** Studio engine `7336051e0a9ec8ea336675f841c773e2e9dce5b5`
  vs `6196e56ed10f8f8e0c94943e51b98c876b12ab3f`: reported 32/32 exact
  interleaved stereo float32 hashes. Eight notes, programs 0/17/32/64/66/79/97/126,
  44.1/48/88.2/96 kHz, score blocks 512 vs live 64/127/256/511 respectively.
  The 128/128 survey at 127/511 is live partition invariance, not 128 cross-host cases.
* **VST3 ↔ score:** Lab's temporary Linux COM probe at
  `630d955f0d999c67b92d5f5dedbbf86232911b1c` selected PROGRAM, serialized,
  reinstantiated and restored. Reported 32 realtime + 32 offline exact matches,
  zero guarded process allocations. `hashes.csv` SHA-256
  `6b8a47f1bd9f6c147e5f8f9a1d5ef7a9961f400d5791181e2d328344d359ce2d`.
  This doesn't cover packaged module loading, Studio project binding or host scheduling.
* **Boundaries matter:** Lab's pressure comparison at 48 kHz/127 and 511 found
  stock Studio `ac6dc72d36d6b96960cb0f28da7011120b21aae7` matched the six
  unpressed cases; 10/10 required a temporary performance hook. Plugin score
  `21e6bbcc2468f09e5c55914d6c53e2a0c56e676f` matched 10/10 directly.
  Block endpoint delivery matters for ramps. Lab also reports a failed historical
  clock hash gate against `44b09733b3876116c8040f48f740a809afed0ac5` on Linux.
  Don't replace historical hashes or assume cross-build identity.
* **Plugin pin `6fabb945c3eec84633e748f14f521bc725bd1d6c`:** embedded ABI tests
  compare a midpoint key per factory preset at 256 frames, rotating four velocities
  and five rates including 192 kHz, not their Cartesian product. Separate tests
  exercise offset automation, transport, sustain and panic. Sparse slot 5
  `env3 → osc2.pos` via `macro8` checks wire 0.75 → depth 0.5 once, adjacent
  replacement, recall and Linux native loader state. The new sustained-route
  test isolates pre-recall writeback, stops and compares a two-note restart
  against a fresh recalled instance. It doesn't promise uninterrupted old voices.

Focused reruns from a **separate checkout of the plugin pin** with its own
locked cache (Linux x86-64 for the loader; allow nested offline Cargo builds):

```sh
export CARGO_NET_OFFLINE=true
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib preset_key_velocity_and_sample_rate_parity_matrix_is_bit_exact -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib sparse_one_based_routes_depth_override -- --test-threads=1
cargo test --release --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib sustained_route_recall_replacement_restart -- --test-threads=1
```

For a fresh integrated claim, replay the portable JSON against the imported
runtime, Studio score and ABI with identical patch, rate, clock, event offsets,
velocity rounding and automation endpoints. Compare identities before PCM,
then first differing sample and channel. Separately verify real Studio save,
reopen, edit, print selection and live routing. The Lab replay commands at the
Lab pin require its pinned Git objects, Python 3.12+, NumPy, SciPy, private
fresh output paths and locked Rust sources; `--fast` skips FFmpeg metering.
