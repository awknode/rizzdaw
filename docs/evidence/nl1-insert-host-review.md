# X1 / X4 · independent host review

Reviewed `dfb0f2e..aa80b96` using `git diff`, `git show`, and the plan,
automation and routing contracts. `git diff dfb0f2e..aa80b96 --check` passed.
Static review accepts the host wiring. Combined runtime verification of the
corrected fixtures is a separate gate.

- **X1** (`8bcbfda`): the normal factory and the public descriptor lookup use
  the reviewed Squash implementation. No new render dispatch or keyed-input
  claim. The compiled mid-solo measurements exercise both gain directions at
  600 Hz with independent −32 and −19.5 dBFS expectations, 0.5 dB tolerance.
- **X4** (`d077fd7`): the regular factory refuses clockless construction.
  `Effect::requires_time`, `new`, `processor` and `process_at` agree. The
  plan pays for tempo history and `automation::clocked` splits on actual
  discontinuities, including wraps within a buffer, even without automation.
  `key::supports_key` excludes Auto Filter, so the keyed detector branch cannot
  bypass this clock. Pink-noise detection measures 1/8 at 140 BPM against
  280/60 Hz (±3%). The 720-tick loop checks a non-integral 1.5 cycles.
- **Fixtures** (`aa80b96`): the source spans now cover the full declared
  clips, with empty-warning, latency, channel and partition assertions intact.
  `common::render` guards the renderer against real-time allocations. The
  tests cover 64, 256, 480, 512 and 4096 frames.

M7 structural pattern routing and the X9 editors are outside this review.
I did not access forbidden sources (§0.2).
