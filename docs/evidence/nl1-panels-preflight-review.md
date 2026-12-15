# Panels preflight · independent static review

Reviewed the frozen diffs via `git show`. No independent execution in this step.

- **G8 372729a — accept.** Creating the leaf directory without `exist_ok`
  rejects an existing pack or directory link before writing any sounds.
  Exclusive binary creation also rejects a late WAV collision; the wave writer
  receives that open stream. The existing-pack test checks both listing and
  original bytes. This addresses the earlier overwrite finding. Parent paths
  are trusted; failure partway through can leave an incomplete new directory.
  Lead reports three passing tests and the assets check.
- **M7 7a579a7 — accept structural binding and schema.** Four named LFO
  pattern keys bypass numeric destinations. Map-only decoding, duplicate checks
  and closed step fields reject positional arrays and escaped duplicate keys.
  Missing mode defaults to reset; explicit null fails. The schema bounds steps
  to 1–32 and forbids free sync/origin with patterns; binding delegates musical
  validation to `rate_pattern` and rejects unsynced clocks. Playback compares
  64 vs 4096 frames and a pattern-free control. The native/opaque round trip
  checks preservation with a test codec, not production host acceptance.
  The step vector is built before length validation; keep upstream input size
  limits in place. No callback work added in the reviewed binding diff.

No shared contract request. I did not access forbidden sources (§0.2).
