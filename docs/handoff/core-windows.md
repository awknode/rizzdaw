# Core architecture · native evidence queue

Start from the [ledger](../architecture/core-upgrade-status.md) and preserve Windows changes made after `87da6e9`. The baseline already includes CR-005. Keep the current Windows release pipeline and versions. Use a fresh profile, target directory and local fixture cache for each checkout. Record compiler, commit, power mode, device, negotiated format and actual callback histogram.

1. Follow [verification](../parallel-core/verification.md) on the reconciled source. Run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1` and `cargo test --locked -p rizz-persist --features fault-injection`. Keep separate results for opted-in tests and desktop journeys.
2. R-PERF-01: 32 × 8, 97 devices, single-thread 256, ≥8× offline. Separately test the physical R-PERF-04 gate for 600 seconds at actual 48 kHz/256, no xruns and ≤40% weighted mean load. Do not substitute a last buffer count, 480-frame run or null backend. Test rate/device changes and recovery. Report 64 and 128 only where supported. Physical latency needs a measured loopback.
3. Repeat native references on matched inputs with declared block sizes. Return digests and differing sample locations, not just file sizes. Never regenerate goldens to pass a comparison.
4. For each installed plugin report scan, instantiate, process, restore, editor/DPI, print and export separately. Verify main-only stereo versus actual routing. Retest consent, quarantine and stale caches, including moved and missing modules. Do not distribute commercial modules.
5. Follow the integrated musical journey on a disposable copy of Night Market. Record blind matched and untrimmed listening separately. Record hardware, UI and commercial plugin gaps independently of synthetic Linux results.
