# CR-draft · X6-X8 reserved effect registration

## Reason

The NL1 bespoke pedal task needs real descriptor tables for Frequency Shifter,
Transient and Formant before those three hardware layouts can expose editable
controls. CR-016 already added stable `BuiltinKind` variants and persisted type
strings, but in this branch the three kinds remain reserved:

- `rizz_dsp::builtin_params(kind)` returns an empty table;
- `rizz_dsp::create_builtin(kind)` returns `This effect is not available in this build`;
- the studio insertion library correctly hides them;
- projects containing the reserved kinds load only as preserved placeholders.

The frontend therefore cannot honestly wire controls to processor parameters or
capture meaningful pedal evidence for X6-X8. This draft records the integration
surface the DSP tasks need to land. It is **not** a request for another
`rizz-core` enum or file-format change.

## Old behaviour

`BuiltinKind::{FreqShift, Transient, Formant}` exist for compatibility, but the
DSP registry publishes no descriptors or processors for them.

## New behaviour

Implement and register X6-X8 together with their descriptor tables and latency
reporting, following `docs/next-level/x-effects.md` and the X0 template. The
frontend layouts currently use these key names and should be adjusted in the
same integration if the DSP tasks choose different frozen keys:

- Frequency Shifter: `mode` (`shift`/`ring`), `shift_hz`, `fine_hz`,
  `carrier_hz`, `feedback`, `mix`.
- Transient: `attack_db`, `sustain_db`, `output_db`, `mix`. There is no
  separate sensitivity control in the X7 direction; do not invent UI for one.
- Formant: `mode` (`vowel`/`comb`), `morph`, `shift_st`, `resonance`,
  `tuning` (`frequency`/`note`), `frequency_hz`, `note`, `feedback`. There is
  no distinct size control in the X8 direction.

Keep incomplete kinds unavailable exactly as CR-016 requires. When the tables
become non-empty, the bespoke pedal layouts in
`experimental/rune/src/studio/fx.rs` activate without further registry-aware
branching; only their key expectations need adjustment if integration chooses
different names.

Related routing-registry coordination: Squash already publishes the detector
`key` descriptor and its processor implements `process_with_key`, but
`rizz_dsp::key::supports_key` currently lists only Compressor, Gate and Pump.
The pedal exposes the published key selector as internal/external hardware;
the routing/registry owner should either add Squash to `supports_key` or
document why external key routing is intentionally unavailable.

## Affected crates and tasks

X6-X8: `rizz-dsp`, `rizz-engine`, persistence round-trip coverage, CLI/catalog
coverage and the Rune Studio device-page evidence. No concurrent mixer/routing
files are involved.

## Compatibility impact

No new serde token, type string or migration is needed; CR-016 already reserves
those identities. Publishing parameters is forward-compatible for projects that
already carry preserved reserved-device payloads, subject to the normal unknown
parameter handling. Older builds still cannot process those devices.

## Checks to rerun

- `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` from
  the repository root, or the equivalent platform gate.
- `cargo test --locked -p rizz-core -p rizz-dsp -p rizzdaw-cli` with descriptor
  validity, factory and non-default persistence cases for all three kinds.
- The Rune Studio pedal interaction and compact-geometry tests in
  `experimental/rune/src/studio/fx.rs`.
- Full-size and compact release-binary captures for Frequency Shifter,
  Transient and Formant.

## Status

Draft · 2026-12-15 · pending integrator/DSP implementation.
