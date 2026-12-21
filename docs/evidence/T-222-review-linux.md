# T-222 (K8) independent review · Linux (static)

Base `bc0699a`, head `a53b92e`. Reviewed commits `c673dbc` (red tests),
`dd96b30` (generators + CLI), `d86b537` (help), `a53b92e` (eight-bar
snapshots). Worktree only; no Cargo builds, network, pushes, subagents or
worktree deletion were used. This is a static review, not a test run.

## Checks actually run

- `git diff --check bc0699a..a53b92e` → exit 0 (no output).
- `git diff --stat/--name-status`, `git show` for all four commits, and
  `git grep` for module declarations at `c673dbc` and `a53b92e`.
- Read `AGENTS.md`, `STATUS.md`, `docs/SPEC.md` §0.2/§2/§3, `k-compose.md`
  K8, `verification.md`, `crates/rizz-engine/src/rack.rs`,
  `apps/rizzdaw-cli/src/{main,rack}.rs`, `tests/rack.rs`, and
  `apps/rizzdaw/src/studio/drums/generate.rs`.
- Python arithmetic check of per-half versus total frame rounding (not a
  substitute for running the Rust tests).

## What holds (static verification)

- **Scope/format:** diff touches only
  `apps/rizzdaw/src/studio/drums/generate.rs` (owned),
  `apps/rizzdaw-cli/src/rack.rs` (owned) and two HELP lines in
  `apps/rizzdaw-cli/src/main.rs`. No workspace/Cargo/core or rack-format file
  changed. `Rack::validate` still accepts v2 only at length 16/32/64.
- **Semantics:** `euclidean(3, 8, 0)` yields `x..x..x.` (formula
  `((step+n-rotation)%n*k)%n < k`, line 33); rotation signs match the test.
  `fill` writes exactly the final 4 or 8 steps, snare 1/16 first half then
  ratchets=2, tom pitch ramp, kick clears the span (lines 70–111). Build
  density is 2/4/8/16 per bar for 4 bars and 2/2/4/4/8/8/16/16 for 8;
  final bar of the final snapshot gets ratchets=2 (lines 116–168). Half-time
  picks the loudest snare cell per bar, moves it to step 8 (beat 3) with its
  expression, and thins kick to steps 0/8 (lines 173–221). Unit tests assert
  these exact numbers.
- **Eight-bar print:** `apply_build(…, 8)` splits `build_plan(8)` into two
  four-bar chunks, clones the source, sets `version=2`, `length=64`, keeps
  other pads, calls `validate()` on each snapshot, and leaves the source
  rack unchanged (lines 143–168). CLI stems/validates each snapshot, renders
  each 4-bar rack and concatenates (rack.rs 185–215). The existing format is
  not extended.
- **Frames/determinism at 120 BPM/48 kHz:** total steps = 64+64 = 128;
  `step_frames = 15*48000/120 = 6000`; each half renders 384,000 frames;
  total is 768,000 frames exactly (resize/truncate are no-ops). `Rack::render`
  uses fixed seeds and deterministic sorting, so repeated renders are
  deterministic. At 120 the WAV is Float32 stereo 48 kHz, 768,000 frames
  (16.0 s per the new test; static, not executed).
- **Ambiguous combinations:** all `--build 8` combinations with another
  generator are rejected before rack mutation (rack.rs 139–146); duplicate
  options are rejected; PAD/K/N/ROT/VEL and fill syntax are range-checked.
- **No existing test files were changed** in `bc0699a..a53b92e`; the only
  edited tests are in the newly added `generate.rs`/`rack.rs`.

## Findings

1. **Red tests were unreachable, and the module is still not wired into the
   app (medium/process).** At `c673dbc`, `generate.rs` was the only file
   added; neither `apps/rizzdaw/src/studio/drums.rs` (only `drop_pad`, `grid`,
   `panel`, `rhythm`) nor `apps/rizzdaw-cli/src/rack.rs` declared
   `mod generate`. The red tests therefore were not compiled by any crate;
   Cargo could not have reported them red. (The original rotation assertion
   also called `Vec::rotate_right` expecting a returned value.) At head,
   `generate.rs` is still absent from the app module tree and is compiled
   only through `#[path = "../../rizzdaw/src/studio/drums/generate.rs"]` in
   the CLI (rack.rs line 15). Consequently `cargo test -p rizzdaw` will not
   run these generator tests, and the Studio does not yet expose the
   generators despite the module doc comment and `allow(dead_code)` note.
2. **Ambiguous 4-bar combinations remain accepted and order-dependent
   (medium).** Only `Build(8)` is checked at rack.rs 139–146.
   `--fill snare:2 --build 4` and `--build 4 --fill snare:2` both succeed
   with different snare lanes because operations execute sequentially and
   build clears/overwrites the whole snare lane; `--build 4 --half-time`
   collapses the build to one hit per bar. The new rejection test covers only
   `--build 8`. Either reject build-plus-generator combinations for both
   lengths or document the application order and pin it with tests.
