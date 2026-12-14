# T-247 X5 · Linux timing re-review at b38a1e1

**Request changes for v1 plan admission.** The three original timing
counterexamples in [the host review](T-247-host-review-linux.md) are resolved
by inspection of `c4b55a5..b38a1e1`. Finding 4 is with the lead.

## Compatibility blocker — untimed plans now pay for resize padding

Consider one ordinary audio track routed straight to master, one plugin
reporting L = 2,796,202 samples of latency, no other effects, sends, keys
or automation. In `crates/rizz-engine/src/plan.rs:1097–1138,1332–1334,1669`
the track needs no output compensation and pays 2L for bypass plus one
history. Previously 3L = 8,388,606 stereo frames fit the 8,388,608 limit.
Now `rt.rs:history_capacity` rounds L + 1023 up to 2,797,568 even with
`timed=false`. Total 8,389,972: `reserve_delay` rejects the same project.
This is a narrow boundary regression, not a cap overrun. Untimed-to-untimed
resize already resets. Preserve exact-size untimed storage and test admission
at this boundary and rejection at L + 1. Account for partial pages on a
transition to a timed graph; simply ignoring allocated padding is unsafe.

## Timing and RT traces

1. `render.rs:189–211` advances main and key alignment before bypass.
   `automation.rs:330–384` skips negative positions before lane evaluation
   or DSP, retaining the original indices for both stereo slices. Static
   controls come from the slot; automation copies all base controls into
   scratch before overriding lane IDs. Thus 5 ms smoothing survives a depth
   lane, and neither depth nor gain sees a padding target. The first unit
   key at depth 100% gives target and initial gain zero (`pump.rs:293–349`).
2. `rt.rs:History::carry` swaps equal rings, copies up to 1024 values oldest
   first, or swaps wrapped pages starting at the oldest retained sample.
   The leading offset is at most 1023; offset plus retained length fits both
   padded rings. Frame and BPM suffixes use the same ages even across growth,
   shrink and loop wraps. `render.rs:hand_over` uses the audible predecessor;
   compatible IDs, signatures, descriptors, latency and block size preserve
   the processor and bypass state. Matching key routes also carry both delays.
3. With a continuous timed insert, pending frame 24000 retains 120 BPM
   (beat 1) after a 150 BPM edit. `Curve::value_on` maps tick 964 to 24100
   on that old clock, not 19280. Spans break on BPM or position discontinuity.
   Both histories carry independently through resize. **Limit:** before the
   first timed insert, only the predecessor BPM is available; earlier tempo
   edits within that unstamped suffix cannot be reconstructed.

`storage_frames` charges padded sample payloads once for positions and again
for timed BPM, before allocation. The 64 MiB delay budget bounds full-page
transfers to 8192 page owners in aggregate; it is not a total heap cap
(page tables and allocator overhead are separate). Recording and delayed
iteration visit at most one block apiece. Historical lane lookup uses binary
search, not a table rebuild. No new callback allocation, free, lock, I/O or
panic path identified. For admitted untimed plans the delayed order, resize
reset and ordinary sample-domain automation arithmetic appear unchanged.

## Handoff

Static review complete (R-RT-01–03, R-ENG-03–06); artifact: this file only.
`git diff --check c4b55a5..b38a1e1` exited 0.
`awk 'BEGIN {L=2796202; P=int((L+2046)/1024)*1024; print L,P,3*L,2*L+P,2^23}'`
returned `2796202 2797568 8388606 8389972 8388608` (arithmetic only).
No builds, tests, allocator runs or platform gates run (static-only scope).
The supplied log covers 86f171c, not b38a1e1. Lead: rerun the guarded matrix
after the storage fix; combine tempo change with resize while old BPM frames
remain pending, as `clocked_effects.rs` currently exercises them separately.
No contract or dependency requests. I did not access forbidden sources (§0.2).
