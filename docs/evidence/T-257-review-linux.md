# T-257 · K1 independent Linux static review · d82a5c6..4743373

**Request changes — preserve an unrecognised project key on write; harden
detection against finite magnitude extremes.** Scale tables, degree/snap
boundaries, Krumhansl-Kessler profiles and ordinary detection cases check
out.

## Findings

1. **`ProjectKey::apply` overwrites unknown/corrupt `org.rizzdaw.key` data.**
   `scale.rs:286-301` inserts over any existing value without rejecting one
   that `read` cannot parse as v1. The test at `scale.rs:504-507` explicitly
   asserts `apply` succeeds on a v2 key after `read` rejects it. This drops
   future or compatibly extended key fields, unlike the project-extension
   convention in `sections.rs` and track automation, which refuse to rewrite
   an unrecognised version. Reject `apply` when an existing key value is not
   a valid v1 object (leaving the document unchanged), and change the test to
   assert the v2 value survives.

2. **Key detection is not scale-invariant for finite extreme weights.**
   `detect_key` (`scale.rs:178-200`) centers and squares the raw histogram
   without normalizing. Positive scalar multiples of the same histogram
   should give the same correlation ranking. Independent `python3 -B` probe:
   a C-major run with duration 1e−200 per note returns `[]` because
   `chroma_energy` underflows to 0; the same C-major run at 1e200 returns
   zero scores ranked to C major, a D-major run at 1e200 also ranks C major
   first, and weights at `f64::MAX` produce `NaN` scores after the mean
   overflows. Normalize by the largest positive entry before centering (or
   otherwise guard magnitude) and add a positive-scalar invariance test.
   Normal musical weights are unaffected.

## Verified by inspection

- All 16 interval tables match their standard definitions, including
  ascending melodic minor, phrygian dominant `[0,1,4,5,7,8,10]` and Hungarian
  minor `[0,2,3,6,7,8,11]`; `Scale::ALL` covers all variants.
- `degree_to_key` is 1-based with signed euclidean wrapping consistent with
  its documented degree-0/negative convention and C4 = MIDI 60; MIDI 0..=127
  bounds and `i32::MIN`/octave extremes return `None` safely. `contains`
  normalizes pitch classes. `snap` leaves in-scale notes unchanged, respects
  requested direction, breaks nearest ties downward, and returns the input
  at MIDI bounds with no tone further in that direction.
- Krumhansl-Kessler major/minor constants match the published 1982 profile
  values and cite Krumhansl & Kessler (1982) and Krumhansl (1990). Rotation
  direction is correct; C-major and A-harmonic-minor runs rank C major and
  A natural minor respectively; flat/non-finite histograms return empty;
  score/root/major-minor tie ordering matches `listen-design.md`.
- `ProjectKey` is a typed v1 object with `version`, pitch-class `root` and
  kebab-case scale; `read`/`apply` use the same top-level `extensions`
  envelope as `rizz-persist` `DocumentData` and `sections.rs`, preserve
  unrelated envelope fields and extensions, and add no persistence
  dependency. No audio-thread path or `rizz-core` contract change.

## Checks run / not run

- Read `AGENTS.md`, `docs/SPEC.md` §0.2, `docs/STATUS.md`,
  `docs/next-level/ledger.md` storage policy, `docs/next-level/k-compose.md`,
  `docs/listen-design.md` A4, both task commits and the builder log
  `/tmp/opencode/nl1-8894eaf/T-257.log` (7 passed; clippy finished; exit 0).
- `git diff --check` → clean (exit 0). Independent `python3 -B` stdin
  arithmetic probes only; no files written.
- Did not run Cargo builds, tests, clippy, rustfmt or the full gate; the
  builder log was not independently re-executed.

I did not access forbidden sources (§0.2).

---

# T-257 · K1 independent Linux re-review · d61e7fe..395bb16

**Approve — both prior findings resolved; no blocking findings.** HEAD
`395bb1677838daf0b12b0fd4747552fa48a9bfba` (`task/T-257-nl-k1`, clean
status). Only `crates/rizz-engine/src/music/scale.rs` changed since
`d61e7fe`.

## Findings resolved

1. **Key overwrite protection fixed.** `ProjectKey::apply`
   (`scale.rs:295-312`) now parses any existing `org.rizzdaw.key` through
   `from_value` before inserting, so malformed/v2/future/extra-field keys
   are rejected and the input document is left unchanged (mutation occurs
   only on the returned clone after validation). Valid v1 keys can still be
   replaced, and unrelated envelope fields/extensions are preserved. Tests
   cover fresh insert, valid replacement, seven corrupt key values
   (including v2, bad root/scale/extra/missing field, null, array),
   immutability on rejection, and non-object `extensions`.
2. **Detection normalization fixed.** `detect_key` (`scale.rs:174-221`)
   rejects non-finite input, divides all bins by the maximum absolute
   magnitude (returning empty when zero), then centers and correlates.
   Normalized entries are bounded by 1, so mean/energy/covariance cannot
   overflow; positive scalar multiples are invariant, equal/nonzero
   histograms still return empty, and `f64::MAX` scores remain finite.
   Added test covers 1e-250/1e250 factors on C-major and D-major runs,
   score equality to 1e-12, `f64::MAX` weights, flat `f64::MAX`, and
   NaN/±Inf bins.

## Verified by inspection

- Prior scale tables, degree wrapping/snap bounds, Krumhansl-Kessler
  profiles/citation, and typed versioned `ProjectKey` remain unchanged and
  valid; no new dependencies, no `rizz-core` contract edit, no audio-thread
  path, no persistence dependency.
- `/tmp/opencode/nl1-8894eaf/T-257-fix.log`: 8 `music::scale::` tests
  passed (`test result: ok. 8 passed; 0 failed; 86 filtered out`), clippy
  `-D warnings` finished, `EXIT:0`.
- `git diff --check d82a5c6..HEAD` → clean (exit 0); independent
  `python3 -B` stdin probe reproduced normalized ranking/score invariance
  at 1e-250/1e250 and finite C-major ranking for `f64::MAX` bins.
- Did not run Cargo builds, tests, clippy or rustfmt; builder log not
  independently re-executed.

I did not access forbidden sources (§0.2).
