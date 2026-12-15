# T-212 · Q3 independent Astra review (Linux)

**Ready for preview integration.** No blocking findings in `bc0699a..bf13256`
(implementation `28743e5`, integrator pins `bf13256`). Native acceptance remains open.

- `vendor/cpal/src/host/wasapi/stream.rs:894`: dual failure constructs
  `cpal::Error` explicitly with `ErrorKind::RealtimeDenied` and both error
  displays. This bypasses the Windows conversion's `BackendError` default.
  MMCSS success still returns `Some(handle)` for one worker-scope demotion;
  fallback success still returns `None`. No new unsafe operation or ownership change.
- `run_input` and `run_output` (lines 796, 836) emit the error unchanged
  and continue with an empty guard. Formatting and the existing error callback
  mutex occur during worker startup before the data loop, outside
  `Engine::process_block`. Capture (`capture/device.rs:133`) queues a nonfatal
  diagnostic; queue overflow remains independently fatal. Playback
  (`cpal_backend.rs:154,341`) reports no stream fault for this kind.
- The register matches Q3's `68f6f75` date and title and distinguishes the
  handle backport from the local mapping. Only the register and stream SHA-256
  pins changed; archive, pristine set, other pins and checker logic are intact.

## Checks run

- `git diff --check bc0699a bf13256` — exit 0, no diagnostics.
- `sha256sum vendor/cpal/RIZZDAW-PATCHES.md vendor/cpal/src/host/wasapi/stream.rs` — both full hashes match `LOCAL`.
- `python3 tools/check-cpal.py` — `cpal 0.18.2: OK (74 pristine, 9 locally pinned)`.

Offline source review only; no Cargo, archive comparison or remote provenance check.
On Windows run the MSVC gate and WASAPI input/output cycle tests. Exercise
MMCSS success, fallback-only success and forced dual denial in both directions.
Confirm only dual denial delivers one `RealtimeDenied` per worker with both
causes, capture and playback continue, and repeated teardown shows no handle growth.
