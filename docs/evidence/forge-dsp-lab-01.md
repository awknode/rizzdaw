# Forge DSP 01 — release tails and factory listening studies

Private development only. Reference `afa7dc32158418c449f5c2e79109738260c3bc2e`
(`crates/rizz-dsp` `ed8224522cf0d9081fafd639e007ccb55e4dcef7`,
`crates/rizz-engine/src` `d2bcb44d3fdd106f63b6515de0cad73c7b6964ae`).
Examples at `3471afc0` use those exact production trees. Performance delta
`13571c6b9c706aad78ac80aa008b446c4233a173` affects the shared ForgeNode in
native rendering and VST3. No preset, parameter, automation or wire change.

## Consumer parity: release, steal and slot reuse · 2026-12-19

[`forge_polyphony.py`](../../crates/rizz-engine/examples/forge_polyphony.py)
builds the same [score probe](../../crates/rizz-engine/examples/forge_polyphony.rs)
on two archived consumer trees. Each uses its own engine, DSP, preset decoder
and lockfile. The only production change is the first three hunks from
`13571c6b9c706aad78ac80aa008b446c4233a173` (patch SHA-256
`1c221ae1fdce9940d0b2407af2d22518226dc8052b210a106d34a65011e6c8b6`).
Run from the lab root, with a fresh output directory:

```sh
python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_polyphony.py OUTPUT_DIR plugin studio
```

Cargo builds `rizz-engine --example forge_polyphony` offline, locked, release
with debug information off. A Bird Wire derivative sets poly mode, capacity
32 and an 8 ms amplitude release. The 16,384-frame score rearticulates ten
samples into release (steals at capacity), drains completely and plays an
inverted voicing. Both channels must sound before and after the silent gap,
stay finite, drain to silence again and leave no pending tail. Hash the left
then right f32 LE samples. At each of 44.1/48/88.2/96 kHz × 1/4/8/16/32 notes,
compare a 2048-frame uninterrupted reference against 32/64/127/256/511/1024/2048
blocks with an in-flight compatible state transfer. Compare all 160 rows
before/after on each parent. That's 20 scores and 140 partition/transfer
checks, not 160 independent performances.

Initial Plugin `0bb50dd105526f8c89eff846ee4f64fd8363d4d5` matched **160/160**.
SHA-256 of headerless `hz,voices,block,transfer,pcm` rows in emitted order
(LF including last row) was `a9b9d81f3a0054639dc03cb854302e2aaf173ac7e41c1a4625dbc674332aa8a9`
on both builds. At 32 notes, median of the 28 transfer cells' active/idle
times (ns/frame) was 4642/180 before and 4480/121 after. Full-block deadline
misses were **0 → 27 of 20,500** in this sequential pass. Preserve the outlier
and investigate with alternating order before attributing a cause. `64f39890`
changes only the editor and its tests relative to this parent.

Studio `7336051e0a9ec8ea336675f841c773e2e9dce5b5` matched **160/160** with
the same row digest. At 32 notes the corresponding active/idle medians were
4578/196 before and 4519/121 after. Full-block misses went **23 → 8 of 20,500**.
The two parents do not agree on the direction of the deadline change; neither
one-pass result establishes a realtime improvement. These first passes used
one pair each. The reproduction command now alternates execution order over
four pairs and rejects missing or duplicated cases.

**Alternating Plugin follow-up** (wall clock, before thread instrumentation):
AB/BA/AB/BA had base misses 61/52/28/29, candidate 1/13/34/14, over 82,000
full callbacks each. All eight runs produced the same matrix digest above.
With the median taken across runs for each cell, then across transfer cells,
32-note active cost was 4648 → 4668 ns/frame (+0.4%), idle 183 → 122 (−33%).
One-note active cost was 277 → 286 ns/frame. These are sequential shared-VM
observations; a late wall-clock block alone does not establish CPU overload.

