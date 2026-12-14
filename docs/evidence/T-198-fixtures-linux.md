# T-198 · L3 workshop prerequisites (Linux)

**Fixtures ready for review; activation blocked on A3 and boundary review.**
Base `ecb309d`, red `f6ce660`, fixture candidate `93991f2` on `task/T-198-L3`.
Independent review follow-up below; re-review pending. Review remains
[saved-project CLI only](T-190-linux.md).

## Reproduce

From the worktree root: `python3 -B tools/test_workshop_review.py -v`.
Red: exit 1, 1 failure (`Refusal not raised`): a project-only check in the
test double missed an unused absolute fallback. Intermediate: exit 0, 14 passed.
Final: exit 0, 16 passed, 0 failed or skipped. `git diff --check ecb309d`
exited 0 on the test changes. Private trees under the checkout were removed
by unittest cleanup. No rendered artifacts or cache files.

## What ran

- Existing bridge helpers: catalog across write/live/transport combinations,
  raw workshop names and depth, regular-file checks, real Linux symlinks and
  hard links, simulated directory reparse attribute. Neither `rizz_review`
  nor `rizz_render` was advertised. Mocked subprocess timeout verified the
  30-second argument, one attempt and sanitized error. The 1 MiB sizing case
  counts the serialized JSON-RPC envelope, escaped text copy, structured copy
  and newline. It measures where the line overflows; it does not enforce a cap.
- Test-only policy on altered copies of `tests/fixtures/projects/sample-v1.rizz.json`:
  every media row including muted and unused entries, relative path depth from
  the workshop, matching portable `abs_path` and `rel_path` only, disabled
  external slots and unknown project extensions. The fake uses marker bytes
  and SHA-256 in place of WAV decoding and BLAKE3. These copies are not CLI inputs.
- Test-only session: hash again before hits and publication, change bytes with
  size and mtime restored, move media, add a link during a hit, cancel, revoke,
  separate sessions and vary revision, scope, IDs, endpoints, rate, block,
  build, algorithm and settings. FIFO bounds are 16 entries and 4 MiB of
  report payloads, excluding keys and interpreter overhead.
- [Night Market observations](T-202-musical-linux.md) supply two **partial**
  report fixtures: master and independent dry peak, RMS and LUFS at −2 and
  −3 dB clip gain, ticks `[3840,15360)`, 48 kHz, block 512. Verified source
  SHA-256 `37ca8816bb0d8f980e212ce43ce771388ad50b0a4d2639e900714841d165b996`
  and independently recomputed both dry peak/RMS pairs from `glass-tide.wav`
  PCM16 frames `[96000,384000)` with centre balance (0.0001 dB tolerance).
  Sparse checkout reads those two tracked blobs via `git cat-file`. Master,
  revisions and LUFS are prior observations. A narrow fake projection checks
  both reply copies for leaks, preserves nulls and rejects invalid readings.

## Independent review follow-up · base `5fff21c`

`python3 -B tools/test_workshop_review.py -v` on Linux:

- Red `74b6086`: exit 1, 18 tests, 12 failures. Direct review succeeded by
  default and 11 mismatched report subcases failed to raise `Refusal`.
- Green `15ae2ad`: exit 0, 19 passed, 0 failed or skipped. `git diff --check
  5fff21c` exited 0.

The fake now requires explicit `allow_review=True`. Direct calls before
opt-in and after revocation fail before snapshot access. With pairing mocked,
all eight write/live/transport combinations rejected a direct `rizz_review`
call in the existing server (`-32602`, no execution). The fixture projection
requires integer CLI and report versions 1, block 512, 48 kHz, 960 PPQ and
the exact tick and frame endpoints above. The nested version comes from the
L1 schema. All 11 invalid path spellings also passed a separate lexical test:
the WAV helper rejected each before calling the filesystem predicate, even
with that predicate set to always succeed. This isolates spelling from missing
files. No change to the bridge or its capabilities.

## Integration still required

Do not use the fake as a security boundary. It checks known JSON fixtures
with separate path checks and reads. The integrator needs stable validated
handles or an immutable snapshot, complete dependency enumeration including
binary projects and nested extension data, verified BLAKE3, revision and
permission checks at publication, and fail-closed handling of unknown inputs.
Test Windows redirects, concurrent replacements, actual timeout termination
and cleanup, output limits on success and failure, and independent opt-in
over stdio. Refuse command, save, plugin and client-supplied cancellation paths.
Keep CLI-only if confinement cannot be established. No builds, CLI runs,
desktop, real MCP review, Windows or full gates in this fixture assignment.
