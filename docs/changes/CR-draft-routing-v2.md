# Routing v2 and a borrowed detector input (T-225, B0)

## Reason

[B0–B4](../next-level/b-routing.md) and [J7](../next-level/acceptance.md)
require independent sends and keys with R-ENG-05 alignment, R-DSP-03
compression and R-RT-01 safety. A key is control audio, never a mix input.

## Old behaviour

`org.rizzdaw.mix` v1 has one post send and one post duck source. Built-ins
are erased to `Box<dyn rizz_core::processor::Processor>`; `process` takes
mutable stereo main slices, frame count and a parameter block. No detector
input survives that boundary. Hosted auxiliary inputs are inactive.

## New behaviour

Adopt the [v2 model and compilation rules](../next-level/routing-v2.md).
Keep `DeviceSlot`, `DeviceKind`, IDs and parameter storage unchanged.
For B3, **integrator wiring requested**: add this object-safe provided method
to the frozen `rizz_core::processor::Processor` trait:

```rust
fn process_with_key(&mut self, left: &mut [f32], right: &mut [f32],
    frames: usize, params: &ParamBlock, _key: Option<(&[f32], &[f32])>) {
    self.process(left, right, frames, params);
}
```

Key slices are read-only, synchronous, aligned to the main input, and cover
the same `frames`. The default is compatibility, not a capability declaration.
Only opted-in devices receive `Some`. A DSP-only extension trait cannot
dispatch overrides through the existing erased factory result. The tuple
keeps core independent of DSP. No B0 core implementation. B4 should use
the managed host adapter; any required frozen `PluginProcessor` or activation
API change needs separate integrator review before implementation.

## Affected crates and tasks

`rizz-engine` B0–B3 (model, graph, plan, render); `rizz-core` (lead before
B3); `rizz-dsp` B3/X0 and future keyed devices; `rizz-plugin` and
`rizz-plugin-clap` B4; CLI, UI and application B5–B8. Persistence already
transports track passthrough.

## Compatibility impact

Separate v2 types preserve exhaustive v1 matches and struct literals. The
provided method keeps existing implementations source compatible; rebuild
trait consumers together. No R-FILE-04 container migration. Write v1 whenever
representable. Older routing validators reject v2; never discard unknown
data to make it open. Existing projects keep their arithmetic and bus policy.

## Checks to rerun

`./scripts/check.ps1`, `cargo test --locked -p rizz-persist --features fault-injection`,
engine routing, routing_time, routing_v2, transport, rt_safety and DSP suites;
example round trips and four-bar parity, Afterglow/showcase/factory render
oracles, J7 engine and CLI journeys. Include guarded block-size and swap
tests. B4 adds keyed and unkeyed host fixtures and native Windows checks.

## Status

Draft, 2026-12-14. Owner preapproved scope; integrator acceptance, numbering
and frozen-trait wiring pending.
