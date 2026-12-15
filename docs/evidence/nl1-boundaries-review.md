# Boundaries preflight — independent static review

- **aa27794** removes the redundant rack lane entry from the extension map
  during reset. The track snapshot now owns deletion. The fixture checks
  undo, redo, save, reopen, absence of the key and vendor preservation.
  At 48 kHz and 64 frames of compensation the final monitored sample is
  12063, the first unmonitored sample 12064. Testing without M2 distinguishes
  the two values even where an LFO edge previously masked expiry. Includes
  512-frame blocks. Added coverage for disappearing mappings and a pending
  write crossing a same-file reopen. The focused run exposed a mistaken
  assumption that generations repeat. Reopening creates a fresh controller
  stamp even for identical bytes. The corrected fixture checks both the
  rejection of a stale pass and a clean editor under the new session epoch.
- **26ed140** closes the earlier project admission issue: count the updated
  bank once, then all other readable banks including later tracks and dormant
  or master targets. Writes above 64 fail; clearing remains possible for an
  already oversized project. Unreadable sibling banks are skipped as in Flow.
- **d25f185** retains the 63-later-lanes fixture and the discovery and rendered
  audio checks. The status assertion prints the supplied recipe and process
  output, so a failing transaction remains diagnosable.
- **8bc943d** supplies the trusted-open progress modal a stable explicit
  `egui::Id::unique` at its call site. Cancellation and promotion gates are
  unchanged. Use the pinned boundaries archive for verification.

No blocking finding in these diffs. I did not access forbidden sources (§0.2).
