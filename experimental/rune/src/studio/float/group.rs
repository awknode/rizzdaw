//! A Mixer host may borrow Devices from the dock. Keep the legacy Devices
//! flag for *independent* windows only: a restart must not spawn a phantom
//! second window, and releasing this child must never close its sibling.
use super::{Cx, El, Palette, Panel, SharedWindowSpec, Studio, Tx, fx, mix};
use rune::{Phase, ScrollSpec, el, row};
use std::sync::atomic::{AtomicU64, Ordering};

#[path = "split.rs"]
mod split;
use split::{Geometry, Split};

#[derive(Default)]
pub(crate) struct GroupState {
    split: Option<Split>,
    revision: u64,
    pending_ratio: Option<u16>,
}

impl GroupState {
    pub(crate) fn saved_ratio(&self) -> Option<u16> {
        self.split.as_ref()?.committed_ratio()
    }

    /// Startup intent only. It does not detach Devices or open a window.
    pub(crate) fn request_restore(&mut self, ratio: u16) {
        self.pending_ratio = (1..10_000).contains(&ratio).then_some(ratio);
    }

    pub(super) fn joined(&self) -> bool {
        self.split.is_some()
    }
}

/// Consume before suppression and reconciliation: an existing or failed
/// host must never make a startup request eligible on a subsequent poll.
pub(super) fn take_restore(s: &mut Studio) -> Option<u16> {
    let ratio = s.float_group.pending_ratio.take()?;
    (s.layout.float_mixer
        && !Panel::Devices.floated(s)
        && !s.float_handles.contains_key(Panel::Mixer.key())
        && !s.float_handles.contains_key(Panel::Devices.key()))
    .then_some(ratio)
}

pub(super) fn restore(s: &mut Studio, ratio: u16) {
    if s.float_handles
        .get(Panel::Mixer.key())
        .is_some_and(|handle| !handle.is_closed())
    {
        join(s, Split::with_ratio(ratio));
    }
}

pub(super) fn owner(s: &Studio, panel: Panel) -> Panel {
    if panel == Panel::Devices && s.float_group.joined() {
        Panel::Mixer
    } else {
        panel
    }
}

// SharedWindowSpec takes function pointers. Put the attempt identity in
// Rune's native key and keep the existing stable panel slots in Studio.
pub(super) fn open_key(s: &mut Studio, panel: Panel) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    match panel {
        Panel::Mixer => mix::cancel_gestures(s), // wheel deadlines use the owning Tx clock
        Panel::Devices => release_devices(s),
        _ => return panel.key().into(),
    }
    format!("{}:{}", panel.key(), NEXT.fetch_add(1, Ordering::Relaxed))
}

pub(super) fn base_key(key: &str) -> &str {
    match key.split_once(':') {
        Some((base @ ("float-mixer" | "float-devices"), id)) if id.parse::<u64>().is_ok() => base,
        _ => key,
    }
}

pub(super) fn current(s: &Studio, key: Option<&str>) -> bool {
    Panel::from_window_key(key)
        .and_then(|panel| s.float_handles.get(panel.key()))
        .is_some_and(|handle| Some(handle.key()) == key)
}

pub(super) fn configure(
    mut spec: SharedWindowSpec<Studio>,
    panel: Panel,
) -> SharedWindowSpec<Studio> {
    if panel == Panel::Mixer {
        spec = spec.min_size((720., 300.));
    }
    spec.on_key(|s, event, tx| current(s, tx.window_key()) && crate::studio_key(s, event, tx))
        .on_key_capture(|s, event, tx| {
            current(s, tx.window_key()) && crate::studio_key_capture(s, event, tx)
        })
        .on_key_up_capture(|s, event, tx| {
            current(s, tx.window_key())
                && (crate::forge::keybed::physical_up(s, event, tx)
                    || crate::typing::up(s, event, tx))
        })
        .on_focus(|s, focused, tx| {
            if current(s, tx.window_key()) {
                if !focused
                    && Panel::from_window_key(tx.window_key()) == Some(Panel::Mixer)
                    && let Some(split) = &mut s.float_group.split
                {
                    split.cancel();
                }
                crate::typing::focus(s, focused);
            }
        })
}

fn release_devices(s: &mut Studio) {
    // fx::view delegates to Forge only when Compose doesn't own it.
    if !crate::workspace::mounted(s, crate::workspace::Panel::Forge) && crate::forge::editing(s) {
        crate::typing::cancel(s);
    }
}

pub(super) fn redock_devices(s: &mut Studio) {
    if s.float_group.split.take().is_some() {
        release_devices(s);
        s.float_group.revision += 1;
    }
}

