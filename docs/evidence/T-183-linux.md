# T-183 · L1 · Native range evidence (Linux)

Base `8732795`, red `a1cabec`, implementation and fixtures `6a23c94` on
`task/T-183-L1`. Independent review pending. The existing file analyzer has
no simultaneous-track or schedule input. The new opt-in engine API reports
measurements for an already rendered range, with no edit or taste score.

## Calling from L2

```rust
use rizz_engine::analysis::review::{Signal, Tap, review};
let signals = [Signal { tap: Tap::Master, left: &left, right: Some(&right) }];
let report = review(&snapshot_id, &doc, &plan, start..end, &signals,
                    &selected_track_ids, || cancelled())?;
```

Use `Ticks` endpoints, the full linear native plan (keep an Arc across
`OfflineRenderer::new`), and the matching document. L2 must reject external
slots before hosting, clear looping on the review copy, budget pre-roll,
decode and verify media, render from zero, discard preceding output and pass
exactly the selected Float32 frames. Use `plan.time_map().ticks_to_samples`
on each endpoint. Supply a 64-hex snapshot digest binding the saved bytes
and verified media; L1 checks its shape, not provenance. Keep the original
file revision separately in the CLI envelope and revalidate before publishing.
L1 is synchronous, checks cancellation during sample, FFT and schedule work
and returns `Err(String)` without a partial report. Serialize `Report` via serde.

Use `None` for a mono right channel. For track comparisons append aligned
`Tap::IndependentDry(id)` signals or `Tap::PreMaster(id)` signals, never mix
the two. Independent passes need not sum to the master. Master-only gives
`need_two_tracks` and still allows symbolic facts for selected IDs. Reject
over-budget input before render: 8 unique tracks per selection, optional
master, 4,800,000 frames per signal, 24,000,000 aggregate frames, 8–384 kHz.
At most 28 pairs each for spectrum and timing, three strongest bands per
pair, four motifs per track, 64 momentary readings per signal. No audio,
paths, labels, state or per-note dumps in the report.

## Meaning and calibration

- Version 1, `range-v1`, half-open absolute frame and tick ranges, constant
  tempo, 960 PPQ. Full-range sample peak is linear and dBFS; clipped samples
  count individual channel values of magnitude ≥1, including float overs.
  RMS is across samples. Correlation uses the existing L/R normalized dot
  product. Undefined readings stay null with reason codes. No true peak.
