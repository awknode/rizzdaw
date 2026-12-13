# T-170 · 0.7.1 VST3 hosting

**Status: Proposed — needs integrator acceptance.** Target 0.7.1, independent
of the Windows 0.7.0 build. R-P4-01, R-PLUG-01..06, R-RT-01, R-FILE-04.

## Reason

The existing processor checkout, instrument event list, scanner and opaque
state slots can host a second native format. Bindings and dynamic loading
need pinned dependencies; plugin identities must remain unambiguous.

## Old behaviour

The sole `PluginFormatId` and plugin device variant are `Clap`. Effects,
live instruments and print workers instantiate CLAP only.

## New behaviour

Use Rust `vst3` 0.3.0 (MIT OR Apache-2.0), its `com-scrape-types` dependency
and already-resolved `libloading` 0.8.9 (ISC). Request integrator adoption
of Cargo's generated lock delta and workspace version 0.7.1 at release cut.
Keep the frozen public Rust contracts unchanged in this prototype. Dispatch
VST3 through the existing plugin slot with a reserved `vst3:` + 32 hex
class ID and verify the scanned module kind before loading. Store component
and optional controller bytes separately in a bounded opaque state envelope.

## Compatibility impact

No project schema bump or conversion of CLAP state. Previous builds see an
unavailable device and can retain the opaque state. An existing CLAP plugin
using the reserved identifier format must not be mistaken for a VST3 module.
Review reserving that namespace versus a new format enum and wire variant
before acceptance. Keep original projects for downgrade. A missing external
instrument is not equivalent to rendering it; retain printed audio.

## Affected crates and tasks

T-165..170: plugin scan/cache, CLAP host service, GUI, CLI and test fixture.
Integrator owns dependency resolution, workspace version and release notices.

## Checks to rerun

`scripts/check.ps1`, persistence fault injection, GUI journeys, scanner
isolation, CLAP regression fixtures and the VST3 fixture on Linux and native
Windows. Exercise editor resize/close, restart, latency, save/reopen, missing
modules, instrument trust, live MIDI and offline renders with installed plugins.