`forge_polyphony.py` now also requests Linux x86-64 callback traces. Run
`python3 -B crates/rizz-engine/examples/forge_callback_report.py OUTPUT_DIR plugin`
or substitute `studio`. Each trace covers 140 transfer cases plus two sample
rates × two buffer sizes for a five-second factory Bird Wire performance:
four sustained bass notes with syncopated chords and a final second of decay.
The initial 20 no-transfer PCM controls are outside these traces. CPU time
brackets both wall-clock reads, conservatively including their overhead. The
report uses per-callback deadlines, nearest-rank percentiles, and four paired
ratios of total thread ns per frame. `wall_only` counts late elapsed blocks
whose CPU time fit the budget; it indicates off-CPU time without identifying
the cause. All individual traces must match the initial score digest, both
phrase fingerprints and the exact frame/block schedule before comparison.

### Decision at `dab574d2`: retain the original consumers

Four pairs on **each** parent, 438,608 full calls. A = unchanged, B = suffix
retirement. All 16 runs match the score digest, and both phrase partitions
match across all 16 at each rate. Phrase stereo BLAKE3 at 48/96 kHz:
`ca056164f76d5f6864ba6c28cdc2be1b965c25c41fb4f391118b905d98eb6f56` /
`d8764773f243eb9debaa4f911c140a1bbb7073aa0d6729cfaa2c2f7be0a42b6f`.

Times in µs per callback, pooled over the specified rates and buffers. Each
column of four = median / p95 / p99 / worst. Misses use the individual block
budget. Counts per row: 81,360 matrix or 28,292 phrase.

| Parent / workload | Thread CPU | Elapsed | Misses elapsed / CPU |
|---|---|---|---:|
| Plugin matrix A | 34.7 / 569 / 2258 / 13597 | 34.5 / 574 / 2323 / 44520 | 118 / 11 |
| Plugin matrix B | 30.6 / 567 / 2238 / 12598 | 30.4 / 572 / 2276 / 13133 | 91 / 10 |
| Studio matrix A | 32.7 / 564 / 2243 / 13031 | 33.1 / 574 / 2327 / 21558 | 195 / 14 |
| Studio matrix B | 29.9 / 569 / 2252 / 11852 | 29.7 / 572 / 2271 / 13443 | 68 / 4 |
| Plugin phrase A | 37.9 / 429 / 646 / 989 | 37.6 / 541 / 653 / 4264 | 6 / 0 |
| Plugin phrase B | 39.4 / 492 / 668 / 6937 | 39.2 / 559 / 675 / 7137 | 12 / 7 |
| Studio phrase A | 36.1 / 452 / 656 / 5377 | 35.8 / 600 / 725 / 13671 | 21 / 1 |
| Studio phrase B | 41.7 / 447 / 720 / 6552 | 41.5 / 596 / 753 / 8765 | 8 / 1 |

471 of 519 elapsed misses fit the CPU budget. None of the 48 CPU misses
recurred at the same rate/voice/block/offset. Five of the seven Plugin B
phrase CPU misses clustered in the last pass, all seven at 96 kHz. The traces
cannot distinguish noisy virtual CPU accounting from actual extra processing
for these events. At 96 kHz/127 frames Plugin phrase CPU p99 rose from 187
to 225 µs. Preserve those observations even though the aggregate matrix improved.

Median paired CPU savings after 32 notes drained: **41.63% Plugin, 37.60%
Studio** (4/4 pairs each). Sustained single-note CPU instead rose 1.17% and
2.05%. Across the full matrix, median paired savings were 3.56% and 0.37%;
on the phrase **−0.28% and +0.68%**, faster in only two pairs each. No
consistent musical CPU benefit. Defer integration; a future experiment should
avoid the per-frame suffix check while the top slot is occupied. Require a
repeatable phrase improvement and acceptable tails on a target machine first.

These are offline whole-ForgeNode timings on the shared Linux host. The
score path does not establish live host scheduling, hardware latency, editor
state serialization or listening quality. Keep the change isolated for now.

## Paired live-clock riff and independent diagnosis · 2026-12-19

