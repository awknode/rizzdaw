# Rune Studio 0.9.3 — workspace acceptance gates

**Plan against W0 `d534af93`. All rows unrun; native behavior, audio and performance unmeasured.**
Source inspection establishes the starting point, not a pass. The target is the
`studio` binary in [experimental/rune/Cargo.toml](../experimental/rune/Cargo.toml),
a separate workspace. Neither classic-app checks nor switching between full
pages demonstrates this slice.

## Owner journey

Use a disposable saved song with a live Forge MIDI track, identifiable notes,
an automatable insert and a second, distinctly named track. Record the target
IDs, note tick/pitch, parameter value, undo position and saved state. Start
playback. Run W1–W6 **in sequence on one Studio instance** except for the
specified restarts. Capture the window count, pane tree, active tabs, focused
control and a screenshot at each checkpoint. Exercise real controls; a layout
fixture is useful for isolation but cannot pass this journey.

| Gate | Action | Required observation |
|---|---|---|
| W1 Split | Keep Arrange visible; split off Notes for the selected part and open Forge alongside Notes. Resize both axes. Move one note, undo, then audition a Forge change and Cancel. | Arrange, roll and playable instrument are simultaneously usable. The note moves on the intended clip and one undo restores it. Cancel restores the sound. Selection, scroll and playback survive resizing. |
| W2 Tab | Drop Automation onto the **center** of the Notes group. Reorder tabs, select Automation, move a point and undo. Return to Notes and back. | One stack, no new split. Only the active tab receives input. Forge and Arrange remain visible. The lane targets the selected track/device and the point returns exactly; the roll keeps its viewport. |
| W3 Native split | Detach Mixer, then drop Devices on an **edge inside that float**. Resize the internal divider. Change a fader and undo; select the second track and inspect its chain. | Exactly one additional native window contains two live siblings, Mixer and Devices. The main layout remains usable. Both windows agree on track and value; meters move. No second editable copy of the Forge draft, no two independent floats masquerading as a split. |
| W4 Redock | Move Devices back to a chosen main target, then dock Mixer. Repeat W3 and close the populated float with the OS close control. | The remaining sibling expands after the first move. The empty host disappears. Both close routes return each panel once, keep edits and return focus to a visible control. Reopen immediately; no stale handle or late close removes the new host. |
| W5 Maximize | Recreate W3, reselect the Forge part and activate Notes. Maximize Notes, edit, then restore. Repeat in the split float. Undo each edit after checking it. Separately maximize/restore the native window. | Pane maximize affects only its host. Hidden siblings take no input. Restore returns the exact split axes, proportions, tab order, active tabs and focus, retaining the edit. OS maximize changes placement, not the pane tree. Confirm a clean song before W6. |
| W6 Persist | Leave the split float open with distinct main/float sizes and Automation selected. Quit immediately after resizing; relaunch the same song twice. Repeat after redocking and quitting. | First layout returns once per launch, including active tabs, split proportions and usable placements. A restored maximized host can reveal its prior frame. Redocked windows stay gone. No layout-only dirty dot, project save prompt, new undo step or song-file change. |

Repeat with no selection, an audio-only clip and a deleted target. Show an
appropriate empty state or explicit refusal; never edit a replacement track by
index. A layout operation must not commit, discard or retarget a draft.

## Automated coverage to add

Paths below are relative to `experimental/rune/src/`. Use `studio/journey.rs`
as the `Runtime<Studio>` pattern: `Studio::new(Score::load(path, true)?)`,
production `view` and `poll`, key/capture hooks as applicable, initial frame,
pointer down/move/up, physical key down/up, settle and bounded waits for async
completion. Check presented bounds, focus and document state, not just flags.
Use `studio/forge/playable_journey.rs::monitored_project` as the live fixture
pattern; its `forge_project` compatibility prints lack live MIDI input.

| Gate | Test design and oracle |
|---|---|
| A1 Model properties | Generate seeded sequences of split on all edges, center-tab, reorder, select, detach, move across hosts, close, redock, resize, maximize/restore, reset and save/load. Include stale IDs, self/descendant drops, duplicate close and invalid targets. Compare with an independent inventory of open panel IDs after **every** step. Preserve seed and minimized failing trace. |
| A2 Structure | One reachable owner per open instance across all roots; unique stable IDs, no cycles or orphans. Splits have two children; prune empty groups, collapse unary splits and retire empty floats. A stack is nonempty with one valid active tab. Focus resolves to visible content. Reject invalid moves atomically. Cancel returns the pre-drag tree; maximize/restore is reversible. |
| A3 Geometry | Generate tiny to wide viewports, fractional DPI, UI zoom, extreme ratios and reversed drag directions. Finite nonnegative content bounds stay inside their parent; child extents plus splitter fill it within one physical pixel after rounding. Enforce minima when feasible; otherwise keep recovery controls reachable. No inverted clamp, overlapping hits, gaps or drift after repeated resize/restore. |
| A4 Persistence | Round-trip normalized layouts in a fresh temp directory; load/save/load is stable. Exercise missing, legacy shared-height and per-tab files, old float flags and placements, malformed/truncated data, unknown panel/version, duplicate IDs, excessive depth and invalid sizes. Repair or fall back deterministically without losing unrelated valid preferences. Never serialize live handles, drag state or polling flags. Inject failed write/rename and retry; retain last good file. |
| A5 Input | Drive W1–W5 within the runtime's limits. Check edge vs center previews, invalid drop, Escape, capture loss, splitter keyboard steps and cancel. Verify one tab-strip stop, arrows rove, Enter activates, Shift+Tab exits. Compare document, undo/redo and transport before/after layout-only actions. One completed edit creates one undo step, cancelled gestures none. |

