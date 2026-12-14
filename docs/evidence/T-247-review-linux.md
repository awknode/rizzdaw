# T-247 · Linux independent X5 review · 95add37..008a7e5

**Request changes for keyed partition invariance.** The default tempo curve meets the numerical targets in an independent model. The split API is usable but requires explicit host dispatch. References below are to `crates/rizz-dsp/src/pump.rs` at 008a7e5.

## Findings

1. **Zero-length calls change subsequent audio** (392–434). With depth 100%, smoothing 5 ms and a full-scale first key sample, gain and meter become zero. Insert `process_with_key` with `frames=0` between two such samples: it falls through to `process`, overwrites gain and meter with unity but leaves `primed=true`. The second gain becomes about 0.99584 instead of zero at 48 kHz. Return early on zero effective frames in both trait entries, as `process_at` already does. Test meter and next sample with and without the empty call.
2. **Partition test is constant unity** (147–155, 772–815). All custom points default to 100%; changing tension alone leaves the entire curve flat. Use alternating levels with smoothing, cross several boundaries, and compare both channels and final meter against single-frame processing. Include a keyed impulse and reset/seek cases. The J4 unit test uses a single sine and broadband RMS, not pad band-envelope measurement.
3. **Key semantics need explicit acceptance** (313–350). Stereo peak drives a 120 ms release detector, not a retrigger of the selected shape. Curve, tension and offset have no effect with key connected. A 0.5 peak at default depth produces 0.625 gain (4.08 dB dip); no binary threshold is specified. A silent key after reset gives unity. At full depth an impulse gives zero then approximately 0.000174. No key audio leaks. `key_env` freezes outside keyed processing: reset on route changes or test re-entry to avoid stale ducking.

## Independent probes and inspection

- `git diff --check 95add37..008a7e5` exited 0. `python3 -` numerical models exited 0; these are not executions of Rust. No Cargo, runtime allocator check or engine render per review scope.
- At 48 kHz/120 BPM, model `1 - .75 * max(0, 1 - (n % 24000)/18000)^2` gives 0.25 at beat starts and unity by frame 18000 (> −0.5 dB). Adjacent 480-frame RMS windows before/after beats 1–3 gave 11.371 dB dips for 1 kHz and 11.364 dB for a sustained sum of 200/300/400/500 Hz sines, above 6 dB. This supports depth, not full J4 acceptance.
- Absolute tick phase and neighboring boundary checks (484–547) avoid accumulated rounding. Signed half-away probe at 44.1 kHz/672 BPM selected ±3938, not their predecessors. Quarter/eighth/half periods at 48 kHz/120 are 24000/12000/48000; 25% quarter offset delays by 6000 frames.
- Float32 recurrence models over 50000 samples with 5 ms smoothing, default tempo shape or full-depth beat impulses, matched one-frame output exactly at 64/256/480/512/4096. Reset-start at frame 24000 vs continuous: 0.25 vs 0.996874 tempo, 0 vs 0.979719 keyed. Absolute phase permits direct default unsmoothed seeks; history-dependent rendering needs preroll from origin for identical results.
- Static RT review: fixed arrays, bounded indices, common stereo length, guarded integer products, clamped gains, nonfinite input sanitization, atomic publication. No apparent callback allocation, blocking or I/O in Pump. Keep factory, meter reader creation and retirement off RT; clock closure and captured-state destruction must also be RT-safe.

## Integrator hook

Retain concrete `Pump::new_with_meter()` per device, configure actual sample rate, preserve state across unchanged plans. For aligned stereo keys use `Processor::process_with_key(..., Some((kl, kr)))`; otherwise call `Pump::process_at` with signed absolute project start of each contiguous span and per-frame `Clock` containing fractional project tick, real BPM and `Some(Frame { absolute, sample_rate })`. Split at wraps and automation changes. Boxed `create()`/`create_with_meter()` erase that method; `process` and `process_with_key(None)` are unity, so ordinary registration alone cannot deliver tempo sync. Verify through real-time and offline paths before release.

## Follow-up · 6952014..560ca80

**Approve the DSP fix.** Both trait methods now return before changing state or publishing when the effective frame count is zero. The regression checks empty and nonempty buffers, the meter, and the next stereo sample against uninterrupted processing. For a unit key followed by silence at 48 kHz with 5 ms smoothing, the modeled next gain is 0.000000722; the old empty-call path gave 0.995843.

The revised tests compare both channels and final meter bits against single-frame processing. Independent `python3 -` float32 models (exit 0) matched stereo output across 64/256/480/512/4096 partitions for all three fixtures:

- Alternating custom points and ±50% tensions over 50,000 frames crossed two beat boundaries. Gain varied from 0.25 to 0.854989.
- The 4,096-frame stereo key fixture dipped to 0.128965 and ended at 0.478413. The second pulse is below the decaying peak, so this tests partitioning rather than independent right-channel retriggering.
- The unsmoothed 512-frame seek from 23,744 matched the corresponding origin-render slice. Gain stepped from unity to 0.25 at index 256 (frame 24,000). The earlier preroll and host-dispatch notes still apply.

`git diff --check 6952014..560ca80` exited 0. The supplied `T-247-fix.log` reports 10 Pump tests passed, 90 filtered out, and a completed dev check with four unused workspace dependency warnings. I did not run Cargo.