fn retire(s: &mut Studio, panel: Panel) {
    s.float_handles.remove(panel.key());
    match panel {
        Panel::Mixer => {
            mix::cancel_gestures(s);
            redock_devices(s);
        }
        Panel::Devices => release_devices(s),
        _ => return,
    }
    panel.set_floated(s, false);
    s.layout.mark();
}

pub(super) fn close(s: &mut Studio, tx: &mut Tx) {
    close_key(s, tx.window_key());
}

fn close_key(s: &mut Studio, key: Option<&str>) {
    if current(s, key)
        && let Some(panel) = Panel::from_window_key(key)
    {
        retire(s, panel);
    }
}

// A rejected request may never install a host or run on_close. Run this
// from the existing primary poll before deciding who owns mixer polling.
pub(super) fn reconcile(s: &mut Studio) {
    for panel in [Panel::Mixer, Panel::Devices] {
        if s.float_handles
            .get(panel.key())
            .is_some_and(rune::WindowHandle::is_closed)
        {
            retire(s, panel);
        }
    }
}

/// Prevent the full-page shortcut from bypassing bottom::view's single-owner guard.
pub(crate) fn detached_page(s: &Studio, p: &Palette, w: f32, h: f32) -> Option<El> {
    let (panel, label) = match s.page {
        crate::Page::Mixer => (Panel::Mixer, "Focus floating Mixer"),
        crate::Page::Devices => (Panel::Devices, "Focus floating Devices"),
        _ => return None,
    };
    panel.floated(s).then(|| {
        el().size(w, h).center().child(
            p.control("float-focus", label, 188., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if panel.floated(s) {
                        super::float(s, panel, tx);
                    }
                }),
        )
    })
}

fn valid(s: &Studio, tx: &Tx, revision: u64) -> bool {
    s.layout.float_mixer
        && current(s, tx.window_key())
        && Panel::from_window_key(tx.window_key()) == Some(Panel::Mixer)
        && s.float_group.revision == revision
}

fn add_devices(s: &mut Studio, tx: &mut Tx) {
    if Panel::Devices.floated(s) {
        super::float(s, Panel::Devices, tx);
        return;
    }
    join(s, Split::default());
    tx.focus_when_shown("float-divider", true);
}

fn join(s: &mut Studio, split: Split) {
    release_devices(s);
    s.float_group.split = Some(split);
    s.float_group.revision += 1;
}

pub(super) fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    if !current(s, cx.window_key()) || !s.layout.float_mixer {
        return el();
    }
    super::configure_help(s, cx);
    let (w, h) = cx.window_size();
    let p = Palette::new(s.style, w, h, cx.env().scale);
    let strip = 36. * p.scale;
    let height = (h - strip).max(1.);
    let revision = s.float_group.revision;
    let joined = s.float_group.joined();
    let mut bar = row()
        .key("float-strip")
        .size(w, strip)
        .px(10.)
        .gap(8.)
        .center()
        .fill(p.panel)
        .child(p.label(
            if joined { "Mixer + Devices" } else { "Mixer" },
            12.,
            650.,
            p.ink,
        ))
        .child(rune::spacer());
    let body = if let Some(split) = &s.float_group.split {
        bar = bar.child(
            p.control(
                "float-redock-devices",
                "Redock Devices",
                138.,
                false,
                |_| {},
            )
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                if valid(s, tx, revision) {
                    redock_devices(s);
                    tx.focus_when_shown("float-add-devices", true);
                }
            }),
        );
        if let Some(g) = split.solve(w, height) {
            for (key, label, delta) in [
                ("float-less", "Narrow Mixer", -0.05),
                ("float-more", "Widen Mixer", 0.05),
            ] {
                bar = bar.child(p.control(key, label, 112., false, |_| {}).on_press(
                    move |s: &mut Studio, tx: &mut Tx| {
                        if valid(s, tx, revision)
                            && let Some(split) = &mut s.float_group.split
                        {
                            split.resize(g.ratio() + delta, true);
                        }
                    },
                ));
            }
            split_view(s, &p, g, revision)
        } else {
            el().size(w, height).center().child(p.label(
                "Enlarge this window or redock Devices",
                12.,
                550.,
                p.dim,
            ))
        }
    } else {
        let label = if s.layout.float_devices {
            "Focus floating Devices"
        } else {
            "Add Devices beside"
        };
        bar = bar.child(
            p.control("float-add-devices", label, 184., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if valid(s, tx, revision) {
                        add_devices(s, tx);
                    }
                }),
        );
        mix::view(s, w, height)
    };
    bar = bar.child(
        p.control(
            "float-dock",
            if joined { "Dock both" } else { "Dock" },
            94.,
            false,
            |_| {},
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if valid(s, tx, revision) {
                tx.close_window();
            }
        }),
    );
    el().key("float-mixer-window")
        .size(w, h)
        .fill(p.bg)
        .hover_motion_within(crate::art::hover_enter(), crate::art::hover_exit())
        .child(body.absolute(0., strip))
        .child(bar.absolute(0., 0.))
}

