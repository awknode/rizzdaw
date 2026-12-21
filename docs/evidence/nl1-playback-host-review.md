# Linux host review · 6c17633

## X9 · accept

The five editor paths and factory chains are present. `sound.md` links the
five sections of `sound-bass.md`. `nl1-panels-d5002ecdd9.log` passed chain
settings and the 12-distinct-path minimum. `nl1-welcome-2286af40a0.log`
passed all five view checks and four observer tests, including the stopped
state, owner-specific Crush seed and an actual clocked processing call.

[The earlier identity hold](nl1-clocked-identity-review.md) is resolved by
`177583e`, independently [reviewed](nl1-continuity-review.md). I checked
the remaining wrapper and replay paths. `0ba7c41` forwards the slot-aware
hook. In `3ee7678`, a fresh worker owns its own factory and initial readings.
The old active taps survive until a successful receipt. Private warmup samples
are drained before submission; a dropped or rejected job never installs the
taps. The UI moves the new plan and its observers together. Both the follower
reorder and the prepared-observer tests passed in the continuity run.

## M2 and V8 · accept only the tested subset

`PlaybackReceipt` arbitrates pending cancellation vs. install with a single
atomic state change. The engine checks the holding slot before popping;
rejected graphs still go to retirement. The control thread settles the
receipt before a fast edit. The callback receives a warmed, claimed plan and
never takes the observer map or the worker's channel. `3ee7678` retains a
pending play when a later scrub replaces the seek position. The gate remains
limited to the supported resident graph, with a 600-second prefix bound.

`645c7af` rejects a frozen or mixed source before conversion. `0ba7c41`
verifies the old snapshot first, keeps wrapper identity and metadata, rejects
nesting the backing inside the score and builds a fresh candidate. Validation
and re-verification precede returning that document. This review covers
self-contained instruments only. Production save, external inputs, freeze
and live reader enablement still require their own evidence.

## U3 · registry and help review

The 600 ms timer follows the device, parameter and viewport. A blocked
context, focused text editor or popup suppresses help. F1 uses an unmodified
key on a current-frame target. All 16 embedded guide anchors resolve to
Markdown headings; I checked them against this tree. Registry coverage,
timing, anchor and blocked-F1 tests passed in the welcome log. Future
instrument controls will need to register their own keys when added.

Static review and examination of the named Linux logs. No Windows run.
I did not access forbidden sources (§0.2).
