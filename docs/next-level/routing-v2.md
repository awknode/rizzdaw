# Routing v2 · B0 design

`rizz_engine::mix::v2::Patch` is the control-side view of one track's
`org.rizzdaw.mix`. B0 supplies the codec, validation and red tests. B1–B3
connect this view to the real graph. The original `mix::Patch` and `Role`
stay available for v1 literals, exhaustive matches and classic channel DSP.

## Wire and edits

Example (one track with a send, a duck and a keyed insert):

```json
{
  "version": 2, "role": "Track", "output": null,
  "sends": [{"target":"af395f64-919c-43b6-bae4-ae581de77ffe","db":-12,"tap":"PreFader"}],
  "idle_send_db": -12,
  "duck_from": "e97bfbe9-a2db-4e51-959a-ada47abb866a",
  "duck": {"amount_db":12,"attack_ms":6,"release_ms":140,"full_depth_dbfs":-6,"key_tap":"PreFader"},
  "device_keys": [{"device":"bbdf958c-778f-42b4-95bd-a786a35c5432","source":"e97bfbe9-a2db-4e51-959a-ada47abb866a","tap":"PostFader"}],
  "volume": [], "pan": [], "position": null
}
```

Use `Patch::read` and `apply` for track edits, not direct serde. Read v1
through its validator; promote `send` to slot zero at `send_db`, PostFader.
An unassigned v1 knob is kept in `idle_send_db` (−60…0, default −12).
When assigning the first send, transfer that level to the send and reset
the idle field to −12. `duck_from` stays optional; `duck_db` becomes
`duck.amount_db`, even when disconnected. Keep lane, position and output
semantics. Volume, pan and optional cutoff each retain the 1,024-point cap.

`as_v1` tests exact representability. Write v1 for classic roles with no
device keys, only default duck timing/depth threshold/tap, and zero sends
or one PostFader send ≤0 dB with no independent idle setting. Otherwise
write v2. Unchanged v1 JSON survives byte for byte; absent default stays
absent. Explicit resets supersede stale compatibility extensions. Preserve
other passthrough keys. Unsupported versions and unrecognised members
block editing rather than being overwritten. 0.9.0 cannot render v2: its
validator requires v1 (strict decoding may reject new fields first). Tell
users **“Routing version 2 requires a newer build than 0.9.0.”** Do not
silently flatten or drop edges. Legacy readers here explicitly refuse v2.

Validate settings and owner-local IDs before writing. B1 must call
`validate_targets` with resolved roles in `Graph::build`, then validate
the whole proposed document before committing the edit. Outputs go to
Group or Final Mix. Up to eight ordered sends per track, −60…+6 dB each,
to distinct Group, Return, Echo or Room buses; no self, plain Track or
duplicate output destination. Deleted track IDs warn as today: output to
Final Mix, missing send/key inactive. A device key must name a unique
insert on this track, currently Compressor or Gate. Remove its binding
atomically when deleting/moving that insert. B3 moves the capability list
to DSP; B4 adds verified hosted support. Agent `pre`/`post` spellings map
to `PreFader`/`PostFader`; names resolve to IDs before validation.

## Schedule and signal order

1. Build a single directed graph: output and each send from source to bus;
   duck and device keys from source to owner, even for muted/bypassed paths.
   One Kahn pass with document-order ties; reject feedback as `Routing cycle`.
   Keep parallel edge counts consistent; deduplicate plan dependencies only.
2. Render clips, delay to bus arrival, sum audio inputs in topological route
   order then send index (direct first). Multiply each send copy by
   `10^(db/20)` once using the existing gain conversion. Keep v1 sum order.
3. Run inserts in list order, aligning each key at **its insert input**.
   Return is a dry, unity-centred bus: no implicit effect. New UI/agent
   returns insert 100% wet Reverb or Delay by default, with empty also
   available. EQ or compression can follow. Legacy Echo and Room retain
   their post-insert wet stage, labelled Classic echo / Classic room;
   neither is offered for new returns. No migration.
4. Align signal and duck key, then run Channel: classic wet stage or dry,
   cutoff, linked peak duck, combined volume offset minus duck reduction,
   relative pan. Use delayed timeline positions. PreFader copies both
   channels **here**, before any track fader, track pan or mute.
5. `mix_track` applies the existing fader, pan/bus balance and audibility
   ramp, then meters. PostFader reads that result. Sends and keys use the
   selected tap independently. Delay final outputs to the common master
   arrival, sum, run master chain and existing output ramps.

Audio edges alone propagate `through` downstream. Reverse `needed` opens
inputs to soloed buses (including pre sends) and off-path key sources,
without opening their other outputs to master. An already-through key
uses its isolated mix. A pre tap bypasses mute, never edge eligibility.

## Timing and memory

In `connect`, start with the maximum incoming audio departure. For each
insert let `A` be current main arrival and `K` the key departure. Delay
main by `max(A,K)−A`, key by `max(A,K)−K`; use `max(A,K)` for insert
automation, then add insert latency, including bypass. Repeat for duck
after the chain (zero intrinsic latency). Unkeyed stages keep existing
timing. Both taps depart together. Include new delays in position history,
downstream PDC and master path. Check arithmetic before allocation.

Reserve via `reserve_delay` inside the 64 MiB plan limit. Only a source
with a pre reader gets one extra stereo f32 block shared by all readers.
64 sources × two pre consumers still cost `64 × 2 × 4 × max_block` bytes:
256 KiB at 512 frames, 2 MiB at 4096. Charge any key scratch and each
edge's stereo delay separately (8 bytes/frame); borrow directly for zero
delay where possible. Reject over-budget plans. No growth, locks, logging,
I/O, panic or destruction on RT. Pre-link compatible swaps by stable source,
destination/device, edge kind, tap and delay length; carry buffers and delay
history, overwrite active tap spans each block. Clear incompatible history
and reset on seek/stop. Retire old storage off RT.

## Detector and device boundary

Duck defaults: amount 9 dB (0–24), attack 6 ms (0.1–50), release 140 ms
(10–1000), full depth −6 dBFS (−40…0), PostFader. Use original `Duck::new`
and step math for default calibration/timing regardless of file version:
the historical threshold is **0.5**, not `10^(−6/20)`. For other thresholds
scale linked absolute peak by `10^(−full_depth_dbfs/20)` and cap at one.
Compile attack/release coefficients once, retain compatible source/tap
envelopes across edits. Missing key releases toward unity.

See [CR draft](../changes/CR-draft-routing-v2.md) for the required frozen
`Processor` method. B3 defines `StereoKey<'a>` (borrowed left/right) and a
key-capable processing trait in `rizz-dsp/src/key.rs`; opted-in processors
adapt the core tuple there. `run_chain` passes the matching sub-slice for
each automation split. No key uses the original call. External mode feeds
only the detector, with optional 20–500 Hz high-pass, default off. Register
controls once with descriptors and help. B4 negotiates the first auxiliary
input on the main thread (mono takes left), reactivates on layout changes,
and visibly warns on refusal with unkeyed fallback. Unkeyed hosts keep
existing bus policy.

## Numeric fixture note

J7's 0.5012 differs from true −6 dB (0.5011872336…) enough to exceed
1e−6 absolute error above roughly 0.0783 peak. Keep both checks: a −18 dBFS
class transient into wet Reverb, verified non-silent and bounded at 0.07,
checks every sample against 0.5012 ±1e−6 and independently checks the true
ratio on significant samples. The test factory's gain-only insert settles
before the delayed wet onset; placing it before Reverb changes excitation.
Production GainPan also applies a centre pan law, so it is not pure gain.
