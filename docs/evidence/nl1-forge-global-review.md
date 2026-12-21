# M2 Forge offsets · independent host review of `57c5658..47a8d67`

Accept the seven continuous destination bindings in `7403fa7` with the
fixture correction `47a8d67`. `git diff --check 57c5658..47a8d67` passed.
The integrated gate at `8cd0760` passed engine library compilation and
strict workspace Clippy, resolving the earlier scheduler E0063.

- Lookup requires enabled slot and live node identity, a known control
  ordinal and an exact descriptor key. Unison stays structural. The scoped
  descriptors are internal; use the documented registry for user-facing
  defaults, units and help when wiring V9.
- `Plan::write` computes the normalized sum as f64 and returns it separately
  from the base. The hook copies only that offset. For a 0.25 base, two
  +0.75 routes and a −1 voice route, the correct value is 0.75. The guarded
  regression compared the result to the equivalent +0.5 internal route
  across blocks of 64, 480 and 4096 samples. Early clamping gives zero.
- A 64-sample detector path delays the voice clock before synthesis. The
  clock is allocated on the worker for a delayed live node only; the history
  budget includes the wait plus a full block. Lag counts frames still to
  consume and subtracts source departure before comparing position stamps.
  Chase does not sample controls. Skipped negative clock stamps therefore
  do not consume values, even on a repeated loop position.
- The follower test aligned against the zero-delay reference, checked
  silence before the first real frame and compared an unsupported target
  before and after the source step at 731. Both guarded regressions passed
  in `gate-8cd0760449/workspace.log`. Clock memory stays on its original
  plan; voice transfers additionally require compatible input delay.

The tests deliberately supply a live factory. This is not an approval of
external input print provenance, application promotion, rack macro binding,
prepared playback installation or profile budgets.

I did not access forbidden sources (§0.2).
