# Independent static review · A5 and B6

Inspected frozen objects via `git show`; test statements below describe
source coverage. Lead reports 42 CLI checks passed; not rerun for this review.

## A5 · 20bada3 — accept fixes for 722b094

Wobble now uses the resolved bass tap's per-bar evidence, with a diagnostic
on absent measurements. Tests put the master and bass in disagreement in
both directions. Suggestions use the actual v2 duck source and amount,
avoid replacing another key, and reject saturated or wrong-direction
changes after rounding. `route_is_valid` admits only route actions and calls
the batch step on the measured snapshot, including graph validation. Tests
cover feedback and existing levels. No blocker found in the reviewed delta.

## B6 · 8e067b8, 7c0d3f0, 4367321 — request changes

`views/mixer/sends.rs` still iterates `0..=visible`. With three sends and
`expanded=false`, `Strip::visible` returns 2, but index 2 is occupied and
passes the `old.is_none()` guard. Three rows appear plus a misleading +1.
Stop at `visible` unless appending to a fully visible list below capacity.
Check actual rendered knob counts at 3 and 8, before and after expanding.

The other earlier issue is addressed: the duck draft is local while dragging
and is emitted on release, like send levels. The session checks generation
and current projected identity before committing through native undo. Key
retargets preserve tap; new keys default post. Native picker coverage selects
the button by role to distinguish the detector control. Canvas projects key
edges separately, dashed, with pre/post send markers and inspector text.
Retain a multi-frame duck drag undo test alongside the intent tests. The
separate key meter is outside this review.

I did not access forbidden sources (§0.2).
