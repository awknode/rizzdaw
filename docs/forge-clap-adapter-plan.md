# Forge CLAP adapter feasibility and implementation plan

Status: M6 planning complete; the M6.1 host-neutral runtime extraction is
implemented in the Forge plugin branch and is undergoing final validation.
CLAP implementation has not started. This document is a plan, not compatibility
evidence.

## Feasibility decision

A CLAP adapter is feasible without weakening the single-Forge rule. The same
canonical `rizz-dsp`/`rizz-engine` runtime used by the native instrument and
VST3 can be hosted in a thin `clack-plugin` adapter. `clack-plugin` and
`clack-extensions` are already approved and pinned at `=0.2.0` for RizzDAW's
CLAP test plugin, are MIT OR Apache-2.0, and require no proprietary SDK.

CLAP is not a replacement for VST3 distribution: host coverage differs, and
RizzDAW's own host support must be validated independently. The correct product
shape is two thin format adapters over one runtime.

## Required architecture

Do not copy the VST3 adapter into a CLAP crate. The VST3 adapter currently
contains host-neutral machinery that CLAP also needs:

- canonical patch binding/expansion and self-contained session-state encoding;
- prepared render/parameter generations;
- wait-free block-boundary publication and retirement off the audio callback;
- note-ID/lane routing and momentary performance actions;
- host transport anchoring and deterministic live automation control input;
- parameter identity, conversion, formatting and immutable factory-preset data.

Before the CLAP audio adapter is implemented, the host-neutral adapter runtime
must live in shared ownership. That extraction now exists as
`rizz-engine::forge_live`; it reuses canonical `ForgeNode` and does not alter
DSP or voice rendering. VST3 consumes the extraction first. CLAP is added only
after the post-extraction VST3 bitwise parity suite remains green. This is the
main architectural gate for M6. `docs/changes/CR-draft-forge-live-runtime.md`
records the approved contract.

## Proposed crate and dependencies

Create an isolated `plugins/forge-clap` workspace, mirroring the VST3 layout:

- path dependencies on canonical `rizz-core`, `rizz-dsp` and `rizz-engine`;
- `clack-plugin = "=0.2.0"`;
- `clack-extensions = "=0.2.0"` with plugin-side `audio-ports`, `note-ports`,
  `params`, `state`, `latency`, `tail`, and later preset-discovery/GUI features
  only when used;
- no dependency added to the native DAW unless the host itself needs it;
- MIT OR Apache-2.0 crate metadata and generated third-party notices in release
  artifacts.

Use plugin ID `org.rizzdaw.forge` unless the owner chooses a different final
reverse-DNS identity. The CLAP descriptor is an instrument with stereo main
output, one CLAP-note input port, zero latency, and dynamic tail.

## Format mapping contract

`docs/forge-parameter-id-mapping.md` is the proposed canonical-key/VST3/CLAP
parameter identity and interpolation boundary. It must be frozen before any
extraction.

| Shared/VST3 concept | CLAP mapping | Gate |
|---|---|---|
| stereo output bus | one main stereo output port | host probes port count/type/flags |
| live MIDI notes | CLAP note dialect on one input note port | overlapping note IDs and release tails bit-match shared runtime |
| VST3 note IDs | CLAP note IDs where supplied, including wildcard/unknown-ID behavior defined explicitly; otherwise adapter lane assignment with no fallback collisions | overlapping same-key notes remain independent and wildcard/unknown IDs are traced separately |
| sample-offset interpolated VST3 parameter queues | CLAP parameter value events as discrete sample-offset values; do not assume identical interpolation | dense, block-edge, same-offset and irregular-block traces before extraction |
| wheel/pressure/bend controls | CLAP note expression where appropriate plus plain parameters for global controls | explicit contract decision before implementation |
| sustain/all-notes-off/panic | host input semantics remain adapter controls; CLAP `NOTE_END` is plugin-to-host voice retirement notification, not host sustain; use choke semantics only for hard retirement | choke, sustain-release and all-notes-off versus panic tests separately |
| `projectTimeSamples` | `transport.song_pos_seconds` converted at the actual sample rate | sample-exact anchor tests |
| `projectTimeMusic` | `transport.song_pos_beats` using CLAP timeline semantics | tempo-change, loopback and half-tick parity against the shared anchor contract |
| factory program list | CLAP preset discovery or nonautomatable stepped parameter; do not silently reuse VST3 program-change semantics | owner/interface decision |
| component state | CLAP state extension with the same self-contained patch JSON and schema/version identity as the shared state contract | invalid/truncated/future-state rejection and exact restore |
| editor | shared Forge editor through CLAP GUI after the shared visual editor exists | no duplicate plugin-specific editor |

