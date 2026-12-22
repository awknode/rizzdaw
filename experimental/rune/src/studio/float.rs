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
use super::layout::{BottomTab, Layout, SavedPlacement};
use super::{Palette, Studio, browser, fx, mix};
use rizzdaw_rune::design::tooltip;
use rune::{Cx, El, SharedWindowSpec, Tx};

#[cfg(feature = "workspace-experimental")]
#[path = "float/group.rs"]
mod group;
#[cfg(feature = "workspace-experimental")]
#[path = "float/transfer.rs"]
mod transfer;
#[cfg(feature = "workspace-experimental")]
pub(crate) use group::{GroupState, SavedGroup, detached_page, project_replaced};

// Studio overrides Rune's default "main" key with App::window_key in bin/studio.rs.
const PRIMARY_KEY: &str = "studio-main";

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
            #[cfg(feature = "workspace-experimental")]
            Panel::Devices if s.float_group.joined() => true,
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
    fn placement(self, s: &Studio) -> Option<SavedPlacement> {
        match self {
            Panel::Mixer => s.layout.placement_mixer,
            Panel::Devices => s.layout.placement_devices,
            Panel::Editor => s.layout.placement_editor,
            Panel::Browser => s.layout.placement_browser,
        }
    }
    pub(crate) fn from_window_key(key: Option<&str>) -> Option<Panel> {
        #[cfg(feature = "workspace-experimental")]
        let key = key.map(group::base_key);
        Panel::all().into_iter().find(|p| Some(p.key()) == key)
    }
}

pub fn encode_placement(p: rune::WindowPlacement) -> SavedPlacement {
    SavedPlacement {
        position: p.position,
        content_size: p.content_size,
        scale: p.scale,
        maximized: p.maximized,
        full_screen: p.full_screen,
        restore: p.restore,
    }
}

/// Pub wrapper for startup restoration in main; see [`decode_placement`].
pub fn decode_placement_pub(s: SavedPlacement) -> rune::WindowPlacement {
    decode_placement(s)
}

