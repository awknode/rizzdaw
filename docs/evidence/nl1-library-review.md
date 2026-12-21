# Library preflight · independent review

Static `git show` inspection limited to the two lead diffs. No rerun here.

- **B7 c299aea — accept preview scope.** Trigger and targets are filtered
  to ordinary tracks. Numbers distinguish duplicate labels; a ghost trigger
  has explicit mute and post-fader send warnings. Empty and oversized target
  sets cannot confirm. Selection and generation are checked before mutation.
  The harness includes Deep Sub and Pads but excludes Ambassador and the
  Bass group; a rename invalidates confirmation without muting the trigger.
  The earlier core review and reported a349ae2 CLI dips are separate evidence.
- **W2 b39ab88 — accept interaction and undo scope.** The overview test
  checks track scrolling without moving the pinned return or master or
  generating a routing edit. Inline titles separate selection and rename,
  reject mismatched strip order and discard a hidden rename target. Native
  dispatch rejects whitespace and multiline names, trims Sub, increments
  depth once and restores the complete document on Undo. The undo test
  exercises dispatch directly, not an end-to-end keyboard journey.

No shared contract request. I did not access forbidden sources (§0.2).
