# Level 3.5 downstream acceptance baseline

[Joint tracking issue #14](https://github.com/mojomast/rizzdaw/issues/14) · [Integration RFC](level-35.md) · [Tool sources](../../tools/renderer_lab)

| Gate | Reference contract and independently reproducible checks |
| --- | --- |
| G1, G4 | [Document versions, migration, transport, monitoring and recording](project-transport.md) |
| G2, G3 | [Parameter transactions and downstream auto-trait impact](transactions-and-sync.md) |
| G3, G5 | [Plugin ownership, activation, retirement, Forge voice and event identity](plugin-voices.md) |
| G2, G4–6 | [Automation, PDC, sidechains, plan publication, paging, stems and realtime budgets](render-graph.md) |

Run from this checkout with Python 3.10+ and full Git history. `0baab77ecffe394c8d6ac7697ab7958d112ef2d9` is the Studio source reference. External Forge `58928671b545c8c96e45cdf6520fa29d80f4881e` is separate. Use `git fetch origin task/macos-forge task/forge-dsp-lab task/forge-plugin` if those histories are absent. Preserve every baseline by digest. Commands in the contract notes specify the appropriate checkout and test target. Empty filters never count as passing tests.

## Captures and evidence

```sh
python3 -B tools/renderer_lab/test_lab.py -v
python3 -B tools/renderer_lab/compare.py live > live-plan.json
python3 -B tools/renderer_lab/compare.py studio > studio-plan.json
python3 -B tools/renderer_lab/transactions.py > transaction-vectors.json
python3 -B tools/renderer_lab/transactions.py "$OBSERVATIONS"
python3 -B tools/renderer_lab/capture.py "$CLI_A" 0baab77ecffe394c8d6ac7697ab7958d112ef2d9 reference "$OUT_A"
python3 -B tools/renderer_lab/capture.py "$CLI_B" "$SPIKE_SHA" candidate "$OUT_B"
python3 -B tools/renderer_lab/compare.py studio "$OUT_A" "$OUT_B"
python3 -B tools/renderer_lab/compare.py live "$LIVE_A" "$LIVE_B"
python3 -B tools/renderer_lab/legacy.py forge "$PORTABLE_CAPTURE"
python3 -B tools/renderer_lab/legacy.py tail "$TAIL_A_CSV" "$TAIL_B_CSV"
```

The CLI driver consumes already-built binaries. It reconstructs only the pinned demo projects and their referenced media from Git into fresh temporary directories and renders eight 4/4 bars of each at 120 BPM, 48 kHz, 512 frames per block. It checks 768,000 frames and preserves the IEEE float payload, including signed zero. Process CPU, wall time and peak RSS include startup, I/O and teardown (CPU/RSS where supported). Use a new private output per run. Never run a third-party binary against private projects without the custodian's authorization.

The live suite is a **stimulus and results contract** for the existing renderer and upstream spike drivers. It contains no graph implementation. All offsets are absolute integer frames from zero. Consume each `blocks` pattern cyclically and truncate the final call. Preserve event order at equal timestamps. Notes carry channel, key, ID and normalized velocity; `off` omits velocity. Latency fixtures require deterministic pure delays. `pdc-continuity` tests cancellation across a same-identity swap while the impulse is in flight. `monitor-exclusion` tests live vs offline isolation. Freeze the exact built-in effect descriptors, parameter snapshots and stem tap points with the first reference producer before comparing `nested-key`. Mark any unsupported mapping explicitly. Do not infer native stem support from the CLI's master path.

Each capture directory has `receipt.json` and `<case-id>.<output>.f32le` files. Example shape (abbreviated):

```json
{"backend":"reference","revision":"<40 hex>","binary_sha256":"<64 hex>","plan_sha256":"<64 hex>","cases":{"swap-active":{"outputs":{"master":"<64 hex>"},"timing":{"callback_ns":[100000,110000],"allocations":0,"deallocations":0,"cpu_ns":260000,"wall_ns":300000,"peak_rss_bytes":1048576}}}}
```

Hash sorted compact UTF-8 JSON, no trailing newline. Include every case and output. Timing is mandatory for live; record one duration per real call with preallocated instrumentation. `cpu_ns` is consumed CPU time, `wall_ns` elapsed, `peak_rss_bytes` process high water. Record guard installation, OS, CPU/ISA, flags, features, sample rate, warmup, device and concurrent load in accompanying evidence. Run alternating A/B then B/A pairs on the same machine; keep raw timings. Inspect each block against its actual frame budget including short tails. Report p99, maximum, missed deadlines, heap traffic, CPU, RSS and offline speed. An overrun in either run is flagged for investigation even if both outputs match. Code review and separate contention probes are required to establish wait freedom.

Exit 0 = exact observed data and no observed live violation, 1 = difference or RT finding, 2 = invalid evidence. Exactness alone cannot prove producer provenance or behavioral coverage. Validate the two revision and binary receipts independently. Retain byte differences and numeric residuals separately. For cross-architecture analysis use [the detailed Forge protocol](https://github.com/mojomast/rizzdaw/blob/d8bafeb9/docs/handoff/architecture-pcm.md).

## Historical controls

* `legacy.py forge` checks the immutable digest fixture from `3dcc0c70` (128 preset attacks + one musical hook, 27 checks). Verify the existing adapter tests separately. `legacy.py tail` reads `forge_tail --matrix` from `51573d65850fd022a11ae9460ea0e269e612a121` and compares 140 keys (4 rates × 5 voice counts × 7 partitions), requiring partition-invariant BLAKE3 within each run. Do not equate those planar hashes to interleaved f32le SHA-256. [Historical DSP Lab methodology](https://github.com/mojomast/rizzdaw/blob/51573d65/docs/evidence/forge-dsp-lab-01.md).
* `python3 -B tools/renderer_lab/compare.py production "$PRIVATE_A" "$PRIVATE_B"` runs only under authorized fixture custody: 200 s at 48 kHz, master plus seven aligned stereo stems, 153,600,000 f32 samples. Require identical project/media inventories and the same anonymous output mapping first. Historical Linux evidence at `98411874` recorded 14.62 s offline for that production, 8/8 identical WAVs and exact reopen. That is a historical check, not a spike benchmark. Keep all private inputs, hashes and captures with the custodian. Share only approved aggregate observations.
