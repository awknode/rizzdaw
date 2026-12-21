# Independent Linux static review · Studio pins

Reviewed the named `git show` changes, excluding my earlier composition and
window work. No independent execution in this review. No blocking findings.

- **2064b51 · accept.** Explicit label words outrank exact aliases, then
  scattered matches. Keyword-only matches have no spurious label highlight.
  Rewind exercises the three tiers; detach still resolves to the mixer.
- **cffe964 · accept lead boundary changes.** At 960 PPQ the 64th bar ends
  at 245760 ticks. A one-tick note starting at 245759 fits exactly. The
  preview and reopened new-song tests check this bound and reject 65 bars.
- **b1342bf · accept worker binder.** The 128 KiB check precedes parsing;
  duplicate controls, unknown tables, >512 controls, invalid or duplicate
  routes and incompatible origins are rejected. Slot 16 maps to index 15.
  The bypass regression checks that incompatible state cannot colour a
  bypassed voice. This review does not certify availability of every preset.
- **3d54b7e · accept persistence correction.** Checking the original patch
  span and decoded map keys before compaction prevents a rejected field
  becoming live on save. Distinct track/clip owner keys and ordered byte
  edits avoid relying on object field order. Retest after future DTO changes.
- **10752b9 · accept generated bank.** Integer bins 1–192 and conjugate
  partners synthesize real, periodic frames without a DC bin. Seeded phase
  and worker-only FFT allocation are appropriate. Checks cover distinctness,
  finite normalized peaks and Basic harmonic ratios. Full-bank release build
  timing and listening quality remain separate gates.

No contract change requested. I did not access forbidden sources (§0.2).
