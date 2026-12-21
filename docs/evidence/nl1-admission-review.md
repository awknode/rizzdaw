# Independent admission review

**ea93fb2 — accept explicit local admission.** The trusted menu action is
separate from ordinary open. The picker blocks dirty/saving sessions and a
pending or draining verifier. Polling checks shell availability and close
before consuming a result, and cancellation drops the receiver. Session
checks plugin/gesture state, epoch, generation, pointer and project base,
then consumes the verified snapshot in the same turn. There is no UI join.
Cancellation cannot interrupt an in-progress hash. A modal interruption and
late successful result are exercised without launching a native file picker.

**1cdc388 — accept discovery for built-in controls.** The three source
variants agree with the decoder's seven LFO shapes, pattern mode and step
bounds, and follower defaults. The three automate alternatives correspond
to the parser's legacy lane, explicit target and generator paths. Graph,
identity, descriptor ranges, period/step collisions and expansion limits
remain runtime checks. The schema cannot establish device availability or
prevent two selectors resolving to the same address. Polarity defaults are
source-dependent and documented outside the target enum.

I did not access forbidden sources (§0.2).

## V8 coverage audit

- `forge_score::engine_renders_the_live_instrument_or_the_print_exactly_once`
  schedules live MIDI, swaps a compiled plan at frame 10239 during a note
  spanning frames 6000–48000, and compares both channels to uninterrupted
  playback for 64/256/480/512/4096. It checks reported zero latency for this
  patch, disabled and unavailable slots and a plain audio-only document.
- `compiled_transport_triplets_wrap_bar_eight_to_one_on_the_origin_grid`
  uses an actual eight-bar loop, a 480-frame callback crossing the boundary,
  the 48-sample transition and a separate 64-frame linear reference.
  Both compiled tests guard rendering against allocation.
- `forge_wobble::exact_prefix_and_swap` covers node replay versus live chase;
  desktop `prepared_playback_verified_forge_matches_linear_and_rejects_stale_media`
  checks a verified modulated seek. `forge_j1` covers release range slices
  separately and is outside this run.
- `forge_print`, `forge_host`, desktop freeze/thaw and `forge_export` cover
  publication, revalidation, opaque reader PCM, archive restoration and
  isolated export. The disabled/plain comparison is an old-reader regression,
  not a historical corpus comparison. Full old-project golden renders and
  nonzero oversampling latency need separate fixtures. External rack, hosted
  and upstream inputs remain outside the self-contained verification path.

## V8 latency follow-up at 7cf8af5

The supported live node runs its oscillators, envelopes and filters at the
transport sample rate. `ForgeNode::latency_frames` returns zero for this
path. The plan records that value on the instrument and includes it in
track arrival accounting. A patch's attack or filter response is not a
fixed pipeline delay.

`forge_limiter_lookahead_aligns_with_a_parallel_audio_marker` places the
production Limiter after a live instrument. Only the detector interpolates
at 4×; a 128-frame FIFO delays the audio. At 48 kHz and 120 BPM the parallel
marker at tick 120 must move from sample 3000 to 3128. The note begins at
tick 240. Both channels must match the unprocessed reference shifted by
128 frames below threshold, under the callback guard at 64/256/480/4096.
The integration follow-up adds a 512-frame case for the workspace gate.

This checks downstream compensation. A future internal oversampler or
V7 insert host must report its own delay through the node and keep print,
seek and live clocks aligned. The separate V7 rack's latency accessor alone
does not connect it to the V8 signal path. Historical full-WAV comparison
is a separate batch check, scoped to the pinned projects and four bars.