fn decode_placement(s: SavedPlacement) -> rune::WindowPlacement {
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

// Rune checks titlebar reachability on the connected displays. Keep negative
// desktop coordinates, but never request an unbounded surface from layout.json.
// Windows may use the normal frame in `restore` instead of `content_size`.
fn usable_float_placement(saved: &SavedPlacement) -> bool {
    // Allow an 8K desktop or a wide multi-display strip, not a 16K square.
    let valid = |(w, h): (u32, u32)| {
        u64::from(w) * u64::from(h) <= 8192 * 4320
            && [w, h].into_iter().all(|n| {
                (1..=16_384).contains(&n)
                    && (1.0..=16_384.0).contains(&(f64::from(n) / saved.scale))
            })
    };
    valid(saved.content_size) && saved.restore.is_none_or(|(_, size)| valid(size))
}

// Only compare live physical coordinates on the host's own display. A
// negative origin is ordinary; a partially visible title bar is intentional.
#[cfg(feature = "workspace-experimental")]
fn unreachable_frame(p: rune::WindowPlacement) -> bool {
    let Some(((left, top), (width, height))) = p.work_area else {
        return false;
    };
    if width == 0 || height == 0 || p.maximized || p.full_screen {
        return false;
    }
    let x = i64::from(p.position.0) - i64::from(left);
    let y = i64::from(p.position.1) - i64::from(top);
    x >= i64::from(width)
        || x + i64::from(p.content_size.0) <= 0
        || y >= i64::from(height)
        || y + (32. * p.scale).ceil() as i64 <= 0
}

/// An unbound Tx or an unrelated shared window owns no Studio placement slot.
fn store_placement(layout: &mut Layout, key: Option<&str>, saved: SavedPlacement) {
    let slot = if key == Some(PRIMARY_KEY) {
        &mut layout.placement_main
    } else {
        match Panel::from_window_key(key) {
            Some(Panel::Mixer) => &mut layout.placement_mixer,
            Some(Panel::Devices) => &mut layout.placement_devices,
            Some(Panel::Editor) => &mut layout.placement_editor,
            Some(Panel::Browser) => &mut layout.placement_browser,
            None => return,
        }
    };
    *slot = Some(saved);
    layout.mark();
}

/// Only the primary window can consume the one-shot startup fit.
pub fn record_placement(s: &mut Studio, placement: rune::WindowPlacement, tx: &mut Tx) -> bool {
    #[cfg(feature = "workspace-experimental")]
    if tx.window_key() != Some(PRIMARY_KEY) && !group::current(s, tx.window_key()) {
        return false;
    }
    if tx.window_key() == Some(PRIMARY_KEY) {
        super::fit::on_placement(s, &placement, tx);
    }
    let saved = encode_placement(placement);
    let panel = Panel::from_window_key(tx.window_key());
    // Minimize can report an iconic position or a zero-size surface. It
    // invalidates a drop target, but must not replace the last usable frame.
    #[cfg(feature = "workspace-experimental")]
    if let Some(panel) = panel
        && !s.float_group.grip.placement(panel, placement)
    {
        return false;
    }
    if panel.is_some() && (placement.minimized || !usable_float_placement(&saved)) {
        return false;
    }
    #[cfg(feature = "workspace-experimental")]
    if let Some(panel) = panel
        && let Some(size) = s.float_group.grip.fit_once(panel, placement)
    {
        if panel == Panel::Mixer {
            let (mw, mh) = group::MIXER_MIN;
            tx.set_window_size_limits(Some((mw.min(size.0), mh.min(size.1))), None);
        }
        if size != placement.logical_content_size() {
            tx.resize_window_instant(size);
        }
        tx.center_window();
        // Wait for the corrected sample before replacing a usable placement.
        return false;
    }
    #[cfg(feature = "workspace-experimental")]
    if panel.is_some() && unreachable_frame(placement) {
        return false;
    }
    store_placement(&mut s.layout, tx.window_key(), saved);
    false
}

/// Reopen panels once, on the first Studio poll after leaving Welcome.
pub fn restore_floats(s: &mut Studio, tx: &mut Tx) {
    restore_floats_with(s, tx, || {
        std::env::args().skip(1).any(|a| a.starts_with("--"))
    });
}

fn restore_floats_with(s: &mut Studio, tx: &mut Tx, suppressed: fn() -> bool) {
    // Welcome's backing song isn't the user's selection. Leave both layout
    // and one-shot group intent intact through a recent-project replacement.
    if s.welcome.is_some() {
        return;
    }
    #[cfg(feature = "workspace-experimental")]
    let group_ratio = group::take_restore(s);
    #[cfg(feature = "workspace-experimental")]
    group::reconcile(s);
    if s.layout.floats_restored {
        return;
    }
    s.layout.floats_restored = true;
    // Shared-window creation is unsupported under the framework's script
    // harnesses (`--script` / `--window-script` overflow the harness), so
    // tooling invocations — anything carrying a `--flag` — skip restoration.
    // Normal launches never pass flags beyond the project path.
    if suppressed() {
        #[cfg(feature = "workspace-experimental")]
        if group_ratio.is_some() {
            // No host will own the restored Mixer or its poll in this run.
            s.layout.float_mixer = false;
        }
        return;
    }
    for panel in Panel::all() {
        #[cfg(feature = "workspace-experimental")]
        if s.float_handles.contains_key(group::owner(s, panel).key()) {
            continue;
        }
        if panel.floated(s) {
            // Restore without stealing focus from the primary window.
            panel.set_floated(s, false);
            detach(s, panel, tx, true);
            #[cfg(feature = "workspace-experimental")]
            if panel == Panel::Mixer
                && let Some(ratio) = group_ratio
            {
                group::restore(s, ratio);
            }
        }
    }
}

fn view_for(panel: Panel) -> fn(&Studio, &mut Cx<Studio>) -> El {
    match panel {
        #[cfg(feature = "workspace-experimental")]
        Panel::Mixer => group::view,
        #[cfg(not(feature = "workspace-experimental"))]
        Panel::Mixer => mixer_view,
        Panel::Devices => devices_view,
        Panel::Editor => editor_view,
        Panel::Browser => browser_view,
    }
}

fn configure_help(s: &Studio, cx: &mut Cx<Studio>) {
    cx.help_look(s.direction().tokens().help_look());
}

#[cfg(not(feature = "workspace-experimental"))]
fn mixer_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    frame(s, w, h, Panel::Mixer, mix::view(s, w, h - 32.))
}

