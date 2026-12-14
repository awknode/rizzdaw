# T-182 · shared application clip gain

**Status** — draft, 2026-12-14. Integrator review and approval pending.

**Reason** — [A1](../parallel-core/agent.md), R-DOC-01/02. File edits and
desktop controls need a common validated, reviewable absolute gain operation.

**Old behaviour** — the CLI called `Clip::with_gain_db` directly on a copy;
desktop controls emitted `EditCommand::SetClipGain` and skipped equal values.

**New behaviour** — application library `rizzdaw_cli::clip_gain::ClipGain`:
`plan(&Track, ClipId, Db) -> Result<Self, String>` checks track freeze,
membership and the v1 request domain (`MIN_DB` −120 through `MAX_DB` +24,
`UNIT` dB, or `Db::NEG_INF`, wire `SILENCE` = `"-inf"`). Review via
`track()`, `clip()`, `before()`, `after()`. On this same snapshot, `command()`
returns `Option<EditCommand>`; skip `None`. Callers enforce read-only,
revision/session policy, batching, undo and publication. A descriptor is
neither write authority nor a receipt for delayed application.

**Affected crates and tasks** — T-182 `rizzdaw-cli` library and binary;
desktop `rizzdaw` wiring owned by the integrator. No change to `rizz-core`.

**Compatibility impact** — additive application API; v1 recipes, schemas,
file readers, Link and MCP capabilities unchanged. No migration. Existing
levels below −120 remain readable. Scope the request floor to shared controls;
review the desktop control range before adopting it for other input paths.

**Checks to rerun** — `cargo test --locked -p rizzdaw-cli -p rizzdaw -p rizz-ui`,
desktop gain → undo → redo → save/reopen on the [parity rows](../evidence/T-182-linux.md),
MCP smoke, `./scripts/check.ps1`.
