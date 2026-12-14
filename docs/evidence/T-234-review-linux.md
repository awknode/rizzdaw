# W0 independent Linux review · 1420981..0c13c46

**Accept the spike; J8 remains open.** `git diff --check 1420981..0c13c46`
was clean. `git diff --stat fe9c13d..0c13c46` showed only the design doc
since the reported release measurement. No builds or tests run by reviewer.
I summed the lead's `test result:` lines in
`/tmp/opencode/nl1-8894eaf/w0-integrator.log`: 583 passed, 0 failed,
23 ignored. The embedded spike passed there; playback and four W1 contracts
were ignored. This log does not independently confirm release timings or red failures.

## Measurement and ownership

The documented opt-in release command targets the right ignored test.
The driver checks playing and changing positive peaks on all 32 tracks,
warms each placement, and measures equal nominal areas through tessellation.
Child elapsed time is subtracted once; thread CPU includes both passes but
excludes the audio thread. Reported immediate overhead is 2.36% versus
docked, comfortably below 35%. One fixed-order run at successive song
positions can confound placement with arrangement content and host load.
For J8 repeat paired runs from identical transport positions, rotate order,
record spread and include native repaint/presentation work.

One active probe dock moves between placements; the shell dock stays closed.
Both callbacks borrow the same session and route edits back to it. Deferred
requires same-thread invocation. No production or RT path changed. W1 must
borrow the shell dock itself and verify edits through native undo.

## Accessibility and W1 tests

The embedded close button is named; `Master output` is a clickable ListItem
in `views/mixer/mod.rs`. The four ignored tests exercise detach, close,
placeholder return and transport via accessible names. `focused_space` can
pass via root input alone: clicking the strip does not assert focus or even
that the strip belongs to the child. In W1 enable the tests, verify child
scope before Space, add a text-entry negative case, and check keyboard
activation and help for the new controls. Verify actual child focus, DPI,
restore and dirty quit on Windows.
