# Static review · EQ and C1 retiming

**ed47484 — accept the EQ control correction.** Band-specific widget IDs
isolate numeric entry. Frequency, applicable gain and Q now use ParamKnob
with the active range. Graph travel validates ordered finite normalized
limits, Shift scales the frame delta, and double-click wraps the applicable
axis resets in one gesture. The graph help still describes frequency; the
gain knob supplies separate help. Test Shift transitions during a drag as a
follow-up (returning to absolute pointer tracking may jump).

**9408f64 — accept the release probe design.** Reviewed by commit, separate
from the e040d4f pin. The regenerated copy reopens with a fresh resolver;
`pcm` requires the instrument to be available. Beats 5–8 independently
expect 1, 2, 3 and 4 cycles per quarter, each within 3%. The non-boundary
range starts 137 samples into beat 7 and compares both channels to linear
playback across block sizes. This checks origin replay, not callback seek
installation. Consider asserting equal lengths before zipped comparisons.
Lead owns the release run; no runtime verdict here.

I did not access forbidden sources (§0.2).
