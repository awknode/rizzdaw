# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-VOICEBOUND-169 | Trace retriggers and stolen pedal voices to exact source indices and first divergent sample, checking allocation guards. |
| LX-CUEQUEUE-198 | Bound selection prerender work to one active and one replaceable request; prove late render, close and device races. |
| LX-RATCHET-196 | Integrate residual-preserving subdivisions on slipped MIDI, including collision checks and focus isolation from live typing. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-THAWPATH-191 | Stress cold thaw across collection, missing pattern media and nested routing; prove old saves remain independent and recoverable. |
| LX-NOTETIME-192 | Use sample-clock placement for release, partial and hidden-note duration; integrate per-degree row labels at stable grid geometry. |
| LX-GLIDEPAIR-186 | Profile independently known moving partials before, during and after peak coalescence and splitting. |
| LX-CUTPRE-188 | Extend bounded offline drain to pre-fader planes independently of speculative exchange; prove automation and send gain clocks against the serial renderer. |
| LX-STEPGRID-197 | Integrate dotted/triplet entry across the combined gate, carry and Back controls without altering quantization. |
| LX-PWM-126 | Use existing lab oracle and corpus → test segment-local warp slope and junction smoothing → alias, retained harmonics and cost, no historical sound migration. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |
| LX-LIMITVIEW-199 | Predict master volume offset against a final limiter ceiling; distinguish configuration from actual overload counts. |

Independent evidence: [editor 18/19 at X](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890611958) with chord scene retest at `94cb4c08`; [tail cut and tonal trials 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890835602). For two closely spaced partials, linked RMS error was 1.32/0.99 Hz versus 0.00021/0.00022 Hz isolated. Measure the separation boundary before changing synthesis. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
