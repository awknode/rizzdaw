# Forge DSP 01 — release tails and factory listening studies

Private development only. Reference `afa7dc32158418c449f5c2e79109738260c3bc2e`
(`crates/rizz-dsp` `ed8224522cf0d9081fafd639e007ccb55e4dcef7`,
`crates/rizz-engine/src` `d2bcb44d3fdd106f63b6515de0cad73c7b6964ae`).
Examples at `3471afc0` use those exact production trees. Performance delta
`13571c6b9c706aad78ac80aa008b446c4233a173` affects the shared ForgeNode in
native rendering and VST3. No preset, parameter, automation or wire change.

## 1. Class B: why does silence cost more after a large chord?

The allocator already retires voices, but modulation and feedback both visited
every slot since the last reset. After 32 voices this is 3,072,000 slot visits/s
at 48 kHz. Trim the suffix after mixing only when IDs, residuals **and fade
time** are clear. An inaudible fade can still attenuate a new voice. No slot
movement, new memory, lock, whole-node bypass or reordered sum. At most 32
trailing slots retire per sample. Keep inserts and host clocks running.

Run `cargo build --locked --offline -p rizz-engine --example forge_tail` on
both revisions, using private serialized targets, rustc 1.100.1 Linux x86-64,
one job, dev opt-level 2, debug-assertions false, debug 0, incremental off.
Run the two `forge_tail` binaries in alternating order for eight pairs. Each
starts with a fresh node. Wobble patch, 1 ms release, off at sample 1000
except held lane 0. At 48 kHz/480 frames time 623 complete calls beginning
after frame 4096. Hash both complete planar f32 LE channels including attack.
`forge_tail --matrix` checks 44.1/48/88.2/96 kHz × 1/4/8/16/32 voices ×
32/64/127/256/511/1024/2048 frames for partition invariance over 16384 frames.
Times include clock and scheduling noise on a shared EPYC 7742 VPS. This
measures **post-release** processing, not peak polyphony or target hardware.

|Initial → remaining voices|Median mean ns/frame, A → B|Median p99 µs/block|Worst observed ms/block|
|---|---:|---:|---:|
|0 → 0|109.77 → 108.36|82.80 → 81.26|11.65 → 2.55|
|32 → 0|182.08 → 107.40|128.28 → 83.67|7.26 → 0.65|
|32 → 1|558.89 → 436.39|388.96 → 292.35|4.20 → 3.93|
|1 → 1|468.66 → 439.41|303.02 → 310.02|1.94 → 3.66|

One 10 ms miss on baseline fresh silence, none on B. The single-voice
control also varied, including worse tail latency on B. All 140 matrix PCM
hashes matched across builds, all four cases repeated exactly, and all ten
float WAVs matched byte-for-byte. Scoped Linux Plugin rerun: 7/7 passed via
`cargo test --locked --manifest-path plugins/forge-vst3/Cargo.toml --lib -- --test-threads=1 parity_matrix historical_preset_parity plugin_render_is_block_size_independent parameter_queue_drives_sample_accurate_sustain_and_panic velocity_pitch_bend_work_and_voice_stealing_is_exercised sample_rate_changes_and_offline_mode`.

Focused checks: `cargo test --offline --locked -p rizz-engine --lib forge -- --test-threads=1`
(31 passed), same command for `rizz-dsp` (66 passed); `cargo clippy --offline
--locked --no-deps -p rizz-engine -p rizz-dsp --examples -- -D warnings` passed.
Includes allocation-guarded fade, reuse and full-scan comparison. Recheck
affected host playback, sustain/steal, recall and audio parity before adoption;
the previous 196 host comparisons apply to the original module only.

## 2. Measured audible risks on the reference engine

