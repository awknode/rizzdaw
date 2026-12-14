# T-202 · Desktop WAV page preview · Linux

## Immutable resident fallback · 2026-12-14

Base `6d2c37c`, controlled replacement regression `70b3562`, repair and
budget regression `932a961`. Supersedes the separate-open limitation below
for the opted-in desktop fallback. The initial scan still selects a backend.
`rizz_media::import::VerifiedSnapshot` captures the candidate from one file
handle, with a size check before allocation, exact read, EOF check and
BLAKE3 comparison against the project. Header validation borrows those
bytes, then Symphonia consumes them via `Cursor<Vec<u8>>`. The original
path supplies the format hint and project location. Packet rate, kept
channels and frame bounds are checked during decode, and the complete
native format is checked before resampling and peak/cache publication.
The default importer still uses its original file-backed route.

The serialized 512 MiB fallback admission covers previously retained PCM,
the candidate's native and engine-rate PCM, plus temporary capacity for the
larger of the encoded snapshot and the native resampling copy. Snapshot
storage retires before resampling. Decoder/codec scratch, peak pyramids,
waveform atlas, and allocator overhead remain outside this admission estimate.

- `paged_fallback_snapshot_survives_same_shape_replacement_after_hash` checks
  the byte limit, overwrites a verified WAV in place with equal-length data
  of opposite polarity, rejects a new capture, and requires the old ID, path,
  digest and positive samples from the prior capture at 48 and 44.1 kHz.
- `paged_fallback_charges_snapshot_only_while_importing` checks rejection
  one byte over the combined budget, admission exactly at the boundary and
  release of the encoded-byte charge.

```sh
bash /tmp/opencode/rd-env rustfmt --check --edition 2024 --config skip_children=true crates/rizz-media/src/{decode,import}.rs apps/rizzdaw/src/{media.rs,media/stream.rs,session/paged_tests.rs}
git diff --check 6d2c37c
```

Both exited 0. Cargo builds and runtime verification deferred to the
coordinator. I did not access forbidden sources (§0.2).

## First fallback verification · 2026-12-14

Base `b649d98`, regression `9bcea5d`, repair `0701272` (CR-008, R-MEDIA-02).
The WAV scanner can select resident resampling at the format header, before
seeing the data. Every admitted opt-in resident candidate now passes a full
digest check before decoding, including first reopen and Locate. For short
and rate-mismatched WAVs with a readable Hound header, rate, channels and
length are checked up front. All resident fallbacks stage the decoded handles
privately and check actual native metadata before publishing playback PCM.
Formats without this header check still rely on the saved size estimate for
admission. Separate file reads do not provide filesystem snapshot isolation.

`paged_first_wrong_rate_fallback_checks_digest_before_decode` replaces a
96,000-frame 48 kHz recording with 144,000 frames at 44.1 kHz. It checks that
first reopen and Locate leave neither a loaded binding nor the replacement's
peak-cache file, then checks that matching bytes with an understated project
length cannot populate the session cache.

```sh
bash /tmp/opencode/rd-env rustfmt --check --edition 2024 --config skip_children=true apps/rizzdaw/src/{media/stream.rs,session/paged_tests.rs}
git diff --check b649d98
```

Both exited 0. Cargo execution deferred to the coordinator's integrated
checks; no runtime result claimed here. I did not access forbidden sources (§0.2).

## Mixed-rate resample follow-up · 2026-12-14

Base `3ab1795`, regression `d971bb9`, repair `712ab91` (R-IO-03).
`MediaCache::get_or_resample` holds the slot mutex through conversion;
`contains` in the fallback completion path could wait on that mutex on
the UI thread. The desktop now coalesces repeated requests before probing
slots, then rechecks the current document and latest device rate after the
single active batch finishes. Conversion uses the same sinc resampler on
the worker, outside the slot lock. Only a ready buffer with a still-current
native binding is inserted. Direct insertions do not increment the cache's
`get_or_build` counter. A rapid switch can wait for the previous batch to
finish in the background.