Run `python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_clock_listen.py NEW_DIR`.
This archives Plugin `0bb50dd1` and compares it to that same tree with **only**
`deafaa25` applied (diff SHA-256 `d95661eacfbb080a962dd9a6a0d6471215578f75527d4a3ce6cd3e0600e4becc`).
The release examples are built offline with locked dependencies. Both schedules
were byte-identical within each pair. At 48 kHz the 6.5 s steady 120 BPM
control matched byte-for-byte; the 8.5 s 120 → 60 → 120 BPM riff differed.
Both used 257-frame buffers split at bar lines, with 0.5 s of tail. This is
a Class C compatibility difference. Keep existing session interpretation;
test restored legacy states, seeks and fractional PPQ before opt-in use.

From `crates/rizz-engine/examples/` run `python3 -B forge_clock_match.py NEW_DIR PRIVATE_ZIP`
and `python3 -B forge_clock_player.py NEW_DIR PRIVATE_HTML` with absolute paths.
First changed stereo frame: **96,000** (tempo change, 2 s); 207,031 of 408,000
frames differ. FFmpeg fixed-gain 24-bit A/B: −19.99/−20.00 LUFS and −10.72/−10.31
dBTP. Control copies: −19.99 LUFS each. Both raw renders, schedules, source
and metrics retained locally. Verified every packaged payload checksum and
decoded all four embedded WAVs byte-for-byte. Node syntax and mocked aligned
starts, 6 ms switch, stop and stale decode cancellation passed. Browser audio,
owner listening and private delivery remain pending.

On the unchanged parent, `forge_legato_probe` reproduced a gain step at
unchanged pitch. A constant stereo source with filters disabled and ENV1 at
sustain changed 0.16 → 0.02 at frame 512 on velocity 1 → 0.125, then back to
0.16 at 1024 on held-note priority return. Equal velocities produced zero step.
Both 64 and 257 frame partitions matched. A step is a potential click source;
the following isolated study measures a short ramp against faster articulations.

### LX-CLOCK-03 · compatibility stop

`python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_clock_edges.py /home/mojo/forge-audio-afa7dc32/clock-edge-01`
compared stock `6196e56e` to that exact source plus `deafaa25`. Eight paired
26,000-frame live traces; square note-synced cutoff, note at the first rendered
frame. Full stereo and cutoff hashes matched for steady, zero-origin tie and
NaN PPQ inputs. The other five changed both hashes.

- At 44.1 kHz, 120 BPM and note-on 367, declaring origin 0 or the equivalent
  sample-95 PPQ produced **identical** stock audio (first cutoff change 368).
  The candidate opened at 368 vs 367, changing PCM on a constant grid. This
  confirms an audible-path difference, not a claim about perceptibility.
- At 48 kHz, switching to 60 BPM at frame 24,000 moved onset 48,000 → 24,000.
  Repositioning to beat 4 at frame 24,000 opened immediately with the candidate;
  the stock trace never opened during the window.
- Starting at 48,000 with explicit beat 2 versus tempo-only after a prior
  24,000/beat 1 anchor produced different candidate PCM despite identical cutoff
  traces. Missing PPQ cannot be treated as equivalent to an explicit position.
  This is an API probe, not a host session restore test.

Keep legacy recall. Require equivalent-grid invariance and explicit host
validity-loss behavior before considering even an opt-in clock migration.

### Legato gain study · isolated, not for consumer import

Applied only `2c23f901` to `6196e56ed10f8f8e0c94943e51b98c876b12ab3f` in a
temporary archive. A single manager-local gain trajectory interpolates the
legato slot's output velocity over ceil(rate / 1000) frames. Gate velocities,
modulation sources and mono/poly behavior are not ramped. A new generation
starts immediately; a redirect interpolates from the last emitted value.
No heap storage or synchronization was introduced. Checked with:

```sh
python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_legato_listen.py /home/mojo/forge-audio-afa7dc32/legato-02
python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_legato_match.py /home/mojo/forge-audio-afa7dc32/legato-02 /dev/shm/forge-private-0-afa7dc32/Forge-legato-02.zip
```

