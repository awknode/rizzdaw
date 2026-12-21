# T-250 · V8 compatibility print · independent Linux review

**Verdict: pass for the worker only.** No blocking defect found in
`1224cae..bfe9de7a0a7003ee9b76237643075c548bb02f1c` under the documented
caller contracts. This does not sign off slot activation, save integration,
hosted freeze, or the separate score/host fixes. Static review, 2026-12-14.

## What the worker establishes

- **Identity** (`crates/rizz-engine/src/forge_print.rs:39–50,97–143`).
  BLAKE3 covers recursively sorted object keys, ordered arrays, the v1 score
  including device but excluding `renderKey`, renderer revision, constant
  tempo bits, sample rate and all five input groups. Provisional media and
  wrapper IDs are generated afterwards. Transport loop settings do not affect
  this linear origin print. Change the revision when render semantics change.
- **Originals and notes** (`forge_score.rs:84–179,237–282`). The worker builds
  the extension from originals, then compiles a private one-clip wrapper via
  the reopen path. IDs, media/native rate, placement, trim, gain, fades,
  shape, name, color and pattern-bearing passthrough survive as JSON data.
  The pattern stays nested. Gain/fades are retained metadata, not applied
  a second time to the shared instrument. Native offsets are rescaled;
  `SynthBudget::parse` retains original tick/key and `Score::place` clips
  half-open intervals. Stable global ordering precedes lane allocation.
  Empty clip arrays fail; if all notes trim away, last off defaults to zero.
  Tied same-key notes can occupy separate lanes. No transport wraps or
  repeated patterns are synthesized by the print loop.
- **Completion** (`forge_print.rs:62–79,252–299`; `forge_node.rs:735–775`).
  Absolute frames advance in blocks of at most 1024. Before the latest off,
  silence cannot stop processing. Afterwards voice IDs, residual slot output
  and hook state keep rendering active. Both the loop and final check reject
  pending tails at off + 30 s, even when the end is tick-aligned. Tick padding
  cannot extend the budget. The padded span must fit 3600 s and 2 GiB of
  stereo f32 payload. Counted nonfinite output aborts publication.
- **Bytes and errors** (`forge_print.rs:169–250,285–299`). The worker finalizes
  and syncs a newly created sibling file, reopens it, checks regular-file
  type, stereo float format/rate, duration and exact header-plus-payload
  length, and compares actual PCM against the streamed little-endian digest.
  Reuse checks the saved key and hashes the entire actual WAV against the
  saved media digest. A hard link, not the preliminary existence check,
  prevents replacing a racing destination. Link failure propagates; no copy
  fallback. Staging removal is best effort. This assumes a trusted media
  directory; no directory sync or filesystem write protection is established.
  No new callback path to file I/O or allocation was introduced.

## Integration conditions and remaining evidence

`Inputs` is descriptive JSON; `publish` separately takes a patch and mutable
hooks. The same plan could render different bytes with different hooks and
still verify against each returned digest. Resolve both from one immutable
snapshot, including effective defaults, tables, macro mappings/values,
automation, modulator dependencies and upstream content/revisions. Fresh FX
hooks must report pending state across silent gaps. Recompute before save,
reserve other clip IDs, retain source media, and replace the document only
after successful publication. A file digest alone cannot prove that binding.

`tests/forge_print.rs` covers two trimmed equal-key clips (frames 6000–12000),
shared release and stereo bit comparison, zero padding, wrapper reconstruction,
repeat bytes, cutoff-only change, stale key, bit damage, truncation, missing
file, duplicate IDs, key dimensions, invalid output, stuck FX, existing path
and span bounds. Add cases for enabled transport loop vs disabled, all notes
trimmed away, off/on lane reuse at frame 1024, delayed echo after silence,
non-aligned tail expiry and competing publishers. In-memory reconstruction
does not exercise the V8/V9 old-reader single playback, resave, future opaque
version or atomic save failure journeys.

## Checks and provenance

- `git diff --check 1224cae..bfe9de7` → exit 0. Inspected the series, relevant
  source/tests and the packet against AGENTS, SPEC §§0.2/2/3/4.1/10.5,
  STATUS, Forge design and CR-014.
- Builder evidence `/tmp/opencode/nl1-8894eaf/T-250-print.log`: two runs
  report 5 print tests passed, 0 failed. Earlier Clippy chunk diagnostics
  and later `forge_score.rs` E0599 are recorded; reviewed code uses
  `as_chunks_mut` and `bfe9de7` imports `EngineCommandSink`. Integrator rerun
  pending. No builds, tests, Clippy or platform gates run by this reviewer.
- No contract changes or dependencies requested. I did not access forbidden
  sources (§0.2).
