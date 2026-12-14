# X0 · Extend the built-in effect catalog once (T-218)

## Reason

[X1–X8](../next-level/x-effects.md) need distinct, stable types for native
effects in projects, presets and recipes (SPEC §3.2–3.3, R-DSP, R-FILE-04).
One integrator change keeps the individual DSP tasks out of frozen contracts.

## Old behaviour

`rizz-core/src/document.rs` defines a snake_case `BuiltinKind` enum and
`ALL: [Self; 16]` ending in `Imager`. `label()` and `type_str()` map each
kind to its display name and persisted ID. The inverse lookups search `ALL`.

## New behaviour

Append these variants to the enum and `ALL: [Self; 24]` in this order.
Extend `label` and `type_str`; keep signatures and inverse lookup rules.

| Variant | Label | Serde token | Type string |
|---|---|---|---|
| Squash | Squash | `squash` | `builtin.squash` |
| Shaper | Shaper | `shaper` | `builtin.shaper` |
| Crush | Crush | `crush` | `builtin.crush` |
| AutoFilter | Auto Filter | `auto_filter` | `builtin.auto_filter` |
| Pump | Pump | `pump` | `builtin.pump` |
| FreqShift | Frequency Shifter | `freq_shift` | `builtin.freq_shift` |
| Transient | Transient | `transient` | `builtin.transient` |
| Formant | Formant | `formant` | `builtin.formant` |

No template kind or new `Processor` methods. Land exhaustive dispatch with
the contract; don't expose unfinished devices as working processors.

## Affected crates and tasks

Integrator: `rizz-core`, schema and exhaustive matches. T-218/X0 and X1–X10:
`rizz-dsp`, `rizz-engine`, `rizz-ui`, `rizzdaw`, `rizzdaw-cli`, `rizz-persist`
and their catalog, chain, automation, routing, telemetry and project tests.

## Compatibility impact

Exhaustive matches and fixed-size consumers require source updates. Existing
IDs, keys, order, defaults and file structure stay stable; no old-project
migration (R-FILE-04). Older readers may reject the added enum values. Retain
CR-002 passthrough for unrelated fields; it does not imply enum support.

## Checks to rerun

- `./scripts/check.ps1` and the Linux [gate](../next-level/verification.md).
- `cargo test --locked -p rizz-core -p rizz-dsp -p rizzdaw-cli` including
  unique IDs, both lookup directions, descriptor validity and factories.
- `cargo test --locked -p rizz-engine --test rt_safety --test routing_time --test transport`
- `cargo test --locked -p rizz-persist --features fault-injection`; save and
  reopen each kind with a non-default value, verify existing example renders,
  inspect `rizzdaw-cli actions` and run J4 with the integrated effects.

## Status

Draft · 2026-12-14 · owner pre-approved scope; integrator approval pending.