fn split_view(s: &Studio, p: &Palette, g: Geometry, revision: u64) -> El {
    let (w, h) = (g.width, g.height);
    let ratio = g.ratio();
    let divider = el()
        .key("float-divider")
        .role("slider")
        .label("Mixer width in percent")
        .range_value(f64::from(ratio) * 100., g.min_percent(), g.max_percent())
        .range_step(2.)
        .focusable(true)
        .focus_ring(2., -2., p.accent)
        .cursor(rune::Cursor::ResizeEw)
        .size(g.gap, h)
        .center()
        .fill(p.grid)
        .hover_fill(p.accent)
        .on_step(move |s: &mut Studio, delta, tx| {
            if valid(s, tx, revision)
                && let Some(split) = &mut s.float_group.split
            {
                split.resize(ratio + delta as f32 * 0.02, true);
            }
        })
        .on_double_press(move |s: &mut Studio, tx: &mut Tx| {
            if valid(s, tx, revision)
                && let Some(split) = &mut s.float_group.split
            {
                split.resize(0.5, true);
            }
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            if !valid(s, tx, revision) {
                return;
            }
            let Some(split) = &mut s.float_group.split else {
                return;
            };
            if d.phase == Phase::Down {
                d.data = ratio;
            } else if !split.previewing() {
                // Focus loss or a keyboard transaction retired this capture.
                return;
            }
            if d.cancelled() {
                split.cancel();
            } else {
                split.resize(d.data + d.dx / w, d.phase == Phase::Up);
            }
            tx.instant();
        })
        .child(el().size(2., 48.).fill(p.dim).a11y_hidden());
    el().key("float-split")
        .size(w, h)
        .child(viewport(s, mix::view, g.left, h, 480.).absolute(0., 0.))
        .child(
            viewport(s, fx::view, g.right, h, if h < 620. { 980. } else { 760. })
                .absolute(g.left + g.gap, 0.),
        )
        .child(divider.absolute(g.left, 0.))
}

