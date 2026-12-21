# Detached windows · W0

## Decision and scope

**Use immediate for W1.** Total UI CPU rose 2.4% relative to docked
(`2.602 / 2.542 − 1`), below the 35% reconsideration threshold. This keeps
the existing borrowed state and ordered intents. Deferred can skip a quiet
parent repaint, but both windows animate during this workload.

Release run at `fe9c13d` (base `1420981`), Linux, AMD EPYC 7742. Times are
means in milliseconds per tick. The last column is the minimum count over
all 32 track meters.

| Placement | Root wall | Child wall | Total UI CPU | Changed peaks / 180 |
|---|---:|---:|---:|---:|
| Docked | 2.786 | — | 2.542 | 153 |
| Immediate | 1.419 | 1.311 | 2.602 | 139 |
| Deferred | 2.151 | 1.364 | 3.149 | 132 |

One sequential run on a shared host supports the threshold decision, not
a general ranking of renderer speed. Recheck native presentation and
repaint frequency on Windows before expanding this policy to several panels.

W0 exercises the egui 0.38 viewport APIs under a test-only driver. W1 owns
production controls, persistence and the native journey. W2 owns new strip
layout in `crates/rizz-vm/src/mixer.rs`. There is no engine, audio callback or project format
change.

## Reproduce on Linux

From the task worktree with Cargo on PATH:

```sh
python3 ../nl1/docs/next-level/build_slot.py env CARGO_PROFILE_RELEASE_DEBUG=0 RIZZ_W0=1 cargo test --release --locked -p rizzdaw --test mixer_window playback -- --ignored --nocapture
```

`RIZZ_W0=1` enables the ignored benchmark. The test includes
`app_shell/detached.rs` directly so it runs before module-root integration.
After the lead declares `pub mod detached;` in `app_shell/mod.rs`, replace
the path import with `use rizz_ui::app_shell::detached;`. Keep the driver
test-only. The integration test uses the public `bottom_dock` entry to reach
the private `mixer_panel`. It closes the shell's normal bottom panel and
moves **one** active `DockState` between placements. There is one `RizzApp`,
one `Session`, one edit history and no second set of meter readings driving
the view. The shell's private inactive dock is not synchronised or used to
render strips. This measures the ordinary unexpanded strips without live
routing overlays.

* The fixture takes the first audio track and `break.wav` from the repo's
  Afterglow-Live example, creates 32 distinct track IDs with two clips each
  and sets each track to −36 dB before loading the project. Play via
  `CommandId::PlayStop` and the real null-audio engine, looping throughout.
  Check `engine().playing` each sample and count transitions into a different
  positive `track_meter(i).peak_l` for **each** strip. Reject a run if even
  the least active track has ≤30 changes. No generated UI meter values.
* Each mode warms up for 30 frames, then measures 180 at a target 60 Hz.
  Equal drawing area: docked 1440×1080 including a 360-point dock; separated
  1440×720 plus 1440×360. Normal horizontal scrolling/clipping applies.
  `embed_viewports=false`; an in-process integration drives `run_ui` then
  `tessellate` per viewport. Immediate enters egui's synchronous renderer;
  deferred invokes the returned `viewport_ui_cb` after the parent pass.
  Both repaint once per tick because the arrangement and meters are live.
  The deferred `Send + Sync` callback captures nothing: it borrows the same
  session from test-thread-local storage after the parent borrow ends.
  This assumes a single event-loop thread and is only a comparator.
* Wall time uses `Instant`, excluding sleeps and meter assertions. Subtract
  nested child time from total for the root column. CPU is Linux
  `/proc/thread-self/schedstat` field 1 delta divided by measured frames,
  including the common test bookkeeping but excluding time asleep and the
  audio thread. Compare **total UI-thread CPU per tick** with docked, not
  child time with parent time. These are release UI costs through mesh
  construction, not eframe/winit scheduling, GPU submission, present, DPI,
  vsync or idle/focus-change repaint measurements.

## W1 integration contract

