# 0.9.2 Desktop — version and packaging approval request

**Reason:** Make the 0.9.2 Desktop build independently identifiable and reproducible. See [the release manifest](../release-092/README.md), gates 5–7.

**Old behaviour:** The integrated source still declares 0.9.1. Its inherited packaging templates identify the prior release. The historical candidate is a read-only baseline.

**New behaviour:** Request integrator approval for the minimal 0.9.2 workspace and Rune package versions, corresponding lockfile version entries, package labels, and accurate first-run text in the integrator-owned templates. Preserve the two locked build roots, deterministic provenance, separate notices and fail-closed packaging. No dependency refresh, new public API or toolchain change requested.

**Affected crates and tasks:** Workspace version inheritors, `rizzdaw-rune`, Windows Integrator and Release Engineering. Stage the approved delta separately for review before adoption on `task/092-integration`.

**Notice coverage:** The existing `scripts/package.ps1` gate checks `clipboard-win` and `error-code` in `THIRD_PARTY_LICENSES_RUNE.md`. Also require the `midir 0.11.2` row and its MIT grant and copyright for the newly incorporated MIDI I/O path. Confirm a missing row or missing attribution is rejected on a disposable copy. A checksum check on the crate cache cannot establish notice coverage in the ZIP.

**Compatibility impact:** No change to project schema, preset encoding or public contracts; no persistence migration for the version bump itself. Use verified copies to test earlier projects and rollback with original media intact.

**Checks to rerun:** `scripts/check.ps1`, persistence fault injection, locked Rune build/tests, both dependency and notice checks, clean installation, CLI and Studio versions, relaunch, migration/rollback, isolated repeated packaging and SHA-256 comparison.

**Status:** Draft, 2026-12-21. Awaiting integrator review.