`paged_fallback_coalesces_slow_resample_and_rechecks_latest_rate` gates
the resident job before it acquires a slot. This exposes the second probe
as a duplicate pending job on the old path without timing a blocked UI.
It requires a single job through a concurrent WAV fallback, Stop and
44.1 → 48 → 44.1 → 48 kHz changes, then checks stopped position and both
buffers at the final rate. The gate is test-only.

```sh
bash /tmp/opencode/rd-env rustfmt --check --edition 2024 --config skip_children=true apps/rizzdaw/src/{media.rs,session/paged_tests.rs}
git diff --check 3ab1795
```

Both exited 0. No Cargo execution in this follow-up by coordinator request;
the new regression and combined build await the coordinator's results.
I did not access forbidden sources (§0.2).

## Independent review follow-up · 2026-12-14

On the integrated `f997ce1` Windows 0.8.3-based tree, red `2b68602`, fix
`d593d35`. This supersedes the original rate-switch limitation below.

- Stop reaches the audible graph while a prime is pending. Earlier deferred
  Play is discarded; musical seeks stay queued for the new graph. The reset
  deadline applies even with a pending prime. Expiry blocks recovery, closes
  the draft handoff and preserves the worker charge until thread retirement.
  A fake callback and deliberately unfilled handoff exercise both cases.
- Collect and rate fallback reuse verified native peaks by project media ID
  and digest. Tests require the same atlas `Arc` after each operation.
- R-IO-03: after a device switch, reverify the bound WAV on a worker, apply
  the existing shared resident admission estimate, and resample before
  submitting Seek/Play. Replacement with another valid WAV leaves the ID
  missing, the cache empty and automatic playback stopped. A fake 48 → 44.1
  kHz switch preserved tick 960 while stopped (24,000 → 22,050 samples)
  and tick 970 while playing (24,250 → 22,280 before a 256-frame block).
  Converted media stays resident until reopen. The admission limit can
  reject large projects. Reverification is not a filesystem snapshot.
