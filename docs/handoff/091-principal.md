# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-CUEGAIN-312 | Key-up within the contextual release → verify compounded gain and exact final callback length. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-SENDTAIL-311 | Switch the send tap under automation → isolate the in-flight return from input gain and compensation. |
| LX-CUEDEVICE-307 | Reconnect at equal rate with pending playback → prove fresh session ownership and retirement under cancellation. |
| LX-SPLITPAIR-306 | Find both fade-safe neighboring cuts across delivery clocks → prove directional choices and bounded search. |
| LX-MIPEDGE-229 | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. |
| LX-WARPLOOP-309 | Repeat a cropped selection → exact loop period, bounded work and no sample from neighboring prints. |
| LX-LOOPTRIM-308 | Contract a pass to the sounding intersection → reject empty results and preserve history and transport. |
| LX-COLLECTREF-231 | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. |
| LX-WARPMETER-310 | Measure raw and tapered crop peaks and RMS → compare with isolated printed windows including silence. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |

Independent evidence: [editor 18/19 at `1b6d6e7f`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890611958) with chord scene retest at `94cb4c08`; [tail cut and tonal trials 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890835602). For two closely spaced partials, linked RMS error was 1.32/0.99 Hz versus 0.00021/0.00022 Hz isolated. Measure the separation boundary before changing synthesis. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
