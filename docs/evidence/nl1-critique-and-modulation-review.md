# Independent static review · critique and insert modulation

Inspected frozen source and tests with git show/diff. The reported Studio
batch predates the formatting fix; this review did not execute those tests.

## A5 · 2f5fd17..f5610d1 — request changes

The revised section checks resolve unique normalized roles and aliases,
request separate processed track taps, intersect the measured bars and use
absolute half-open frame ranges. Ambiguous/missing roles and unavailable taps
produce diagnostics. Energy is a hint, not a fabricated loudness threshold.
Project hashes bracket measurement. Slug resolution checks repository,
executable ancestors and working directory; tests exercise `minimal`, explicit
paths, unsafe names and symlink components. The CLI suite now includes real
wave fixtures, a complete golden, broad-target clean case and planning emitted
snippets. A7 remains explicitly unavailable.

* In `critique.rs` around 1091, the bass wobble ratio still uses master
  `per_bar` after resolving the bass track. A steady bass plus a loud pulsing
  lead can pass as bass wobble. Use the resolved bass tap for this finding,
  handle failed taps, and regress both directions with unrelated master motion.
* `sidechain_fix` takes the current duck amount from the **pack**, without
  checking actual routing. A project already ducking more deeply can receive
  a weaker setting for a low dip. If Bass already feeds Kick via a key, adding
  Kick → Bass can form a cycle. Validate candidate edits against the measured
  document before emitting a ready-to-plan snippet; use a diagnostic when
  impossible. UUID targeting and the restricted single-action mix hints are
  improvements but planning the fixture snippets alone misses these cases.

## M2 · 06b1482..69421c9 — accept scoped insert/clock slice

Preparation checks actual descriptor identity and availability; absent live
destinations retain the unmodulated path. History is admitted as maximum
arrival plus max block, capped at 65,536 samples per source and 64 MiB total.
At sample i the lookup uses arrival + N − 1 − i and checks the delayed
transport stamp. The last arrival plus maximum suffix fits exactly. Positions
are pushed before insert processing, even across wraps. Flow supplies the
fresh base before offsets; manual parameters remain untouched. Clocked
processing switches to single samples for modulation and skips PDC padding.

Matching track/source history transfers by swap or bounded suffix copy;
resets invalidate rings. No callback allocation or ownership drop found in
this delta. Tests cover delayed summation, loop/swap continuity, real filter
output, dormant targets and guarded load. Add exact history budget failure
and resized-ring tests; profile worst-case copy/reset time before broadening
admission. Followers, Forge, rack and prepared seeks excluded from verdict.

I did not access forbidden sources (§0.2).
