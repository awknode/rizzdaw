# T-195 · Link recovery fixture · Linux

Review follow-up to `6b45ef5`. The [fixture](../../tools/test_link_recovery.py) models one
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
  selection reported generation 44. The previously admitted generation-42
  proposal retained a `stale` receipt. A fresh generation-42 submission at
  generation 44 returned a `stale` error, recorded no intent or receipt, and
  yielded `not_found` on explicit lookup. Neither path retried or rebased.
- A proposal admitted at second 30 remained pending at age 119 and expired
  at age 120. Identical replay at age 119 did not extend review. After expiry,
  identical replay returned `expired`, and changing the gain with the same ID
  returned `id_conflict`. The original expired receipt remained available.
  Admission at second 1,750 capped review at the pairing deadline of 1,800;
  the last lookup at 1,799 succeeded and the next at 1,800 was blocked locally.
- Pair replacement even with an unchanged epoch, epoch change, expiry at
  second 1,800 (still available at 1,799), and loss of `clip_gain.v1` each
  emptied discovery and blocked all three actions. Each action was tried
  first from a cached catalog. Restoring inputs did not revive the launch.
  Capability loss during reply delivery also discarded the pending result.
- With the local pin unchanged, simulated authenticated `proposals_denied`
  and `wrong_epoch` replies each revoked discovery and all three actions for
  the rest of the launch. `busy` left discovery intact. Only an explicit
  second lookup recovered the pending receipt.
- An applied receipt identified document generation 43. Each audio value
  (`pending`, `submitted`, `rebuild_failed`, `unconfirmed`) was preserved
  exactly, without asserting engine adoption or playback.

## Checks and limits

- `python3 -B --version` → Python 3.13.5.
- Red: `python3 -B tools/test_link_recovery.py -v` after changing the tests
  against the `6b45ef5` model → exit 1, 11 tests, 6 failures and 1 error.
  The old model mishandled both stale paths, ignored the three error inputs,
  kept review pending at age 120 and lacked a per-proposal deadline.
- Green: `python3 -B tools/test_link_recovery.py -v` after fixing the model
  → exit 0, all 11 tests passed.

These are model results only. No network, credentials, pairing files,
framing, production bridge, desktop or audio engine were exercised. The
fixture assumes session changes are observable; detecting them in a live
integration remains unverified. No Cargo, workspace or Windows gates ran.