**Ownership.** Use `DetachablePanel::Mixer` for a stable viewport ID and a
panel-keyed placement in the shell. Project title is display text only.
The header, View menu and Ctrl+Shift+M (Command+Shift+M on macOS; no `Key::M`
binding in the base keymap) dispatch one toggle. Clear `full_mixer` when
detaching. In `bottom_dock`, replace the Mixer content and controls with
“Mixer is open in its own window” and “Bring back”; leave Devices usable.
Show the child every root frame independently of tab, dock visibility and
Studio replacement, not inside a collapsible dock closure. Render exactly
one mixer with `&mut self.docks`, the same `model` and the same frame's
`Intents` before command/action draining. Keep `project_mixer_routes`,
`take_mixer_edit`, gesture boundaries and the app's routing adapter in place.
Don't call `RizzApp::ui` again from the child or tick audio twice. On return
select Mixer and open the normal dock. For W3 add IDs and panel renderers;
reuse the placement, focus, preferences and close policy per ID.

**Paint.** `docks::mixer_panel` builds `MixerData` from track and master
readings. `views/mixer/levels.rs` updates ballistics then calls
`widgets::meter::paint_meter`; strips, labels, faders, routing controls and
meters are ordinary egui shapes. Neither `widgets/waveform` nor the
visualizer's wgpu callback is on that path. Leave both in the parent. No
cross-viewport GPU resource claim follows from this spike. Recheck before
moving a panel that actually submits custom paint callbacks.

**Keys.** In a focused native child, run the shell's shared keymap lookup
against the child context before widgets consume keys. Apply the root
modal/workspace locks and suppress lookup on text edit focus, popups or
menus. Permit only globals (PlayStop, Undo, Redo, Save/SaveAs, panel toggle
and app Quit when bound), never timeline edits. `pressed_commands` can skip
plain keys for any focused widget and can consume unrelated bindings: factor
its exact matching into a scoped lookup rather than replaying input or
blindly filtering after consumption. Explicitly test Space after clicking a
strip and suppress it while typing. Dispatch through the shell's existing
command queue, once per input event. In embedded mode there is only root
input; do not run a second lookup. Preserve the scope when U7 changes maps.

**Lifetime.** Title “Mixer — <project name>”, same app icon. Child
`close_requested()` means finish any live gesture, retain geometry and stop
submitting this ID next frame. In 0.38 `ViewportClass::EmbeddedWindow` is
created by egui itself. Offer an explicit “Close mixer” action there; never
interpret root close as child close. Main close remains exclusively in
`app.rs`: request close, `CancelClose` while blocked/dirty, run the existing
unsaved dialog once, then close the root after confirmation. A Quit action
from either window targets `ViewportId::ROOT` via `send_viewport_cmd_to`,
never child Close. Keep the child alive but edits locked while prompting;
cancel preserves placement. Successful exit drops both windows.

**Restore.** Default “Open mixer detached on launch” to false. Store per-ID
preferences separately from projects: normal outer origin relative to a
monitor work area, inner size in logical points, scale at capture, monitor
hint (name plus bounds), maximised/fullscreen flags. Keep the last normal
rectangle while minimised, maximised or fullscreen. Debounce changes on the
UI side and flush on redock/exit. Do not record embedded geometry. Recompute
from current monitor scale rather than reusing physical pixels; allow
negative desktop origins. Resolve a unique matching display, otherwise use
the root display and centre. Reject non-finite/degenerate values, bound
inner dimensions to available work area minus decorations, then clamp outer
origin on **both** axes to keep the entire frame visible. Recheck after the
first actual decoration measurement and on display changes. Apply fullscreen
or maximisation only after normal placement. Never continually force the
saved rectangle on drag. `ViewportInfo.monitor_size` alone gives no desktop
origin or monitor list: use the native host's monitor enumeration through
`Frame::winit_window()` and a platform work-area adapter. Where absolute
placement is unsupported, omit unverified coordinates and use compositor
placement. Unit-test mixed scales, missing monitors and invalid bounds.

## Acceptance

`spike_embeds_and_returns_the_dock_on_close` exercises the fallback directly.
The four `W1 red` cases use real `RizzApp` kittest with forced embedding;
remove those ignores in W1. Run them now with:

```sh
python3 ../nl1/docs/next-level/build_slot.py cargo test --locked -p rizzdaw --test mixer_window -- --ignored --skip playback
```

Retain the native undo-stack regression. J8 still needs Windows: pop out,
drag 100% → 150%, check crisp text and animated meters, maximise/restore,
Alt+Tab, Space, undo/redo, save, quit with dirty edits from each window,
relaunch with/without the monitor and close to re-dock.
