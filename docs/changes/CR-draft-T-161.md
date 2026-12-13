# T-161: matrix entry point

**Status:** Proposed — needs owner acceptance, 2026-12-13.

**Reason:** R-PERF-04 needs a repeatable Windows buffer/rate sweep.
**Old behaviour:** `scripts/` has no unattended audio matrix.
**New behaviour:** integrator to `git mv scripts/audio-matrix.py scripts/audio-matrix.py`;
until then run it in place. It launches the desktop binary once per cell, keeps
the actual negotiated settings in each JSON and emits one CSV, even if a device
fails on one configuration. `measured` denotes completion, not a performance pass.

**Affected crates and tasks:** rizzdaw, rizz-audio-io, T-161. **Compatibility
impact:** no format, contract or dependency change. **Checks to rerun:**
`scripts/check.ps1`, eight-cell matrix on WASAPI and null, unsupported device,
forced-period endpoint and pre-existing destination.