- A batch of nine incorrect relative paths now retries all nine saved
  absolute paths on a single worker. The manual Locate cap remains eight.

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw --lib paged
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw --lib device_rate_changes_keep_ticks_and_loss_stops_transport
bash /tmp/opencode/rd-env rustfmt --check --edition 2024 --config skip_children=true apps/rizzdaw/src/{audio.rs,audio/pages.rs,session.rs,session/paged_tests.rs,media.rs,media/stream.rs}
git diff --check f997ce1
git diff --cached --check
```

1. Red exit 101: 9 passed, five failures matching the four findings
   (Stop and deadline were separate tests). Intermediate 14 passed; final
   **15 passed, 0 failed, 0 ignored, 317 filtered**, exit 0, including the
   playing/changed-file test, three stretch matches and one Link match.
2. Resident rate/loss regression passed once before and once after the fix,
   exit 0, 1 passed each, 330 then 331 filtered. Four existing unused
   workspace dependency warnings in Cargo runs.
3. Formatting and both whitespace checks exited 0. Linux fake/null only;
   no hardware, Windows, plugin fixture, full gate, clippy or RSS rerun.
   No dependency or contract request. I did not access forbidden sources (§0.2).

## Original implementation

Base `9ab2d76`, red `0cdafb6`, wiring `cf5fc54`, further red `92e3208`,
candidate `9a530d7`. CR-008 desktop M2, review pending. See
`apps/rizzdaw/src/{media/stream,audio/pages,session/paged_tests}.rs` and
their parents. Compared the leased entry points to `e4dadca`; Windows
integration and checks on that line remain with the coordinator.

## Scope and recovery

- Start the desktop with `RIZZ_PAGED_PLAYBACK=1`, open a saved project and
  let verification finish. Restore the default by unsetting the variable,
  restarting and reopening. Fresh drops and generated prints stay resident.
  Reopen/Locate require the saved digest. M1 scans same-rate WAVs longer
  than 8,192 frames and checks format, builds disk peaks and rereads one
  verified page at a time for the exact 16-frame min/max/RMS desktop atlas.
  Short, resampled or unsupported sources report the resident reason.
  Invalid/changed files enter the existing missing-file path. Collect
  verifies the new paths asynchronously and keeps the controller and undo.
  `Session::paged_source` and `paged_generation` expose binding invalidation
  on reset/reload/relink for M3. Seek epochs remain engine-owned.
- Prime off the UI and callback. A newer rebuild invalidates the pending
  handoff; queue-full preserves the ready draft. Each worker holds only its
  engine endpoints after handoff and pumps until the plan drops, including
  while successors are pending. Shutdown joins off RT. A blocking OS read
  can delay shutdown. Failed preparation or capacity refusal queues Stop;
  release pins, restore availability and press Play to rebuild. A device
  rate change requires reopening for resident resampling or restoring the
  original rate. Live read errors report once per worker and continue
  pumping. Restore transient access to recover; changed metadata/content
  requires fresh verification. UI notices sample cumulative missing source
  frames, pressure, recovery and sticky failure on the latest submitted
  plan, throttled to two seconds. Short-lived predecessors can retire
  between polls. Cold jumps can miss frames.
- Per desktop: seven live/preparing/retiring pools × 32 pages × 65,536 B =
  14 MiB PCM; one serialized scan/atlas pass uses one additional PCM page.
  Per live pool: one outstanding disk read, 128 KiB reader scratch, 16
  pages/window, engine ready/return depth one and eight demands. One draft
  channel slot per prime, seven diagnostic slots, 64 deferred transport
  commands, eight queued Locate batches. Overflow is reported. Index,
  schedule, thread stacks, peaks and UI atlas are separate; the latter
  grow with duration. Resident fallback admission uses a shared 512 MiB
  estimate of native plus resampled PCM from saved metadata. This is not
  a hostile-input or total RSS bound; fresh imports are outside it.
- Offline audit by inspection: export/mastering and bounce use the isolated
  snapshot/CLI path (separate `RIZZ_PAGED_EXPORT` switch, strict render
  errors). Consolidation checks resident cache entries, capture guide rejects
  unavailable media warnings, Link preview requires resident pins and Studio
  follow requires a cache hit. Reopen resident for those workflows. Native
  pattern freeze renders from the recipe. No live plan enters an offline
  renderer. Stretch, real CLI delivery and hardware combinations need their
  own integrated checks.

## Commands and results

```sh
bash /tmp/opencode/rd-env env CARGO_TARGET_DIR=$PWD/target CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 cargo test --locked -p rizzdaw --lib paged
bash /tmp/opencode/rd-env rustfmt --check --edition 2024 --config skip_children=true apps/rizzdaw/src/{audio.rs,audio/pages.rs,session.rs,session/paged_tests.rs,media.rs,media/stream.rs,media/freeze.rs}
git diff --check 9ab2d76
```

1. First two runs both reached the wired tree (the cold build compiled
   dependencies during editing): 3 passed, 311 filtered each. Restored only
   leased paths to `0cdafb6` for isolated red: exit 101, absent pages and
   adapters plus two incorrect `Ticks::new` calls fixed in `cf5fc54`.
   `92e3208`: exit 101, 4 passed, 2 failed: Collect left generation 3
   unchanged; renaming the WAV changed Unix ctime so recovery correctly
   required fresh verification. Fixed Collect and simulated transient loss by
   renaming the containing directory. Then 6 passed and final **7 passed,
   0 failed, 0 ignored, 311 filtered** (exit 0; four existing unused
   workspace dependency warnings). Six desktop tests plus one existing
   Link selection match. Disposable generated mono PCM16, 48 kHz, 96,000
   frames at 8192, replacement at 1024, short 8,192 frames at 4096. Tests
   set the per-session selector directly to avoid mutating the process
   environment. Null driver verifies seek/meter activity, undo, old-plan
   pin/retirement, full reader budget with Play retry, changed-file rejection,
   Locate, Collect, short fallback and reported starvation followed by audible
   sample levels on the same plan. Temporary fixtures removed by staging.
2. Focused formatting and diff checks exited 0.

Targeted scope only: no full gate, clippy, persistence faults, RSS/performance
matrix, Windows, plugin, physical-device, listening, or M3 integration run.
No dependency or contract request. I did not access forbidden sources (§0.2).
