# CR-draft: portable Forge wavetable recipe identity

## Reason

Forge session state must prove that a restored patch uses the same wavetable
recipe revision that authored it. Current patch state stores exact recipe
names, but a future semantic change to a recipe could reuse that name. The
worker-computed `Bank::fingerprint()` cannot become the portable session
identity: recipe frames are generated through `rustfft` with CPU/backend-
dependent rounding, so identical source recipes can produce different bits on
different machines.

This blocks the M2 “complete session state restoration” claim for independently
distributed Forge plugins and affects the shared native instrument, VST3 and
future CLAP adapter.

## Old behaviour

- `rizz-dsp::forge::recipes::Recipe` exposes `name`, `description`, `family`
  and private catalog colour; generated frames are the runtime artifact.
- `rizz-engine::forge_node::Bank::fingerprint()` hashes generated frame content
  once on the worker. It is a useful local cache identity, not a portable file
  format or cross-machine version contract.
- Forge patch JSON stores table names in `set` (for example `"osc1.table"`),
  with no recipe catalog or per-recipe semantic revision.
- No public contract defines whether restored state must reject, migrate or
  approximately accept a recipe whose semantics changed.

## New behaviour

Add an integrator-owned, deterministic recipe identity contract independent of
generated sample bits:

1. Every canonical recipe has a stable `name` plus explicit integer
   `revision`. The revision starts at `1` for the current catalog.
2. Any change to recipe mathematics, harmonic count, phase behavior, seeds,
   normalization, mip generation or meaning of the morph position must increment
   that recipe's revision. Editorial description-only changes do not.
3. The catalog has a schema/version constant describing the identity format
   itself. The constant is not a substitute for per-recipe revisions.
4. Public read-only identity data is available without generating frames,
   preferably as a compact value such as:
   - `name: &'static str`
   - `family: Family`
   - `revision: u32`
   - `catalog_version: u32`
5. Patch/session state may record the exact identities for every referenced
   table. Restoration compares names and revisions before binding:
   - exact match: canonical restore;
   - missing identity from an older file: legacy migration path with explicit
     compatibility classification;
   - known different revision: migrate only through an owner-approved semantic
     mapping, otherwise restore as non-parity/compatibility state rather than
     claiming exact sonic restoration;
   - unknown recipe: reject as today.
6. `Bank::fingerprint()` remains a worker-local generated-content diagnostic
   and is documented as non-portable. It is not serialized as the identity.

The exact Rust type names and module placement are integrator decisions. The
important contract is stable source-level identity, not generated-frame bits.

## Affected crates and tasks

- `rizz-dsp` — recipe catalog metadata and identity contract.
- `rizz-engine` — patch binding/restoration validation and any migration hook.
- `plugins/forge-vst3` — session-state encode/decode and parity evidence.
- future `plugins/forge-clap` — same shared state contract.
- native Forge persistence/editor owners — shared migration/classification UX.

## Compatibility impact

This is an additive contract for newly written state. Older state that only
contains table names needs an explicit legacy classification. No generated
audio, voice allocation or DSP behavior should change when the identity feature
is introduced by itself.

A persistence migration may be needed if native `.rizz` or preset files embed
Forge patch JSON. That migration should write current revisions for known exact
matches, but must not claim compatibility for unknown or already-modified user
recipes without owner review.

## Checks to rerun

- `./scripts/check.ps1` on the integrator branch.
- `cargo test --locked -p rizz-dsp -p rizz-engine`.
- `cd plugins/forge-vst3 && FORGE_PLUGINVAL=/path/to/pluginval cargo test --locked`.
- Plugin state restore tests covering exact identity, missing legacy identity,
  unknown recipe, changed revision and rejected malformed revisions.
- Native patch/preset round-trip tests once native persistence adopts the field.
- The bitwise parity matrix must remain unchanged when no recipe semantics
  change.

## Status

draft — prepared by the Forge Plugin agent, awaiting integrator/owner review.
