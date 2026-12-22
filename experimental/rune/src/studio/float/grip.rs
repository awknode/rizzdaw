//! A standalone Devices host may explicitly move into a live Mixer host.
//! Only the source grip starts a move. Keep both native hosts intact until
//! the release has been checked against their current generations.
use super::{El, Palette, Panel, Split, Studio, Tx};
use crate::float::placement::{Action, Fit, title_on};
use crate::float::transfer::{Client, Outcome, Transfer, Window};
use rune::{Phase, WindowPlacement};

const DEVICES: u64 = 2;

#[derive(Clone, Copy)]
struct Endpoint {
    window: Window,
    view: Option<((f32, f32), f32)>,
    visible: bool,
    fit: Fit,
}

#[derive(Default)]
pub(in crate::float) struct State {
    transfer: Transfer,
    // Editor and Browser are registered too: an overlap is ambiguous.
    hosts: [Option<Endpoint>; 4],
    pub(super) hovering: bool,
    pub(super) focus_revision: Option<u64>,
}

impl State {
    fn host(&self, panel: Panel) -> Option<Endpoint> {
        self.hosts[panel as usize]
    }

    pub(in crate::float) fn open(&mut self, panel: Panel, key: &str) {
        self.close(panel);
        self.hosts[panel as usize] =
            self.transfer
                .open(panel as u64 + 1, key)
                .map(|window| Endpoint {
                    window,
                    view: None,
                    visible: true,
                    fit: Fit::default(),
                });
    }

    pub(super) fn cancel(&mut self) -> bool {
        self.hovering = false;
        self.host(Panel::Devices)
            .is_some_and(|host| matches!(self.transfer.interrupt(host.window), Outcome::Restore(_)))
    }

    pub(super) fn close(&mut self, panel: Panel) {
        if matches!(panel, Panel::Mixer | Panel::Devices) {
            self.cancel();
        }
        if let Some(host) = self.hosts[panel as usize].take() {
            let _ = self.transfer.close(host.window);
        }
    }

    pub(super) fn visible(&mut self, panel: Panel, visible: bool) {
        let Some(host) = &mut self.hosts[panel as usize] else {
            return;
        };
        host.visible = visible;
        if !visible {
            host.fit.interrupt();
            let _ = self.transfer.update(host.window, None);
            if matches!(panel, Panel::Mixer | Panel::Devices) {
                self.cancel();
            }
        }
    }

    pub(in crate::float) fn placement(&mut self, panel: Panel, placement: WindowPlacement) -> bool {
        let Some(host) = self.hosts[panel as usize].as_mut().filter(|h| h.visible) else {
            return false;
        };
        if placement.minimized {
            host.fit.interrupt();
        }
        let client = host
            .view
            .and_then(|(size, scale)| Client::from_rune(size, scale, Some(placement)));
        if matches!(
            self.transfer.update(host.window, client),
            Outcome::Restore(_)
        ) {
            self.hovering = false;
        }
        true
    }

    // Fit a normal frame once per display configuration. A manual resize or
    // visibility cycle alone must never undo the user's arrangement.
    pub(in crate::float) fn fit_once(
        &mut self,
        panel: Panel,
        placement: WindowPlacement,
    ) -> Action {
        let Some(host) = self.hosts[panel as usize].as_mut() else {
            return Action::Wait;
        };
        if !host.visible || placement.minimized {
            return Action::Wait;
        }
        if placement.maximized || placement.full_screen {
            // Windows can report the still-oversized normal frame in `restore`.
            // Keep the last confirmed placement until a normal sample settles.
            host.fit.interrupt();
            return match host.fit {
                Fit::Interrupted => Action::Wait,
                _ => Action::Store,
            };
        }
        let (Some(area), Some(work)) = (placement.work_area, placement.logical_work_area()) else {
            return host.fit.without_display();
        };
        let (_, (w, h)) = work;
        if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
            return Action::Wait;
        }
        let display = (area, placement.scale);
        let frame = (
            (placement.position, placement.content_size),
            placement.scale,
        );
        // Query other monitors only for a title bar outside this work area.
        let reachable = title_on(frame, display, false)
            || rune::displays()
                .iter()
                .any(|d| title_on(frame, (d.work_area(), d.scale), cfg!(target_os = "macos")));
        let size = placement.logical_content_size();
        // Fractional DPI may round the requested logical size back to the
        // current physical size. Such a request would never produce an ack.
        let resize = crate::fit::decide(size, work).resize.filter(|&(w, h)| {
            let pixels = |n: f32| (f64::from(n) * placement.scale).round() as u32;
            (pixels(w), pixels(h)) != placement.content_size
        });
        host.fit.normal(display, size, resize, reachable)
    }
}

