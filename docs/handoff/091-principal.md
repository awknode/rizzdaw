# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-BEND-135 | Separate actual pitch rate changes, voice/tail overlap and wavetable level recalculation. Test exact reusable state against paired whole-score PCM and callback percentiles. |
| LX-SCALE-136 | 8/16/32 instrument full graph with inserts and routing → compare offline throughput, sustained mean and deadline miss tails independently. |
| LX-DENSITY-133 | Bound automation redraw at high point counts → retain exact step changes and visible endpoints across zoom → measure frame budget and verify navigation and clip hits. |
| LX-MIXRANGE-142 | Build on integrated mixer-offset lanes → duplicate point ranges with their leading gap and time base → check undo, collisions and static fader identity. |
| LX-TRIM-141 | Derive the fully playable tick interval from native source offset, render rate and timeline endpoints → constrain step entry and ghost to that interval → compare scheduled samples across rates and clip seams. |
| LX-VOICE-140 | Attribute active and releasing voice counts, modulation routes and filter calculations with an allocation-guarded dense Swell witness → compare identical score outputs and deadline bursts. |
| LX-POOL-122 | Inspect scheduler fixtures and graph dependencies → isolated fixed-worker prototype with bounded fallback → require deterministic summation, no callback waits, better p99 under contention. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-FREEZE-124 | Follow existing thaw metadata and direct rack ownership → determine dependency closure and tail span → offline parity, lower active work and original MIDI on thaw. |
| LX-WARP-125 | Compare current linked WSOLA with normalized stereo alignment, transient protection and locked-phase tonal experiment. Require attack timing, pitch, stereo, cost and level-matched listening. |
| LX-PWM-126 | Use existing lab oracle and corpus → test segment-local warp slope and junction smoothing → alias, retained harmonics and cost, no historical sound migration. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |
| LX-TAIL-114 | Measure stopped master versus rolling effect returns → bound tail retirement using activity → preserve silence, explicit stop and fresh attacks. |

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
