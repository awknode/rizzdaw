# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-LOOPDOUBLE-267 | Translate played attacks by a rehearsal length → exact interval preview and atomic collision refusal on slipped clips. |
| LX-SPLITRATE-273 | Cross-rate split alignment → compare native offsets and shared PCM seams across 44.1, 48 and 96 kHz. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-KEYDELAY-269 | Vary upstream detector latency at fixed output latency → trace stale program or key samples through a live swap and check cold fallback. |
| LX-CUEFADE-274 | Place short audition edge tapers in audible context when there is sufficient lead and post-roll → preserve attack and release transients across a short rehearsal pass. |
| LX-MIPEDGE-229 | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. |
| LX-RETURNCLOCK-230 | Check automation through stopped pre/post sends into a tempo-dependent return. Compare rounded event frames across rates and cuts. |
| LX-COLLECTREF-231 | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. |
| LX-WARPUNDO-272 | Restore original fractional anchors after grouped moves → stale reversal refusal and exact cold PCM without retained prints. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |

Independent evidence: [editor 18/19 at `1b6d6e7f`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890611958) with chord scene retest at `94cb4c08`; [tail cut and tonal trials 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890835602). For two closely spaced partials, linked RMS error was 1.32/0.99 Hz versus 0.00021/0.00022 Hz isolated. Measure the separation boundary before changing synthesis. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