fn devices_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    #[cfg(feature = "workspace-experimental")]
    if !group::current(s, cx.window_key()) || s.float_group.joined() {
        return rune::el();
    }
    configure_help(s, cx);
    let (w, h) = cx.window_size();
    frame(s, w, h, Panel::Devices, fx::view(s, w, h - 32.))
}

fn editor_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    #[cfg(feature = "workspace-experimental")]
    if !group::owns(s, Panel::Editor, cx.window_key()) {
        return rune::el();
    }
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
        #[cfg(feature = "workspace-experimental")]
        if !group::owns(s, Panel::Editor, tx.window_key()) {
            return;
        }
        // Native deactivation retains the text field's logical focus in Rune.
        if !focused && s.edit.cancel_fade(true) {
            tx.instant();
        }
    })
}

fn browser_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    #[cfg(feature = "workspace-experimental")]
    if !group::owns(s, Panel::Browser, cx.window_key()) {
        return rune::el();
    }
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
    let hint = p.label("floating — close or dock to reattach", 11., 500., p.dim);
    #[cfg(feature = "workspace-experimental")]
    let hint = if panel == Panel::Devices {
        group::grip::controls(s, &p).unwrap_or(hint)
    } else {
        hint
    };
    let root = rune::col()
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
                .child(hint)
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
        .child(content);
    #[cfg(feature = "workspace-experimental")]
    let root = group::grip::observe(root, panel);
    root
}

fn mixer_poll(s: &mut Studio, _dt: f64, tx: &mut Tx) -> bool {
    #[cfg(feature = "workspace-experimental")]
    if !s.layout.float_mixer || !group::owns(s, Panel::Mixer, tx.window_key()) {
        return false;
    }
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
    #[cfg(feature = "workspace-experimental")]
    if !s.layout.float_browser || !group::owns(s, Panel::Browser, tx.window_key()) {
        return false;
    }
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

#[cfg(not(feature = "workspace-experimental"))]
fn close_mixer(s: &mut Studio, _tx: &mut Tx) {
    Panel::Mixer.set_floated(s, false);
    s.layout.mark();
}
#[cfg(not(feature = "workspace-experimental"))]
fn close_devices(s: &mut Studio, _tx: &mut Tx) {
    Panel::Devices.set_floated(s, false);
    s.layout.mark();
}
#[cfg(not(feature = "workspace-experimental"))]
fn close_editor(s: &mut Studio, _tx: &mut Tx) {
    s.edit.cancel_fade(true);
    Panel::Editor.set_floated(s, false);
    s.layout.mark();
}
#[cfg(not(feature = "workspace-experimental"))]
fn close_browser(s: &mut Studio, _tx: &mut Tx) {
    Panel::Browser.set_floated(s, false);
    s.layout.mark();
}

#[cfg(not(feature = "workspace-experimental"))]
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
    if s.welcome.is_some() {
        return;
    }
    if panel.floated(s) {
        #[cfg(feature = "workspace-experimental")]
        let panel = group::owner(s, panel);
        tx.focus_window(
            s.float_handles
                .get(panel.key())
                .map_or(panel.key(), rune::WindowHandle::key),
        );
        return;
    }
    detach(s, panel, tx, false);
}

fn detach(s: &mut Studio, panel: Panel, tx: &mut Tx, inactive: bool) {
    #[cfg(feature = "workspace-experimental")]
    if panel == Panel::Editor && crate::workspace::active(s) && !crate::workspace::can_leave(s) {
        return;
    }
    panel.set_floated(s, true);
    s.layout.mark();
    open_host(s, panel, tx, inactive);
}

