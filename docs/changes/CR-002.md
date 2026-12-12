# CR-draft-T-12 — Unknown-field passthrough storage on `Document`

Status: draft (T-12). Integrator decision T-12/1 approved the persist-side
workaround below for Wave 1; this draft proposes the long-term core field.

## Reason

R-FILE-04 requires unknown JSON fields at a known schema version to survive a
re-save ("newer files survive older apps"). `rizz_core::Document` has no place
to hold opaque data, so `rizz-persist` keeps it in a side structure
(`rizz_persist::Extensions`) keyed by entity ID that the app must carry next
to every document snapshot and pass back to the save functions
(`save_atomic`, `save_in_background`, `write_autosave`, `collect_and_save`).
Forgetting to pass it silently drops data; undo snapshots do not include it.

## Old behaviour

- `Document`, `Track`, `Clip`, `DeviceSlot`, `MediaRef`, `MasterBus` carry
  only modelled fields.
- `rizz-persist` returns `LoadedProject { document, extensions, read_only, .. }`;
  callers hold `Extensions` separately. Entries for deleted entities are
  ignored on save. `Extensions::newer_schema` makes saving refuse
  (`PersistError::ReadOnly`) for newer-schema files.

## New behaviour (proposed)

Add an opaque, cheaply clonable passthrough value to each persisted node:

```rust
/// Opaque persisted data this build does not interpret (R-FILE-04).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passthrough(Option<Arc<str>>); // canonical JSON text of an object
```

with `pub fn passthrough(&self) -> &Passthrough` and
`with_passthrough(self, Passthrough) -> Self` on `Document`, `Track`, `Clip`,
`DeviceSlot`, `MediaRef`, `MasterBus`. Edit commands copy it with the entity
(duplicate/paste copy it; split copies it to both halves). Keeping it as JSON
text avoids a `serde_json` dependency in `rizz-core`.

`rizz-persist` would then map `Extensions` into these fields and drop the side
structure (or keep it only for `newer_schema`, which could become
`Document::read_only_reason`).

## Affected crates and tasks

- `rizz-core` (T-02 contracts, T-17 edit commands: copy passthrough on duplicate/split).
- `rizz-persist` (T-12): mapping changes; public API loses the `Extensions` parameter.
- `apps/rizzdaw` (T-22), `apps/rizzdaw-cli` (T-24): simpler save wiring.

## Compatibility impact

No file-format change and no migration: the JSON stays identical. Source
change for callers of the `rizz-persist` save API. `Document` equality would
include passthrough data (desired: the verified save compares it).

## Checks to rerun

`./scripts/check.ps1`; `cargo test -p rizz-persist --features fault-injection`
(unknown-field preservation, proptest round trip); `cargo test -p rizz-core`.
