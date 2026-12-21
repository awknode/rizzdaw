# T-219 A1 independent Linux review · bc0699a..c1274c1

**Request changes before freezing A2/A4.** The duck fixture and the specified kick detector disagree. This is independent of pending CLI wiring.

## Blocking numerical finding

`docs/listen-design.md:48–55,69–70,77–84,139–145,287–295`: on the exact PCM16 pump, frame zero contains only the 320 Hz carrier, but the zero-padded Hann leaks **1.12%** of total power into bins 2–5 (35–120 Hz at 44100). Flux against zero is 1. This qualifies as a kick with no preceding 50 ms, hence a null dip, incompatible with eight numeric dips. Moreover the first real kick's local flux maximum at frame 42 has only 0.92% power; frame 43 has 7.24% but flux has fallen from 0.7244 to 0.6082.

Independent NumPy reproduction: quantize as `measure`, use the documented one-sided powers, normalize flux within the kick band. Rejecting low-power peaks **after** local maxima and adaptive threshold leaves only frame 0. Zeroing low-share flux **before** peak picking gives local maxima above 0.05 at frames 0, 43, 128, 214, 300, 385, 471, 557, 643. Specify gate order, band normalization and boundary handling. Fade in the fixture carrier before the first baseline; assert eight event times as well as dips. Define a separate shoulder-backed analysis stream for ranges so selection padding cannot invent kicks or erase real downbeats. Keep missing evidence distinct from a passing dip.

## Other review results

- Correctly separates 150–2000 Hz A1 and 200–2000 Hz journey measurements, P90−P10 and J1 whole-hold extrema, and half-time fraction versus J2/J3 bar coverage. Independent middle-bar 1/8T trial scans peaked at 7 Hz (scores 0.915/0.931); pink tilt −3.172 dB/oct. These are formula probes, not engine results.
- Clarify the bar pass rule for changing patterns and the denominator for silent beats. Add a journey-specific depth assertion: the analytic depth test currently checks only `wobble`; the 172 Hz test checks frame separation only. At 384 kHz the first positive bin is 187.5 Hz: document unavailable kick/sub evidence rather than inferring successful ducking from an empty list.
- Parser agrees with source/flag rules. Dispatch and processed stem capture remain integration work. Schema distinguishes tap, grid, modulation and missing readings; cross-record ordering and range checks remain producer responsibilities. No RT path changed.

## Checks actually run

TemporaryDirectory under `/tmp/opencode`, cleaned; existing `target/` untouched.

- `git diff --check bc0699a c1274c1` → clean.
- `~/.rustup/toolchains/1.92.0-x86_64-unknown-linux-gnu/bin/rustc --edition 2024 --test apps/rizzdaw-cli/src/listen.rs -o <tmp>/t` then `<tmp>/t` → 3 passed.
- `python3 -B -` inline probes: `jsonschema.Draft202012Validator.check_schema` passed; isolated bar accepted, extra beat field and `none` with numeric rate rejected. NumPy results above.
- `python3 -B -` with extracted design Python block in temporary cwd → exit 1, 11/11 FileNotFoundError (no CLI there); verifies fixture invocation only. No Cargo builds per review scope; no end-to-end descriptor, journey or Windows verification.

## Recheck · 7ec8803

**Approve A1.** The revised gate precedes peak picking, uses ungated spectral history and removes the fixture's false initial kick. The 35-frame shoulder covers the bounded event chain (4+10+20+1) and the dip windows (−10…−1 mean, 0…+12 minimum), with full Hann support. Changing-pattern scoring and unavailable sub evidence are explicit.

`python3 -B -` in a cleaned `/tmp/opencode` TemporaryDirectory → exit 0. Draft 2020-12 schema check passed. Ran the revised `test_duck`, `test_kick_shoulders` and `test_depth_and_band_separation` against an independent NumPy `measure` using the specified PCM16 rounding and absolute centres, not a CLI build:

- Eight kicks within 5 ms, eight dips 5.8748–5.9569 dB. Both 35-frame-shouldered bar-2 cuts exactly matched the four corresponding full-source events and dips. Full downbeat and late-hit fixtures yielded 7/8 and 11/12 defined dips respectively, null only at the expected source edge.
- Both 150–2000 and 200–2000 Hz readings gave P90−P10 18.9197 dB and peak-to-trough 19.9069 dB. The 172 Hz separation exceeded 10 dB. No remaining review blocker; engine and CLI integration still require execution.
