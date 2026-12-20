//! Floating panels: detach a zone panel into its own native shared window.
//!
//! Uses the framework's `Tx::open_shared_window`: the floating window shares
//! the same `Studio` state, so edits, meters and selection stay live in both
//! windows without any synchronisation code. Closing the float re-docks the
//! panel automatically via the spec's `on_close`.
//!
//! Poll ownership: each panel's poll runs in exactly one window. While a
//! panel is floated the main window skips its poll (meters, preview import
//! machinery) and the float window runs it instead, so nothing is consumed
//! twice and closing the float hands polling back to the main window.
use super::layout::BottomTab;
use super::{Palette, Studio, browser, fx, mix};
use rizzdaw_rune::design::tooltip;
use rune::{Cx, El, SharedWindowSpec, Tx};

/// Which panel a float window hosts. Keys double as shared-window keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Mixer,
    Devices,
    Editor,
    Browser,
}

impl Panel {
    pub fn key(self) -> &'static str {
        match self {
            Panel::Mixer => "float-mixer",
            Panel::Devices => "float-devices",
            Panel::Editor => "float-editor",
            Panel::Browser => "float-browser",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Panel::Mixer => "RizzDAW — Mixer",
            Panel::Devices => "RizzDAW — Devices",
            Panel::Editor => "RizzDAW — Editor",
            Panel::Browser => "RizzDAW — Browser",
        }
    }
    pub fn floated(self, s: &Studio) -> bool {
        match self {
            Panel::Mixer => s.layout.float_mixer,
            Panel::Devices => s.layout.float_devices,
            Panel::Editor => s.layout.float_editor,
            Panel::Browser => s.layout.float_browser,
        }
    }
    fn set_floated(self, s: &mut Studio, value: bool) {
        match self {
            Panel::Mixer => s.layout.float_mixer = value,
            Panel::Devices => s.layout.float_devices = value,
            Panel::Editor => s.layout.float_editor = value,
            Panel::Browser => s.layout.float_browser = value,
        }
    }
    pub fn from_bottom_tab(tab: BottomTab) -> Panel {
        match tab {
            BottomTab::Mixer => Panel::Mixer,
            BottomTab::Devices => Panel::Devices,
            BottomTab::Editor => Panel::Editor,
        }
    }
}

impl Panel {
    pub fn all() -> [Panel; 4] {
        [Panel::Mixer, Panel::Devices, Panel::Editor, Panel::Browser]
    }
    fn placement(self, s: &Studio) -> Option<super::layout::SavedPlacement> {
        match self {
            Panel::Mixer => s.layout.placement_mixer,
            Panel::Devices => s.layout.placement_devices,
            Panel::Editor => s.layout.placement_editor,
            Panel::Browser => s.layout.placement_browser,
        }
    }
    fn set_placement(self, s: &mut Studio, placement: Option<super::layout::SavedPlacement>) {
        match self {
            Panel::Mixer => s.layout.placement_mixer = placement,
            Panel::Devices => s.layout.placement_devices = placement,
            Panel::Editor => s.layout.placement_editor = placement,
            Panel::Browser => s.layout.placement_browser = placement,
        }
    }
    pub(crate) fn from_window_key(key: Option<&str>) -> Option<Panel> {
        Panel::all().into_iter().find(|p| Some(p.key()) == key)
    }
}

pub fn encode_placement(p: rune::WindowPlacement) -> super::layout::SavedPlacement {
    super::layout::SavedPlacement {
        position: p.position,
        content_size: p.content_size,
        scale: p.scale,
        maximized: p.maximized,
        full_screen: p.full_screen,
        restore: p.restore,
    }
}

/// Pub wrapper for startup restoration in main; see [`decode_placement`].
pub fn decode_placement_pub(s: super::layout::SavedPlacement) -> rune::WindowPlacement {
    decode_placement(s)
}

fn decode_placement(s: super::layout::SavedPlacement) -> rune::WindowPlacement {
    rune::WindowPlacement {
        position: s.position,
        content_size: s.content_size,
        scale: s.scale,
        maximized: s.maximized,
        full_screen: s.full_screen,
        restore: s.restore,
        ..rune::WindowPlacement::default()
    }
}

/// `on_placement` for every window of the app: remembers where each window was,
/// keyed by the shared-window key (the main window is anything without one).
pub fn record_placement(s: &mut Studio, placement: rune::WindowPlacement, tx: &mut Tx) -> bool {
    super::fit::on_placement(s, &placement, tx);
    let saved = encode_placement(placement);
    if let Some(panel) = Panel::from_window_key(tx.window_key()) {
        panel.set_placement(s, Some(saved));
    } else {
        s.layout.placement_main = Some(saved);
    }
    s.layout.mark();
    false
}

/// Reopen panels that were floating when the app last quit. Runs once from poll.
pub fn restore_floats(s: &mut Studio, tx: &mut Tx) {
    if s.layout.floats_restored {
        return;
    }
    s.layout.floats_restored = true;
    // Shared-window creation is unsupported under the framework's script
    // harnesses (`--script` / `--window-script` overflow the harness), so
    // tooling invocations — anything carrying a `--flag` — skip restoration.
    // Normal launches never pass flags beyond the project path.
    if std::env::args().skip(1).any(|a| a.starts_with("--")) {
        return;
    }
    for panel in Panel::all() {
        if panel.floated(s) {
            // float() re-reads the flag and only focuses, so clear first.
            panel.set_floated(s, false);
            float(s, panel, tx);
        }
    }
}

fn view_for(panel: Panel) -> fn(&Studio, &mut Cx<Studio>) -> El {
    match panel {
        Panel::Mixer => mixer_view,
        Panel::Devices => devices_view,
        Panel::Editor => editor_view,
        Panel::Browser => browser_view,
    }
}

