# 0.9.2 versioning and packaging reconciliation — draft plan

Status: Source review complete; see [integration decision](CR-draft-092-release.md).
Original Release Engineering proposal based on
task/092-integration `5662eda37c37b47389d687ea00e142af569a72c5`
(tree `682c79d214b90dd27da07749a8c383e1782fddd8`). No distribution.

## 1. Version bump surface (complete inventory at the base pin)

| location | current | 0.9.2 action |
|---|---|---|
| `Cargo.toml` `[workspace.package] version` | `0.9.1` | bump to `0.9.2` |
| `experimental/rune/Cargo.toml` | `0.9.1` | bump |
| `experimental/rune/src/studio/welcome.rs:521` label `0.9.1 · Rune` | UI-visible | bump label |
| `Cargo.lock` workspace crate entries | `0.9.1` | refresh mechanically (no manual edit) |
| `scripts/package-readme.md` title/body | `0.9.1` text | retitle 0.9.2, refresh feature summary |
| `scripts/package.ps1` comments | `0.9.1` text | refresh references |
| `docs/handoff/smoke_091_cli.py --expect-version` default `0.9.1` | checker | new 0.9.2 default or renamed checker copy; keep the 0.9.1 file byte-frozen for historical re-verification |

Historical records that must NOT be rewritten: `docs/changes/CR-draft-091-package.md`,
`docs/evidence/091-*.md`, `docs/handoff/check_091_assets.py` (they are the frozen 0.9.1
evidence chain; the 0.9.2 chain gets parallel `092` files).

## 2. Version semantics

- Workspace crates move in lockstep; the lockstep invariant is itself part of the audit
  (single grep surface, no stragglers).
- `rust-version = "1.95"` MSRV is unchanged; toolchain pin 1.100.1 unchanged.
- The `.rizz` container `FORMAT_VERSION` stays **1** — 0.9.2 introduces no container
  schema change. Migration machinery (`migrate.rs` v0→v1) is untouched.

## 3. Migration and rollback contract

- **Forward**: every 0.9.0/0.9.1 project opens unchanged in 0.9.2 (container v1, no
  migration step). Verification: reopen the frozen 0.9.1 evidence corpus projects.
- **Backward/rollback**: projects written by 0.9.2 must open in 0.9.1 unless they use
  features introduced in 0.9.2 — inventory of any new persisted fields required from
  the integrator diff (unknown-field preservation means additive fields degrade
  gracefully on downgrade; this is a container design property, verify not assume).
- User-facing rollback = reinstall 0.9.1 package; no project conversion either way.

## 4. Packaging reconciliation (isolated)

Existing machinery carries over unchanged: `scripts/package.ps1` (cargo-about notices
via `scripts/notices.hbs`, license gates for egui/symphonia/midir/midly, bundled-asset
license embedding, byte-reproducible READ-ME-FIRST rendering from pin revision/tree —
never wall-clock), `scripts/zip_package.py`, `scripts/cleanroom-check.ps1`.

Reconciliation checklist for 0.9.2:
1. Dependency drift audit since the 0.9.1 lockfile — `cargo deny check licenses` plus
   the runtime-vs-build-only inventory split (RE-SCOPE-09 method, 69/15 baseline).
2. Notice completeness re-verified against the actual shipped binary set (studio.exe
   is the primary frontend; cli + helper binaries per package.ps1 inventory).
3. Integrity: SHA256SUMS coverage of every shipped file; reproducibility proven by
   double-build byte comparison (0.9.1 established the method at 516/516).
4. Package readme refresh for R8/C1 feature content (recovery modal, remembered
   output, picker convergence) — text diff scoped, no structural change.

## 5. Verification gates before any candidate

- Stage R8 batch green at `05c1b29b` (in progress).
- Composition batch green at `5662eda37c` (queued).
- Version-bump branch compiles and the version label/checker agree.
- Windows packaging rehearsal on the exact pin (Windows Verification session),
  Linux audit in parallel (RE method from RC4: composition manifest, archive
  integrity, SHA256SUMS, byte-identical repack).

## 5a. Dependency delta facts (owner-measured at abd468f6, adopted)

- Workspace root lock unchanged; Rune lock 476 → 489 packages, zero removals,
  no source/checksum changes on common records; all 13 added archives SHA-256 matched.
- Sole new direct dependency: `midir = "=0.11.2"` (MIT). Archived license carries
  "Copyright (c) 2015 Patrick Reisert and the RtMidi contributors" — verified in the
  local crate cache; the notices template renders full per-crate license text, so the
  attribution will appear in generated notices.
- Gate additions implemented in `scripts/package.ps1` on this branch: `midir` crate row
  plus explicit `Patrick Reisert` attribution check; negative rejection test on a
  disposable copy is a packaging-rehearsal step (PowerShell-only, cannot run on Linux).
- Integrator approval request consumed: docs/changes/CR-draft-092-release.md at
  abd468f6 — this branch stages exactly that delta for review.

## 6. Explicitly out of scope

No distribution, no publication, no new features, no 0.9.1 convergence work,
no speculative reruns of unchanged greens.
