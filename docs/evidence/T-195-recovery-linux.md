# T-195 · Link recovery fixture · Linux

Base `29eee54`. The [fixture](../../tools/test_link_recovery.py) models one
already-negotiated launch under [CR-009](../changes/CR-009.md) and the
[T-195 draft](../changes/CR-draft-T-195.md). Pairing identity, editor epoch,
operation and target are synthetic UUIDs. Time and capability changes are
explicit inputs to an in-memory session.

## Observations

- The fake desktop retained a −3 dB proposal at generation 42 before delivery
  raised `InterruptedError`. The caller returned `Unknown` with the original
  epoch and operation ID. Losing the first explicit lookup also returned
  `Unknown`; the next explicit lookup recovered `pending`. The dispatch log,
  recorded before deduplication, contained one proposal and two lookups.
- A wrong request epoch stopped before dispatch. A reply for another epoch
  or operation left the outcome unknown. After a simulated edit and undo,
  selection reported generation 44. Both recovery of the stale intent and a
  separate stale submission preserved generation 42 without a retry or rebase.
- Pair replacement even with an unchanged epoch, epoch change, expiry at
  second 1,800 (still available at 1,799), and loss of `clip_gain.v1` each
  emptied discovery and blocked all three actions. Each action was tried
  first from a cached catalog. Restoring inputs did not revive the launch.
  Capability loss during reply delivery also discarded the pending result.
- An applied receipt identified document generation 43. Each audio value
  (`pending`, `submitted`, `rebuild_failed`, `unconfirmed`) was preserved
  exactly, without asserting engine adoption or playback.

## Checks and limits

- `python3 -B --version` → Python 3.13.5.
- `python3 -B tools/test_link_recovery.py -v` → 7 tests passed.

These are model results only. No network, credentials, pairing files,
framing, production bridge, desktop or audio engine were exercised. The
fixture assumes session changes are observable; detecting them in a live
integration remains unverified. No Cargo, workspace or Windows gates ran.