8/8 voice tests, including allocation guard, interrupted transitions, same-frame
events and exact endpoints at 44.1/48/88.2/96 kHz. The 48 kHz isolated step
fell from 0.14 to 0.002917. Six-second D–C–D bass performance: 24 retargets,
127/512-frame partitions identical. Median maximum absolute sample step in the
first 48 frames of each retarget fell 0.03454 → 0.001265; worst 0.07199 →
0.002203. Exactly 1,128 frames differed (24 × 47), all inside the ramp windows.
Equal-velocity WAVs were byte-identical. Both listening copies measured −20.00
LUFS. These are sample-step measurements, not perceptual ratings. Class C:
retain historical sound until listening, CPU and session compatibility review.

### Filter headroom

`forge_filter_probe` completed 24 mono cases with finite output. Minimum
1 kHz tone headroom (dB), 0.125 input amplitude, 44.1/48/88.2/96 kHz:

| Resonance | Low-pass | Cascaded low-pass | Ladder |
|---|---:|---:|---:|
| 0.35 | 17.58 | 17.04 | 25.14 |
| 1.0 | −4.91 | −24.08 | 10.36 |

At full resonance, ladder output in the second 100 ms of silence after a
step reached RMS 0.189, versus ≤1.02e−9 for both low-pass modes. Check gain
staging and intended self-oscillation before considering changes. These raw
filter levels are not host output, and the public API can sanitize internals.

### LX-FILTER-02 · whole-instrument headroom

`python3 -B ../nl1/docs/next-level/build_slot.py --quick python3 -B crates/rizz-engine/examples/forge_filter_stage.py /home/mojo/forge-audio-afa7dc32/filter-stage-01`
ran the example on unchanged Plugin `6196e56e`. One A4 or staggered A4/A3/E4
at velocity .85, fixed cutoff 440 Hz, no modulation; four sample rates and
three resonance values. All 72 cells finite, 127 and 512 frame partitions
bit-identical. Maximum absolute sample across both channels, rates and voicings:

| Resonance | Low-pass | Cascade | Ladder | Cells above ±1 |
|---|---:|---:|---:|---:|
| .35 | .21274 | .23145 | .09602 | 0/24 |
| .85 | .46396 | 1.31255 | .10527 | 4/24 |
| 1 | 1.19773 | 4.22646 | .10974 | 12/24 |

Worst: 48 kHz cascade, three voices, resonance 1, **+12.52 dBFS sample peak**,
33,314 channel samples outside ±1. Last 100 ms silent throughout after envelope
release. This tests an intentionally resonant derivative, not factory prevalence
or clipping at a device. Preserve raw floats for analysis only; listen to the
nine fixed-gain copies (−23.03 to −22.97 LUFS, max −13.63 dBTP). Before any
gain law change, measure existing presets and expose overload in the editor.
CSV SHA-256 `8369fa88c8a79466ca3cc0008dc37783cce38f283ad74c886415b3266cf64455`.

### Reused host note ID while the sustain pedal is down

On `3ecc5e56` an isolated event probe got note-off at frame **4** instead of
pedal-up at **20** when ID 3 was reused after note-off. Unique IDs and anonymous
notes passed the same gate sequence. Affected input: note-on 0, pedal down 1,
note-off 3, same-pitch note-on 4, pedal up 20, final note-off 29. Original
`forge_lifetime` plus this comparison: 5 passed, 1 failed.

`90ef8938` excludes pedal-owned lanes from explicit ID lookup without changing
the storage or event budget. Projected just the two changed files onto
`9588fb282556c42a4c1f8fb90f53d974f9bfc7a9` (unchanged input blobs). Ran
`cargo test --offline --locked -p rizz-engine --test forge_lifetime -- --test-threads=1`:
6/6 including no-allocation conversion, distinct attacks and releases at 20/29.
This changes audio for the affected sequence. Plugin should verify the host
ID contract and recall behavior before integration; do not import the lab tree.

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
