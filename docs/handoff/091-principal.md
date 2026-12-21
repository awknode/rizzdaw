# Linux principal engineering backlog

Priority within the [existing queue](091-queue.md); its pins and receipts govern execution. One primary at a time. Engineering owns warm builds and measurements, WI native shell, IF shared controls, PL host adapter, QA independent Windows acceptance. No candidate changes.

| Work | Existing implementation → next decision → adoption evidence |
|---|---|
| LX-REPLAY-139 | Trace routed graph hashes across save/reopen and varying callback shapes → localize divergent automation and tail samples independently of timing. |
| LX-CUEGAIN-312 | Key-up within the contextual release → verify compounded gain and exact final callback length. |
| LX-UNIFY-123 | Reuse live, scored and host schedule witnesses → localize pedal, retrigger and seek differences → matching dry samples on equivalent schedules. |
| LX-PDC-127 | Measure nested sends and changing latency against isolated impulse plus musical phase witnesses → correct shared compensation → compare offline trim and live transitions. |
| LX-RESIDENT-128 | Trace cache pins through collection, history and recovery → bound session growth → cold restore of older saves and unchanged imports. |
| LX-ALLOC-317 | Protect optimized allocator controls against elision before trusting real-time passes. |
| LX-PITCHSPAN-318 | Remove repeated fixed pitch work from bend spans → compare phases and sample output → measure tails, dense and idle before live use. |
| LX-ARRANGE-319 | Adapt editor branch loop and split choices → combined Studio full-song editing and recovery. |
| LX-CUEDEVICE-307 | Reconnect at equal rate with pending playback → prove fresh session ownership and retirement under cancellation. |
| LX-SPLITUNDO-315 | Validate both directional cuts with stereo exports after slip, Undo and stale menu replay. |
| LX-MIPEDGE-229 | Separate harmonic loss at moving PWM mip thresholds from seam error using a time-varying filtered reference and reversed sweeps. |
| LX-WARPRETURN-314 | Retarget a loop cursor across marker revisions without reviving a deleted slice or expired source. |
| LX-LOOPTRIM-308 | Contract a pass to the sounding intersection → reject empty results and preserve history and transport. |
| LX-COLLECTREF-231 | Validate shared freeze backing across collected relocation, historical snapshots and stale aliases. Exercise partial missing generations and rollback. |
| LX-WARPPEAKS-313 | Map stereo min/max bins to playback frames → compare peaks with the measured selection and check reversed endpoints. |
| LX-SPLICE-129 | Trace split, slip, reverse and gain through waveform projection → repair discontinuities → compare sample joins and source hashes. |

Production paths (separate from musician admission): schedule independent graph roots only after exact serial recovery under missed deadlines and paired 8/16/32 release timings. Cache static pitch work only with unchanged dense expression and tails. Link verified time/pitch prints to editable clip anchors after stereo pitch and attack measurements beat the failed drum baseline. Expose Freeze/Thaw only after relocated backing verification and original score restoration. Evict decoded media only when no live, history or recovery pins remain. Route compensated taps through the live graph after exact bypass, automation and tail transitions. Adopt prepared PWM only after measured harmonic improvement and CPU margin under modulation. All callback changes require release allocation guards.

Independent evidence: [tail cut and tonal trials 5/5](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7890835602). For two closely spaced partials, linked RMS error was 1.32/0.99 Hz versus 0.00021/0.00022 Hz isolated. Measure the separation boundary before changing synthesis. See the [combined inventory](091-round7-engineering.md).

Round 6 owner relay on `3a452530`: both complete productions delivered sample-identical aligned unclipped outputs in 69.31 s (was 791.76) and 71.80 s (was 841.55); cancellation/retry passed. 24/24 custom presets imported, reopened and produced distinct audio. Do not repeat. Original 88-bar song delivered 12 stems in 76.05 s. Investigate six missing notes of 975, fixed PCM tempo changes, ambiguous empty patches, master headroom and drum storage. [Block control trial](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880464972) stayed experimental: only ~1.5% mean reduction. [Bend-only](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7880501575) mean load 128.1/140.6%.
