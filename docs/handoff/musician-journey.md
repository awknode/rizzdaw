# Musician journey MJ1 — from fresh start to moved session

Use a disposable Windows profile and a unique scratch directory **outside**
the installation. Never terminate a user's Studio or move their media. Keep
the original Night Market project, media and historical mixes read-only.
Run in order against the extracted package. This is a protocol, not a pass.

## Evidence header (one per artifact and environment)

Record UTC, operator/role, environment, OS, renderer/GPU, DPI, sample rate,
output/driver, MIDI input, package variant, full source commit/tree, ZIP size
and SHA-256, extracted Studio and CLI SHA-256, verifier pin and composition
manifest link. Re-hash before unpacking into an empty path. If identities
differ, stop and return the discrepancy to the Windows integrator. A rebuilt
binary has a different record. Redact personal paths and device identifiers.

For each ID record `environment | UTC | action | expected | observed | status |
proof path/hash | issue/receiver`. Status: PASS, FAIL, PARTIAL, BLOCKED or
NOT RUN. Preserve failed attempts. Include the exact command/exit for each
automated check. A later screenshot cannot prove an earlier action succeeded.

- **A, automated:** hashes, file inventory, CLI validate/analyze, persisted
  recents and session comparisons. Linux may check portable outputs.
- **V, isolated Windows QA:** packaged Studio actions and screenshots/UI trees,
  dialogs and process lifecycle. A virtual or null device cannot certify sound.
- **P, physical Windows:** Windows integrator with authorized local operator.
  Owner-assisted if needed: listen on a real output, exercise MIDI input and
  Record, inspect the real GPU at actual display scaling and operate native
  dialogs. Record observations, not an inferred pass from meters or WARP.

## One continuous session

1. **MJ01 — launch (V/P).** No prior layout or recovery data. Confirm
   `RIZZ_AUDIO` is absent. Launch packaged Studio without arguments, overrides
   or a launcher wrapper. Record device status, first-run tour and Welcome.
   On P require a real device. Separately test unavailable output → visible
   warning → Settings retry after restoration. Explicit null is a control only.
2. **MJ02 — listen (V/P/A).** Open bundled Night Market. Space starts, time
   and meters progress, Space stops. On P describe a recognizable passage and
   its time range; listen for dropouts and stuck sound after tails. Recheck
   source project and media hashes. Never save over the bundled session.
3. **MJ03 — create (V/P/A).** From Welcome choose Blank. Record the offered
   location *before editing it*: user projects, never a demo sibling. Create
   `MJ-<run>` there. Repeat on a template in a separate scratch session; return
   to Blank. Confirm no new files inside the installation.
4. **MJ04 — compose (V/P).** At 120 BPM add a native instrument and four
   quarter-note attacks C4, E4, G4, E4. Move the last to C5, shorten it and
   change velocity. Undo/redo; compare visible notes and audition on P. With
   a physical controller verify key-up, sustain release and Stop. Exercise
   the recording template's actual arm button and, on P, record a short take.
5. **MJ05 — arrange and export (V/A/P).** Duplicate the phrase into bar 2;
   move it to bar 3, leaving bar 2 empty. Play through the gap. Use Studio's
   File → Export for bars 1–3. Record WAV hash, rate, duration (six seconds
   before any explicitly selected tail), peak and RMS via bundled CLI analyze.
   Require finite non-silent audio and both phrases in order. Listen to the
   exported WAV independently on P. CLI render cannot substitute for UI export.
6. **MJ06 — persist (V/A).** Save As `MJ-A.rizz` beside the session media,
   close, relaunch and reopen from Recent Projects. Confirm the exact new path
   in persisted `layout.json` and verify the C5 and empty bar. Check eligible
   Ctrl+S saves in place. On a dirty session repeat via close → Save → Save As
   from a Save-As-only origin to `MJ-B.rizz`. Verify transition actually
   completes and B survives relaunch. For **both** paths try cancel and a
   controlled unwritable destination first: compare ordered recents before
   and after, unchanged old file hash, retained edits and no accidental close.
   Also test a missing recent, locate its moved copy and open a non-first row.
7. **MJ07 — recover (V/A).** Save a disposable native project. Hash it. Add
   an unsaved, unmistakable change: a fourth-bar phrase starting on D5. Wait
   for a newer completed autosave sidecar; record its timestamp and hash.
   Force-stop **only this test PID** after confirming its executable and scratch
   session. Relaunch bare, without passing a project. Find the recovery card
   for this project even if the demo loaded. Recover and verify bar 4 and D5,
   not just a banner or the older saved notes. Ctrl+S must require Save As;
   cancel once, check edits remain, then save a distinct recovered copy.
   Reopen it and check D5 again. Original must retain its pre-crash hash.
8. **MJ08 — move (V/A/P).** Add an imported WAV to the recovered copy plus
   an independent playable source. In a disposable duplicate remove access
   to just that WAV, reopen degraded, click Back to session and play remaining
   material. Restore the WAV. In the intact session use **File → Collect and
   Save**. Record copied media inventory. Close, move the collected folder,
   make original scratch sources unavailable, restart and open the moved copy.
   No missing paths; compare timeline and exported audio to the pre-move
   reference at identical settings. Listen for both sources on P.
9. **MJ09 — scale and navigate (V/P).** Set 125%, replace session and relaunch;
   check persistence. Exercise 50%, 100%, 200% and reset at supported DPI.
   Check overflow, readable focus and unobscured buttons, including Welcome,
   tour and dialogs. In each supported Arrange dock state count ≤24 tab stops,
   traverse forward and reverse, keep active descendants visible, activate
   with Enter and verify global Space transport outside text entry.

## Handoff and reuse

QA returns V/A rows to Windows and Release Engineering. Windows supplies P
rows and records unavailable devices explicitly. Linux reviews composition
and discrepant audio evidence. Reuse isolated checks only with an explicit
unchanged-input diff and scope; rerun affected interactions on the exact
artifact. A recovery, save or playback failure holds acceptance. A missing
physical result remains open. This journey cannot grant publication approval.

For 0.9.1, R3 targets MJ06–08 plus MJ04 arm, MJ05 interactive export and the
previous regression cluster. The combined candidate owns the full journey.
Attach a manifest mapping each input commit/tree to the resulting paths,
conflict resolutions, other changes, lockfile deltas, variant, ZIP size/hash,
raw portable archive names, verifier identity and reused/invalidated checks.
Keep [the R2 findings](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828415614)
and [scope correction](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7828441513)
with their original artifacts.
