//! Studio adapter for the first Compose surface. No project state, drafts,
//! audio readers or services live here. Model and chrome share stable IDs.
#[path = "workspace/compose.rs"]
mod compose;
#[path = "workspace/recall.rs"]
mod recall;
use crate::{
    Palette, Studio, automation, forge, layout::BottomTab, notes, typing, workspace_ui as ui,
};
pub use compose::Panel;
pub use recall::restore_startup;
use rizzdaw_rune::controller::Controller;
use rune::{El, Phase, ScrollSpec, Tx, col, el, row};

impl Panel {
    fn minimum(self, u: f32) -> (f32, f32) {
        match self {
            Self::Notes => (760. * u, 260. * u),
            Self::Automation => (760. * u, 360. * u),
            Self::Equalizer => (760., 330.),
            Self::Precision => (760., 300.),
            Self::Grains => (760., 320.),
            Self::Forge => (516., 244.),
        }
    }

    fn render(self, s: &Studio, cx: &mut rune::Cx<Studio>, p: &Palette, w: f32, h: f32) -> El {
        let (mw, mh) = self.minimum(p.scale);
        let (width, height) = (w.max(mw), h.max(mh));
        let body = match self {
            Self::Notes => notes::view(s, p, width, height),
            Self::Automation => automation::view(s, p, width, height),
            Self::Equalizer => crate::eq_panel::view(s, cx, width, height),
            Self::Precision => forge::precision::view(s, cx, width, height),
            Self::Grains => crate::grain_panel::view(s, cx, width, height),
            Self::Forge => forge::view(s, width, height),
        };
        // Protect the grid and fixed tool rows at high UI zoom.
        let body = body.min_w(width).min_h(height);
        let body = if width > w {
            row().size(w, height).min_h(height).scroll_x().child(body)
        } else {
            body
        };
        if height > h {
            col().size(w, h).scroll(ScrollSpec::default()).child(body)
        } else {
            body
        }
    }
}

pub struct State {
    enabled: bool,
    lower: compose::Compose,
    chrome: ui::State,
    solo: Option<Panel>,
    pub(crate) grains_loaded: bool,
}

impl Default for State {
    fn default() -> Self {
        let chrome = ui::State {
            tabs: vec![
                ui::Tab::new(Panel::Notes.key(), "Piano Roll"),
                ui::Tab::new(Panel::Automation.key(), "Automation"),
                ui::Tab::new(Panel::Equalizer.key(), "EQ"),
                ui::Tab::new(Panel::Precision.key(), "ENV 1"),
                ui::Tab::new(Panel::Grains.key(), "Grain preview"),
            ],
            active: Some(Panel::Notes.key().into()),
            menus: vec![ui::Menu {
                key: "compose".into(),
                label: "Compose".into(),
                items: vec![
                    ui::MenuItem::new("save", "Save workspace"),
                    ui::MenuItem::new("restore", "Restore saved layout"),
                    ui::MenuItem::new("reset", "Reset Compose"),
                    ui::MenuItem::new("balance", "Balance editors"),
                    ui::MenuItem::new("exit", "Return to single editor"),
                ],
            }],
            ..Default::default()
        };
        Self {
            enabled: false,
            lower: Default::default(),
            chrome,
            solo: None,
            grains_loaded: false,
        }
    }
}