fn configure_help(s: &Studio, cx: &mut Cx<Studio>) {
    cx.help_look(s.direction().tokens().help_look());
}

fn mixer_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    frame(s, w, h, Panel::Mixer, mix::view(s, w, h - 32.))
}

fn devices_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    frame(s, w, h, Panel::Devices, fx::view(s, w, h - 32.))
}

fn editor_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    let p = Palette::new(s.style, w, h, cx.env().scale);
    frame(
        s,
        w,
        h,
        Panel::Editor,
        super::bottom::editor_pub(s, &p, w, h - 32.),
    )
    .on_window_focus(|s: &mut Studio, focused, tx| {
        // Native deactivation retains the text field's logical focus in Rune.
        if !focused && s.edit.cancel_fade(true) {
            tx.instant();
        }
    })
}

fn browser_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    let p = Palette::new(s.style, w, h, cx.env().scale);
    frame(s, w, h, Panel::Browser, browser::view(s, &p, w, h - 32.))
}

/// Shared-window chrome: a slim strip with a dock-back button above the panel.
/// Flex layout — no absolute pixel math — so the strip is correct at any size
/// and scale; the panel title lives in the native titlebar, not duplicated here.
fn frame(s: &Studio, w: f32, h: f32, panel: Panel, content: El) -> El {
    const STRIP: f32 = 32.0;
    let p = Palette::new(s.style, w, h, 1.);
    rune::col()
        .key(format!("{}-window", panel.key()))
        .size(w, h)
        .fill(p.bg)
        // Shared windows have separate roots, so the main window's inherited
        // hover curves do not reach their embedded panels.
        .hover_motion_within(super::art::hover_enter(), super::art::hover_exit())
        .child(
            rune::row()
                .key("float-strip")
                .w_full()
                .h(STRIP)
                .px(10.0)
                .center()
                .fill(p.panel)
                .child(p.label("floating — close or dock to reattach", 11., 500., p.dim))
                .child(rune::spacer())
                .child(
                    tooltip(
                        p.control("float-dock", "Dock", 68., false, |_| {})
                            .on_press(|_s: &mut Studio, tx: &mut Tx| {
                                // close_window triggers on_close, which clears the flag.
                                tx.close_window();
                            }),
                        "Re-dock this panel into the main window",
                    )
                    .label("Re-dock this panel into the main window"),
                ),
        )
        .child(content)
}

fn mixer_poll(s: &mut Studio, _dt: f64, tx: &mut Tx) -> bool {
    let finished = mix::poll(s, tx);
    // Strip-meter ballistics advance inside the view build, which only re-runs
    // when this window repaints. The main window's playback loop updates the
    // shared telemetry but does not by itself repaint shared windows, so the
    // float must keep waking at console rate or its meters freeze mid-playback.
    if s.playing || s.pending > 0 || crate::forge::monitor_live(s) {
        tx.wake_after(std::time::Duration::from_millis(16));
        return true;
    }
    finished
}

fn browser_poll(s: &mut Studio, _dt: f64, tx: &mut Tx) -> bool {
    browser::poll(s, tx)
}

fn no_poll(_s: &mut Studio, _dt: f64, _tx: &mut Tx) -> bool {
    false
}

fn poll_for(panel: Panel) -> fn(&mut Studio, f64, &mut Tx) -> bool {
    match panel {
        Panel::Mixer => mixer_poll,
        Panel::Browser => browser_poll,
        _ => no_poll,
    }
}

fn close_mixer(s: &mut Studio, _tx: &mut Tx) {
    Panel::Mixer.set_floated(s, false);
    s.layout.mark();
}
fn close_devices(s: &mut Studio, _tx: &mut Tx) {
    Panel::Devices.set_floated(s, false);
    s.layout.mark();
}
fn close_editor(s: &mut Studio, _tx: &mut Tx) {
    s.edit.cancel_fade(true);
    Panel::Editor.set_floated(s, false);
    s.layout.mark();
}
fn close_browser(s: &mut Studio, _tx: &mut Tx) {
    Panel::Browser.set_floated(s, false);
    s.layout.mark();
}

fn close_for(panel: Panel) -> fn(&mut Studio, &mut Tx) {
    match panel {
        Panel::Mixer => close_mixer,
        Panel::Devices => close_devices,
        Panel::Editor => close_editor,
        Panel::Browser => close_browser,
    }
}

/// Detach `panel` into its own window, or focus the window when already floating.
pub fn float(s: &mut Studio, panel: Panel, tx: &mut Tx) {
    if panel.floated(s) {
        tx.focus_window(panel.key());
        return;
    }
    panel.set_floated(s, true);
    s.layout.mark();
    let mut spec = SharedWindowSpec::new(panel.key(), panel.title(), (920., 640.), view_for(panel))
        .poll(poll_for(panel))
        .on_key(crate::studio_key)
        .on_key_capture(crate::studio_key_capture)
        .on_close(close_for(panel));
    if let Some(saved) = panel.placement(s) {
        spec = spec.window_placement(decode_placement(saved));
    }
    let handle = tx.open_shared_window(spec);
    s.float_handles.insert(panel.key(), handle);
}

/// Toggle a panel's floating state: detach when docked, close the float window
/// (which re-docks through `on_close`) when floating. When the float is already
/// open but its handle was lost (older session restore), falls back to focusing it.
pub fn toggle_float(s: &mut Studio, panel: Panel, tx: &mut Tx) {
    if panel.floated(s) {
        if let Some(handle) = s.float_handles.get(panel.key()) {
            handle.close();
        } else {
            tx.focus_window(panel.key());
        }
    } else {
        float(s, panel, tx);
    }
}