fn open_host(s: &mut Studio, panel: Panel, tx: &mut Tx, inactive: bool) {
    #[cfg(feature = "workspace-experimental")]
    let key = group::open_key(s, panel);
    #[cfg(not(feature = "workspace-experimental"))]
    let key = panel.key();
    let mut spec = SharedWindowSpec::new(key, panel.title(), (920., 640.), view_for(panel))
        .poll(poll_for(panel))
        .on_placement(record_placement);
    #[cfg(feature = "workspace-experimental")]
    {
        spec = group::configure(spec, panel).on_close(group::close);
    }
    #[cfg(not(feature = "workspace-experimental"))]
    {
        spec = spec
            .on_close(close_for(panel))
            .on_key(crate::studio_key)
            .on_key_capture(crate::studio_key_capture)
            .on_key_up_capture(|s, event, tx| {
                crate::forge::keybed::physical_up(s, event, tx) || crate::typing::up(s, event, tx)
            })
            .on_focus(|s, focused, _| crate::typing::focus(s, focused));
    }
    if let Some(saved) = panel.placement(s).filter(usable_float_placement) {
        spec = spec.window_placement(decode_placement(saved));
    }
    if inactive {
        spec = spec.open_inactive();
    }
    let handle = tx.open_shared_window(spec);
    #[cfg(feature = "workspace-experimental")]
    s.float_group.grip.open(panel, handle.key());
    s.float_handles.insert(panel.key(), handle);
}

/// Toggle a panel's floating state: detach when docked, close the float window
/// (which re-docks through `on_close`) when floating. When the float is already
/// open but its handle was lost (older session restore), falls back to focusing it.
pub fn toggle_float(s: &mut Studio, panel: Panel, tx: &mut Tx) {
    if s.welcome.is_some() {
        return;
    }
    #[cfg(feature = "workspace-experimental")]
    if panel == Panel::Devices && s.float_group.joined() {
        group::redock_devices(s);
        return;
    }
    if panel.floated(s) {
        if let Some(handle) = s.float_handles.get(panel.key()) {
            #[cfg(feature = "workspace-experimental")]
            s.float_group.request_close(panel);
            handle.close();
        } else {
            tx.focus_window(panel.key());
        }
    } else {
        float(s, panel, tx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_restore_accepts_negative_monitors_but_rejects_invalid_surface_sizes() {
        let saved = SavedPlacement {
            position: (-1900, -120),
            content_size: (1380, 960),
            scale: 1.5,
            ..Default::default()
        };
        assert!(usable_float_placement(&saved));
        for bad in [
            SavedPlacement { scale: 0., ..saved },
            SavedPlacement {
                content_size: (0, 960),
                ..saved
            },
            SavedPlacement {
                content_size: (16_384, 16_384),
                ..saved
            },
            SavedPlacement {
                restore: Some((saved.position, (u32::MAX, 960))),
                ..saved
            },
        ] {
            assert!(!usable_float_placement(&bad));
        }
    }

    fn positions(layout: &Layout) -> [Option<(i32, i32)>; 5] {
        [
            layout.placement_main,
            layout.placement_mixer,
            layout.placement_devices,
            layout.placement_editor,
            layout.placement_browser,
        ]
        .map(|slot| slot.map(|saved| saved.position))
    }

    #[test]
    fn primary_and_float_keys_write_only_their_own_slot() {
        for (index, key) in [
            "studio-main",
            "float-mixer",
            "float-devices",
            "float-editor",
            "float-browser",
        ]
        .into_iter()
        .enumerate()
        {
            let mut layout = Layout::default();
            let saved = SavedPlacement {
                position: (-920, 100),
                ..Default::default()
            };
            store_placement(&mut layout, Some(key), saved);
            let mut expected = [None; 5];
            expected[index] = Some(saved.position);
            assert_eq!(positions(&layout), expected, "{key}");
            assert!(layout.dirty, "{key}");
        }
    }

    #[test]
    fn unbound_and_unknown_keys_leave_saved_placements_clean() {
        let mut layout = Layout::default();
        layout.placement_main = Some(SavedPlacement {
            position: (40, 80),
            ..Default::default()
        });
        let before = positions(&layout);
        for key in [None, Some("main"), Some("float-unknown"), Some("inspector")] {
            store_placement(&mut layout, key, SavedPlacement::default());
            assert_eq!(positions(&layout), before, "{key:?}");
            assert!(!layout.dirty, "{key:?}");
        }
    }
}
