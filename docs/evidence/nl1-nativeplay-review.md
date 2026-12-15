# Independent static review · desktop native playback

**13dff73 — handoff sound; lifecycle needs correction.** Only modeled,
enabled slots with a project path start verification. The worker uses the
actual snapshot and ProjectForge; the factory consumes one patch for the
matching device and owner. A refusal leaves compatibility audio eligible.
Stop can pass while a rebuild waits. However, the job checks equality only
after completion. An observed A→B→A during a scan can resurrect A's old
result. Clearing the path on replacement still retains the old document
and possibly a completed patch map if no further rebuild polls it. Cancel
on first divergence and release stale inputs/results without UI joins.
An in-progress file read is not interruptible through this API.

**c194350 — accept scoped keyboard fix.** The shared helper prioritizes
the original focused Enter/Space press over synthetic click, rejects repeat
and modifiers, and excludes text editing, popups and inactive windows.
Path-scoped identity and blocking the filter-change frame prevent activation
by recycled row index. The narrow regression checks a stale Enter and a
freshly focused positive case. Global shortcuts still rely on shell focus
ownership; this review did not run browser interaction tests.

**69c0714 — accept as additional controlled measurement only.** The dark
C1 square spaces odd partials by about 65 Hz and avoids the wide sweep's
flat envelope. Retiming changes only the pattern on that fixture. The saw
and 16-copy checks remain, but per-beat assertions now run only on the
square; they do not close the wide-saw measurement finding. No release run.

I did not access forbidden sources (§0.2).
