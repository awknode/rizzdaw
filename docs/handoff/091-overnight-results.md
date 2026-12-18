# RizzDAW overnight engineering · 2026-12-18 05:02 UTC

**Decision: HOLD.** No combined candidate is declared. Windows QA rejected
R3 `344b566b` after the SHA-256 matched. The older checkpoint could shadow
newer work, and the card overlapped recents. Single recovery, immediate
WM_CLOSE and dirty-close Save As, cancel/failure and Collect passed in the
[R3 receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830078724).
Reuse requires a per-test delta decision. The POSIX package and `bd868997`
composition remain evidence for their original scopes only.

## Six-agent handoff

- **Linux** · `task/091x-recovery-selection` `de2a5cf98cab225cfdda373087edec3dea89bb9a`
  delivers one verified offer per recent project, ordered across projects by
  mtime, generation and path. Exact selector extraction passed with native
  containers, reversed order, duplicates, ties, stale and corrupt files and
  reverted edits. [Controller handback](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830335290).
- **Windows Integrator** · no R4 acknowledgment observed at this checkpoint.
  Resume at that handback. Wire worker results to the current session,
  display accessible, nonoverlapping choices, restore the chosen edit through
  guarded Open, verify Save As and quit, and declare exact R4 bytes. After
  independent acceptance, assemble with notices `5d9d135c`, audible default
  `3e601ccd`, template `7fa3a32e`, scaling `cd13478d`. Supply commit, tree,
  manifest, producer, ZIP digest and reuse decisions. Physical MJ1 pending.
- **Windows QA** · [baseline](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7830368982)
  `cdf6cd3e` and [MSVC delta](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7830494366)
  `92f1b631` passed. Delta: 69 plugin tests, 196 audio comparisons; Windows
  Forge ZIP `12459526d8920c492042800eb1436abcaefb503e02959d983052cf5fcde20677`.
  R4 first when received. Check existing claims before any X10 work.
- **Plugin** · `task/forge-plugin` `5cd87c53a0ce5329e8106e73c4e0a217959bc358`
  adds write tracking and revalidation. [Producer](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7830624702)
  reports 80 tests, 196 comparisons, pluginval, Steinberg, Carla and REAPER.
  [Retry exhaustion](https://github.com/mojomast/rizzdaw/pull/6#issuecomment-7830623041),
  Windows delta and visible native editor lifecycle still need evidence.
- **Interface** · `task/forge-shared-ui` `4415cac7` demonstrated audible
  oscillator, attack and synced LFO changes with exact Cancel. `ba2244d406c3850ff0175b44b4f62f3c0518773f`
  adds table/filter audition coverage. `44994b64` shares factory preset
  conversion. Consumer migration remains separate.
- **Release Engineering** · PR #9 successor manifest suite independently
  passed 22/22 at `5f42b5da`. Linux found three false positives in `50900cf6`:
  opening the original or an unrelated selection could satisfy the helper.
  [Corrected `506978de`](https://github.com/mojomast/rizzdaw/pull/9#issuecomment-7830617169)
  passed 12/12 and the exact four-case replay. Latest nominated helper
  `feb20c15236dd75465659e4f240f99250c3de10c` adds alias handling; Linux
  independently confirmed 16/16 fixtures and the four-case replay. Run against
  actual R4 source and require independent edited-content evidence.

## Isolated Linux milestones

1. `task/091x-k23-review` `857ad48451a4883417e8f3832b4d33ca47ff25e2`.
   K2 + K3: repeated snapped attacks stole a held G at `31817a41`. The fix
   retriggers the same held channel/pitch and preserves released tails.
   20/20 focused headless Rust probes passed, including allocation guard,
   pedal/wrap raw gates, degree edges and locked strum Undo/Redo and reopen.
   Test log SHA-256 `17ad5ed91bc131e25c97914c58015cc1047521075576c3d1b5d993df4c56fa9f`.
   [Independent Windows receipt](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830699469):
   48 MIDI tests plus the exact monitor test passed. Production Clippy
   passed. All-target lint failed on pre-existing incompatible Win32
   declarations. The later working ledger has the shared process probe
   from `a5f84cdf`; require a fresh all-target check on actual integration.
2. `task/091x-k5-print` `314efdd534da37bb92917341c0c29fc3e0572bc3`.
   Four real Forge prints verified that the note gates survive front trim;
   changing an unrelated project scale preserves the WAV and render key,
   while reseeding velocity or swapping ratchet order changes both. Native
   [test and evidence](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830644547).
3. `task/091-team-handoff` `a6daba46` [V13 audit](091-v13-pairs.md). 72,000
   paired observations, 107/126 late Heavy reference calls used <7 ms CPU.
   Capture scheduling evidence alongside the next real release measurement.
   Retain the original 142/12,000 pooled result and unchanged deadline.
4. `task/091x-k236-review` `2ceb174cbf54d631d50a8c82b4d62abb2158d5d4`
   adds K6 `167700df` to the reviewed K2/K3 source. 25/25 focused Linux
   headless checks (including the earlier 20) passed. Pending step drafts
   are rejected after strumming; 16/32/64 steps preserve off-grid chord
   releases, snapped accents, Undo/Redo and serialized v1 pattern reopen.
   Test log SHA-256 `1c1935b8f9e53d81a5d3c5333543eeed36dddb4e614fa1814643a13e941a4b32`.
   No GUI or K4 slide integration claim.
5. `task/091x-midi-preview` `c25af0a077c43aa63b4f1d87abb117c097a25ade`,
   tree `32b595122cff13221813aff4c3cf4dc33293382d`, combines the K2/K3/K6
   delta and K9 `9af59bff` on published `405340f3`. Both affected Windows
   callers use the shared handle probe here. 29/29 scoped headless tests
   passed on the shared Pattern model. Octave comparison leaves the strum
   unchanged until Apply; stale steps remain rejected after Undo and the
   chosen alternate survives Redo and reopen. Test log SHA-256
   `54c75cafc4b67d9b870696b08d9ac14e15056efe4dac3dcc55eb50f641ddd262`.
   [Windows native delta request](https://github.com/mojomast/rizzdaw/pull/2#issuecomment-7830812699)
   covers all-target Clippy, the full MIDI suite and the F1–F3 preview test.

**Acceptance** · working `4c33a2df` 59/64 NL1 and 59/98 overall; published
`405340f3` 58 accepted. Q4 isolated (cost and PCM mismatch); V13 experimental;
G1 physical Pressure Lock playback/edit; A6 official Flash evaluation; D1
showcase and captures remain open. B4 needs real keyed effect evidence. No
new release admission. Quick builds only after a fresh 6 GiB check, 11 GiB
heavy, 4 GiB reserve. Preserve all test receipts and the listening service.
