# T-258 · A5 independent Flash review · Linux

**Verdict: changes requested before integration.** The command reuses the
validated offline `listen` adapter, rejects unsafe style slugs, distinguishes
missing evidence from measured zero, and emits only catalogued recipe ops.
Two correctness issues remain in section/role handling and ready-to-plan fixes,
plus follow-up gaps for wobble, half-time and coverage.

Reviewed `abd2161` base plus lead commit `62eb4d5` and implementation
`f2b8119a85c9a23cca7a0204292fd5655acb3577` on `task/T-258-nl-a5`.
`f2b8119` touches only the owned `apps/rizzdaw-cli/src/critique.rs` and
`apps/rizzdaw-cli/tests/critique.rs`. Review was static; no builds, CLI
execution, network, nested agents, push or cleanup were run by the reviewer.

## Findings

1. **High — section findings ignore `active` roles and can approve a project
   playing an unintended instrument.** `critique.rs:947-978` checks only
   whether master spectral frames in a section exceed a `-100 dBFS` peak, and
   ignores `section.active` and `section.energy` apart from using bass activity
   for wobble and returning `active` in `target`. In the CLI test itself,
   `pulse_project` has only one track named `Bass`, while the minimal pack's
   first section is `Call` with `active: ["lead"]`; `section_activity.1` still
   reports `ok` because the bass is non-silent. A pack expectation that a lead
   or snare plays in a section is therefore not tested at all. Map style roles
   to project tracks (and fail or mark missing when a required role is absent)
   or capture the relevant track taps rather than unconditionally reporting the
   master peak as the section result.

2. **High — role-addressed repair snippets assume project track names equal
   style role tokens.** `sidechain_fix` (`critique.rs:379-414`) builds
   `{"op":"route","track":"bass","duck_from":"kick",...}` directly from role
   strings. The recipe selector contract accepts only a track UUID or exact
   unique track name (`agent/catalog.rs:101,223`), so on a project whose tracks
   are named `Bass`/`Kick` the emitted "ready-to-plan" snippet is rejected by
   `plan`. The CLI test does not catch this because its strict pack has no kick
   role and no ducks, so the sidechain fix is `null`; the golden unit test
   names roles exactly `bass`/`lead` and never runs `plan` on that route.
   Resolve roles against the loaded project's tracks before emitting a route.
   Also select a bass/sub duck rather than `ducks.first()` when a pack has
   several ducks; the first duck can target an unrelated role.

3. **Medium — wobble is reported missing on a range where the style schedules
   no bass.** `critique.rs:827-839` intersects measured bars with sections
   whose `active` contains `"bass"`, but if that intersection is empty it
   replaces `expected` with **all** measured bars. For the minimal pack
   (`Call` bars 1–2 lead-only, `Answer` bars 3–4 bass), adding a `wobble` tag
   and running `--range 1:1` reports wobble `missing` even though the style
   schedules no bass there. Likewise `bass_sections.is_empty()` in the filter
   at line 834 treats a missing bass-active section as "every bar expects
   wobble". Skip the wobble expectation when no measured bar belongs to a
   bass-active section (or report not-applicable), and add a non-bass-range
   test.

4. **Medium — the wobble finding accepts the journey band as evidence.**
   `modulation_active` and `modulation_depth` (`critique.rs:443-455`) OR/max
   `wobble` and `journey`. A3/A5's wobble check is specifically the
   `wobble_dbfs` 150–2000 Hz reading; a bar with `division: none` in `wobble`
   but an active `journey` reading is counted as wobble present. Use the
   `wobble` interval only for the wobble finding and its depth.

5. **Medium — half-time coverage ignores which sections activate snare.**
   `critique.rs:910-944` divides bars with `snare_on_three` by every measured
   bar. A style with half-time feel and silent/no-snare intro or break
   sections is marked `low` even when every bar that activates `snare` has the
   beat-3 hit. Restrict the denominator to bars where the style's `snare` role
   is active (or otherwise define and test the expected half-time bars).