// Keep the fixed rack columns usable below their design width, including
// the compact tier where the pedalboard consumes a whole extra column.
fn viewport(s: &Studio, render: fn(&Studio, f32, f32) -> El, w: f32, h: f32, min_w: f32) -> El {
    let (width, height) = (w.max(min_w), h.max(260.));
    let body = render(s, width, height).min_w(width).min_h(height);
    let body = row().size(w, height).min_h(height).scroll_x().child(body);
    if height > h {
        rune::col()
            .size(w, h)
            .scroll(ScrollSpec::default())
            .child(body)
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::float::float;
    use rune::{Env, Key, KeyEvent, Runtime};

    fn studio() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let state = Studio::new(crate::Score::load(&path, true)?);
        let size = (1280., 720.);
        let mut rt = rune::AppSpec::without_init("Studio", size, crate::view)
            .with_state(state)
            .headless_runtime(size, Env::new(true, 1.));
        rt.frame(0.);
        Ok(rt)
    }

    fn detach(rt: &mut Runtime<Studio>, panel: Panel) -> String {
        rt.update(|s, tx| float(s, panel, tx));
        rt.frame(0.016);
        rt.state.float_handles[panel.key()].key().to_owned()
    }

    #[test]
    fn startup_restores_one_group_and_close_consumes_it_permanently() -> anyhow::Result<()> {
        let mut rt = studio()?;
        rt.update(|s, tx| {
            s.layout.float_mixer = true;
            s.float_group.request_restore(6137);
            assert_eq!(s.float_group.saved_ratio(), None);
            assert!(!Panel::Devices.floated(s));
            super::super::restore_floats_with(s, tx, || false);
        });
        rt.frame(0.016);
        let mixer = rt.state.float_handles[Panel::Mixer.key()].key().to_owned();
        assert_eq!(rt.shared_window_keys(), [mixer.as_str()]);
        assert!(Panel::Devices.floated(&rt.state));
        assert!(!rt.state.layout.float_devices);
        assert_eq!(rt.state.float_group.saved_ratio(), Some(6137));
        rt.with_window(&mixer, |w| {
            w.frame(0.);
            assert!(w.find("float-divider").is_some());
            assert!(w.find("mix-bank").is_some() && w.find("fx-track").is_some());
        })
        .unwrap();
        assert!(rt.request_close_window(&mixer));
        rt.update(super::super::restore_floats);
        rt.frame(0.016);
        assert!(rt.shared_window_keys().is_empty());
        assert_eq!(rt.state.float_group.saved_ratio(), None);
        assert!(!Panel::Mixer.floated(&rt.state) && !Panel::Devices.floated(&rt.state));
        Ok(())
    }

    #[test]
    fn suppressed_or_already_consumed_startup_cannot_retry() -> anyhow::Result<()> {
        let mut rt = studio()?;
        rt.update(|s, tx| {
            s.layout.float_mixer = true;
            s.float_group.request_restore(6000);
            super::super::restore_floats_with(s, tx, || true);
            assert!(s.float_group.pending_ratio.is_none());
            assert!(!s.layout.float_mixer);
            s.layout.float_mixer = true;
            s.float_group.request_restore(5500);
            super::super::restore_floats_with(s, tx, || false);
            assert!(s.float_group.pending_ratio.is_none());
        });
        rt.frame(0.016);
        assert!(rt.shared_window_keys().is_empty());
        assert_eq!(rt.state.float_group.saved_ratio(), None);
        assert!(!Panel::Devices.floated(&rt.state));
        Ok(())
    }

    #[test]
    fn standalone_devices_precedes_a_conflicting_startup_group() -> anyhow::Result<()> {
        let mut rt = studio()?;
        rt.update(|s, tx| {
            s.layout.float_mixer = true;
            s.layout.float_devices = true;
            s.float_group.request_restore(5250);
            super::super::restore_floats_with(s, tx, || false);
        });
        rt.frame(0.016);
        assert_eq!(rt.shared_window_keys().len(), 2);
        assert_eq!(rt.state.float_group.saved_ratio(), None);
        let mixer = rt.state.float_handles[Panel::Mixer.key()].key().to_owned();
        assert!(rt.request_close_window(&mixer));
        assert!(rt.state.layout.float_devices);
        assert_eq!(rt.shared_window_keys().len(), 1);
        Ok(())
    }

    #[test]
    fn one_shared_window_resizes_and_redocks_only_the_remaining_children() -> anyhow::Result<()> {
        let mut rt = studio()?;
        let first = detach(&mut rt, Panel::Mixer);
        rt.with_window(&first, |w| {
            w.window_focus(true);
            w.frame(0.);
            w.click("float-add-devices");
            w.frame(0.016);
            assert!(w.find("mix-bank").is_some() && w.find("fx-track").is_some());
            w.update(|_, tx| tx.focus("float-divider", true));
            let before = w.find("float-divider").unwrap().0;
            let right = KeyEvent::from(Key::Right);
            w.key(right.clone());
            w.key_up(right);
            w.frame(0.016);
            let (x, y) = w.find("float-divider").unwrap();
            assert!(x > before);
            w.pointer_down(x, y);
            w.pointer_move(x - 56., y);
            w.frame(0.016);
            w.pointer_up(x - 56., y);
            w.frame(0.016);
            assert!(w.find("float-divider").unwrap().0 < before);
        })
        .unwrap();
        assert!(Panel::Devices.floated(&rt.state));
        assert!(!rt.state.layout.float_devices);
        rt.update(|s, tx| float(s, Panel::Devices, tx));
        rt.frame(0.016);
        assert_eq!(rt.shared_window_keys(), [first.as_str()]);
        rt.with_window(&first, |w| {
            w.frame(0.016);
            w.click("float-redock-devices");
            w.frame(0.016);
            assert!(w.find("mix-bank").is_some() && w.find("fx-track").is_none());
        })
        .unwrap();
        assert!(!Panel::Devices.floated(&rt.state));
        assert!(rt.request_close_window(&first));
        assert!(!rt.state.layout.float_mixer && rt.state.float_handles.is_empty());

        let next = detach(&mut rt, Panel::Mixer);
        assert_ne!(first, next);
        rt.with_window(&next, |w| {
            w.frame(0.);
            w.click("float-add-devices");
            w.frame(0.016);
        })
        .unwrap();
        rt.update(|s, _| close_key(s, Some(&first)));
        assert!(rt.state.float_group.joined() && rt.state.layout.float_mixer);
        assert!(rt.request_close_window(&next));
        assert!(!Panel::Devices.floated(&rt.state));
        assert!(!rt.state.layout.float_mixer && rt.state.float_handles.is_empty());
        Ok(())
    }

    #[test]
    fn mixer_cannot_steal_or_close_a_standalone_devices_window() -> anyhow::Result<()> {
        let mut rt = studio()?;
        let devices = detach(&mut rt, Panel::Devices);
        let mixer = detach(&mut rt, Panel::Mixer);
        rt.with_window(&mixer, |w| {
            w.frame(0.);
            w.click("float-add-devices");
            w.frame(0.016);
            assert!(w.find("fx-track").is_none());
        })
        .unwrap();
        assert!(!rt.state.float_group.joined());
        assert!(rt.request_close_window(&mixer));
        assert_eq!(rt.shared_window_keys(), [devices.as_str()]);
        assert!(rt.state.layout.float_devices);
        Ok(())
    }
}
