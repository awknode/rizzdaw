# Workspace 0.9.3 — Rune native-window audit

**Recommendation:** keep one `Studio` and one primary service poll. Open one
`SharedWindowSpec<Studio>` per detached **group**, render its active panel,
and route by the window key. Keep the mixer's wheel timer with its input
window. Moving tabs must never move an audio or worker queue reader.

Source inspection only. Product baseline `d534af93`; `P/` below means
`experimental/rune/src/`. `R/` means `crates/rune/src/` in the actual Rune
checkout `be411453add75cc6c9fae62d627a54d7a4e9a8a3`, matching
`experimental/rune/Cargo.toml:49–60` (including the winit patch). Other Rune
crate paths are relative to that checkout. Recommendations below are proposed
changes, not claims of native verification.

## What the pinned host provides

- `Tx::open_shared_window` queues creation at turn end and immediately returns
  a handle. Rune promotes the existing runtime on demand. One UI-thread state
  backs separate retained trees, clocks, focus, accessibility, layout and
  surfaces (`R/el/tx/window.rs:48–64`, `R/runtime/shared_state.rs:1–12,470–485`,
  `R/runtime/shared_state/host_runtime.rs:45–64`). `WindowSpec` instead owns
  independent state (`R/window/spec.rs:70–85`). Keep the controller, document,
  undo, plugin host, input and recording services in the one `Studio`.
- Shared window views and most hooks are **function pointers**. Register a
  single `group_view(&Studio, &mut Cx<Studio>) -> El`, plus common functions
  for keys, focus, placement and lifecycle. Read `cx.window_key()` in the view
  and `tx.window_key()` in callbacks. Main explicitly sets `studio-main`;
  overlays and standalone runtimes can have no key. Never interpret any
  unknown key as main (`R/window/spec/shared.rs:21–45,154–176`,
  `R/runtime/cx/window.rs:56–82`, `R/el/tx/window.rs:646–669`,
  `P/bin/studio.rs:1692–1708`).
- Each spec installs its **own** poll and input hooks. Rendering defaults such
  as wheel policy, fonts and frame pacing can be inherited; the main hooks
  are not copied (`R/runtime/shared_state.rs:498–538,544–565`,
  `R/window/host/shared.rs:30–42,211–241`). A shared mutation bumps a revision,
  wakes other subscribers and dirties their next build. A poll returning
  `false` does not announce a change. `tx.local_only()` rebuilds just this
  window; `live_only()` is for live-value-only changes. Neither wakes peers
  (`R/runtime/shared_state.rs:112–125,281–297`, `R/runtime/panic_recovery.rs:696–708`,
  `R/el/tx.rs:503–532`). Rune cannot infer that a changed field needs repaint.
- Rune also ships `Dock`/`DockLayout` and grouped tab tear-out events in
  **other crates** (`crates/rune-kit-core/src/shell/dock.rs:1–25,65–69`,
  `crates/rune-headless/src/dock.rs:147–161,325–334`,
  `crates/rune-kit-core/src/shell/tab_strip/types.rs:212–233`). Studio depends
  directly on `rune`. These are not `rune::Dock` APIs or an automatic native
  workspace manager. The app still owns membership, opening and persistence.

## One ownership model for docked and detached panels

Today `Panel` maps four identities to four static keys, flags, placements,
views, polls and close functions. Opening sets the flag before admission;
close clears the flag but leaves the handle in the map
(`P/studio/float.rs:17–91,157–164,267–335`, `P/bin/studio.rs:180–187`). The
bottom slot suppresses detached content, but the full-page Mixer, Browser and
Devices routes call the views directly (`P/studio/bottom.rs:146–165`,
`P/studio/session.rs:576–597`). A flag alone cannot enforce one mounted editor.

Use one app-owned workspace reducer with these invariants:

1. A stable `GroupId` owns ordered, unique `PanelId`s, one valid active tab,
   dock return location(s) and a location (dock slot or detached). Each panel
   occurs exactly once, including hidden panels. Derive reverse lookup and
   visibility; remove empty groups and select a surviving neighbor. Treat
   page shortcuts, tab selection, focus-existing, dock, split and merge as
   commands against this same model. Never render a second editable instance
   for a detached page. Keep arrangement and main session dialogs anchored.