- `cargo run --locked -p rizz-engine --example forge_tempo`: trigger a note at
  beat 1 with zero-delay quarter-square LFO → cutoff. First movement is at
  frame 0 for each constant-tempo control. Starting at 120 then moving to 90
  or 60 BPM delays movement by 8000 or 24000 frames at 48 kHz. Note ticks use
  the host anchor, but discrete grid comparisons project the current BPM back
  to sample zero. Next class C experiment: anchor gate, wave and pattern edges
  together, preserving half-frame ties and constant-tempo playback. Dropping
  the frame clock would sacrifice exact grid rounding. See Steinberg
  [ProcessContext](https://github.com/steinbergmedia/vst3_pluginterfaces/blob/master/vst/ivstprocesscontext.h).
- `cargo run --locked -p rizz-dsp --example forge_warp`: single sine, 8192
  samples at 48 kHz, bins 73/137/293. Unwarped nonharmonic/harmonic energy
  below −148 dB. Maximum Pulse Width: −19.64/−15.96/−14.20 dB; mean −0.623888.
  This metric excludes DC and aliases coincident with harmonics. At 1% width
  the fast segment traverses the wave at 50×. Mips alone cannot remove the
  compressed fundamental. Compare optional worker-built, DC-corrected warped
  mips (extra banks, static amounts) against oversampling (per-voice cost)
  and [slope correction](https://research.aalto.fi/en/publications/rounding-corners-with-blamp/)
  for moving widths. Preserve legacy output. No factory PW use found.

## 3. Listening, capability and priority

`cargo run --locked -p rizz-engine --example forge_listen -- RAW` at `bca5f11c`
(dev opt-level 1, 48 kHz, 480 frames) produces nine studies and a five-part
offline composition, each 10.79–18.55 s. `python3 crates/rizz-engine/examples/forge_levels.py RAW LISTEN`
(NumPy and FFmpeg) measures float originals, writes gain-only 24-bit copies,
then meters them again. Copies: −20.06 to −20.00 LUFS, maximum −4.84 dBTP.
Patch JSON, intent, velocities and frame times accompany the private WAVs.
Seven solo renders have identical channels; pad and texture correlations
are 0.612 and 0.656. No subjective verdict. All 128 factory states are distinct
by expanded parameters, yet 91 use just one route and 116 use sine LFO1.

The canonical path has FFT mips, interpolated frames, procedural recipes,
sync-style phase warp, unison, dual serial/parallel filters, per-voice ADSR,
random and stepped modulation, macros and preset metadata. FM/ring, sub/noise
and a four-slot distortion/saturation/chorus/delay/reverb/EQ/compressor chain
exist as components; default hooks do not expose a complete patch workflow.
After timing and warp quality, prioritize controlled opt-in use of these
existing sources and expressive pressure routing. Verify UI feedback in the
integrated editor. No complete user-table import/editor, spectral morphing,
arbitrary PM/AM or external hard-sync routing, sample layers, MSEG/freehand
curves, MPE or selectable oversampling/offline modes established in this path.
Workflow references: [Vital](https://vital.audio/) and [Phase Plant](https://kilohearts.com/products/phase_plant).

## Live clock follow-up — Class C, isolated for listening

Reference `288ce1419dd91c69a6a17e0cdb6b097ba56db1d3`, correction
`deafaa25b51d6c51a5ed996eab7f62e14d090b65`. Run at each pin:

```sh
cargo run --offline --locked -p rizz-engine --example forge_tempo -- take.wav
```

Keep each take separately. The 12-note phrase uses Wobble, local square
LFO1 → cutoff and a straight quarter at 48 kHz. Sample 24000 starts beat 1
at 60 BPM after one quarter at 120 BPM. The two renders have identical
note timing, velocity and patch. Listen to the attack of each note. In the
old render the cutoff stays at base for the first half-beat. In the corrected
render it moves on sample 0. For 120 → 90 the delay fell from 8000 frames to
0; for 120 → 60 from 24000 to 0. All three constant-tempo controls still
start at 0. The listening copies measure −20.00 and −20.01 LUFS respectively.

The shared gate, shape and pattern comparisons now subtract the host's
musical anchor and compare relative frames, retaining the absolute sign
for exact half-sample ties. A fixed-size anchor is copied in the control
frame; edges need one additional scaled subtraction and relative frame
calculation. No new heap state or per-voice buffer. Existing project clocks
use the zero anchor. **Potentially audible on recall** when live hosts supply
offset musical positions or tempo changes. Compare existing sessions before
adoption. The A/B pack is private; the earlier 196 comparisons do not cover
this correction. To compare against the old behavior use the reference pin.

`cargo test --locked --offline -p rizz-dsp --lib motion:: -- --test-threads=1`
passed 48 tests, including fractional anchor/pattern and signed half-frame
boundary coverage. `cargo test --locked --offline -p rizz-engine --lib forge
-- --test-threads=1` passed 32, including the allocation-guarded live tempo
regression. `cargo clippy --offline --locked --no-deps -p rizz-dsp -p
rizz-engine --lib -- -D warnings` passed. Private `Forge-clock-AB.zip`:
14,188,863 bytes, SHA-256 `b9cfb7600a40baa55059c8b710e0dee5533fc1b9c60f8a9fcf2b5b9b6a5bbded`.
