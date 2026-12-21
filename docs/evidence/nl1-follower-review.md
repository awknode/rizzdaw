# M2 insert followers and G8 snare correction · independent Linux review

## M2 `fe60baa..f315732` · accept the insert follower slice

`git diff --check fe60baa..f315732` passed. Reviewed the frozen code and
guarded fixtures against the modulation design. `nl1-followers-8c83b309c1.log`
records 88 Rust passes. The follow-up `nl1-gesture-7f6614e6eb.log` includes
the same insert, transport, routing and allocation regressions with B6.

* Scheduling, cycle pruning, rank remapping and path hashing are worker work.
  Empty or fully pruned follower sets leave track order alone. For live
  followers, routing, metadata and RT states move together; track and device
  indices are built afterwards. Source-only solo dependencies can feed the
  detector without being added to the master. The signal is post-fader stereo.
* Compensation precedes the affected insert. For a source departing at D
  and consumer arriving at A, the lookup uses A−D additional samples. It
  rejects underflow and checks the timeline stamp. The right-only fixture
  covers both latency directions and solo isolation; feedback must not
  invalidate unrelated clocks or existing audio paths.
* The callback reads only completed predecessors. No resizable collections
  are grown there. Focus uses two prebuilt filters, with in-place reset. The
  envelope reset passes `None` to the M1 constructor, avoiding its allocating
  focus branch. Swaps compare owner, rate, config, source latency and path
  digest before moving detector state. Equal rings swap; resized histories
  copy the shared suffix. Profile that bounded copy before closing M2.

Scope excludes rack/Forge outputs, edit-time rejection in the agent and
desktop prepared-seek invalidation. Keep those gates open.

## G8 `900742f` · accept the measurement correction

The snare begins above 185 Hz, so its accumulated phase at 185 Hz is not
fixed at zero. The norm of the sine and cosine projections is independent
of that phase. The window, 185 Hz frequency and threshold of 1000 remain.
`python3 -B examples/styles/test_sound.py` passed in the `57c5658` batch,
including identical bytes at equal seeds and changes at another seed for
each of the seven mono WAVs.

I did not access forbidden sources (§0.2).