- Reviewed the official [ITU-R BS.1770-5 Annex 1](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I!!PDF-E.pdf)
  and [EBU Tech 3341 §§2.2–2.3](https://tech.ebu.ch/docs/tech/tech3341.pdf)
  directly. Reuse `analyze_with_hops` and its gated meter, reset at the
  selection start. Complete 400 ms windows, 100 ms hops; integrated uses
  −70 LUFS then −10 LU relative gating. Momentary is ungated K-weighted
  power, −0.691 + 10 log10(power), sampled evenly including both ends if
  over budget. This is not a conformance test. Full-scale 1 kHz opposite
  stereo checks 0 ±0.1 LUFS and −1 correlation; hard pan −6.0206 ±0.0001
  dBFS RMS. Silence, below-gate tone and short overs exercise nulls.
- Experimental spectrum: complete periodic Hann windows, N=2048, hop=512
  frames at all rates. No padding. `covered_frames` is the union from the
  selected start; trailing partial hops are excluded only from FFT evidence.
  Subtract each channel's window mean, multiply by Hann, forward radix-2 FFT,
  sum channel powers. Per-bin linear power = |X|² / (N × 3N/8), doubled
  except DC and Nyquist. Bin k is k × rate/N Hz; compare 20–20,000 Hz.
  Both total powers must reach 1e-6 (−60 dB relative to unity power).
  Also require Hann²-weighted mean of the per-frame minimum of the two
  original summed-channel powers ≥1e-6. This rejects noncoincident activity
  even across a hard edit. A shared bin must hold ≥1% of **each** total.
  Rank by greatest weaker-side power over coincident windows; suppress
  neighbors within two bins. First/last frames bound shared windows, not
  continuous activity. Window smearing, noise, phase, transients and nearby
  tones can affect results; these are audition cues, not masking diagnoses.
- At 48 kHz, bin 40 = 937.5 Hz. A 0.5 sine has power 1/8; its central
  bin holds 1/12 mono and 1/6 inverted stereo (absolute tolerance 1e-7).
  Test 9/9 shared vs 0 for disjoint or abutting alternating tones. Mono
  amplitudes .0014/.0015 bracket the activity threshold; added .05/.07
  sines against .5 at 3 kHz bracket the fractional threshold. A 6,400-frame
  range has 6,144 frames covered. These constants are experimental.
- Symbolic facts use active direct `ClipSource::Synth` schedules and the
  engine pattern parser with actual rescaled offsets, source length, Nyquist
  exclusion and latest-clip precedence. No attack for a chased sustain.
  Swing and committed groove are already in note starts and velocities.
  Muted/inactive tracks, printed audio, media fallback and indirect rack
  schedules have unavailable reasons; no inference from sound or drafts.
  Density counts attacks per selected second. Motifs compare non-overlapping
  occurrences of four ordered keys and relative rounded ticks, ignoring
  velocity. Timing pairs each distinct A start to nearest B within 480 ticks,
  earlier on ties, allowing reuse; signed B−A in rounded ticks and actual
  frame milliseconds. Fixture: +24 ticks = 12.5 ms at 120 BPM, 25 ms at
  60; includes trimmed, shifted and aligned starts, an exclusive-end attack,
  +96-tick swing, repeated velocity variation, mute and an overriding clip.

## Commands and results

Linux `6.12.113+deb13-cloud-amd64`, AMD EPYC 7742, rustc 1.100.1. Every
Cargo command below used this exact prefix from the assigned worktree:

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=/tmp/opencode/c183 CARGO_BUILD_JOBS=1 cargo
```

| Arguments / other command | Result |
|---|---|
| `test --locked -p rizz-engine --lib analysis` | Baseline with module declaration removed (parent identical to base): exit 0, 4 passed. Initial concurrent build reached red sources; it and explicit red rerun exited 101 E0432 missing API. Intermediate 5 passed; one fixture build failed E0308 then 8 passed after signed tick fix. Final exit 0, 11 passed, 0 failed/ignored, 37 filtered, 10.16 s. |
| `test --locked -p rizz-engine --lib analysis -- --nocapture --test-threads=1` | Exit 0, 10 passed, 0 failed/ignored, 37 filtered, 17.18 s before adding mute/masking test. |
| `fmt --check -p rizz-engine` | Exit 0. |
| `clippy --locked -p rizz-engine --lib --tests -- -D warnings` | Exit 0. Cargo separately warns about four existing unused workspace dependencies. |
| `git diff --check 8732795` | Exit 0. |

Generated in memory, no examples or external fixtures. Fixture source
`crates/rizz-engine/src/analysis/review/tests.rs` SHA-256
`3d46a5ca2e0bb76180f5ee822fb2dfeded685b69c52104f32caa99ce796f4fbe`.
Raw cost line from `bounded_history_and_same_input_cost_probe` (stdout/stderr,
no retained WAV or target): `8s dual stereo: level-only=1.387592835s review=11.689400459s JSON=10265 bytes`.
Same two 384,000-frame dual-mono 0.5 sines, 937.5 Hz, 48 kHz. Existing
`analyze` twice vs L1 with 747 windows and one pair, excluding serialization.
Single unoptimized run on a shared host, not a release or callback benchmark.
FFT scratch scales by tracks and per-pair bin maxima, not duration. Pair
work is quadratic in selected tracks; apply stricter L2 time budgets.

Compatibility: additive module only, no callback, existing analyzer, document,
file, command or protocol changes. Roll back by disabling the caller or
reverting `6a23c94` and `a1cabec` together after removing any dependents.
Scoped engine-only assignment: Windows, release perf, full Linux/Windows
gates, hardware, CLI/UI/MCP, external plugins, persistence fault injection,
examples, listening and integrated journeys unverified.