2. Keep a separate runtime table keyed by owned strings such as
   `studio-group-<id>-<generation>` with group ID, generation, handle,
   lifecycle, visibility, focus request and transient interaction state.
   Match both identity and generation on every callback, including callbacks
   from a previously built tree. Validate the session and current membership
   again before acting. Do not persist handles, drag sessions or native keys.
3. On detach reserve one `Opening` entry; coalesce repeated requests. Keep
   the old owner until the new root mounts, initially showing an inert shell.
   Use a keyed root `El::on_mount` to confirm the still-current attempt and
   transfer membership in one mutation (`R/el/layout_watch.rs:506–522`).
   Disable stale input by checking ownership even before the old tree repaints.
   `on_created`/`on_ready` receive handles, not `&mut Studio`; ready follows
   first submission, not necessarily presentation (`R/window/spec/shared.rs:300–307`).
4. Separate native creation failure (`on_open_failed` then `on_close`) from
   **pre-host rejection**. Empty/duplicate keys or shutdown can reject a spec;
   `ErasedShared::reject` only marks the handle closed. Reconcile pending
   handles via `is_closed()`/`failure()` from main with a scheduled wake while
   pending; remove failed reservations, report once and retain/restore a dock
   owner. Bound the wait and retire obsolete attempts. A handle is not proof
   of a window (`R/window/startup.rs:13–58`, `R/window/spec/erased.rs:366–374`,
   `R/window/handle.rs:366–382,441–442`, `R/window/spec/shared.rs:269–276`).
5. Native close may defer in `on_close_request`. Approve Dock through the
   same policy before `tx.close_window()` (current host, bypasses request) or
   `handle.close()` (specific peer). In `on_close`, remove the matching
   generation and redock **only remaining members**, once. Moving the last
   tab out first leaves an empty `Closing` host; its callback cannot undo the
   move. Prefer ordinary destroy-on-close; `keep_running` hides the tree and
   does not keep the app alive alone (`R/el/tx/window.rs:80–85`,
   `R/window/handle/requests.rs:182–198`, `R/window/spec/shared.rs:17–20,289–297`).
6. On project replacement, carry the live workspace, handle table and restore
   guard across `*self = Studio::new(song)`; invalidate old session gestures,
   drafts, focus and worker replies. Otherwise startup can try to reopen live
   keys with stale disk preferences (`P/studio/session.rs:229–269,283–298`,
   `P/bin/studio.rs:396–405,480–483`). On accepted main close/quit, freeze the
   desired workspace **before** native teardown. Ignore redock mutations from
   shutdown closes. Keep dirty-document decisions on main, including deferred
   Save/Discard continuations (`P/studio/session.rs:218–226,309–338`).

## Polling and rendering contract

`P/bin/studio.rs:776–851,864–933` runs services, recovery, telemetry and
playback pacing. It skips Browser and Mixer by float flags;
`P/studio/float.rs:246–273` takes over those polls and adds a 16 ms mixer
repaint. Do not install that bundle on every group or select a queue consumer
by active tab. A hidden Browser can still have an import in flight.

| Work | Proposed sole owner | Why |
| --- | --- | --- |
| Output, Link, plugins, record, Forge/native, MIDI then typing, recovery, automation, layout writes | Main service tick | Preserve ordering, especially releases before monitor installation (`P/bin/studio.rs:805–817,829–880`). |
| Browser scan, presets, preview, audition and import completion | Main, even when unmounted | `P/studio/browser.rs:830–927` consumes results, changes selection and schedules its own worker wake. Route resulting focus explicitly. |
| Engine meters/scope and derived snapshot | Main, once per service tick | `P/controller.rs:293–294` reaches `P/controller/audio.rs:524–562`, which pops both queues. Publish the result for all views. |
| Mixer wheel expiry | Only the runtime that owns the live Mixer gesture | `P/studio/mix.rs:916–941` polls active controls with `tx.clock()`; `P/controls.rs:145,302–305,348–355,484–494` stamps and wakes a 250 ms deadline on that window's clock. |
| Group poll | Local focus/effect requests and the above owner-only timer | No service drains, no unconditional `true`, no independent playback loop. Omit when no local work is needed. |

