# T-277 · V13 independent release comparison

Audio reviewed `f0538fc..fa2ff27` for cache invalidation, muted oscillator
phase, matrix accumulation order, independent voice smoothing, transfer and
chase. No static blocker was found. Two coverage gaps mattered: a reset
cache still used the optimized arithmetic, and a matrix test discarded its
right reference. The second pass restores both channels in that test.

## Published `b75e376` against `fa2ff27`

`python3 -B /tmp/opencode/nl1-8894eaf/two-astra/compare_forge.py fa2ff2724e10e761f6a4c2c933722f0bf26df435`
completed in `nl1-forgeab-f3295fbc50`. Two isolated Git archives received
the same external `crates/rizz-engine/tests/forge_ab.rs`. Each ran
`cargo test --locked --release -p rizz-engine --test forge_ab -- --nocapture --test-threads=1`.
The reference was `b75e376ed65804752c323f2fcde22b476d9104f5`. The probe wrote
finite stereo samples as interleaved little-endian f32 bit patterns. The
comparison includes signed zero and does not use an amplitude tolerance.

| Case | Files | Stereo frames per file | Different samples |
|---|---:|---:|---:|
| Unison 1/2/7/16; five warp modes, seeded resets, forward and reverse mip sweeps, detune and spread changes | 4 | 20,480 | 0 |
| Same four unison counts at 44.1/48 kHz, serial and parallel filters, 7/32 voices | 16 | 8,393 | 0 |

All **432,416 samples** matched. The node probe uses 143 BPM, a second
gate, an envelope via source, silent-to-audible transitions and discontinuous
play positions. Each build also compared 64-frame rendering with 480-frame
rendering including a compatible mid-ramp swap. These checks establish
equivalence on the specified inputs, not a performance result.

SHA-256 of the probe: `dd156ace34c2d8afe92a7fbe1b36b7c145bb4c360526e84141b57b09dc44618f`.
SHA-256 of concatenated reference bytes in sorted filename order:
`1f85cbc214f97ebc0bcf0a48a927fa1185a9df4053fc649afd0ce8cc0d754acf`.
Subsequent passes reuse this reference only after checking both hashes,
the file set and per-file sizes.
