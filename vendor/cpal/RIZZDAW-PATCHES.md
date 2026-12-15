# CPAL 0.18.2 — local patch register

Apache-2.0; see [LICENSE](LICENSE). Source: [crate](https://static.crates.io/crates/cpal/cpal-0.18.2.crate),
SHA-256 `6f02e8d0327b42d3e2e4ab2119af397344eb9fc54a34bf0ddeaa1277af8681f1`
([index](https://index.crates.io/cp/al/cpal)); packaged Git revision
`e1612d5d98152f8dc2a62e1b51ef7cbf4f7f26b7` per `.cargo_vcs_info.json`.
Compare to the published package, including its normalized manifest, not a Git checkout.
The workspace uses `[patch.crates-io]` with the same exact version, so its lockfile
does not authenticate this path dependency.

## Differences

- T-192 review, `src/host/wasapi/device.rs`: guard the endpoint ID returned
  by `IMMDevice::GetId` during `Device::id` conversion, including errors.
  This matches the existing RAII ownership in the adjacent lookup paths.
  [Allocation contract](https://learn.microsoft.com/en-us/windows/win32/api/mmdeviceapi/nf-mmdeviceapi-immdevice-getid).

- `src/host/wasapi/{device,stream}.rs`: build the stream client and obtain, use
  and release capture/render and clock services on the COM-initialized worker.
  Resolve pinned endpoints by ID; bypass the config cache; move monitor ownership;
  return initialization status synchronously. Optional `CPAL_WASAPI_COM_TRACE`
  logs setup/teardown milestones, not individual COM calls. This addresses the
  [service-thread defect](../../docs/evidence/T-102.md). It does not guarantee
  bounded shutdown, apartment-safe notifications or COM-free activation callbacks.
- Same two files plus `src/lib.rs` and `src/capture_start.rs`: T-159 narrows the
  local [startup workaround](../../docs/evidence/windows-clip-view-integration.md).
  Count suppressed flags across the process. Report a flagged forward jump
  between adjacent valid positions even in the first `sample_rate / 10` frames;
  report every subsequent flag, including at position zero. First-packet and
  invalid-clock losses remain ambiguous. Local only; requires native verification.
- `src/host/mod.rs`: allow dead code on `frames_to_duration` (Windows build warning).
- T-159, `src/host/wasapi/stream.rs`: share ownership of the command event
  between builder/handle and worker. Failed startup drops both owners; a
  surviving handle can safely signal after worker exit. Local; not upstream.
- T-159, `src/host/wasapi/{mod,stream,packet}.rs`: return acquired buffers
  once on the owner thread, including timestamp errors and unwinds. Discard
  incomplete output using the WASAPI silence flag. Handle empty success before
  accessing capture data and use preallocated aligned scratch for silent
  packets. Borrow services rather than cloning per wakeup.
- T-159, `src/host/wasapi/{device,stream}.rs`: notification callbacks flag
  and wake only. Classify with the stream owner's enumerator. Bind the event
  to callback lifetime and retain the callback if unregister fails. Local.
- Windows integration, `src/host/wasapi/stream.rs`: close the MMCSS task
  handle. `boost_current_thread_priority` now returns the
  `RtPriorityHandle` and a worker-scope guard demotes it on exit; upstream
  0.18.2 discards it, and since the type has no `Drop` every stream worker
  leaked one kernel handle (measured natively: exactly one handle per
  open/close cycle, gone after the fix). `AvRevertMmThreadCharacteristics`
  is the only close path and runs once per thread at teardown, never in the
  audio callback. This is a backport of upstream cpal `68f6f75` (2026-10-19,
  "fix(wasapi): revert MMCSS registration when the audio thread exits"),
  not an upstream candidate.
- T-212, `src/host/wasapi/stream.rs`: when MMCSS promotion and the
  `SetThreadPriority` fallback both fail, `boost_current_thread_priority`
  returns `ErrorKind::RealtimeDenied` with both causes in the message
  instead of the `BackendError` produced by the generic Windows error
  conversion. A successful `SetThreadPriority` fallback still returns
  `Ok(None)`. Local; not upstream.
- Packaging: omit the crate's `Cargo.lock`; retain Cargo's `.cargo-ok` marker
  (`{"v":1}` without newline); add this register. All remaining 74 files match.
- MMCSS is an upstream `realtime` feature selected by the workspace; the
  handle-lifetime correction above is a source backport of upstream
  `68f6f75`. No dependency or manifest edits inside the crate.

See [independent review](../../docs/evidence/T-158-cpal-review.md) for hunk map,
risks and native acceptance criteria; [drafts](../../docs/upstream/cpal/) target
a different upstream revision and must not be applied here.

## Maintenance

From the workspace root, `python3 tools/check-cpal.py` checks every file offline
(Windows: `py -3 tools/check-cpal.py`). Add `--crate PATH` to verify a local
archive against the published digest and compare its members. For a readable
diff extract that verified archive outside the repo and run
`git diff --no-index -- path/to/cpal-0.18.2 vendor/cpal` (exit 1 = differences).

For each intentional change review the diff, update this register and adjust
only the affected SHA-256 entries in `LOCAL` in the checker, including this file.
If touching another upstream file, move its digest out of the unchanged set too;
recompute that set **from the verified archive**. Re-run both checks. Never
refresh pins from an unreviewed working tree. On upgrade reassess each patch
against upstream and repeat native lifetime, capture and failure-path checks.
Remove the path override, register and checker together only after a released
dependency satisfies those checks and the workspace lockfile is regenerated.
