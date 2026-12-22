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

## Validation

From this directory:

```bash
cargo test --locked --lib -- --test-threads=1
cargo clippy --locked --all-targets -- -D warnings
cargo fmt -- --check
```

## License

`MIT OR Apache-2.0`.
