# Core architecture · native evidence queue

Start from the [ledger](../architecture/core-upgrade-status.md). The original
baseline includes CR-005. The production authority is now Windows 0.8.3 at
`f89ea81`, including CR-006 and CR-007. The candidate also contains the
[0.8.3 publication record](../evidence/windows-production-083.md) at `eb6a407`.
Keep the current Windows release
pipeline and versions. Use a fresh profile, target directory and local fixture
cache for each checkout. Record compiler, commit, power mode, device, negotiated
format and actual callback histogram.

1. Follow [verification](../parallel-core/verification.md) on the reconciled source. Run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` and `cargo test --locked -p rizz-persist --features fault-injection`. Keep separate results for opted-in tests and desktop journeys.
2. R-PERF-01: 32 × 8, 97 devices, single-thread 256, ≥8× offline. Separately test the physical R-PERF-04 gate for 600 seconds at actual 48 kHz/256, no xruns and ≤40% weighted mean load. Do not substitute a last buffer count, 480-frame run or null backend. Test rate/device changes and recovery. Report 64 and 128 only where supported. Physical latency needs a measured loopback.
3. Repeat native references on matched inputs with declared block sizes. Return digests and differing sample locations, not just file sizes. Never regenerate goldens to pass a comparison.
4. For each installed plugin report scan, instantiate, process, restore, editor/DPI, print and export separately. Verify main-only stereo versus actual routing. Retest consent, quarantine and stale caches, including moved and missing modules. Do not distribute commercial modules.
5. Follow the integrated musical journey on a disposable copy of Night Market. Record blind matched and untrimmed listening separately. Record hardware, UI and commercial plugin gaps independently of synthetic Linux results.

For the 0.8.3 reconciliation, compare the released and candidate behavior
with the default environment first. Re-run the eight-class matrix, including
instruments with audio inputs and the large automation table. Verify old v1
and v2 caches, quarantined failures, requested rescan, restored instrument
consent and mono print-only availability. Re-run the released acceptance
workflow. Record any change in bus classification, actual main output or
editor behavior per class, independently of the opt-in synthetic cases.

### Candidate-specific checks

* Use a fresh profile and compare the seven-class default VST3 fixture with
  `RIZZ_MAIN_ONLY` unset. In separate runs set `RIZZ_MAIN_ONLY=0` (strict)
  or `1` (experimental), restart the host and scan helper and request a rescan.
  Check [post-activation changes and parameter remapping](../evidence/T-202-vst3-reconcile-linux.md),
  stale class role before state restore, and unchanged GUI quarantine after a
  CLI scan with a different search path. Remove the variable to roll back.
* On a private project with a long same-rate WAV, compare resident playback
  with `RIZZ_PAGED_PLAYBACK=1` on reopen. Seek, wrap a loop, press Stop while
  preparing, Collect twice, replace a file, Locate, and change the device rate
  while stopped and playing. Record the transport tick, missing-frame count,
  verified fallback reason, working set and recovery behavior. Test preview,
  estimate and print across cancellation, relink and project reset. Check
  that rejected work leaves no orphan WAV or undo entry. Restart without
  the variable and reopen to recover resident behavior.
* Separately run CLI `render` with `RIZZ_PAGED_EXPORT=1`. Compare PCM and
  frame count against resident at 64, 256, 480, 512 and 4096. A changed
  source, persistent processing failure or failed restart must leave no
  published file. Check [fallback limits](../evidence/T-202-export-review-linux.md)
  before trying resampled inputs. Unset the variable after testing.
* The new [Link transport](../changes/CR-draft-T-195.md) is a draft. Its
  synthetic tests use in-memory keys. File ownership, private Windows ACLs,
  reparse points and file replacement require separate native validation.

After an H1 device run use `python tools/check-soak.py <report.json>` to independently check numeric playback conditions. Exit 1 records rejected measurements, 2 malformed input. Confirm the reference project, binary, physical device, format, listening and any new worker or starvation counters separately. A diagnostic with mixed periods remains useful even though it cannot qualify for the fixed-period gate.
