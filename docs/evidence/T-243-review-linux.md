# T-243 · independent Linux A3 review · 2156bb0

**Approve with one low-priority numerical finding.** The detector meets the
packet's synthetic criteria. This does not certify J1–J3 renders.

`git diff --check a30324b..2156bb0` exited 0. Inspected the module export
and detector against `listen-design.md` A2/A3 and the modulation schema.
No changes to existing measurements or callback paths. No Cargo runs in
this review. Used a disposable stdin harness (`rustc` 1.92, edition 2024,
`-O`, serde derive removed, test helpers exposed); exited 0, scratch removed.

- At 140/150 BPM, tested all eight independently specified multipliers,
  including 0.5 and 1.5, with −8%, −4%, 0%, +2.5%, +8% detuning on
  `−40 + 3t + 9 sin(2πft + 0.4)` dB, t in 200 Hz steps. Beat/bar lengths
  85/86/343 and 80/320 frames: correct labels, trial Hz within 1e−9,
  confidence >0.999999. No half-rate substitution. Flat −120 dB and
  shallow ±0.4 dB returned none/null/zero. Raw interpolated depth and
  extrema are taken separately before trend removal and confidence gates.
- Reused the 55 Hz filtered saw and direct bin projection at 140 BPM.
  Bar two: 7 Hz in both bands, confidence 0.915 wobble / 0.931 journey.
  Changing pattern: 86/86/85/86 frames, correct four divisions in both
  bands, measured 2.14667/4.67833/7/9.31 Hz. **Beat one is −8%** despite
  the correct label. A3 tests labels here; J2/J3 must fail this programmed
  bar under ±3%. Likewise the triplet journey span (9.49 dB) is below J1's
  12 dB gate. Do not snap rates or use percentile depth to score journeys.
- Caller still owns complete half-open beat/bar slices, selection-local
  frames per band, whole-hold extrema across frames and scheduled rests.
  No prior measurement enters `detect`. Add permanent detuned-rate and
  cross-bar extrema regressions when wiring the caller.

**Follow-up:** `detect` treats residual SSE ≤ 1e−12 times raw dB energy
as zero. For 343 frames at 140 BPM, `offset + 10t + 0.00006 sin(14πt + 0.4)`
reports 7 Hz at −20 dB offset but none at −90, despite identical 13.68 dB
robust depth. This departs from A3 for a near-perfect ramp with minute
ripple. Tighten the roundoff guard and test gain invariance while retaining
pure-ramp rejection. No evidence of this issue at musical depths.