**Enforce the boundary at the source.** Existing callers outside the main
sample include Link's playback handler, diagnostics, device changes and record
preconditions (`P/studio/link.rs:131–149,265–293`, `P/studio/dock.rs:33–45`,
`P/studio/settings.rs:185,229–238`, `P/controller/record.rs:361–369,425–435`,
`P/bin/studio.rs:392–397`). Give display consumers the published snapshot and
provide a fresh **non-draining** status/position/device query for safety checks
and transport. Preserve readiness and fault checks. A guard around the main
call alone cannot prevent these reads from stealing scope samples.

**One owner is not one invocation.** Ordinary handlers and `request_poll()`
can cause same-frame follow-ups with the same poll clock (bounded to four
rounds; `R/el/tx.rs:317–325`, `R/runtime/frame/drain.rs:462–479,508–545`,
`R/runtime/frame/mount.rs:7`). Use an app-defined service tick:

- On primary poll, always process cheap pending intents, focus and wake
  scheduling. Before any irreversible drain, compare the primary poll clock
  with its last serviced stamp and claim that stamp **before** calling services.
  At most one service pass per distinct primary clock sample. Keep this guard
  with the primary runtime across project changes. If work arrives after the
  pass, arm the next frame with `wake_after(Duration::ZERO)` rather than
  recursively polling or losing the wake. Never compare clocks across windows
  or treat this stamp as a global OS frame ID (`R/el/tx.rs:299–311,391–397`).
- Start shared work from a group via a normal shared mutation; for work with
  no visible mutation explicitly wake the primary `AppHandle` (obtain before
  `run`, or use its `update_if` to enqueue primary effects). A secondary's
  `tx.wake_after` is not a primary timer. Hidden/covered runtimes can poll on
  wakes without drawing (`R/app.rs:635–640`, `R/app/handle.rs:23–27,206–222`,
  `R/runtime/frame/hidden.rs:39–68,114–128`). Stop rearming when work ends.
- Record the mixer's gesture owner `(window key, generation, gesture id)` at
  input. Both primary and group local paths check this same token. Poll only
  due wheel work once per deadline; avoid broadcasting `mix::poll`'s current
  `had_active` as a change on every peer wake. Finish or cancel before tab
  hide, move, blur or close (`P/studio/mix.rs:874–914`). Ignore stale timer
  wakes. Centralizing this timer too requires moving **both** the deadline
  stamp and wake to a common clock; simply calling `mix::poll` on main fails.
- Determine meter demand across visible active panels, including detached
  Mixer. Use the existing 16 ms console / 24 ms ordinary playback targets,
  pending tail, stopped monitor and device-loss handling. Return shared
  `true` when rendered telemetry changes (including final stop/loss), even if
  main itself only updates `Live` bindings. Never wake main back from a group
  just because it rebuilt. `mix::measure` already updates by meter serial;
  `mix::view` calls update again but the serial guard normally skips it
  (`P/studio/mix.rs:472–520,3968–3978`). Make views read the published result.

