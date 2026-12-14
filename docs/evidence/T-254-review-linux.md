# T-254 · independent Linux static review · 6784bc9

**Accept the leased Squash processor.** Reviewed `squash.rs` against X1 and
the effect template. The second all-pass on the low branch aligns it with
the mid/high split; neutral depth with default trims instead returns dry.
Separate key filters and linked detectors keep key audio out of the sum.
The callback advances fixed-size state per stereo frame, bounds short slices
and publishes applied dB after the bypass ramp. No RT blocker found.

Independent check: the mid knee at −24 dBFS with 4:1 downward compression
maps −18 and −6 to −22.5 and −19.5. A 2:1 upward ratio maps −40 to −32.
These match the ±0.5 dB tests. DC transition checks constrain both sample
steps and final levels. The crest gate checks ≥4 dB and compares complete
stereo output across partitions with and without the external detector.

Evidence read, not rerun: `nl1-audio-a0e19bafc6.log` pins this tip and
reports nine Squash passes. Combined Clippy failed in the separate M2
engine test. This does not certify host registration or listening quality.