3. **New CLI behavior is tested through a private function, not the
   executable (medium/coverage).** Both new tests in `rack.rs` call
   `beat(&args)` directly (lines 350–353). No new test in
   `apps/rizzdaw-cli/tests/rack.rs` invokes `CARGO_BIN_EXE_rizzdaw-cli` with
   `--euclid`, `--fill`, `--build`, `--half-time`, or an 8-bar build. Static
   routing exists (`main.rs` `Some("beat") => rack::run`), but the executable
   path and repeated-run byte determinism are not covered. The
   `eight_bar_build_supports_pad_stems_and_matches_rack_render` test derives
   its expected audio from the returned pair, so it checks stemming/
   consistency rather than an independent oracle; the first test anchors the
   pair to `build_plan(8)`.
4. **Eight-bar JSON response changes the `rack` field shape (low/medium).**
   For 8 bars, `rack` becomes an array and is duplicated as `racks`
   (rack.rs 209–213; asserted by the test). The v2 rack document format is
   unchanged, but consumers that expect `reply["rack"]` to be one rack object
   can no longer feed it back to `beat -`; this response contract should be
   documented or simplified (e.g. a single explicit field).
5. **Edge semantics not covered (low).** `fill` and `half_time` preserve a
   pad's existing `cycle`; on a v2 rack with `cycle < steps` the fill cells or
   moved step-8 hit can be masked by cycle playback. Concatenating two
   independent 4-bar renders also fades/truncates tails at the bar-5
   boundary (e.g. the bar-4 step-14 snare tail), unlike a continuous 8-bar
   timeline. At other tempos the concatenated half lengths can differ by one
   frame from `round(total_steps*step_frames)` (137 BPM: 672,700 vs 672,701),
   which the resize/truncate silently absorbs; 120 BPM/48 kHz is exact.

## Not run / limits

No Cargo build, fmt, clippy or test command was run (forbidden by the review
packet). Therefore no claim of compilation or passing tests is made; all
green-test statements above are static inspection of the committed assertions
and code. Windows, hardware, MCP descriptions and docs outside the packet
were not verified.

**Clean-room attestation:** I did not access forbidden sources (§0.2).

## Re-review at 470cbed (follow-up to b49be0a)

**Verdict: all b49be0a findings are addressed statically; no blocking
findings remain.** Checks run: `git diff --check b49be0a..470cbed` → exit 0;
static inspection of commits `d9060c4` and `470cbed`. Same limits as above:
no Cargo builds, fmt, clippy or tests were run.

- **Red tests / Studio wiring:** `drums.rs` now declares
  `#[cfg(test)] mod generate;`, so the shared generator tests run in the
  Studio regression harness without adding a Studio UI surface (K8 has no UI
  requirement). The CLI includes the same source directly via `#[path]`.
- **Ambiguous combinations:** `rack.rs` now rejects every `--build 4|8`
  combined with another generator in either option order; both the internal
  test and executable CLI test cover fill/euclid/half-time in both orders.
  Non-build generator chains remain deliberately order-sensitive and are
  covered by the executable test.
- **Executable CLI coverage:** three new tests in
  `apps/rizzdaw-cli/tests/rack.rs` spawn `CARGO_BIN_EXE_rizzdaw-cli` and
  cover all new flags, pad stemming, rejection exit 64/no file, single-rack
  preservation, 8-bar pair metadata, 768,000 frames at 120 BPM/48 kHz,
  137/140 BPM frame counts, exact WAV bytes and repeated-run determinism.
- **Cycle correctness:** `fill` and `half_time` reset the edited lane's
  `cycle` to 0 (snare and kick for half-time; euclidean/build already did),
  so written/moved hits are not masked. The new unit test checks 32-step
  racks with `cycle=4` and confirms cleared cycles and audible hits.
- **Metadata contract:** single-rack and 4-bar responses keep the existing
  `rack` object and omit `racks`; 8-bar responses now return only the ordered
  `racks` pair (no duplicate/array `rack` field). Tests assert both branches,
  and v2 snapshot legality (version 2, length 64) remains unchanged.
- **Existing tests:** `apps/rizzdaw-cli/tests/rack.rs` changes are append-only;
  existing tests are unmodified. Internal test edits only update the 8-bar
  response expectation and expand combination rejection; generator semantics
  remain covered. The four-bar seam release and the one-frame 137 BPM pad are
  documented in code and pinned by the executable byte test.

Residual note (non-blocking): `docs/evidence/T-83.md` still describes only
the legacy single-rack beat reply/flags and was not updated; no behavior or
format regressions were found.

**Clean-room attestation:** I did not access forbidden sources (§0.2).
