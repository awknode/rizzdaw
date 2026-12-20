# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-LEGATO-160 | Find each pitch’s next attack across the entire pattern, then apply bounded length changes to the selected set atomically. |
| LX-RANGESEEK-153 | Map grouped note selection to audible frames including slipped sustain and truncated release. Audition without changing the saved loop. |
| LX-CHOOSE-161 | Build selection sets from scheduled sample intervals. Verify shortened attacks, hidden members and edit scope. |
| LX-KEYCUT-164 | Split selected notes at an exact step position, preserving unsplit members, onsets and releases with one atomic publication. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-FREEZE-124 | Follow existing thaw metadata and direct rack ownership → determine dependency closure and tail span → offline parity, lower active work and original MIDI on thaw. |
| LX-HOP-165 | Compare linked pitch tracking across vibrato and beating unisons for different hop sizes with identical analysis windows. |
| LX-FANOUT-162 | Derive impulse paths for nested delay fanout with unequal lookahead, then test absolute timing after a fractional range cut. |
| LX-PWM-126 | Use existing lab oracle and corpus → test segment-local warp slope and junction smoothing → alias, retained harmonics and cost, no historical sound migration. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |
| LX-THRESHOLD-154 | Apply bounded quiet retirement to isolated wet state. Trace repeated echoes, first-hit silence, noisy hard deadline and stereo fade. |

Focused [O verification](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7888920697): strict Clippy and 19 tests passed, including the initial replay model, mixer range and graphical projection. [SEAM](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7889312912) passed 3/3 at `8ebf7a82`. The preview successor, grouped lengths, step controls, paced service and tonal closing trials await independent verification. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