6. **Low — sub-mono target crossover is not equivalent to listen's fixed
   band.** `critique.rs:640-694` marks the finding `missing` only when
   `sub_mono_below_hz > 120` or the rate is unsupported, but compare any
   value in `20..=120` against `summary.sub_correlation_ratio`, which listen
   measures over 20–120 Hz. A style target of 80 Hz is therefore judged by a
   wider band with no `note` explaining the approximation. Either state that
   approximation in the finding or mark exact crossovers below 120 Hz
   unavailable.

## What checks out

- `critique` calls `crate::review::listen::measure` directly once with
  `Source::Project { track: None }`; it does not spawn a nested CLI or render
  twice. Errors from `listen` become nonzero exit with no stdout.
- Findings always include `{id, severity, measured, target, where, fix}` with
  severities in `missing|high|low|ok`. `reading` distinguishes `null` missing
  evidence from finite `0.0`; `sidechain_dip_db: 0.0` is `low`, not `missing`.
  True peak is treated as a ceiling, clipping is `high` above zero, and
  out-of-range values get `low`/`high` consistently.
- Built-in snippets use valid catalogued ops, fields and ranges:
  `builtin.gain_pan.gain_db` in −60..24, `builtin.limiter.ceiling_db` in
  −24..0, `builtin.imager.mono_bass_hz` in 0..500, `builtin.equalizer` band 8
  gain in −6..6 (default high shelf), `tempo` in 20..999, and `route`
  `duck_db` in 0..24. `SUPPORTED_OPS` matches the current 18-op catalog
  (15 base plus `compose`, `tone`, `notes`). The CLI plans the loudness fix;
  the other built-ins are not exercised through `plan`.
- Style loading rejects missing/empty/control/non-UTF8 arguments, `..`
  traversal on both separators, bad slugs, duplicate JSON members, packs over
  256 KiB, non-regular `style.json` targets and symlinked style files, and
  runs `style::generate` validation before rendering. An intermediate
  directory symlink on an explicit path is not rejected by
  `symlink_metadata` on the path/candidate itself; this is low risk because
  explicit local pack paths are an intended input.
- Missing-evidence handling for high-rate sub band, `>120 Hz` crossover,
  empty `per_bar` and wavestate checks are covered by pure tests. Wobble
  reserves its unsupported `wobble` op and emits `fix: null` with a note
  rather than an unplannable snippet.
- Golden/clean tests exist, but the full golden finding list is asserted only
  against a synthetic JSON report. The real CLI test asserts selected
  measured values/severities and one plan round-trip; there is no real fixture
  project asserting the complete golden list, and the test helper duplicates
  the op allowlist instead of consulting `actions`/`plan`. Add a real fixture
  golden and plan-validate every emitted built-in/route snippet.

## Actual checks and log

- Read `AGENTS.md`, `docs/SPEC.md` §0.2/§2/§3/§4.1/§10.5, `docs/STATUS.md`,
  `docs/changes/CR-017.md`, `docs/listen-design.md`, the style and listen
  schemas, `examples/styles/{README.md,minimal/style.json,generate.py}`,
  `style.rs`, `review/listen.rs`, `review/listen/report.rs`, `listen.rs`,
  `agent/catalog.rs`, `agent/edit.rs`, device editing/descriptors, and both
  T-258 source/test files.
- `git status --short --branch` → clean on `task/T-258-nl-a5`;
  `git diff --check` → exit 0; `git show --name-status f2b8119` → only the two
  owned files.
- Inspected `/tmp/opencode/nl1-8894eaf/T-258.log` (291 lines). Lines
  128–139: `cargo test ... critique` bin tests 7 passed, 0 failed, 37 filtered.
  Lines 173–180: `--test critique` 3 passed, 0 failed, finished in 31.19s.
  Lines 182–291: `cargo clippy --locked -p rizzdaw-cli --all-targets -- -D
  warnings` finished dev profile, exit 0. Four repeated warnings concern
  unused workspace dependencies (`anyhow`, `clap-sys`, `raw-window-handle`,
  `realfft`), not crate warnings. The log contains no `fmt --check`,
  `git diff --check`, full Linux gate or Windows results; the reviewer did not
  rerun Cargo or the CLI.

Clean-room attestation: I did not access forbidden sources (§0.2).
