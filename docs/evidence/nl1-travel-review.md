# Travel preflight — independent static review at ebcc276

- **36f9554**: snapshot writer restricts admission to the captured track and
  exact modeled slot, then verifies against the output location. Unmodeled
  data is not promoted by the save. Recovery removes relative backing paths;
  embedded pattern references survive pruning. Ordinary saves verify during
  serialization/reopen but cannot lock media against a later external change.
- **97411a2**: candidate detection checks structural fields rather than labels;
  malformed candidates fail closed. The recursive unique-key visitor catches
  escaped duplicate keys before Value conversion. Comparing the decoded slot
  with its original value rejects unknown fields that would otherwise be lost.
- **13dff73**: only enabled modeled slots trigger asynchronous verification.
  Acceptance checks document equality and project path; the factory consumes
  a verified patch by device and owner. A disconnected worker yields an empty
  set for compatibility playback. Stop can still be forwarded during a scan.
  **Lifetime follow-up:** the spawn handle is dropped. An obsolete scan can
  delay the next native document; switching to a non-native one can leave the
  old document and eventual result retained until the next poll or session
  drop. Session drop disconnects the receiver but does not cancel or join the
  disk worker. Owned inputs prevent a dangling borrow; this is not a bounded
  shutdown guarantee. Consider draining completed jobs on idle and adding
  cancellation between tracks if large projects expose retention.

No blocking data-loss finding in these diffs. No runtime verification claimed
for the reviewed code. I did not access forbidden sources (§0.2).
