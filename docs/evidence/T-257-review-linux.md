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
