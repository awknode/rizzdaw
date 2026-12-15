# T-288 · Saved-copy listening and critique in the stdio bridge

**Status:** draft for integrator review, 2026-12-15. No activation in this draft.

## Reason

[A9](../next-level/a-agent.md)
needs measured feedback on a saved workshop copy so an agent can inspect,
plan and remeasure one reviewed fix. The bridge and its smoke tests are
integrator-owned. The local analysis CLI alone does not enforce the workshop
boundary for nested assets.

## Old behaviour

`rizz_style` lists bundled IDs. `rizz_analyze` measures an explicitly selected
workshop WAV. Neither runs a saved song through the mix engine. Desktop status
and transport do not grant permission to render a project.

## New behaviour

Add two read-only tools to `scripts/rizz-mcp.py` after workshop confinement
review. Examples of the proposed arguments:

```json
{"song":"Orchard/Answer.rizz","range":"3:4","track":"bass"}
```

`rizz_listen` takes a workshop `.rizz` song, optional inclusive `range`
(`FIRST:LAST`, positive complete bars) and optional unique `track`. Return
the internally pinned revision, tap, absolute sample bounds, grid, summary,
per-bar and per-beat readings, and bounded kick evidence. Keep the journey
band separate from the diagnostic band. Omit dense frame arrays.

```json
{"song":"Orchard/Answer.rizz","range":"1:4","style":"minimal"}
```

`rizz_critique` takes the same song and optional range plus a required
installed style ID. Use only trusted bundled style data, never a path or a
working-directory lookup controlled by the caller. Return findings and
proposed edits without running any edit. Keep `rizz_intents` out of discovery
until A8 provides its actual command and schema.

For both tools, require a validated immutable snapshot of the project and
all referenced media within the workshop. Reject external plugins (including
disabled slots), redirects, links, traversal, missing or changed assets,
ambiguous names and incomplete analysis. Recheck the saved revision and
dependencies before returning. No plugin load, native activation, live
session access, save or network operation. Respect the 30-second process
limit and 1 MiB JSON-RPC bound including both response representations.
Return a bounded public error, never partial metrics, raw paths or stderr.

## Affected crates and tasks

T-288/A9; A1–A5 reports; G6 discovery; `rizzdaw-cli` workshop admission;
`scripts/rizz-mcp.py` and `scripts/check-mcp.py`. See the [saved-copy
boundary](../parallel-core/agent.md) and `tools/test_workshop_review.py`.

## Compatibility impact

Additive stdio discovery. Existing v1 pairing, permissions, action revisions,
saved formats, and `rizz-core` interfaces are unchanged. No migration.

## Checks to rerun

- `python3 -B tools/test_workshop_review.py` and real-CLI workshop tests:
  stale revision, out-of-root nested media, link/reparse and late replacement,
  non-finite input, oversized reports and cancellation.
- `python3 -B scripts/check-mcp.py --cli <release-cli>` in both permission
  modes. Check typed discovery, post-fader vs master, range boundaries,
  style ID rejection, stale suggestion rejection and unchanged files.
- `cargo test --locked -p rizzdaw-cli` and `./scripts/check.ps1`.
