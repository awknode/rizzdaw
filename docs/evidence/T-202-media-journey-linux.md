# T-202 · Night Market resident and paged export · Linux

**Passed the offline media comparison, 2026-12-14.** All eight native exports
were byte-identical. Every paged run reported `paged export: verified WAV (32 shared pages)`
as its only diagnostic. Resident stderr was empty. No resident fallback or
capacity refusal occurred. All 38 WAVs remained in the project; the 32 pages
bound the working set, not the number of files in the project.

## Reproduce

Worktree `arch-mode-journey`, base `6d2c37c0403ee4488616c1d2cab6d46c9abd32e0`,
checker `e7248fe`. Linux `6.12.113+deb13-cloud-amd64` x86_64, AMD EPYC 7742,
Python 3.13.5. The supplied debug CLI was attributed to
`b649d9875434a70d66ebcbe2ef0101c0e574514d`. Source comparison below was clean;
the binary was not rebuilt or independently traced to that commit.

```sh
git diff --exit-code b649d98 6d2c37c -- apps/rizzdaw-cli crates Cargo.toml Cargo.lock examples/night-market tools/render-parity.py
TMPDIR="$PWD" python3 tools/check-night-market-pages.py --cli ../arch-delivery/target/debug/rizzdaw-cli
git diff --exit-code 6d2c37c -- examples/night-market
python3 -B -m unittest -v tools/test_render_parity.py
```

All exited 0. The checker printed `PASS exact resident/paged PCM and integrity controls; private copies removed`.
The existing WAV oracle suite passed 17 tests with no skips. The checker
copied the executable before running it and verified its digest. Private
`$TMPDIR/night-market-pages-*` held the executable, profile, separate resident,
paged and negative-control inputs, and raw WAV outputs until automatic cleanup.
The child environment set only `HOME` and `TMPDIR` to that directory, adding
`RIZZ_PAGED_EXPORT=1` only for paged renders. Unset it for resident export.

## Signal and mode checks

`render <copy>/Night Market.rizz.json <fresh.wav> --range 5 --rate 48000 --block N`
used the whole mix from frame zero through the first bar of Lantern call:
bars 1–5 at 120 BPM, 15 clips starting in range, 14 distinct backing media IDs.
The last 512-frame call had 256 frames. Each WAV contained 480,000 stereo
Float32 frames (10 s), zero nonfinite or clipped samples, sample peak
0.6875830888748169 (−3.253496 dBFS) and untrimmed RMS −18.484832 dBFS.

| Driver | Block | CLI wall seconds, first / repeat | Exits |
|---|---:|---:|---|
| Resident | 480 | 5.172 / 5.234 | 0 / 0 |
| Resident | 512 | 7.500 / 6.031 | 0 / 0 |
| Paged | 480 | 9.267 / 8.465 | 0 / 0 |
| Paged | 512 | 8.472 / 6.238 | 0 / 0 |

The [checker](../../tools/check-night-market-pages.py) rejects missing or extra
driver diagnostics. It uses [render-parity](../../tools/render-parity.py) to
validate RIFF and compare repeat files and exact sample bits against the first
resident 480 render. Four repeats and three cross-setting comparisons: zero
differing words, no first differing frame/channel, max absolute delta and
RMS null both 0. No shift, gain adjustment or tolerance. Observed SHA-256:

- WAV: `eb0ac6ca464c00af62340e349c920ff9065f67304c2a7dd6c11291157d61e6c8`
- Sample data: `aa181385df05ddfd3eadb0f77c2b6c5d2af6a7888235a8a3e02d52bdea7f78b1`
- CLI: `eead5579f5b117c84957ce5a6ce827fcbd63258a55887c817d9721c570c2c9a6`
- Source project: `37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996`
- Project + WAVs, sorted JSON filename → SHA-256 map:
  `bc5372218e947bf7aa85ce05aee0bed9caaa68e8f6e8b67e2af6e949c1e78427`

## Integrity and scope

The fixture digest matched the [saved-project journey](T-202-musical-linux.md)
before and after the run, on all three initial copies and after each successful
render. Six `inspect` calls exited 0 with no warnings and equal before/after
state per copy, including file revision (BLAKE3)
`144fe8dadcb8aea626b3fa2f4c801c51ad24e2fa5f13506f335adb2841bc0903`.
`render` has no revision argument. On the control copy `review` with a 64-zero
revision and ticks `[0,3840)` exited 2, `stale_revision`. Flipping one bit at
byte 4096 of **only** the control `glass-tide.wav` left the project revision
unchanged. Both 480 renders exited 4 without publishing: resident `content hash
differs`, paged `Paged export source verification failed: source changed or hash mismatch`.

This covers the native offline media slice of [journey 4](../parallel-core/verification.md#integrated-musical-journey)
under CR-008. Debug process timings include setup and I/O; they do not establish
performance or live playback guarantees. No parallel DSP worker comparison,
listening, desktop, plugin, hardware, Windows or cross-host checks. No Cargo or
workspace gates per assignment. Reviewer: T-202 media journey subagent;
independent static review of both journey tests found no blockers at `b2976b3`.

The coordinator reran `TMPDIR=/tmp/opencode python3 -B tools/check-night-market-pages.py --cli target/debug/rizzdaw-cli`
at `b2976b3` in `arch-delivery` after rebuilding the CLI for the optional-input
test. Exit 0, matching the WAV and PCM hashes above, the stale-revision error
and both corrupt-media refusals. `git diff --exit-code 6d2c37c -- examples/night-market`
exited 0. Log: `/tmp/opencode/night-pages-b2976b3.log`.
