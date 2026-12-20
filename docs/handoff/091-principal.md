# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-SNAP-148 | Guard whole-pattern quantization against accidental attack merging while retaining deliberate doubles and pattern-end compatibility. |
| LX-HIDDEN-146 | Distinguish played, edge-truncated and archived attacks → reveal first conflict and seek using placement time → validate slipped origins and untrim. |
| LX-SEAM-147 | Plan multi-clip MIDI paste over contiguous sources → preflight every attack, release, collision and capacity → require all destinations or none. |
| LX-CORRELATE-150 | Reduce repeated overlap energy calculations → compare chosen alignments on low-level stereo, silence and opposing channels → paired service costs and unchanged pitch. |
| LX-RESERVE-151 | Speculate only on immutable resident sources → reject stale jobs without replay of stateful DSP → compare copy burden, p99 and deadlines under contention. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-FREEZE-124 | Follow existing thaw metadata and direct rack ownership → determine dependency closure and tail span → offline parity, lower active work and original MIDI on thaw. |
| LX-WARP-125 | Compare current linked WSOLA with normalized stereo alignment, transient protection and locked-phase tonal experiment. Require attack timing, pitch, stereo, cost and level-matched listening. |
| LX-PWM-126 | Use existing lab oracle and corpus → test segment-local warp slope and junction smoothing → alias, retained harmonics and cost, no historical sound migration. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |
| LX-ISOLATE-149 | Prepare separate stopped-monitor return histories off thread → prevent old master audio on rebind → quantify retirement, additional memory and callback deadlines. |

Implemented, awaiting independent execution: LX-VOICE-140, LX-TRIM-141, LX-TRANSFORM-144, LX-GAP-143, LX-MIXRANGE-142, LX-POOL-122, LX-DENSITY-133, LX-MONITOR-145 and revised LX-ANCHOR-138. See the [combined inventory](091-round7-engineering.md) for test-only vs user-facing scope.

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
