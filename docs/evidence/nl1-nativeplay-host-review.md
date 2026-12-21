# M2 and V8 · prepared instrument handoff

Independent review of `51f5a69` and `aecb222` on `b303d6c`.

**M2: accept the resident modulation path.** The active plan must admit
each enabled device. Playback prepares fresh patches for the captured
document and path off thread. It verifies them again after prefix replay;
the UI checks path as well as revision, and checks cancellation before
submission. A failed native verification requests a rebuild rather than
sending the queued seek to the previous graph. Taps transfer only after
the callback commits. Neither patch verification nor filesystem operations
run in `process_block`. This adds no work to the callback's command drain.

The earlier [rack](nl1-welcome-preflight-review.md), [follower](nl1-follower-review.md),
[insert](nl1-critique-and-modulation-review.md), [Forge offset](nl1-forge-global-review.md)
and [driver transition](nl1-snapshot-review.md) reviews cover the other
bindings and the exclusive generation change. Keep exact prefix replay
bounded to supported resident graphs and 600 seconds. The 512-link release
fixture measures a mean load, not guaranteed worst-case latency.

**V8: accept the stale verification fix.** `Verifier::poll` first drops a
divergent snapshot and its receiver. Equality after undo cannot resurrect
that job. A replacement waits for the worker to finish without joining from
the UI. A read already in progress can finish. Documents with no enabled
native slot skip the wait. The ordinary reader still needs a supported way
to select live instruments before the whole card is complete.

`nl1-nativeplay-04a2c8a03d`: formatting and strict Clippy passed; 105 Rust
tests passed, seven ignored. Desktop checks include bit-identical native
seek vs linear playback, missing and changed media, project-path change,
receipt-bound observers and superseding edits. See [Linux evidence](next-level-nl1-linux.md).
I did not access forbidden sources (§0.2).