Stable numeric parameter IDs can intentionally match the VST3 host IDs because
both formats expose `u32` IDs. That does not make semantics identical: each
adapter still documents which parameters are automatable, read-only, stepped,
momentary or structural.

## Implementation slices

1. **M6.0 — contract freeze.** Record final plugin ID, feature flags, canonical
   key/VST3/CLAP parameter ID table, note-expression mapping, transport
   interpretation and state magic. Include the shared-runtime extraction CR.
   Plugin-owned golden VST3 adapter traces and retirement counters now exist in
   the harness for lane allocation/reuse/choke, generation publication/
   retirement, same-offset ordering, parameter queue interpolation,
   sustain-release, wildcard/unknown note IDs, block-scoped transport flags and
   seek/loopback positions. Before extraction, rerun them unchanged on the
   exact pre/post-refactor baselines. This characterization creates no new
   crate, no parallel DSP implementation and no RC3 dependency.
2. **M6.1 — extraction.** Move host-neutral prepared-generation/state/parameter
   machinery out of the VST3 crate without behavior changes, reusing
   `ForgeNode` and the original 960 PPQ musical tick contract. Gate: existing
   VST3 pluginval/bitwise suite and golden traces remain green.
3. **M6.2 — loadable shell.** Build `Forge.clap`, export entry/factory, expose
   audio/note/params/state extensions, and scan/instantiate through an actual
   CLAP host harness. Compilation alone is not evidence.
4. **M6.3 — genuine audio.** Render live CLAP notes through the canonical
   runtime and compare bitwise with the same shared references and block-size
   matrix used for VST3.
5. **M6.4 — automation/transport/state.** Implement sample-accurate parameters,
   performance controls, transport anchoring, state round-trip, patch
   replacement and generation-concurrency interleavings.
6. **M6.5 — host validation.** Validate in RizzDAW's CLAP host and at least one
   independent host or validator on Windows and Linux. Record actual binary
   hashes, command lines, host versions and failures separately from compiled
   coverage.
7. **M6.6 — packaging.** Extend package assembly for single-file `.clap`
   artifacts and platform install documentation; include dependency notices and
   never mark unsigned/macOS artifacts as release-ready.

## Non-goals and risks

- No second synth, voice allocator, preset representation, parameter registry,
  rendering engine or pre-extraction crate scaffold.
- No CLAP GUI before the shared professional Forge editor exists.
- No claim of host compatibility from scanning, compilation or unit-only calls.
- CLAP note-expression semantics and preset discovery are the largest format
  mismatches; both need explicit owner/interface decisions before public API
  freeze.
- `clack` 0.2.0 API coverage must be verified against the exact pinned crate;
  do not design from upstream documentation alone.

## Minimum acceptance evidence

M6 is complete only when all are true:

- the shared-runtime extraction landed without VST3 parity regression;
- the actual compiled `.clap` renders canonical Forge audio from live CLAP note
  events in a host harness;
- bitwise native/VST3/CLAP parity covers the same representative factory,
  key/velocity, dense automation, transport, block-size and state matrix;
- audio-thread allocation guards and generation-concurrency tests pass;
- independent host evidence is recorded for Windows and Linux;
- release packaging contains validated binaries, hashes, licenses and generated
  dependency notices.