`studio/bottom.rs` already tests per-tab heights, splitter drag, keyboard
traversal and embedded mixer undo. Its `float_marks_state_and_close_redocks`
manually clears a flag; `two_panels_float_without_recursing` checks separate
handles. Neither proves W3–W4. `studio/layout.rs` stores flags and placements,
not a nested workspace. The Rune manifest has no direct `proptest` dependency;
use deterministic generated traces or an approved property-test dependency.

**Isolate writes.** `bin/studio.rs` uses default layout in tests but `poll`
can still save dirty state under `s.paths.local`. Redirect that path before
input/poll and use a disposable profile for process tests. `studio/link.rs`
resolves `RizzDAW-Rune/layout.json` under `LOCALAPPDATA` on Windows or
`XDG_DATA_HOME` (fallback `~/.local/share`) on Linux. Check the 1,500 ms
save throttle and both `studio/session.rs` teardown flushes. Current writes
clear dirty before checking success and ignore rename errors.

## Native interaction and poll ownership

Run the actual Windows release executable with a positional project path and
**no `--` flags**. `bin/studio.rs::poll` skips float restore in tests;
`studio/float.rs::restore_floats` skips it on any `--…` argument, including
`--script` and `--window-script`. Use native input and verify actual window
creation, focus, placement and close callbacks. Record other platforms separately.

| Gate | Stress and failure detector |
|---|---|
| N1 Pointer and scale | At 1920×1080, 2560×1440 and higher, cross monitors at 100%/125%/150% scaling, including negative origins. Bound 1280×720 to compact smoke. Drag beyond the source, cancel, release outside and resize while playing. Preview must match drop; no click-through or stuck capture. Remove a display before W6; all title bars, restore and dock controls must remain reachable. Test Reduce Motion. |
| N2 Focus and sound | Try menu, text field, modal, physical Ctrl+Shift+2/3, Space, Delete and undo from each host. Only the intended owner acts. Hold a Forge key across tab change, Alt+Tab, redock and close; verify release, silence and subsequent retrigger. Check active automation pass, failed pass and pending Forge print: preserve finish/discard/retry guards. |
| N3 Poll handoff | Trace owner window, panel, event ID, poll, repaint and completion on the UI thread. Move Mixer during a gesture and Browser during import; each stream has one consumer, each completion one effect. No stranded gesture, duplicated import or frozen meters. Repeat with a second float, rapid dock/close/reopen and minimized main. |

Audit `bin/studio.rs::{poll,studio_key,studio_key_capture}` and
`studio/float.rs::{poll_for,mixer_poll}` together. Main publishes telemetry
and polls global jobs; `studio/mix.rs::poll` services active controls. Meter
motion also needs a repaint in the owning host, including stopped transport
with live monitoring. A 16 ms wake request is not a frame measurement.
`studio/automation.rs`, `studio/macro_lanes.rs`, `studio/forge/keybed.rs` and
`studio/forge/dock.rs` use page or bottom-slot tests: a pane can be visible
while those tests say otherwise. Check key-up and blur on shared windows as
well as main. `studio/fit.rs` and placement recording recognize panel keys;
verify a new host key cannot overwrite main placement.

## Performance and attribution controls

Use the [SPEC §4.10](SPEC.md) proposed reference targets on Windows 11,
RTX 4070 Laptop GPU, release build. Report each workload separately.

| Gate | Workload and required evidence |
|---|---|
| P1 Frame | R-PERF-01 project (32 tracks × 8 clips, specified effects), 1440p playback fully out then in. R-PERF-02 CPU frame p95 ≤7 ms. Separately repeat split, float, drag and maximize; report per-window p50/p95/p99/worst, missed presents and aggregate CPU. |
| P2 Idle | R-PERF-03 stopped, monitoring off, settled, 10 s without input, ≤2% total CPU. Compare single and split hosts; count wakeups and commits. Separately test monitoring on, then off; no lingering continuous repaint. |
| P3 Audio | R-PERF-04 same project, real endpoint at actual 48 kHz/256 frames for 10 min, zero xruns, average callback load ≤40%. Repeat during W1–W5. Record misses, peak load and audible faults; silent driver cannot qualify. No callback allocation, locks, I/O or panic paths. |
| P4 Restore | R-PERF-05 empty cold start to interactive ≤1.5 s. Measure W6 separately through first successful input in each host. Track memory and live window/handle counts over repeated detach/redock cycles; investigate sustained growth. |

Compare the **pre-workspace parent**, candidate in equivalent legacy layout,
then the same candidate with the new slice. Match toolchain, lock, features,
fixture/media hashes, driver, display, power mode and profile seed; alternate
run order and retain repetitions and raw traces. Run default and
`manifold-experimental` separately. Replay failures on the parent; label
pre-existing, candidate-only or unresolved. Never subtract a baseline failure
from acceptance. Compare same-build saved song and aligned non-silent render
before/after layout-only operations. Log revision/tree, executable SHA-256,
commands, discovered/executed/skipped counts, expected vs actual and evidence
per gate in `docs/evidence/`. Keep profile data and private media out of logs.
For redistribution reconcile notices and asset rights against the actual
shipping graph per [packaging](packaging.md) and [0.9.3 tracker](creative-expansion-093.md).

Planned commands from the repository root, **not run** here:

```powershell
cargo test --locked --manifest-path experimental/rune/Cargo.toml --bin studio -- --list
cargo test --locked --manifest-path experimental/rune/Cargo.toml --bin studio
cargo test --locked --manifest-path experimental/rune/Cargo.toml --features manifold-experimental --bin studio
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check.ps1
cargo test -p rizz-persist --features fault-injection
```

The persistence suite covers project storage; A4 still needs dedicated
`layout.json` tests. A missing instrument, unavailable endpoint, zero matched
tests or unobserved native callback leaves the corresponding gate open.