Build each root with its own `cx.zoom`, reduced motion, `cx.window_size()`,
scale, help, hover, clipped content and overlay layer. Existing floats set
help but omit main zoom/reduced motion and use scale `1.` for their strip
(`P/bin/studio.rs:944–952`, `P/studio/float.rs:166–220`). Reuse panel builders;
scope focus, scroll, memo and hit geometry to the mounted host. Browser row
metrics are shared cells today (`P/studio/browser.rs:2172–2177,2532–2553`).
Two mounts can overwrite each other's measurements. Bound native windows by
the number of nonempty detached groups (at most four with today's panel set),
not an assumed Rune window limit. Each has a surface and frame costs; measure
with `WindowHandle::surface_stats` and per-window presentation hooks
(`R/window/handle.rs:461–464`, `R/window/spec/shared.rs:308–316`).

## Event and focus routing

Rune finds the owning native host by window ID, promotes focus order, routes
active payload drags specially, then dispatches ordinary events to that host
(`R/window/handler.rs:407–466`). `on_window_event` is optional native raw
input interception. `true` suppresses widget routing only for consumable
input; focus, modifiers, movement, resize, scale, occlusion and close continue
(`R/input/window_event.rs:209–255,268–277`). Do not replay raw keys into the
other window. Use close-request hooks for vetoes.

- Register capture, **key-up capture**, fallback, focus and visibility per
  host. Capture precedes widget handling outside IME composition; fallback
  order depends on whether a control has focus (`R/runtime/input/keys.rs:123–142,230–245,379–383`,
  `R/runtime/input/key_releases.rs:472`, `R/window/spec/shared.rs:247–259`).
  Today floats copy key-down and fallback only; main also releases keybed and
  typing gates and calls `typing::focus` (`P/studio/float.rs:310–318`,
  `P/bin/studio.rs:1295–1325,1692–1699`, `P/studio/typing.rs:45–70`).
- Track active host and held-key owner. On gain, release any displaced owner
  before enabling the new one. On blur/close release only that owner's gates,
  ignore late blur from the old window, cancel its transient edits and dismiss
  menus without stealing focus. Native blur can preserve logical text focus;
  Rune runs app focus, cancels pointer, queues root focus and clears keys/IME
  (`R/window/host/events/window/keys.rs:58–67,104–118`,
  `R/runtime/frame/wakes.rs:134–178`, `P/bin/studio.rs:989–1002`).
- Gate local actions, shortcuts, pointer edits and drops on the same global
  modal/session policy. Keep release cleanup available. Respect text entry,
  key repeat and local tab navigation; use Space for transport only when
  eligible. Move the float shortcut behind modal guards
  (`P/bin/studio.rs:1230–1260`). A modal in one tree cannot make peers inert;
  block their editable content and direct activation to the modal owner.
- `focus_window(key)` requests native activation/restoration at turn end,
  last request wins; hidden/unknown keys are ignored. Wayland can limit focus
  to attention. Store a one-shot destination request, select its tab, then
  run `focus_when_shown_in` in **that host's** poll or mount. Expire on newer
  input or owner change. There is no atomic cross-window widget focus transfer
  (`R/el/tx/window.rs:66–78`, `R/el/tx/focus.rs:43–73`,
  `R/window/handle/requests.rs:182–195`). Replace panel-key tests in
  `P/studio/browser/import.rs:68–75` and `P/studio/browser.rs:882–908`;
  completion's poll window no longer identifies where import began.

## Drag, drop and tear-out

Use typed payloads on tab/group grips, separate from OS titlebar movement,
file drops and browser media/preset drags (`R/el/layout/pointer.rs:44–62`,
`P/bin/studio.rs:1003–1020`, `P/studio/browser.rs:1446–1449`,
`P/studio/board.rs:859–882`). Carry IDs, generation and layout revision only
(`Any + Send + Sync + 'static`). Use `drag_preview` or a label; Rune paints
a raised non-hit-tested ghost. Use `accepts_payload`, `on_payload_hover` and
`on_payload_drop_as` on strips and explicit dock zones. Resolve insertion or
edge from **target-local** coordinates. Render the highlight locally; reject
stale, self, blocked and incompatible drops again at commit. Rejection can
fall through to ancestor targets (`R/app_drag/builders.rs:36–66,93–141,192–204`).

Commit an accepted move only in the target drop handler. Terminal Leave and
source `on_payload_drag_end` clear preview state; `Dropped` must not move it
again. Only `ReleasedOutside { screen }` starts detach, after revalidation;
use the optional physical point for initial positioning. Cancel, Escape,
handoff and unknown outcomes preserve membership. Avoid `drag_out` on panel
grips (`R/app_drag.rs:177–214`, `R/window/app_drag.rs:228–267`).

Native cross-window routing here covers cursor motion and left-button
release. Windows/macOS probe the frontmost window, otherwise Rune falls back
to focus order when screen coordinates exist. Own chrome can cancel; a
covering foreign window can count as outside. Missing screen coordinates
leave source routing in place. The destination converts to its own viewport
and requests redraw (`R/window/app_drag.rs:96–137,182–198`,
`R/window/host/events/window/pointer/drag.rs:4–33,67–118`). Do not promise
global positioning on Wayland, reliable overlapping-window z-order on X11,
or identical touch routing. Always offer keyboard/menu Move to group,
Detach, Dock group and Reset layout. Rune supplies no automatic OS-titlebar
drop-to-dock or live retained-subtree transfer.

## Geometry and persistence

**Current defect:** `P/studio/float.rs:121–133` expects every window's
placement, yet only main registers it. Float specs restore a placement but
never subscribe. Register `.on_placement(record_placement)` on every group,
dispatch strictly by key/generation and run `fit::on_placement` only for
`studio-main` (`P/studio/fit.rs:65–84`, `R/window/host/shared.rs:175–180,235–241`).

- `WindowPlacement` stores physical outer origin, content origin/size, scale,
  mode flags, restore frame, display and work area. Existing `SavedPlacement`
  omits content origin, minimized and display/work area (`R/window/spec/display.rs:300–327`,
  `P/studio/layout.rs:68–76`, `P/studio/float.rs:93–118`). Preserve the last
  useful normal bounds and valid restore frame. Validate scale and sizes,
  allow negative origins, cap dimensions to usable space. `.window_placement`
  restores physical Windows/X11 geometry, logical macOS geometry, logical
  size only on Wayland and ignores minimized. An unreachable top strip drops
  the position, **not the size** (`R/window/placement.rs:222–232,507–527`).
- Placement is coalesced and deduplicated per idle turn; no placement hook on
  Wayland, headless or web. `WindowHandle::placement()` is an optional UI-thread
  query; `display()` and `rune::displays()` help fit on demand. Shared specs
  have no `on_window_geometry` hook. Use local size/scale and, if needed,
  native resize/scale observation for a logical-size fallback. `min_size`,
  `centered`, `logical_position`, physical `WindowOptions.position` and
  logical **content** `tx.set_window_frame` are distinct APIs
  (`R/window/spec/shared.rs:232–236,362–427`, `R/window/handle.rs:524–535`,
  `R/window/displays.rs:140–153`, `R/window/spec/options.rs:47–51`,
  `R/el/tx/window.rs:535–558`). Do not mix desktop pixels with panel points.
- Persist a separate versioned workspace file beside local `layout.json`. Migrate
  legacy float flags/placements into singleton groups, preserve per-tab sizes
  and unrelated preferences, validate unique IDs, membership and active tabs,
  repair invalid groups independently and restore once after session choice.
  Keep the existing tooling bypass under review: it skips **all** `--` flags
  without clearing saved float flags (`P/studio/float.rs:135–155`). Unsupported
  hosts should render a docked projection without overwriting desktop intent.
  `App::layout_seed` caches first-frame layout reads only (`R/app/options.rs:479–493`).
- Current save throttles at 1.5 s, clears dirty before synchronous best-effort
  temp write/rename and has an unthrottled flush (`P/studio/layout.rs:78–142,183–252`).
  A placement callback returning `false` need not wake main. Explicitly wake
  the primary writer, arm its remaining debounce, coalesce snapshots to one
  ordered worker, acknowledge revisions and retain dirty state on failure.
  Flush the frozen revision on all approved exit paths, including programmatic
  close. Keep workspace I/O out of input, painting and the audio callback.

## Verification to require

Use `App::headless_runtime`, `shared_window_keys`, `with_window`,
`focused_window_key` and `request_close_window` for deterministic tests
(`R/playground/testing.rs:7–27,37–41`, `R/runtime/shared_state/headless.rs:281–358`).
Exercise the actual close callback; the current test manually clears a flag
(`P/studio/bottom.rs:488–508`). Count service ticks, queue drains, individual
import completions and wheel commits while alternating runtime order, issuing
same-clock follow-ups, moving the last tab, closing during work, rejecting
opens and replacing a project. Assert zero drains in secondaries, one per
eligible primary tick, one undo per completed gesture and no stuck notes.

Native checks still needed: minimized main with active detached meters,
external blur/IME, overlapping drag targets, mixed DPI and monitor removal,
close/quit immediately after a move, restore and idle redraw counts. Headless
does not establish native focus, placement or presentation. In the inspected
worktree `P/bin/studio.rs:15–16` includes `P/studio/link.rs:12–15`, whose
`apps/rizzdaw/src/link/{pairing,server}.rs` targets were absent; the server
dispatch path could not be traced. No build, test or GUI run was performed.