/// Observe the effective scale of this root, not the primary window's zoom.
pub(in crate::float) fn observe(root: El, panel: Panel) -> El {
    root.on_layout_tx(move |s: &mut Studio, [_, _, w, h], tx| {
        if super::owns(s, panel, tx.window_key())
            && let Some(host) = &mut s.float_group.grip.hosts[panel as usize]
        {
            host.view = Some(((w, h), tx.scale()));
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pair {
    source: Window,
    target: Window,
    revision: u64,
}

fn pair(s: &Studio) -> Option<Pair> {
    let group = &s.float_group;
    if !s.layout.float_devices || !s.layout.float_mixer || group.joined() {
        return None;
    }
    let live = |panel: Panel| {
        let host = group.grip.host(panel)?;
        let handle = s.float_handles.get(panel.key())?;
        (!group.closing.contains(panel.key())
            && !handle.is_closed()
            && group.grip.transfer.matches(host.window, Some(handle.key())))
        .then_some(host.window)
    };
    Some(Pair {
        source: live(Panel::Devices)?,
        target: live(Panel::Mixer)?,
        revision: group.revision,
    })
}

fn allowed(s: &Studio, expected: Pair, tx: &Tx) -> bool {
    super::owns(s, Panel::Devices, tx.window_key())
        && pair(s) == Some(expected)
        && s.prompt.is_none()
        && s.forge.replace.is_none()
        && !s.commands.is_open()
        && !s.link.open
        && !s.dock.modal()
        && !s.menus.is_open()
}

fn move_devices(s: &mut Studio, expected: Pair, tx: &mut Tx) {
    if !allowed(s, expected, tx) {
        return;
    }
    // Retire just the source key before close. A delayed on_close cannot
    // redock the joined child or cancel its new editor.
    s.float_group.grip.close(Panel::Devices);
    s.float_handles.remove(Panel::Devices.key());
    Panel::Devices.set_floated(s, false);
    super::join(s, Split::default());
    s.float_group.grip.focus_revision = Some(s.float_group.revision);
    s.layout.mark();
    if let Some(mixer) = s.float_handles.get(Panel::Mixer.key()) {
        tx.focus_window(mixer.key());
    }
    tx.close_window();
}

// Placement notifications are coalesced. Resample on press/release so a
// window moved during capture can't receive a drop at its former location.
fn refresh(s: &mut Studio) {
    let state = &mut s.float_group.grip;
    for panel in Panel::all() {
        let Some(host) = state.host(panel) else {
            continue;
        };
        let result = match (host.view, s.float_handles.get(panel.key())) {
            (Some((size, scale)), Some(handle)) if host.visible => {
                state.transfer.refresh(host.window, handle, size, scale)
            }
            _ => state.transfer.update(host.window, None),
        };
        if matches!(result, Outcome::Restore(_)) {
            state.hovering = false;
        }
    }
}

fn apply(s: &mut Studio, expected: Pair, result: Outcome, tx: &mut Tx) {
    match result {
        Outcome::Ignored => return,
        Outcome::Preview(_, point) => {
            s.float_group.grip.hovering = point.is_some_and(|hit| hit.window == expected.target);
        }
        Outcome::Restore(_) => s.float_group.grip.hovering = false,
        Outcome::Release(capture, hit) => {
            s.float_group.grip.hovering = false;
            if capture.source == expected.source
                && capture.revision == expected.revision
                && capture.item == DEVICES
                && hit.window == expected.target
            {
                move_devices(s, expected, tx);
            }
        }
    }
    tx.instant();
}

fn drag(s: &mut Studio, expected: Pair, d: &mut rune::Drag, tx: &mut Tx) {
    if !allowed(s, expected, tx) {
        if pair(s) == Some(expected) && super::owns(s, Panel::Devices, tx.window_key()) {
            s.float_group.grip.cancel();
        }
        return;
    }
    if d.phase != Phase::Move && !d.cancelled() {
        refresh(s);
    }
    let result =
        s.float_group
            .grip
            .transfer
            .drag(expected.source, DEVICES, expected.revision, d, tx);
    apply(s, expected, result, tx);
}

pub(in crate::float) fn controls(s: &Studio, p: &Palette) -> Option<El> {
    let expected = pair(s)?;
    let grip = rune::el()
        .key("float-devices-grip")
        .size(142., 26.)
        .center()
        .cursor(rune::Cursor::Grab)
        .fill(p.grid)
        .hover_fill(p.accent.alpha(0.25))
        .label("Drag Devices onto Mixer")
        .help("Drag to an exposed part of the Mixer window. Escape cancels. Or choose Join Mixer.")
        .on_drag(move |s: &mut Studio, d, tx| drag(s, expected, d, tx))
        .child(p.label("⠿  Drag to Mixer", 12., 600., p.ink));
    let join = p
        .control("float-join-mixer", "Join Mixer", 104., false, |_| {})
        .on_press(move |s: &mut Studio, tx: &mut Tx| move_devices(s, expected, tx));
    Some(rune::row().gap(8.).center().child(grip).child(join))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{detach, studio};
    use super::*;

    #[test]
    fn normal_frame_after_maximize_fits_again_on_a_different_dpi() {
        let mut state = State::default();
        let panel = Panel::Mixer;
        state.open(panel, "float-mixer:1");
        let mut p = WindowPlacement {
            position: (-1580, 20),
            work_area: Some(((-1600, 0), (1600, 1000))),
            content_size: (1500, 980),
            scale: 1.25,
            maximized: true,
            ..Default::default()
        };
        assert_eq!(state.fit_once(panel, p), Action::Store);
        p.maximized = false;
        assert_eq!(state.fit_once(panel, p), Action::Correct((1200., 752.)));
        p.content_size = (1500, 940);
        assert_eq!(state.fit_once(panel, p), Action::Store);
        p.content_size = (1600, 1000);
        assert_eq!(state.fit_once(panel, p), Action::Store, "manual resize");
        p.scale = 2.;
        assert_eq!(state.fit_once(panel, p), Action::Correct((784., 452.)));
        assert_eq!(state.fit_once(panel, p), Action::Wait);
    }

    #[test]
    fn work_area_fit_is_once_per_host_on_its_own_display() {
        let mut state = State::default();
        let panel = Panel::Mixer;
        state.open(panel, "float-mixer:1");
        let mut placement = WindowPlacement {
            content_size: (2400, 1600),
            scale: 1.5,
            ..Default::default()
        };
        assert_eq!(state.fit_once(panel, placement), Action::Store);
        placement.work_area = Some(((-1440, 0), (1440, 900)));
        placement.position = (-1440, 0);
        state.visible(panel, false);
        assert_eq!(state.fit_once(panel, placement), Action::Wait);
        state.visible(panel, true);
        assert_eq!(
            state.fit_once(panel, placement),
            Action::Correct((944., 552.))
        );
        state.visible(panel, false);
        state.visible(panel, true);
        assert_eq!(
            state.fit_once(panel, placement),
            Action::Correct((944., 552.)),
            "interrupted before resize"
        );
        placement.content_size = (1416, 828);
        assert_eq!(state.fit_once(panel, placement), Action::Store);
        state.visible(panel, false);
        state.visible(panel, true);
        placement.content_size = (2400, 1600);
        assert_eq!(
            state.fit_once(panel, placement),
            Action::Store,
            "settled before hiding"
        );
        state.open(panel, "float-mixer:2");
        assert_eq!(
            state.fit_once(panel, placement),
            Action::Correct((944., 552.))
        );
    }

    #[test]
    fn cancelled_hover_preserves_both_hosts_then_release_moves_only_devices() -> anyhow::Result<()>
    {
        let mut rt = studio()?;
        let mixer = detach(&mut rt, Panel::Mixer);
        let devices = detach(&mut rt, Panel::Devices);
        let before = rt.state.song.doc().clone();
        rt.with_window(&devices, |w| {
            w.frame(0.);
            assert!(w.find("float-devices-grip").is_some());
            w.update(|s, tx| {
                // Headless handles have no native placement. Supply the two
                // client observations at the transport boundary only.
                let hosts = pair(s).unwrap();
                for (window, x) in [(hosts.source, 0), (hosts.target, -1200)] {
                    let client = Client::new((920., 640.), 1.25, Some(((x, 0), (1150, 800))));
                    let _ = s.float_group.grip.transfer.update(window, client);
                }
                let capture = s
                    .float_group
                    .grip
                    .transfer
                    .begin(hosts.source, DEVICES, hosts.revision)
                    .unwrap();
                let preview = s.float_group.grip.transfer.desktop(
                    hosts.source,
                    capture.token,
                    hosts.revision,
                    (-250, 80),
                    false,
                );
                apply(s, hosts, preview, tx);
                assert!(s.float_group.grip.hovering);
                assert!(s.float_group.grip.cancel());
                let stale = s.float_group.grip.transfer.desktop(
                    hosts.source,
                    capture.token,
                    hosts.revision,
                    (-250, 80),
                    true,
                );
                apply(s, hosts, stale, tx);
                assert!(!s.float_group.joined() && s.layout.float_devices);
                let capture = s
                    .float_group
                    .grip
                    .transfer
                    .begin(hosts.source, DEVICES, hosts.revision)
                    .unwrap();
                let release = s.float_group.grip.transfer.desktop(
                    hosts.source,
                    capture.token,
                    hosts.revision,
                    (-250, 80),
                    true,
                );
                apply(s, hosts, release, tx);
            });
        })
        .unwrap();
        rt.frame(0.016);
        assert_eq!(rt.shared_window_keys(), [mixer.as_str()]);
        assert!(rt.state.float_group.joined() && !rt.state.layout.float_devices);
        assert!(std::sync::Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.with_window(&mixer, |w| {
            w.frame(0.016);
            assert!(w.find("float-divider").is_some() && w.find("fx-track").is_some());
        })
        .unwrap();
        Ok(())
    }

    #[test]
    fn explicit_join_rejects_replaced_mixer_and_works_without_desktop_geometry()
    -> anyhow::Result<()> {
        let mut rt = studio()?;
        let old = detach(&mut rt, Panel::Mixer);
        let source = detach(&mut rt, Panel::Devices);
        let stale = pair(&rt.state).unwrap();
        assert!(rt.request_close_window(&old));
        let new = detach(&mut rt, Panel::Mixer);
        rt.with_window(&source, |w| {
            w.frame(0.016);
            w.update(|s, tx| move_devices(s, stale, tx));
            assert!(!w.state.float_group.joined());
            w.click("float-join-mixer");
            w.frame(0.016);
        })
        .unwrap();
        assert!(rt.state.float_group.joined());
        assert_eq!(rt.shared_window_keys(), [new.as_str()]);
        Ok(())
    }
}
