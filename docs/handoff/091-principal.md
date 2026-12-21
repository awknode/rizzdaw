# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-LOOPEND-301 | Scale a pass backward from a fixed exclusive end → guard fractional midpoints, negative starts, disabled state and history. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-KEYCHAIN-305 | Switch back during drain → verify detector history cannot return from the detached route. |
| LX-CUEDEVICE-307 | Reconnect at equal rate with pending playback → prove fresh session ownership and retirement under cancellation. |
| LX-SPLITPAIR-306 | Find both fade-safe neighboring cuts across delivery clocks → prove directional choices and bounded search. |
| LX-MIPEDGE-229 | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. |
| LX-WARPRANGE-304 | Select within printed slices → rebase private audition edges without altering prints or changing source provenance. |
| LX-LOOPTRIM-308 | Contract a pass to the sounding intersection → reject empty results and preserve history and transport. |
| LX-COLLECTREF-231 | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. |
| LX-WARPVIEW-302 | Locate selected crop intervals on both clocks → exact boundary ownership on reversal and virtual silence. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |

Independent evidence: [editor 18/19 at `1b6d6e7f`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890611958) with chord scene retest at `94cb4c08`; [tail cut and tonal trials 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890835602). For two closely spaced partials, linked RMS error was 1.32/0.99 Hz versus 0.00021/0.00022 Hz isolated. Measure the separation boundary before changing synthesis. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
