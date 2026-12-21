# T-227 · B2 independent Linux review · 95add37..4ba46c0

**Verdict: DSP looks correct; request timing regression coverage before sign-off.** Frozen CLI parity remains a lead-run gate.

## Findings

- `tests/routing_compat.rs:64` selects 3 ms but checks settled depth and default 140 ms recovery. `routing_v2.rs:119` also checks late samples. Neither pins the 3 ms trajectory; no routing render selects a nondefault release. Add a guarded test with e.g. 3/50 ms, sampling both time constants. My `python3 -B` calculation `0.4 * 10**(-0.6*(1-exp(-144/(48*ms))))` gives 0.167027 at frame index 143 for 3 ms vs 0.232262 for 6 ms at 48 kHz. Check recovery after 2400 silent key frames against `0.4 * 10**(-0.6/e)` after saturation. Compare identical renders at 64/256/480/512/4096: the logged send matrix exercises sends, not this detector.
- Add a plan-swap case during release: retain the envelope across timing edits, but start fresh on a tap change. The source/tap checks look correct by inspection; no new test distinguishes these swaps.

## Static trace

`plan.rs` passes `route.duck` and records `side_tap`; `render.rs` reads the selected B1 buffer. The protected ghost test checks a muted pre key, silent right and 12 dB left reduction. `Channel::with_duck` replaces the initially constructed duck even for defaults, but `from_settings` preserves the exact 0.006/0.140 literals, coefficient expression and 2.0 multiplier (threshold 0.5). Other times divide milliseconds by 1000; other thresholds use inverse dB gain. Coefficients and scale are computed at compile. Linked finite absolute peak, clamp, recurrence and tiny-envelope reset retain their order. No new allocation, lock, I/O or panic path apparent on RT.

Matching track, rate, role, key ID and tap carry only the duck envelope into new settings. Key delay history separately requires matching source, tap and length. Reset zeros the envelope; absent samples drive release.

The in-process bit comparison shares the candidate DSP. The ignored CLI test supplies the independent oracle if the lead verifies distinct frozen and candidate builds. It requires both environment variables, recursively discovers projects (`find examples -name '*.rizz.json' | wc -l` → 20), checks both exit statuses and compares complete WAV bytes for `render ... --range 4 --block 512`. Adequate for the requested four-bar comparison, not proof until run. Use the command in `routing_compat.rs` with the actual candidate path.

## Evidence boundaries

- `git diff --check 95add37..4ba46c0` → exit 0. `git diff --exit-code 95add37..4ba46c0 -- crates/rizz-engine/{tests/routing{,_v2,_time,_sends}.rs,src/mix/dsp/tests.rs}` → exit 0. Only the lead plan hook, DSP and new suite changed.
- Inspected `/tmp/opencode/nl1-8894eaf/T-227.log`: routing 11, compat 3 (1 ignored), sends 3, time 4, v2 10 and DSP 7 passed, including both named B2 cases. Dev check finished with manifest warnings. `common::render` guards rendering. No independent Cargo, CLI, full RT suite or platform runs under this static-only assignment.

I did not access forbidden sources (§0.2).

## Independent follow-up · 30ede4c..227dab1

**Approve B2.** The four added tests close the review findings. At 48 kHz, indices 143 and 16799 correctly sample 144 attack frames and 2400 release frames. The guarded timing swaps check bit continuity for an attack-only edit during release and the new release slope (`1248/2400 + 2400/4800 = 1.02` time constants at index 15647). Switching PostFader to PreFader with the same silent key requires immediate unity after measurable reduction. Both channels are compared bitwise across 64/256/480/512/4096 frames. Only `routing_compat.rs` changed. `git diff --check 30ede4c..227dab1` exited 0; the builder’s `T-227-timing.log` records all four passing. Static review only; frozen CLI parity remains lead-owned.
