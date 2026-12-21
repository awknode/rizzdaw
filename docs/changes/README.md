# Contract change records

The public types and traits of `rizz-core` (SPEC §3 "Shared contracts") are
frozen at the git tag `contracts-v1`. After the freeze, any change to them
follows this procedure (SPEC §3.7).

## Procedure

1. **Builders** who need a contract change do not edit `rizz-core` public
   contracts. They write `docs/changes/CR-draft-<TASK-ID>.md` in their worktree,
   continue with a local stub, and mention the draft in their handoff under
   `CONTRACT CHANGE REQUESTS`.
2. **The integrator** (contract owner) reviews the draft. If accepted, it is
   renumbered to `docs/changes/CR-nnn.md` (three digits, sequential, never
   reused) and merged together with the contract change.
3. Only the integrator merges CRs. Every task affected by a CR is notified in
   its next handoff/prompt, and the listed checks are rerun on `main`.

## Required contents of a CR

Each `CR-nnn.md` must contain these sections:

- **Reason** — why the change is needed (link the task and requirement IDs).
- **Old behaviour** — the current contract (signatures, semantics).
- **New behaviour** — the proposed contract.
- **Affected crates and tasks** — e.g. `rizz-engine` (T-13), `rizz-ui` (T-15).
- **Compatibility impact** — source/serde/file-format impact; whether a
  persistence migration (R-FILE-04) is needed.
- **Checks to rerun** — at minimum `./scripts/check.ps1`, plus any crate or
  journey tests that exercise the changed contract.
- **Status** — draft | accepted | rejected, with date and approver.

## Index

| CR | Title | Status |
|---|---|---|
| CR-001 | Plugin host contract refinements (T-16) | accepted, implemented |
| CR-002 | Unknown-field passthrough on `Document` (T-12) | accepted, implemented by T-34 |
| CR-003 | Sound built-in device catalog | accepted for Inspire |
| CR-006 | Expanded VST3 host audio buses | accepted on Windows 0.8.3 |
| CR-007 | Production milestones T-171–178 | accepted on Windows 0.8.3 |
| CR-008 | Opt-in verified native WAV pages (T-185) | accepted for bounded experiments |
| CR-009 | Redacted selection and local gain approval (T-189) | accepted for opt-in Link preview |
| CR-010 | Full-mix resident audition (T-195) | accepted for opt-in desktop preview |
| CR-011 | Shared application clip gain (T-182) | accepted for core preview |
| CR-012 | Bounded main-only layout policy (T-179) | accepted for adapter development |
| [CR-013](CR-013.md) | Track modulation v1 (T-217) | accepted for NL1 implementation |
| [CR-014](CR-014.md) | Native track instrument slot (T-216) | accepted for NL1 implementation |
| [CR-015](CR-015.md) | Routing v2 and borrowed key input (T-225) | accepted for NL1 implementation |
| [CR-016](CR-016.md) | Eight native effect kinds (T-218) | accepted for NL1 implementation |
| [CR-017](CR-017.md) | Style pack inputs and seeded recipe generation (T-220) | accepted for NL1 implementation |
| [CR-018](CR-018.md) | Saved-copy listen and critique in the stdio bridge (T-288) | accepted for opt-in NL1 review |
