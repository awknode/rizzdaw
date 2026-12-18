# 0.9.1 Linux handoff — 2026-12-18, publication HOLD

Use [MJ1](musician-journey.md) and the [live status](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7819939091).
This is a scoped review. Later declarations supersede individual rows.

## Package and composition

- `5d9d135c8208e25f34d82620c402f4c2a929adff`, tree `089fcb7ad8bb5225a3ac34dfc68b35344a802374`:
  seven packaging files over RC3. [Three-way README and notices](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828593357)
  stand. The [raw-name verdict](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828710993)
  supersedes both earlier overall passes: 13/14 on the `D3CBAE9A…` ZIP.
  Windows-normalized names concealed 510 raw backslash paths. No more old ZIP runs.
- [POSIX replacement](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828889956)
  `B958C2C7E125D96326F258A568D27AEA2AA480D8D8A4F2AFE63DAB83642A3AA2`
  (88,084,487 bytes). Track payload source `5d9d135c` separately from ZIP
  producer `be33de90`. Require independent transfer hash, raw names and
  517-file content equality before carrying forward unchanged payload checks.
- [R3 source review](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828878023)
  `be33de90580dbe0611a657af80d76e17fe1ef9a2`, tree `7088d9b9b2cffede13aa0fa16eb90dc1fab41d4c`.
  Test ordinary and immediate transition persistence on disk, not just dirty
  layout memory. Verify edited notes with competing recovery candidates.
- `git merge-base` and `git diff --name-only`, each versus R2 `2b926ee5`,
  confirm the R3, audio `3e601ccd`, location `f575e12f` and scaling `cd13478d`
  heads share that base. Ten paths in union. Only Rune `src/bin/studio.rs`
  and `src/studio/session.rs` overlap (location, scaling, R3). `git diff -U0`
  shows separate hunks at this snapshot. Check the resulting callbacks and
  boot order together. Preserve `scripts/package.ps1` and the README template
  from the packaging line; include the POSIX producer. Windows owns the
  resulting manifest, tree, resolution review and exact new ZIP after R3 QA.

Linux [synthetic interop](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828908665):
Python 3.13.5 `python -IB zip_package.py payload out.zip` twice at `be33de90`
with different mtimes, then `python -IB check_archive_integrity.py out.zip
--expected-sha256 <digest> --json result.json` at `e71eb051`. Five files
including non-ASCII paths, an empty file and ZIP-like bytes in the content.
Identical archives SHA-256 `3c72d39c38f24d51c6370979f0af888a21ea9be5234b547beeb35a1fdf208d91`;
10/10, backslash-only and hash-only negatives each 9/10 with the right
failure. The raw checker is necessary: producer self-check uses `namelist()`.

## Separate maintenance and instrument work

**Delay boundary.** [Test only](https://github.com/mojomast/rizzdaw/commit/52adb7e08ad30d6bb1e7b67634fadc9aabf6d17b)
over `3c8e51e4`. For one latency L, no parallel path or extra timed devices,
two buffers cost 2L and position history L stereo frames. Both downstream
curves share one additional L of tempo history. Source-checked integer
bisection over `[0, 2^23]` with 8 bytes/frame gives these **calculated**
limits, excluding plugin-internal storage. No RSS or execution claim.

| Case | Last admitted L / bytes | First rejected L / bytes |
|---|---:|---:|
| RC3 either order; corrected upstream curves | 2,796,202 / 67,108,848 | 2,796,203 / 67,108,872 |
| Corrected downstream curves | 2,097,152 / 67,108,864 | 2,097,153 / 67,108,896 |

Next: `cargo test --locked -p rizz-engine --test pdc_tempo delayed_lane_budget -- --test-threads=1 --nocapture`.
Require the precise delay-budget diagnostic, no silent lane removal.

**Live MIDI.** [Probe](https://github.com/mojomast/rizzdaw/commit/ace6920cfab9532fbc3c2bd69c11ec78f2881039)
on [verified plugin input](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7828631420).
`cargo test --locked -p rizz-engine --test forge_lifetime -- --test-threads=1 --nocapture`.
Independent controls: retrigger with overlapping channel and deferred pedal
release, per-frame wheel/bipolar bend/pressure. At 128 alternating pedal
points inspect explicit panic delivery and initial panic queue growth.
[Execution handoff](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7828841732).
Linux checked both Rust test files with `rustfmt +1.100.1 --edition 2024
--config skip_children=true --check` and `git diff --cached --check`.
Local Cargo execution blocked below 6 GiB quick admission. No product edits.

**Shared editor.** `0ad135f2` → `6d49e25f` changed UI tests only in the
second commit. [Replacement-draft gap](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7828727090)
addressed in [reviewed source](https://github.com/mojomast/rizzdaw/pull/8#issuecomment-7828908682)
at `94ce82a0`. Consumers must check validation errors, reopen stale drafts,
and stage the returned request, including preset replacement and routes.
Rune owns undo and rendering; VST3 consumes the normalized scalar once,
keeps the seven fixed IDs, and must balance begin/perform/end on cancellation.
`osc1.pos` 0.62 maps to `0x46470003`. Neither consumer is proven by a
headless draft render alone.

**NL2 source review.** `8021bdc` stores raw (channel,key) separately from
snapped monitor pitch, suppressing Off until the last matching physical
key releases. Preserve the attack pitch through scale changes. `90bfdf7`
maps pentatonic roots through parent-major degrees and stages a strum with
one common release. Independent arithmetic sweep: 60/120/150/300 BPM ×
3/4/5 notes × 0–120 ms, 1,452 nondecreasing attack sequences with positive
one-beat durations. Next verify locked-channel overlaps, pedal reset and
wrapped releases on a composed K2/K3 input before applying K4 voice reuse
and K5 reprint checks. Individual branch results do not prove composition.

**NL1** (`4c33a2df` ledger): Q4 stays isolated over budget, V13 experimental
pending miss-log audit. G1 still needs Windows play/edit, A6 official Flash,
D1 G7 showcase and captures. No acceptance count advanced.
