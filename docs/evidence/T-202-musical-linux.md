# T-202 · Night Market saved-project CLI review (Linux)

**Passed.** Setting the first Glass tide clip from −2 to **−3 dB absolute**
reduced the selected dry track by 1 dB. The exported mix also changed:
over bars 2–4 its RMS fell by 0.105048 dB, and subtracting the two exports
sample for sample gave a residual RMS of −47.069664 dBFS.

## Reproduce

Linux x86_64, Python 3.13.5. Base `1dbb6d7`, checker `4408aab` on
`task/T-202-musical`. Reviewer: T-202 musical CLI subagent. From the worktree:

```sh
TMPDIR="$PWD" python3 tools/check-musical-review.py --cli /dev/shm/core/debug/rizzdaw-cli
```

Exit 0, `PASS saved-project CLI; private copy removed`. The supplied debug
binary was used directly (SHA-256
`f95d98ee705a645dcae034a29557e89722b23e23c06e035846292fc0d491be05`);
its build provenance was not independently verified. The checker copies
[Night Market](../../examples/night-market/README.md) and all 38 WAVs into
`$TMPDIR/musical-review-*`. Raw files including both renders occupied
30,838,094 bytes at completion and were removed on leaving the temporary
directory. The command prints measurements and digests for each run.

## File decisions

- Source `Night Market.rizz.json`, SHA-256
  `37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996`.
  Fixture SHA-256 over the sorted JSON filename → SHA-256 map (including media):
  `bc5372218e947bf7aa85ce05aee0bed9caaa68e8f6e8b67e2af6e949c1e78427`.
- `inspect` returned the required initial file revision
  `144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903`.
  Glass canopy `5b23d5cd-5ee4-5a18-81be-a8968a04c103` has repeated Glass
  tide names. The v1 `clip` action used that track UUID and clip
  `5a72f376-08cd-5688-806c-ce502f8e551f` (ticks `[0,15360)`), `gain_db: -3`
  and the inspected revision.
- Rejected the first `plan` by discarding it. The inspected state and file
  inventory were unchanged. After planning on another identical copy, saved
  a local −4 dB change there and confirmed a new revision. `review`, `plan`
  and `apply` with the old revision each exited 2 with `stale_revision`;
  the local change survived and no output appeared.
- Planned again on the unchanged baseline. `apply` wrote sibling `Edited.rizz`,
  revision `5552df1d10bafbaf44caedd0089ee0d38319f5c47797a7a5c4eaef896f106c4c`.
  Repeating with that destination exited 4, `output_exists`. Fresh `inspect`
  matched the initial response except for the revision and one clip gain.
  The checker compared all preview and apply state fields, verified different
  review snapshot IDs and rehashed both input sets and the sibling after export.

## Audio check

120 BPM, 960 PPQ, stereo 48 kHz, block 512. `review --revision … --start 3840
--end 15360 --track …` covered frames `[96000,384000)` after pre-roll.
`render --rate 48000 --block 512 --range 4` exported bars 1–4 from zero.
Both Float32 WAVs had 384,000 finite stereo frames and zero clipped samples.

| Review, bars 2–4 | Sample peak dBFS | RMS dBFS | Integrated LUFS |
|---|---:|---:|---:|
| Master, reference | −5.756011 | −18.561187 | −17.572530 |
| Master, edited | −5.804706 | −18.666235 | −17.724585 |
| Independent dry, reference | −7.989719 | −21.578091 | −18.965080 |
| Independent dry, edited | −8.989719 | −22.578091 | −19.965080 |

Peak and RMS agreed within 0.0001 dB with independent measurements: the
corresponding WAV slice for the master, and `glass-tide.wav` PCM16 at centre
pan (divide by √2) plus the expected clip gain for the dry pass. Dry excludes
the mixer, effects and routing. LUFS is reported by the CLI. The untrimmed
mix difference peaked at −32.465329 dBFS; the checker requires residual RMS
above −80 dBFS to rule out negligible numerical differences in this fixture.
Full export sample-data SHA-256, observed on this host:

- Reference: `fcf7a3395e82f0d9c5a177448aa81e79979beb0f358a4b0d8bddefc3bd2e6900`
- Edited: `9efa8544138db1bd17dc7ecc59b5cba0d830baa5f5e77820b6ddc81792cf8f17`

## Scope

This covers the saved-file portion of the [musical journey](../parallel-core/verification.md#integrated-musical-journey).
File revision checks and output collision refusal do not establish desktop
A3 proposal handling, stale-after-undo, idempotent receipts or history.
Desktop, listening, generated tone/latency, plugins, alternative engine modes,
hardware and Windows gates were not exercised. No fallback was needed.
