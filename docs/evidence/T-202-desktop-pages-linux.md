# T-202 · Desktop WAV page preview · Linux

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
