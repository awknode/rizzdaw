# T-198 · L3 private snapshot prerequisite (Linux)

Base `29eee54`, red `1ba9744`, test candidate `55caa79`. Independent review
follow-up below. The [earlier workshop fixtures](T-198-fixtures-linux.md) could miss
an identical replacement between two reads. The new test double rejected
all nine replacements during copy and all nine before mock publication.

## Reproduce

From the worktree root on Linux, Python 3.13.5:

- `python3 -B tools/test_review_snapshot.py -v` — red: exit 1, one failure
  (`Refusal not raised` for a substituted muted WAV). An intermediate run
  failed when a directory swap moved the remaining files away from their
  pinned parent and the subtest generator failed on unwind. The final test
  swaps parents during the last file to isolate the binding check. Final:
  exit 0, 8 passed, 0 skipped.
- `python3 -B tools/test_workshop_review.py -v` — exit 0, 19 passed, 0 skipped.
- `git diff --check 29eee54` — exit 0 on the test changes.

The test creates small temporary trees inside the checkout. Source template:
`tests/fixtures/projects/sample-v1.rizz.json`, SHA-256
`43e390ec3757a83186bd83e7e4911466c72df62e27b0527fa0c4bdf054244368`.
Marker bytes and SHA-256 stand in for WAV and BLAKE3. No retained snapshot.

## What the test establishes

- A closed JSON fixture accepts only the expected structure after removing
  path and digest values. It checks every media row (including muted and
  unused), identical portable `abs_path` and `rel_path`, and Studio sampler
  `source.File` in a single v1 patch or both v2 bank layers, even with synth
  selected. The fixture interprets sampler paths relative to the project.
  Four unchanged controls cover both versions and both project depths.
- From a trusted temporary parent, the test opens each component relative to
  held directory descriptors with `O_NOFOLLOW`. It checks owner, device,
  regular file type, link count, a 16 KiB aggregate limit and expected digests.
  Only immutable bytes in a read-only mapping reach the mock consumer.
  Before consumption and publication it compares held bytes and rechecks
  each name against its original device/inode without following links.
- Real renames between two `pread` calls and after consumption cover the
  project, five assets, project and media directories, and workshop root.
  File replacements preserve bytes; directory swaps preserve child inodes.
  A redirected media directory could not supply subsequent reads. Link
  targets stayed inside the disposable tree. A same-inode, equal-size edit
  with restored mtime left private bytes intact and blocked publication.
- Refusals also cover initial links, FIFO, stale revision, wrong layer hash,
  excess bytes, disabled plugin, saved plugin patch, unknown nested data,
  future sampler version, alternate fallback, duplicate keys and binary input.

## Independent review follow-up · base `0b18014`

Removing `Kick.wav` could not rule out earlier reads of other dependencies.
All assets now remain present. A wrapper records every `os.open` attempt
during the review call. For each of the seven unsupported envelopes above,
only the temporary parent, workshop and project were opened: **zero dependency
opens**. The valid control observed those three opens plus `Audio` and all
five assets, including the unused row and inactive layer, exactly once each.

- `python3 -B tools/test_review_snapshot.py -v` — exit 0, 9 passed, 0 skipped.
- `python3 -B tools/test_workshop_review.py -v` — exit 0, 19 passed, 0 skipped.
- `git diff --check 0b18014` — exit 0.

## Limits

This is a deterministic test of persistent changes. Sequential checks are
not atomic with publication and do not prove detection of transient swaps,
hostile mounts or concurrent writers. Keep review CLI-only pending boundary
review, real format and digest verification, Windows redirect coverage and
the remaining L3 integration gates. No production wiring, credentials,
Cargo, CLI render, MCP review call or Windows verification in this assignment.
