# T-226 · Independent Linux review · B1

Reviewed `8761ae8..064853c`. **Request changes: solo isolation across swaps.**
Static review only; no builds or test executions per review assignment.

## Finding: a hidden dry signal can become audible when switching solos

`src/plan.rs:939,995` (paths relative to `crates/rizz-engine`) uses one
audibility ramp for both feeding readers and playing dry. Take an unmuted
hard-left DC source with Final Mix output and a PreFader send to soloed
Return A. Add an unrelated silent track B. Initially the source is needed
but not through: its ramp is at unity, but `to_master` is false. In one
swap, solo only B. The source is now neither needed nor through, so
`route.through || !route.needed` opens its master path. `hand_over` copies
the unity ramp (`src/render.rs:416`), and `mix_track` fades it down over
5 ms **on the newly opened path**. With zero latency expect a left-channel
burst where both channels should be exactly silent. A previously needed
key source has the same problem; `pdc` can also contain hidden dry samples.

This gating predates B1 but applies to the new taps. Add a guarded A→B
swap regression (also with pending compensation); keep the dry path closed
when hidden in both plans, without losing the normal audible→hidden fade.
The new swap test submits an equivalent plan and cannot catch this change
of eligibility. This finding is from tracing state, not a measured render.

## Other checks

- `Graph::build` reads v2 and validates resolved roles. Missing output and
  send resolve independently (two warnings, unity direct fallback); a live
  collision fails. One Kahn pass counts parallel audio and control edges,
  breaks ties by document order and remaps indices before solo traversal.
  Only audio propagates through. Off-path keys request upstream computation;
  already-through keys retain the isolated mix. Pre taps do not bypass
  input eligibility. Device keys are dependencies only; B3 owns delivery
  and insert-level compensation.
- `connect` appends inputs in route order, direct then send vector order.
  No sorting of the mix inputs. Direct unity and one `volume_to_linear`
  per send preserve v1 multiply/add order; legacy channels and duck math
  remain intact. Return maps to the dry, unity-centred Group stage.
- Both taps depart at the same sample. Incoming copies delay to maximum
  arrival, duck aligns signal and key to the later departure, master aligns
  direct paths. Tap storage is one budgeted stereo block per active source,
  shared by readers. The callback copies only the current span after channel
  processing and before mix, reuses scratch for delays, and introduces no
  apparent allocation, blocking, I/O or destruction. Input metadata is
  appended in lockstep. Compatible planes swap by track and block size;
  input history matches destination, source, direct/send, tap and length.
  B2 should check tap compatibility for the envelope too: `Channel::carry`
  currently compares only source ID even when the side delay is reset.
- `routing_sends` checks exact stereo impulses at 64 and 4159, including
  all other samples zero, at blocks 1/64/97/256/480/512/4096. Two pre and
  six post copies distinguish pan placement. `common::render` guards the
  callback. The second test swaps at frame 31 with a pending 64-frame send
  delay and checks isolated stereo unity under the allocation guard.

## Evidence

`git diff --check 8761ae8..064853c` returned clean. `git diff --exit-code
745e4ab HEAD -- crates/rizz-engine/{tests/{routing,routing_time},src/mix/dsp/tests}.rs`
returned no differences at reviewed HEAD. `git ls-tree` at both revisions:

| Protected file | Identical blob |
|---|---|
| `tests/routing.rs` | `deec20316c62edafb929cbad6ccb68ace114fa0b` |
| `tests/routing_time.rs` | `d960cf8cc4deff0b05eb4cdb4ed1d2b0c219bd17` |
| `src/mix/dsp/tests.rs` | `4c445f302036767f88ecfc6324754106422ca519` |

Inspected `/tmp/opencode/nl1-8894eaf/T-226.log`: after earlier compile
errors, suite pass counts 67+11+2+4+9+19+10 = 122, two ignored, one
failure. Both new tests passed. `ghost_key_ducks_while_muted` reached
`routing_v2.rs:139` (dB tolerance, after silent right and first linear
check). B2 still needs the requested 3 ms attack instead of legacy 6 ms.
No independent workspace, performance or example-render verification.

## Re-review verdict · `9907231` — approve B1

Solo-swap finding resolved. A previously disconnected dry path reconnecting
silent keeps its fresh zero gain and empty compensation history. Connected
v1 paths retain normal ramps and compatible delays. The guarded regression
failed before the fix and passed afterward: at zero and 64 frames of delay,
no hard-left dry signal escapes; only the stereo return's pending frames
survive. Guarded eight-send alignment and pending-send swap tests also pass
in `/tmp/opencode/nl1-8894eaf/T-226-fix.log` (123 passed, two ignored, only
B2 `ghost_key_ducks_while_muted` failed). No new RT or graph issue found:
the fix only gates existing state transfers. `git diff --check` clean; three
protected blobs unchanged from `745e4ab`. Static and log review, no builds.
