# Audition preflight · frozen lead diffs

Independent static inspection via `git show`; no execution claimed here.

- **Q2 b204ff3 — accept probe scope.** Windows test-only Release/Acquire
  acknowledgement follows successful play, unlike the earlier armed flag.
  The 150 immediate-stop cycles allow only explicit cancellation/no-frame
  results for empty takes. Another 150 wait for actual input; nonempty WAV
  duration must equal the frame count. Both modes bound polling and compare
  handle counts at 50 and 150 (tolerance two). Immediate stops can still race
  with a first packet. Native WASAPI execution remains necessary.
- **W2 a3f241a — accept footer correction.** The overview has reserved
  space below the bank. Inline send controls use compact numeric readouts
  while other callers retain their existing layout. At 1920×1080 the test
  checks both overview bottoms at or above the 1072-pixel limit and their
  tops below the strip, plus the last insert above pan. Meter data belongs
  to the fixture. This does not establish coverage of other DPI settings.

No shared contract request. I did not access forbidden sources (§0.2).
