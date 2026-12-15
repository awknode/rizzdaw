# T-225 · independent Astra review · Linux · B0 only

**Request changes: one v1 round-trip case.** Reviewed `1420981..04aadbb`.
The expected red suite is not the reason for this verdict.

## Compatibility finding (static counterexample)

In a one-track project let both `output` and `send` name the same absent
TrackId, with all other v1 settings default. Legacy validation accepts this.
`mix/graph.rs` resolves both to `None` **before** comparing destinations:
two warnings, direct to Final Mix, no send. The new `v2::Patch::read` promotes
it successfully, but `validate` rejects `Some(s.target) == self.output` even
without resolution. Thus `as_v1()` errors and `apply` fails at `validate_for`
before reaching byte preservation. The existing dangling-ID test uses
different IDs. This breaks B0's unchanged v1 contract, not today's renderer.

Add a codec regression with that shared dangling UUID. Compare output/send
collisions after resolution in `validate_targets` (reject a live duplicate),
retaining list uniqueness and self checks. Verify unchanged bytes and, in
B1, both warnings and unity fallback. Do not relax live graph validation.

Otherwise the promotion preserves idle gain, lanes, position and duck level;
the writer distinguishes positive gain, pre taps, extra sends, Return, keys
and custom duck settings. Unknown fields fail closed. For B3, clear key
bindings **before** removing an insert: `apply` rereads and validates the
old binding against the supplied track.

## Red contracts and lead evidence

Inspected `/tmp/opencode/nl1-8894eaf/b0-integrator.log` via
`grep -E 'test result|panicked|version 2|^test .*\.\.\.'` (lead run, not
mine). Two passed: byte-preserving v1 plus upgrade/downgrade and unrelated
data; invalid self/plain/duplicate/count/gain/non-keyable cases. Seven failed
on the v2 reader diagnostic, including the cycle assertion. No v2 audio
assertion has thereby been demonstrated.

- Pre: isolated solo Return, −60 dB hard-panned source, both channels checked
  against 0.5 × −12 dB gain within 1e−6. Detects post-pan or dry leakage.
- Post: nonzero legacy dry-group plus send reference, explicit slot-zero
  mapping, forced v2 wire and both channels compared by bits.
- Eight: solos each Return separately, exact −1…−8 dB copies and silent right;
  aggregate includes dry first, then Returns in document tie order.
- Ghost: right-only muted trigger, exact right silence throughout, left-only
  program checked at steady state in linear gain and dB within 1e−4. B2 should
  also test transient timing; steady state alone cannot certify 3 ms attack.
- Duck: forced v2 at 12 and 9 dB versus legacy bits; checks linked sides,
  attack/release landmarks and silent program under active key. Saturated
  stimuli cannot distinguish 0.5 from true −6 dBFS; add a sub-threshold
  comparison in B2. Swap/reset cases remain in the original DSP suite.
- Cycle: valid Group send back to a Compressor key source, requires the
  cycle diagnostic rather than any rejection. B3 still needs a legal keyed DAG.
- Return: real Reverb, 40 ms predelay versus test gain's 20 ms ramp makes
  order observable. Both wet peaks bounded away from zero and ≤0.07; rounded
  J7 multiplier differs from exact gain by <9e−7 absolute there. Significant
  samples also require true gain ratio. This tests routing, not GainPan DSP.

## RT checklist, timing and CR

B0 adds control-side serde, collection and validation work only. No new
callback path, modulation, voices, state transfer, or measured CPU claim.
Legacy reader only adds a version-2 diagnostic; graph, render, delay and
DSP arithmetic untouched. Design specifies one Kahn graph, audio-only
`through`, reverse `needed` for control, same departure for both taps,
max(main,key) alignment at each insert and again before Channel, delayed
positions and final master PDC. Pre follows Channel and precedes mute/pan;
post retains mute. One shared stereo block per pre source costs 256 KiB at
64 × 512 frames, plus separately charged delays/scratch. Compatible history
carry and seek/stop clearing are specified. B1–B3 must prove this under
allocation guard, swaps, block-size changes, repeat renders and J7 impulses.

`docs/changes/CR-draft-routing-v2.md` covers §3.7. Provided borrowed slice
method matches `Processor::process`, remains object-safe and defaults to
legacy dispatch. Integrator numbering/acceptance and wiring before B3;
host changes separate. No frozen contract edited.

## Checks actually run

- `git diff --stat 1420981 04aadbb`: four expected paths only; no existing
  render oracles changed. `git diff --check 1420981 04aadbb`: clean.
- `for rev in 745e4ab 1420981 04aadbb; do git ls-tree $rev crates/rizz-engine/{tests/routing.rs,tests/routing_time.rs,src/mix/dsp/tests.rs}; done`:
  identical blobs at all three revisions, respectively
  `deec20316c62edafb929cbad6ccb68ace114fa0b`,
  `d960cf8cc4deff0b05eb4cdb4ed1d2b0c219bd17`,
  `4c445f302036767f88ecfc6324754106422ca519`.
- Review only per assignment: no rebuild, Rust checks, persistence suite,
  example renders, PCM/hash comparisons, J7 or native gate run by reviewer.

I did not access forbidden sources (§0.2).

## Recheck at `88e91ec` — approve B0

The shared dangling destination finding is closed. `git diff 60fef5f 88e91ec`
shows output/send collision detection moved to `validate_targets` after
resolution. An absent shared ID now survives `as_v1` and unchanged `apply`;
a live Group matching the output is rejected. Send-list uniqueness and self
checks remain intact. The regression checks identical passthrough bytes,
two warnings and unity fallback, then restores that same Group and requires
both target and graph validation to reject the duplicate. B1 must still call
`validate_targets` during graph construction.

- `git diff --check 1420981 88e91ec`: clean.
- `git diff --exit-code 745e4ab 88e91ec -- crates/rizz-engine/{tests/routing.rs,tests/routing_time.rs,src/mix/dsp/tests.rs}`: exit 0, all three unchanged.
- Builder reports `routing_v2`: 3 passed, 7 expected red. No reviewer build
  or test rerun, per assignment. No remaining B0 blocker.
