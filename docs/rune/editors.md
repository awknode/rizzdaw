# R-10 · Plugin editor feasibility

**First trial: keep editor windows under the existing plugin service.** Give Rune
the Open/Close buttons and generic parameter controls. Call
`PluginHostService::open_editor(instance, track_name, None)` on the UI thread,
just as [the desktop does](../../apps/rizzdaw/src/windows.rs#L266). This needs
no Rune parent handle. In-panel hosting is a separate, higher-risk experiment
(SPEC R-P4-04); a floating native window satisfies the design of R-PLUG-05.

Evidence: source inspection at RizzDAW `546351b` and
[Rune `be41145`](https://github.com/anomalyco/rune/tree/be411453add75cc6c9fae62d627a54d7a4e9a8a3/crates/rune/src),
plus a standalone ownership model. **No native plugin was opened in Rune.**
Prior desktop results in [STATUS](../STATUS.md) do not verify this event loop.

## What Rizz can open

The [core contract](../../crates/rizz-core/src/plugin_api.rs#L335) takes an
`EditorParent` (title and `RawEditorParent`). Its integer handles convey no
lifetime. The [service](../../crates/rizz-plugin-clap/src/host_service.rs#L1318)
supplies `Track — Plugin` and translates `None` to `Floating`. Despite the name,
that permits a host-created top level containing a plugin child.

| Format / OS | Actual path and constraints |
|---|---|
| CLAP / Windows | [Mode selection](../../crates/rizz-plugin-clap/src/instance.rs#L125) tries embedded Win32 before plugin floating. With `None`, the service creates a `HostWindow` for embedding. An explicit `Win32 { hwnd: NonZeroIsize }` skips that creation; floating fallback may still succeed. Success alone cannot prove attachment to a supplied HWND. |
| CLAP / Linux | `Floating` only. Try floating Wayland if `WAYLAND_DISPLAY` or `WAYLAND_SOCKET` is set, then floating and embedded X11 if `DISPLAY` is set. The [X11 parent](../../crates/rizz-plugin-clap/src/editor/x11.rs) uses its own Xlib connection. No external `RawEditorParent::X11`, embedded Wayland or direct Rune slot. Environment variables are hints; opening can fail. |
| VST3 / Windows | [Editor::attach](../../crates/rizz-plugin-clap/src/vst3/editor/windows.rs#L192) creates a host window or checks a supplied HWND belongs to the current UI thread. `setFrame` → `attached`; handle synchronous `resizeView` even during attach. Poll for DPI and client-size changes. On successful attach call `removed` before clearing the frame and releasing the parent. Only an owned window is fitted by the host. |
| VST3 / Linux | [Fallback](../../crates/rizz-plugin-clap/src/vst3/editor.rs#L22) reports unavailable: X11 alone lacks VST3 `IRunLoop` integration. Use generic controls. |

[CLAP teardown](../../crates/rizz-plugin-clap/src/instance.rs#L858) calls
`gui.destroy` before dropping an owned parent, even on failed attachment after
creation. [Resize servicing](../../crates/rizz-plugin-clap/src/instance.rs#L535)
depends on `editor.window`: the caller-HWND path lacks that negotiation. A
plugin floating title is a suggestion. Preserve generic controls on unsupported
or failed open; a missing plugin keeps its state blob and never gets an editor.

## Which way does Rune embed?

Paths below are relative to the pinned `crates/rune/src`.

- **Rune into an existing surface** (`platform/embed{,/desktop}.rs`):
  `rune::embed::LayerHost::from_window_handle` is unsafe. It takes a live
  display/window pair (Windows/Win32, Xlib, Xcb or Wayland). The caller owns
  the OS loop, feeds logical pointer, wheel and key events via `runtime_mut`,
  drives `frame`, calls `resize` for viewport/scale and must `detach_surface`
  or drop on the UI thread before window destruction. Reattachment can retain
  runtime state. This paints Rune, e.g. inside a plugin written with Rune;
  it does not acquire another plugin's GUI.
- **A native child in Rune layout** (`native_view/mod.rs`, `windows/backend.rs`,
  `linux/{backend,x11,wayland}.rs`): `El::native_view(&slot)` hosts a cloneable,
  UI-only `NativeView`. Check `is_backed()` and `in_window()` and handle
  `HasWindowHandle`/`HasDisplayHandle` failure. Windows exposes a container
  child HWND, not the top level described by Rizz's Win32 contract. X11
  (`x11` feature) and same-connection Wayland subsurfaces are lazily backed.
  Unmount may only hide the slot; retain it through GUI teardown, including
  failure. Don't assume hiding, clipping, detaching or dropping a slot closes
  a plugin. Resizing a child also cannot replace plugin size negotiation.
- **Top levels** (`window/handle/requests.rs`, `app/hooks.rs`):
  `WindowHandle::with_raw_handle` and `with_raw_display_handle` lend handles
  inside callbacks. Do not cache an extracted pointer or convert a short borrow
  to a long-lived `EditorParent`. Pair `on_window` with synchronous
  `on_window_released` on every recreation, including GPU release. `on_close`
  alone misses replacements. Check unexpected OS destruction separately:
  `window/host/lifecycle/close.rs::destroyed` can run after the window is gone.
  Require a proven parent lifetime through plugin destruction before attempting
  caller parenting. Never use the main studio HWND as the editor area.
- **Multiple windows** (`window/spec/erased.rs`, `app.rs`): `open_window` queues
  a distinct keyed `WindowSpec` on the UI thread at turn end. It can keep the
  loop alive. Check `WindowHandle::failure()` for duplicate keys or failed
  creation; native creation failure runs `on_open_failed` then `on_close`
  without `on_ready`. An `App::window` secondary instead hides on close and
  can reopen. Neither mechanism is needed to open a service-owned window.
- **Input** (`input/window_event.rs`): `App::on_window_event` can consume
  keyboard/IME, pointer, wheel and touch before Rune widgets, but cannot
  suppress focus, modifier or lifecycle updates. It does not establish
  delivery to a separate plugin window. Let the OS route native input; gate
  studio shortcuts on focus, clear held keys/capture on loss, and verify Tab,
  text entry, drag-out and focus return. Avoid forwarding events twice.

## UI owner and retirement

1. Keep one main-thread service across windows. `PluginInstance` is **not
   Send** (CR-001 supersedes the SPEC sketch). Only an authorized, exclusive
   processor enters a plan. No GUI, allocation, locking, I/O or teardown in
   the audio callback. Key queued UI actions by instance and opening generation.
2. Check `has_editor` and `is_editor_open` before opening. Service `poll()`
   at least every UI frame and arrange periodic UI wakes during idle/minimize.
   Test this while nothing in Rune redraws. Handle restart, parameter, latency
   and dirty events. `EditorClosed` carries only the instance ID and is emitted
   for an open-to-closed transition observed during polling. Re-read service
   state; don't replay it as a close command after reopen. Explicit close is
   idempotent and should update the UI without waiting for that event.
3. On removal, invalidate queued opens and close the GUI immediately.
   `remove_instance` may return `PendingRetirement`; block reopen until the
   matching checkout retires and removal completes. On quit stop new work,
   close editors, retire plans off the callback, then poll to drain releases
   before dropping the service. [Service Drop](../../crates/rizz-plugin-clap/src/host_service.rs#L1519)
   deliberately leaks still-checked-out instances rather than violate ordering.

## Reproduction and outstanding native checks

From the repository root on Linux (standalone, no Cargo):

```sh
rustc --edition=2024 --test -D warnings experimental/rune/probes/editor.rs -o /tmp/opencode/r10-editor-test
/tmp/opencode/r10-editor-test
```

On Windows use `-o "$env:TEMP\r10-editor-test.exe"` and run
`& "$env:TEMP\r10-editor-test.exe"` in PowerShell. The [probe](../../experimental/rune/probes/editor.rs)
uses thread-affine mock resources, actual Rust drop order and a collector
receipt. Four Linux tests passed: duplicate/reopen and independent windows,
partial attach rollback, pending removal with stale notifications, and shutdown
after retirement. The generation guard is a proposed UI policy. The model does
not exercise Rune, plugin binaries, input, OS handles, GPU or audio timing.

**Future baseline checks** in a dedicated production checkout, separate from
the experimental workspace. These existing tests do not exercise Rune:

- Linux: install Xvfb, `xauth` and `xwininfo`; unset `RIZZ_TEST_PLUGIN_PATH`.
  Run `xvfb-run -a cargo test --locked -p rizz-plugin-clap --test host_service native_editor_lifecycle -- --ignored --exact`.
  Inspect the fixture's floating, embedded, retry, failed-show, unsupported
  and headless cases. Verify one 320×120 titled window, correct child presence
  and no residual windows after WM close, removal and drop.
- Windows 10/11 x64 MSVC, interactive desktop: run
  `cargo test --locked -p rizz-plugin-clap --test instance editor_opens_and_closes_without_leaking_windows -- --exact`
  and `cargo test --locked -p rizz-plugin-clap --lib resize_during_attachment_and_from_host_then_close_in_order`.
  Verify each selects a test. Check Win32 close/poll, synchronous VST3 resize,
  scale, size constraints and `removed` while the HWND is still live.

**Rune integration gate (pending a real adapter):** repeat with original
fixtures under Rune's own event loop, without a second message pump. On Linux
separate X11, Wayland-only and mixed XWayland runs; use `xwininfo -root -tree`
only for X11. The X11 fixture cannot prove Wayland floating; require a trusted
Wayland-capable CLAP for that case. On Windows inspect actual parent/child
HWNDs and thread IDs, move between differently scaled displays and resize.
On both, open two instances, exercise input and shortcuts, close each via UI
and OS, reopen, remove during playback, undo, and quit with editors open.
Check callbacks during idle, parameter reflection within 100 ms (R-PLUG-03),
state save/reload and zero leftover windows or outstanding checkouts. Record
OS/backend, revisions, plugin/format, DPI, event order and before/after window
counts. Use an owner-approved real CLAP after fixtures for R-PLUG-05; log
unsupported modes as such, never as native passes.
