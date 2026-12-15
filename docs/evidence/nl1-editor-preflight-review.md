# Independent editor preflight · Linux static review

Frozen lead diffs via `git show`; excludes my earlier B6 implementation.
No independent test runs in this review. Lead reports 36 passes and strict
Clippy at 9f2977b; that result predates later bank changes.

- **e7cbb0e — accept.** Append is available only after the last visible
  slot, below the eight-slot cap. Collapse/expand checks include the hidden
  controls themselves. Duck drag checks unchanged state during movement,
  one undo on release, and restoration of the old patch.
- **08df823, 24bc6fe — accept display and accumulator only.** Source ID
  comparison rejects stale inputs. Silence floors at −60 dBFS, while a
  missing reading stays absent. A half-scale peak is −6.0206 dBFS. Stereo
  absolute maxima and per-sample decay make a 0.1 ratio after 0.3 seconds
  independent of block size. Single atomic writer, no callback allocations
  observed. Render integration remains a separate lease.
- **9f2977b, 0ef0bc4, de481b2 — accept.** Binding checks the slot against
  requested inputs and hashes ordered table fingerprints and the defaults
  version. Publication consumes the bound patch. Typed fixture JSON removes
  malformed-string ambiguity. Exact-name worker cache tests cover same-bank
  sharing, missing names and reconstruction with a fresh cache.
- **64a3242 — accept synthesis; output safety follow-up.** Per-kind seeds,
  edge fades and mono PCM tests cover reproducibility, headroom, endpoints
  and timbral differences. `sound.py::generate` accepts existing directories
  and opens named WAVs with `wb`, so an existing file or symlink target can
  be truncated. Require fresh output or exclusive creation before exposing
  this generator on user-selected output paths.

No contract change requested. I did not access forbidden sources (§0.2).
