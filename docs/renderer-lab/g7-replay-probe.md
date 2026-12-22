# G7 native replay probe: delivery capacity and graph replacement

[Scratch integration target](../../tools/renderer_lab/g7_replay_probe.rs) for
Manifold `306875991be96255cd02378c7827227794b719aa`. These are downstream requirements from
[device authoring](device-authoring.md). A limit on controller emissions alone
does not bound the events that native DSP must consume at one frame.

## Run in a disposable checkout

From the RizzDAW root, set `MANIFOLD_SCRATCH` to a clean scratch copy of that
revision with dependencies already cached. Only the test file needs copying.

```sh
rustfmt --edition 2024 --check tools/renderer_lab/g7_replay_probe.rs
cp tools/renderer_lab/g7_replay_probe.rs \
  "${MANIFOLD_SCRATCH:?}/crates/manifold-project-js/tests/"
cd "$MANIFOLD_SCRATCH"
cargo test --locked --offline -p manifold-project-js --test g7_replay_probe -- --nocapture
```

To isolate a case, append its exact name and `--exact` after `--nocapture`.
Use the default features, including scripting. The controller, graph and calls
are generated locally; playback uses the native `voice-synth` connected to the
output. Each case renders 512 frames at 48 kHz twice: `[128; 4]` and
`[83, 44, 2, 13, 54, 93, 95, 128]`. Both have positive lengths, exact total
and the same preparation maximum (128). The irregular partition cuts at 127,
129 and 196. Compare ordered absolute frame, target and full event payload
(excluding sub-block-relative offset), exact cancellations, stereo samples and PCM
digest, accepted/rejected counts, full audit and final project bytes. The last
comparison covers the exposed project snapshot, not hidden voice or VM state.

## Expected at the pin (source review only; all four should pass)

* **`g7_real_delivery_control` — expected pass.** Two attacks at 127 + 2
  (IDs −23, 42) and a release for −23 at 129 + 0 must all reach 129 in that
  order, with three positive ACKs, silence beforehand and audible output after.
  A failed control invalidates the saturation diagnosis.
* **`g7_delivery_window_reserves_release`.** Insert two
  more attacks at 128 + 1 (IDs 7, −4). All five now target frame 129. In the
  delivery window `[128, 256)` the ceiling is three, with one reserved for
  releases. Require the control trace and PCM, unchanged project, three accepts
  and two distinct `EventWindowSaturated` non-release refusals stamped
  `(128, 1, 129)` for commands 3 and 4. The pinned guard charges both emission
  and delivery windows. A call-only limit would admit all five.
* **`g7_reused_node_does_not_inherit_pending_attack`.** At frame 127 submit
  two attacks due at 130 and 129 respectively, then a release due at 130.
  Replace `/original` with `/replacement` at 128, reusing node 17.
* **`g7_same_frame_cut_reclaims_delivery_slots`.** Repeat with replacement
  at 129. Calls at a frame run before native processing of that frame. Even
  the attack due exactly at the cut must be cancelled.

Both replacement tests require exact `cancelled_events` in command order
**2, 1, 3** by due frame then issue order, retaining original offsets and
payloads. The replacement ACK belongs to graph 1. Three `Superseded` entries
must follow it, reporting `StaleGeneration` (expected graph 2, observed 1;
timeline stays 1) with original timing. All seven commands were accepted;
cancellation does not turn a prior ACK into a refusal. At the cut, immediately
after replacement, graph 2 requests two attacks for 196 and a release for 225.
They must use all three returned slots in `[128, 256)`. Issuing graph 1's calls
before 128 intentionally avoids exhausting graph 2's emission budget.

## Source constraints

* `psychoscript_adapter.rs` binds `var ManifoldProject`; saved input selects
  `restoreProject`, and stamped methods are looked up on the returned object.
  Each `play` awaits one `host.sendEvent` (kind 9 or 10). Only replacement
  cases grant `host.replaceGraph`; `install` changes the saved graph on ACK.
  No seed hook or startup commands: IDs start at 1. The pinned replay result
  exposes cancellation records; this target cannot compile at `a6536df1`.
* `GraphWorkspace` supplies output 3. The core synth's `out` connects to `in`;
  no pack or custom MIDI source is needed. Check named instance and type by
  native re-import, then compare re-exported graphs using exactly representable
  envelope and level settings. Byte equality is required between partitions.
* `graph/kernel.rs` forwards events to `VoiceSynth::event`, which converts
  `NoteOnId` to legacy MIDI internally. Signed IDs and fractional velocity
  are checked at delivery, not as synth voice-ownership guarantees. Distinct
  pitches keep a voice sounding after release. Require silence before the
  first surviving attack and a sample above `1e-5` in magnitude within 32
  frames; the attack envelope may start at zero.
