# T-217 · Track modulation v1

## Reason
M0 needs a portable way to move native controls without baking modulation
into recorded lanes (SPEC §§3.1–3.3, 3.7; R-RT-01/02, R-FILE-04).

## Old behaviour
Track passthrough carries unknown JSON. Flow drives effect parameters in
plain units. Rack macros are static; no track modulation graph exists.

## New behaviour
Reserve `org.rizzdaw.modulators` v1 per track per the [schema](../schema/modulators.schema.json)
and [execution contract](../modulation-design.md). Compile up to eight
sources with eight local targets each. Validate follower dependencies with
audio routing. Add offsets in normalized space before taper and smoothing.
Pass Forge the exact plain base and unclamped f64 track sum per target/sample.
Forge combines internal routes before the only clamp, taper and destination
smoothing; preserve exact base on cancellation. No voice-to-global LFO links.

## Affected crates and tasks
`rizz-dsp` (V0/V4/M1/M7), `rizz-engine` (M2/M3 and integrator plan/render
wiring), Forge, `rizzdaw`, `rizz-ui`, `rizzdaw-cli` (M4–M6), `rizz-persist`
(passthrough verification).

## Compatibility impact
Additive track extension; no public Rust signature, root serde schema,
container version or migration change. Old readers retain data without
playback. Preserve opaque versions and unresolved assignments per CR-002.

## Checks to rerun
`./scripts/check.ps1`, `cargo test --locked -p rizz-persist --features fault-injection`,
all example round trips, M1/M2 tests including RT safety, routing_time and
transport, legacy render parity, M5 plan/apply/reopen and NL1 J1–J3.

## Status
Draft · 2026-12-14 · owner pre-approved scope; integrator approval pending.
