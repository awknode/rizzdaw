# Shelf review at 4fa5dc6

Independent static review of the requested diffs. No blocking finding within
these scopes. No profiling, device or beat-probe execution claimed.

- **2dcaa80**: the three installed full mixes use explicit paths, avoiding
  ambiguous starter matches. Discovery is gated on the chooser. The Signal
  Hill test checks the opened filename and tour transition. It depends on
  packaging the factory examples.
- **69c0714**: separates the one-beat rate measurement onto the C1 square
  whose odd partials are about 65 Hz apart. The wide saw and 16-copy cases
  remain, but retiming evidence from the square cannot establish wide-sweep
  beat accuracy. Lead owns execution.
- **2810c0e**: matched insert baseline, guarded warmup and timed block loops,
  device availability, non-silence, finite output and changed samples make
  the Filter and 512-route comparison meaningful. Mean release cost at
  64/256/480 frames does not bound worst callback latency.
- **57f162d, 5b58e02**: prepared installs restore and resolve the runtime
  loop. The interrupted flag retains seek coalescing through flush. At the
  test wrap, 6000 + 256 crosses 6100 and lands at 5156. Exclusive bridge
  generation changes invalidate prepared work even without a format change;
  explicit and fault-driven reopen tests render before UI polling. Fake
  drivers do not establish native device lifecycle behavior.
- **d2785a2**: Forge freeze archives the source over its existing print,
  verifies off callback, and gates destructive bounce. Active and opaque
  reopen/thaw, media identity, undo and stale verification are exercised in
  the fixture. Mix and inserts remain live; this is not a post-FX print.

No contract request. I did not access forbidden sources (§0.2).