impl ui::Host for Studio {
    fn target_actions() -> bool {
        false
    }
    fn workspace_ui(&self) -> &ui::State {
        &self.workspace.chrome
    }
    fn workspace_ui_mut(&mut self) -> &mut ui::State {
        &mut self.workspace.chrome
    }
    fn emit(&mut self, intent: ui::Intent) {
        if !active(self) {
            return;
        }
        match intent {
            ui::Intent::ActivateTab { tab } => {
                if let Some(panel) = Panel::from_key(&tab) {
                    show(self, panel, false);
                }
            }
            ui::Intent::MenuAction { menu, item } if menu == "compose" => match item.as_str() {
                "save" => recall::save(self),
                "restore" => recall::restore(self),
                "reset" => recall::reset(self),
                "balance" => self.workspace.lower.resize(0.5, true),
                "exit" if can_leave(self) => {
                    self.workspace.enabled = false;
                    self.workspace.solo = None;
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// Capture an actual project, matching the first eligible editor's track.
pub fn capture(s: &mut Studio) {
    let selected = s
        .song
        .doc()
        .tracks()
        .iter()
        .enumerate()
        .find_map(|(i, track)| {
            let slot = track.native_instrument()?;
            (slot.enabled && !rizz_engine::freeze::is_frozen(track)).then(|| {
                (
                    i,
                    track
                        .clips()
                        .iter()
                        .position(|clip| Controller::midi_grid(clip).is_ok()),
                )
            })
        });
    let Some((track, Some(clip))) = selected else {
        s.notice = "Compose capture requires editable MIDI on the first Forge track".into();
        return;
    };
    s.select_clip(track, clip);
    forge::open_first_editor_env1(s);
    s.switch(crate::Page::Arrange);
    s.layout.bottom_tab = BottomTab::Editor;
    s.layout.bottom_open = true;
    s.layout.bottom_height_editor = 420.;
    open(s);
}

pub fn active(s: &Studio) -> bool {
    s.workspace.enabled && !s.layout.float_editor && s.bottom_tab_visible(BottomTab::Editor)
}

/// The main poll is the only owner of visual jobs. Leave inactive editors
/// dormant and never acquire device or audio resources from a Rune view.
pub fn sync(s: &mut Studio, tx: &mut Tx) -> bool {
    if !active(s) || s.workspace.solo == Some(Panel::Forge) {
        return false;
    }
    match s.workspace.lower.left() {
        Panel::Equalizer => crate::eq_panel::sync(s, tx),
        Panel::Precision => forge::precision::sync(s),
        Panel::Grains if !s.workspace.grains_loaded => {
            load_grains(s);
            true
        }
        _ => false,
    }
}

fn load_grains(s: &mut Studio) {
    if !s.workspace.grains_loaded {
        crate::grain_panel::load(s);
        s.workspace.grains_loaded = true;
    }
}

pub fn capture_eq(s: &mut Studio) {
    capture(s);
    show(s, Panel::Equalizer, false);
    crate::eq_panel::prepare_capture(s);
}

pub fn capture_grains(s: &mut Studio) {
    capture(s);
    s.layout.bottom_height_editor = 556.;
    show(s, Panel::Grains, false);
}

pub fn capture_precision(s: &mut Studio) {
    capture(s);
    show(s, Panel::Precision, false);
    forge::precision::sync(s);
}

pub fn capture_automation(s: &mut Studio) {
    use rizz_core::{BuiltinKind, DeviceKind};
    capture(s);
    let Some(track) = s.song.doc().tracks().get(s.track) else {
        return;
    };
    let Some(slot) = track
        .devices()
        .iter()
        .find(|d| matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::Filter)))
    else {
        s.notice = "Sound Design requires a track with Filter automation".into();
        return;
    };
    if let Some((_, desc)) =
        rizz_core::params::find_param(rizz_dsp::builtin_params(BuiltinKind::Filter), "freq_hz")
    {
        s.automation.open_effect(track.id(), slot.id(), desc);
        s.layout.bottom_height_editor = 506.;
        show(s, Panel::Automation, false);
    }
}

pub fn capture_rack(s: &mut Studio) {
    s.switch(crate::Page::Devices);
    s.forge.open = false;
    let selected = s
        .song
        .doc()
        .tracks()
        .get(s.track)
        .and_then(|track| track.devices().get(1))
        .map(|d| d.id());
    s.fx.select(selected);
}

pub fn maximized(s: &Studio) -> bool {
    active(s) && s.workspace.solo.is_some()
}

pub fn menu_open(s: &Studio) -> bool {
    active(s) && s.workspace.chrome.open_menu.is_some()
}

/// Only the Studio host owns transient interactions. Move no handlers,
/// staged split transactions or keyboard focus to a new song.
pub fn interrupt(s: &mut Studio) {
    forge::precision::interrupt(s);
    crate::eq_panel::interrupt(s);
    ui::cloud::CloudHost::cloud_ui_mut(s).drag = None;
    s.workspace.chrome.open_menu = None;
    s.workspace.lower.cancel();
}

pub fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    if !active(s) {
        return false;
    }
    if menu_open(s) {
        interrupt(s);
        tx.focus("wui-menu-compose", true);
    } else if s.workspace.lower.previewing() {
        s.workspace.lower.cancel();
        tx.focus("compose-divider", true);
    } else if let Some(panel) = s.workspace.solo {
        show(s, panel, false);
        tx.focus(
            if panel == Panel::Forge {
                "compose-forge"
            } else {
                "compose-left"
            },
            true,
        );
    } else {
        return false;
    }
    tx.instant();
    true
}

pub fn mounted(s: &Studio, panel: Panel) -> bool {
    active(s)
        && s.workspace.solo.map_or_else(
            || panel == Panel::Forge || panel == s.workspace.lower.left(),
            |solo| solo == panel,
        )
}

pub fn open(s: &mut Studio) {
    if !s.bottom_tab_visible(BottomTab::Editor) || s.layout.float_editor {
        return;
    }
    s.workspace.enabled = true;
    s.workspace.chrome.active = Some(s.workspace.lower.left().key().into());
    if s.layout.bottom_height_editor < 360. {
        s.layout.set_bottom_tab_height(BottomTab::Editor, 360.);
        s.layout.mark();
    }
}

pub fn can_leave(s: &mut Studio) -> bool {
    if s.automation.active() {
        s.notice = "Finish or discard the automation pass first".into();
        return false;
    }
    if mounted(s, Panel::Forge) {
        typing::cancel(s);
    }
    interrupt(s);
    true
}

fn show(s: &mut Studio, panel: Panel, maximize: bool) {
    if !active(s) || (s.automation.active() && panel != Panel::Automation) {
        return;
    }
    let had_forge = mounted(s, Panel::Forge);
    interrupt(s);
    if panel != Panel::Forge && !s.workspace.lower.activate(panel) {
        return;
    }
    if panel == Panel::Grains {
        load_grains(s);
    }
    if panel == Panel::Precision {
        forge::precision::sync(s);
    }
    if panel != Panel::Forge {
        s.workspace.chrome.focus = panel.index();
    }
    s.workspace.solo = maximize.then_some(panel);
    s.workspace.chrome.active =
        (s.workspace.solo != Some(Panel::Forge)).then(|| s.workspace.lower.left().key().into());
    if had_forge && !mounted(s, Panel::Forge) {
        typing::cancel(s);
    }
}

pub fn view(s: &Studio, cx: &mut rune::Cx<Studio>, p: &Palette, w: f32, h: f32) -> El {
    let t = s.direction().tokens();
    let header = el()
        .key("bottom-slot")
        .size(w, h)
        .fill(p.panel)
        .child(ui::menu::bar(s, t).absolute(4., 4.))
        .child(ui::strip::view(s, t).absolute(108., 2.));
    content(s, cx, p, w, h, header).child(ui::menu::overlay(s, t))
}

fn content(s: &Studio, cx: &mut rune::Cx<Studio>, p: &Palette, w: f32, h: f32, mut tree: El) -> El {
    let u = p.scale;
    let y = 54.0_f32.max(36. * u);
    let height = (h - y).max(1.);
    let left = s.workspace.lower.left();
    let solo = s.workspace.solo;
    let mut x = w - if solo.is_some() { 128. * u } else { 264. * u };
    for (key, title, panel) in [
        ("compose-left", "Maximize left", left),
        ("compose-forge", "Maximize Forge", Panel::Forge),
    ] {
        if solo.is_some_and(|v| v != panel) {
            continue;
        }
        let label = if solo.is_some() {
            "Restore split"
        } else {
            title
        };
        tree = tree.child(
            p.control(
                key,
                label,
                if solo.is_some() { 118. } else { 126. },
                false,
                move |s| show(s, panel, solo.is_none()),
            )
            .disabled(s.automation.active() && panel != Panel::Automation)
            .absolute(x, (y - 28. * u) * 0.5),
        );
        x += 132. * u;
    }
    if let Some(panel) = solo {
        return tree.child(panel.render(s, cx, p, w, height).absolute(0., y));
    }

    if w >= 590. + 596. * u {
        let mixer = crate::float::Panel::Mixer;
        let label = if mixer.floated(s) {
            "Focus Mixer"
        } else {
            "Float Mixer"
        };
        tree = tree.child(
            p.control_tx(
                "compose-mixer",
                label,
                110.,
                mixer.floated(s),
                move |s, tx| {
                    if active(s) {
                        crate::float::float(s, mixer, tx);
                    }
                },
            )
            .absolute(w - 592. * u, (y - 28. * u) * 0.5),
        );
    }

    let Some((width, gap)) = s.workspace.lower.split(w, height) else {
        // Keep both owners mounted on a narrow monitor. Each pane provides
        // its own scroll viewport and the last user split survives reflow.
        let gap = 4.0_f32.min(w * 0.01);
        let half = ((w - gap) * 0.5).max(1.);
        return tree
            .child(left.render(s, cx, p, half, height).absolute(0., y))
            .child(
                Panel::Forge
                    .render(s, cx, p, half, height)
                    .absolute(half + gap, y),
            );
    };
    let ratio = (width + gap * 0.5) / w;
    tree = tree
        .child(left.render(s, cx, p, width, height).absolute(0., y))
        .child(
            Panel::Forge
                .render(s, cx, p, w - gap - width, height)
                .absolute(width + gap, y),
        );
    if w >= 590. + 480. * u {
        for (key, title, x, step) in [
            ("compose-less", "Narrow left", 476., -0.05),
            ("compose-more", "Widen left", 372., 0.05),
        ] {
            tree = tree.child(
                p.control(key, title, 98., false, move |s| {
                    s.workspace.lower.resize(ratio + step, true);
                })
                .absolute(w - x * u, (y - 28. * u) * 0.5),
            );
        }
    }
    tree.child(
        el().key("compose-divider")
            .role("slider")
            .label(format!("Left editor width {:.0} percent", ratio * 100.))
            .range_value(f64::from(ratio) * 100., 0., 100.)
            .range_step(2.)
            .cursor(rune::Cursor::ResizeEw)
            .focusable(true)
            .focus_ring(2., -2., p.accent)
            .size(gap, height)
            .absolute(width, y)
            .center()
            .hover_fill(p.accent.alpha(0.22))
            .on_step(move |s: &mut Studio, delta, _| {
                s.workspace.lower.resize(ratio + delta as f32 * 0.02, true);
            })
            .on_double_press(|s: &mut Studio, _: &mut Tx| s.workspace.lower.resize(0.5, true))
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == Phase::Down {
                    d.data = ratio;
                } else if !s.workspace.lower.previewing() {
                    // Escape, focus loss or an intervening tab change already
                    // cancelled this gesture. Ignore its late release.
                    return;
                }
                if d.cancelled() {
                    s.workspace.lower.cancel();
                } else {
                    s.workspace
                        .lower
                        .resize(d.data + d.dx / w, d.phase == Phase::Up);
                }
                tx.instant();
            })
            .child(
                el().size(3. * u, 52. * u)
                    .radius(1.5)
                    .fill(p.dim)
                    .a11y_hidden(),
            ),
    )
}
