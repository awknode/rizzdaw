# rizz-forge-visual-model

Standalone pure mathematical model for Forge ADSR presentation geometry and
inverse gestures. It is not audio DSP, voice state, UI, a plugin ABI or host
integration. It exists so Rune/Shared Interface/Astra can share one exact
interpretation of the stable Forge envelope laws and control descriptors.

## Boundary

Owned here:

- stable `env1`/`env2`/`env3` envelope key stems, units, ranges and defaults;
- exact rational curve shape and algebraic inverse for presentation math;
- integer-rounded segment frame conversion used by Forge;
- segment-local time/level points for attack, decay and release;
- canonical note-on attack/decay geometry and independent gate-off release geometry;
- strict inverse horizontal time and vertical unit-level gestures;
- inverse curved segment progress where mathematically unique;
- inverse curve percent at fixed interior normalized progress;
- restart/legato/reset-to-zero visual start-state math.

Explicitly unavailable or outside scope:

- sustain has no time endpoint and no inverse curved progress because it is constant while gated;
- inverse progress is unavailable when endpoint mapping is flat or a requested level is outside endpoint range;
- curve inversion is unavailable at normalized progress 0 or 1 because every curve maps endpoints identically;
- release placement in an absolute song timeline is host state and is not inferred;
- no renderer, widget, automation lane, preset, audio callback, DSP fork or MIDI lifecycle behavior is implemented.

## DTO semantics

`AdsrControlValues` uses stable descriptor units: attack/decay/release in
seconds, sustain as normalized ratio-unit `r` `0..1`, and curves in percent `-100..100`. Descriptors also expose the stable Linear/Log/Choice taper and 5 ms/0 ms smoothing metadata.
`TimeLevelPoint` uses mathematical upward-positive level coordinates; screen
vertical inversion remains renderer responsibility. `ShapedLevelPoint.time_s`
is segment-local. `EnvelopeGeometry` deliberately separates note-on-relative
attack/decay time from gate-off-relative release time.

Inverse gesture functions are strict: coordinates outside normalized windows,
non-finite input or times outside Forge descriptor domains return `None`
rather than pretending a mathematically unsupported edit exists. Accepted time
gestures report both requested seconds and the effective integer-frame time
that Forge will render.


## FW4a upstream meter vectors

At exact isolated Manifold pin `8c14b6a11244e1106467c0eccd4d72ed6c41aa02`,
the crate also verifies presentation meter semantics through the real upstream
EQ8 and Multiband Dynamics code. These are measurement/geometry receipts, not
copied DSP and not a UI join.

EQ8 meter bands are exactly 64 log-spaced frequency bins:
`20 * 1000^(band/63)` Hz for bands `0..63`, so band 0 is 20 Hz and band 63 is
20 kHz. Meter values are dB and must match the upstream
`Eq8::response_db_at` query at the same frequency; band 64 is unavailable.
The generated fixture uses band1 low shelf enabled at 150 Hz with +12 dB gain,
Q 1, output 0 dB and mix 1 after reset-to-target.

Multiband Dynamics meter bands `0..2` are signed dB gain adjustments: upward
expansion is positive and downward compression is negative. Band 3 is
unavailable. The fixture uses a 1 kHz stereo sine with threshold -16 dB,
downRatio 8, upDepth 0.85, attack 1 ms, release 50 ms and mix 1. Quiet
amplitude 0.008 yields positive mid meter; loud amplitude 0.75 yields negative
mid meter. Exact full three-band sign vectors are committed because loud input
can leave low/high side bands in upward-positive territory.

Regenerate and compare with:

```bash
cargo run --locked --release --example fw4a_meter_vectors > /tmp/fw4a-meter-vectors.json
cmp /tmp/fw4a-meter-vectors.json fixtures/fw4a-meter-vectors.json
```

## FW4b wavefolder transfer-plot audit

At the same exact Manifold pin, `fw4b-wavefolder-transfer.json` compares the
65-point input contract used by upstream `mountCurve` (`x = -1 + 2i/64`) with
controlled probes through the real upstream `Wavefolder` kernel. The generic
`mountCurve` default sampler is included only as the existing presentation
comparison; it is a normalized tanh shaper and is not a wavefolder model.

The exact memoryless raw wavefolder transfer plot is **unavailable at this
pin** without upstream API support. `fold_raw` is private upstream and is not
copied here. The complete public processor is also not a memoryless transfer
function: it includes anti-aliasing, pre/post history, a 5 Hz DC blocker, tone
damping, smoothing and optional factory oversampling. The fixture therefore
contains two honest real-processor probes at 48 kHz with folds 2.5, symmetry 0,
dampHz 14000 and mix 1:

- `stepOutput`: output at the second frame after a fresh `0 -> x` transition;
- `rampOutput`: output at the final frame of a fresh 64-frame linear `0 -> x` ramp.

Their mismatch is evidence of input-path dependence. In particular, the
asymmetric topology is rectifying and does not follow the odd-sign shape of the
generic UI shaper. These vectors must not be presented as exact raw static
`fold_raw` samples; they are measured nonlinear-system responses.

Regenerate and compare with:

```bash
cargo run --locked --release --example fw4b_wavefolder_transfer > /tmp/fw4b-wavefolder-transfer.json
cmp /tmp/fw4b-wavefolder-transfer.json fixtures/fw4b-wavefolder-transfer.json
```

## Validation

From this directory:

```bash
cargo test --locked --lib -- --test-threads=1
cargo clippy --locked --all-targets -- -D warnings
cargo fmt -- --check
cargo run --locked --release --example fw4a_meter_vectors > /tmp/fw4a-meter-vectors.json
cmp /tmp/fw4a-meter-vectors.json fixtures/fw4a-meter-vectors.json
cargo run --locked --release --example fw4b_wavefolder_transfer > /tmp/fw4b-wavefolder-transfer.json
cmp /tmp/fw4b-wavefolder-transfer.json fixtures/fw4b-wavefolder-transfer.json
```

## License

`MIT OR Apache-2.0`.
