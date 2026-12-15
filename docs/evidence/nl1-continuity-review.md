# Independent static review · detached mixer and processor observers

## X9 · af75ab3..177583e — accept the slot hook

The compiler now passes the actual slot at clocked processor creation.
The default implementation forwards to the original factory method. The
desktop reader map binds new taps by DeviceId, so the order of equal-kind
filters no longer matters. The regression reverses two filters with a
follower, checks distinct cutoff readings, then checks carry on recompile.
Matching existing observers also requires a compatible configuration, kind
and available instance. Registration is off the callback. This verdict
does not cover wrappers that omit forwarding or fresh prepared graphs.

## W2 · 650cd21..021677f — accept with coverage follow-up

Bank traversal retains original indices and strip widgets and widths are
keyed by TrackId. Fold and resize are local view state. Rename keeps a
draft for one ID, cancels on changed original name or Escape and sends one
trimmed value on focus loss through `rename_mix_track` and `commit_mix`.
The existing strip gesture path remains shared. No blocking defect found
in the current same-order document projection.

`show_detached` checks only the lengths of `details` and `data.tracks`
before indexing both. If projections ever diverge, a strip could render
another track's controls. Check paired IDs or look up details by ID. The
1920 px interaction test covers geometry, not undo: add a rename/reorder
and single-undo interaction, including hiding the draft's owner by folding.

No UI tests rerun for this review. I did not access forbidden sources (§0.2).
