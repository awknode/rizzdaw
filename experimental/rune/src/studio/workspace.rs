//! Studio adapter for the first Compose surface. No project state, drafts,
//! audio readers or services live here. Model and chrome share stable IDs.
#[path = "workspace/compose.rs"]
mod compose;
#[path = "workspace/recall.rs"]
mod recall;
#[path = "workspace/region.rs"]
mod region;
use crate::{
    Palette, Studio, automation, forge, layout::BottomTab, notes, typing, workspace_ui as ui,
};
pub use compose::Panel;
pub use recall::restore_startup;
use rizzdaw_rune::controller::Controller;
use rune::{El, ScrollSpec, Tx, col, el, row};

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Self::Notes => "Piano Roll",
            Self::Automation => "Automation",
            Self::Equalizer => "EQ",
            Self::Precision => "ENV 1",
            Self::Grains => "Grain preview",
            #[cfg(feature = "manifold-experimental")]
            Self::Pattern => "Pattern",
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => "Strings",
            Self::Routing => "Mix Map",
            Self::Oscillator => "OSC",
            Self::Audio => "Audio",
            Self::Sounds => "Sounds",
            Self::Drums => "Drums",
            Self::Forge => "Forge",
        }
    }

    fn minimum(self, u: f32) -> (f32, f32) {
        match self {
            Self::Notes => (760. * u, 260. * u),
            Self::Automation => (760. * u, 360. * u),
            Self::Equalizer => (760., 330.),
            Self::Precision => (760., 300.),
            Self::Grains => (760., 320.),
            #[cfg(feature = "manifold-experimental")]
            Self::Pattern => (760., 300.),
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => (760., 340.),
            Self::Forge => (516., 244.),
            Self::Routing => (570. * u, 318. * u),
            Self::Oscillator => (510., 250.),
            Self::Audio => (680., 260.),
            Self::Sounds => (520., 240.),
            Self::Drums => (1060. * u, 500. * u),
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
            #[cfg(feature = "manifold-experimental")]
            Self::Pattern => crate::pattern_panel::view(s, cx, width, height),
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => crate::native_part::workspace_view(s, cx, width, height),
            Self::Forge => forge::view(s, width, height),
            Self::Routing => crate::routing::view(s, p, width, height),
            Self::Oscillator => forge::oscillator::view(s, cx, width, height),
            Self::Audio => crate::audio_panel::view(s, cx, width, height),
            Self::Sounds => crate::discovery::view(s, cx, width, height),
            Self::Drums => crate::drums::view(s, p, width, height),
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
    docking: bool,
    dragging: Option<region::Move>,
    focus_search: bool,
    picker: recall::picker::State,
    pub(crate) grains_loaded: bool,
}

impl Default for State {
    fn default() -> Self {
        let chrome = ui::State {
            tabs: Panel::EDITORS
                .iter()
                .map(|p| ui::Tab::new(p.key(), p.title()))
                .collect(),
            active: Some(Panel::Notes.key().into()),
            menus: vec![ui::Menu {
                key: "compose".into(),
                label: "Compose".into(),
                items: vec![
                    ui::MenuItem::new("layouts", "Workspace layouts…"),
                    ui::MenuItem::new("save", "Save workspace"),
                    ui::MenuItem::new("restore", "Restore saved layout"),
                    ui::MenuItem::new("reset", "Reset Compose"),
                    ui::MenuItem::new("balance", "Balance editors"),
                    ui::MenuItem::new("move", "Move selected editor"),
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
            docking: false,
            dragging: None,
            focus_search: false,
            picker: Default::default(),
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
                "layouts" => recall::picker::open(self),
                "save" => recall::save(self),
                "restore" => recall::restore(self),
                "reset" => recall::reset(self),
                "balance" => self.workspace.lower.balance(),
                "move" => region::toggle_move(self),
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
    capture_midi(s, true);
}

fn capture_midi(s: &mut Studio, edit_patch: bool) -> bool {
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
        return false;
    };
    s.select_clip(track, clip);
    if edit_patch {
        forge::open_first_editor_env1(s);
    }
    s.switch(crate::Page::Arrange);
    s.layout.bottom_tab = BottomTab::Editor;
    s.layout.bottom_open = true;
    s.layout.bottom_height_editor = 420.;
    open(s);
    true
}

pub fn active(s: &Studio) -> bool {
    s.workspace.enabled && !s.layout.float_editor && s.bottom_tab_visible(BottomTab::Editor)
}

/// Navigation commands share the same activation path as the panel tabs.
/// A closed workspace and independent editor windows retain page routing.
pub fn route_editor(s: &mut Studio, page: crate::Page) -> bool {
    if !active(s) {
        return false;
    }
    let panel = match page {
        crate::Page::Automation => Panel::Automation,
        crate::Page::Routing => Panel::Routing,
        crate::Page::Notes => Panel::Notes,
        crate::Page::Drums => Panel::Drums,
        _ => return false,
    };
    show(s, panel, false);
    s.pending = s.pending.max(1);
    true
}

/// The main poll is the only owner of visual jobs. Leave inactive editors
/// dormant and never acquire device or audio resources from a Rune view.
pub fn sync(s: &mut Studio, tx: &mut Tx) -> bool {
    if !active(s) {
        return false;
    }
    let mut changed = recall::picker::sync(s, tx);
    if s.workspace.solo == Some(Panel::Forge) {
        return changed;
    }
    if mounted(s, Panel::Sounds) {
        if std::mem::take(&mut s.workspace.focus_search) {
            tx.focus_when_shown("discovery-search", true);
            changed = true;
        }
        changed |= crate::discovery::sync(s);
    }
    if mounted(s, Panel::Audio) {
        changed |= crate::audio_panel::sync(s);
    }
    if mounted(s, Panel::Equalizer) {
        changed |= crate::eq_panel::sync(s, tx);
    }
    if mounted(s, Panel::Precision) {
        changed |= forge::precision::sync(s);
    }
    if mounted(s, Panel::Oscillator) {
        changed |= forge::oscillator::sync(s, tx);
    }
    if mounted(s, Panel::Grains) {
        if !s.workspace.grains_loaded {
            load_grains(s);
            changed = true;
        }
        changed |= crate::grain_panel::sync(s, tx);
    }
    #[cfg(feature = "manifold-experimental")]
    {
        if mounted(s, Panel::Pattern) {
            changed |= crate::pattern_panel::sync(s);
        }
        if mounted(s, Panel::Strings) {
            changed |= crate::native_part::workspace_sync(s);
        }
    }
    changed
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
}

pub fn capture_oscillator(s: &mut Studio) {
    capture(s);
    show(s, Panel::Oscillator, false);
    forge::oscillator::prepare_capture(s);
}

pub fn capture_audio(s: &mut Studio) {
    capture(s);
    let choice = s
        .song
        .doc()
        .tracks()
        .iter()
        .enumerate()
        .find_map(|(ti, track)| {
            track
                .clips()
                .iter()
                .position(|clip| {
                    !rizz_engine::freeze::has_pattern(clip)
                        && s.song.events(clip).is_empty()
                        && s.song.peaks.contains_key(&clip.media())
                })
                .map(|ci| (ti, ci))
        });
    if let Some((track, clip)) = choice {
        s.select_clip(track, clip);
    }
    show(s, Panel::Audio, false);
}

pub fn capture_sounds(s: &mut Studio) {
    if capture_midi(s, false) {
        show(s, Panel::Sounds, false);
    }
}

#[cfg(feature = "manifold-experimental")]
pub fn capture_pattern(s: &mut Studio) {
    capture(s);
    show(s, Panel::Pattern, false);
}

#[cfg(feature = "manifold-experimental")]
pub fn capture_strings(s: &mut Studio) {
    capture(s);
    crate::native_part::capture_strings(s);
    show(s, Panel::Strings, false);
}

pub fn capture_split(s: &mut Studio) {
    use rizz_workspace_model::{DropEdge, DropTarget, DropZoneKind, WindowId};
    capture_eq(s);
    s.layout.bottom_height_editor = 740.;
    if let Some(group) = s.workspace.lower.group_of(Panel::Notes) {
        s.workspace.lower.dock(DropTarget {
            group,
            window: WindowId::MAIN,
            kind: DropZoneKind::Edge(DropEdge::Bottom),
        });
    }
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
    active(s) && (s.workspace.chrome.open_menu.is_some() || s.workspace.picker.visible())
}

/// Only the Studio host owns transient interactions. Move no handlers,
/// staged split transactions or keyboard focus to a new song.
pub fn interrupt(s: &mut Studio) {
    s.workspace.picker.dismiss();
    notes::interrupt_workspace(s);
    crate::audio_panel::interrupt(s);
    crate::discovery::interrupt(s);
    s.workspace.focus_search = false;
    s.workspace.dragging = None;
    forge::precision::interrupt(s);
    forge::oscillator::interrupt(s);
    crate::eq_panel::interrupt(s);
    crate::grain_panel::interrupt(s);
    s.workspace.chrome.open_menu = None;
    s.workspace.docking = false;
    s.workspace.lower.cancel();
}

pub fn escape(s: &mut Studio, tx: &mut Tx) -> bool {
    if !active(s) {
        return false;
    }
    if s.workspace.docking || s.workspace.dragging.is_some() {
        interrupt(s);
        tx.focus("compose-move", true);
    } else if menu_open(s) {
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
        && s.workspace
            .solo
            .map_or_else(|| s.workspace.lower.mounted(panel), |solo| solo == panel)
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
        forge::precision::reveal(s);
    }
    if panel == Panel::Oscillator {
        forge::oscillator::reveal(s);
    }
    if panel == Panel::Audio {
        crate::audio_panel::sync(s);
    }
    if panel == Panel::Sounds {
        crate::discovery::sync(s);
        s.workspace.focus_search = true;
    }
    #[cfg(feature = "manifold-experimental")]
    match panel {
        Panel::Pattern => {
            crate::pattern_panel::sync(s);
        }
        Panel::Strings => {
            crate::native_part::workspace_sync(s);
        }
        _ => {}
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
    let tools = region::toolbar_width(w, p.scale, s.workspace.solo.is_some());
    let strip = row()
        .size((w - tools - 112.).max(1.), 54.0_f32.max(36. * p.scale))
        .scroll_x()
        .child(ui::strip::view(s, t));
    let header = el()
        .key("bottom-slot")
        .size(w, h)
        .fill(p.panel)
        .child(ui::menu::bar(s, t).absolute(4., 4.))
        .child(strip.absolute(108., 0.));
    let tree = content(s, cx, p, w, h, header).child(ui::menu::overlay(s, t));
    if s.workspace.picker.visible() {
        tree.child(recall::picker::overlay(s, cx, w))
    } else {
        tree
    }
}

fn content(s: &Studio, cx: &mut rune::Cx<Studio>, p: &Palette, w: f32, h: f32, mut tree: El) -> El {
    let u = p.scale;
    let y = 54.0_f32.max(36. * u);
    let height = (h - y).max(1.);
    let left = s.workspace.lower.left();
    let solo = s.workspace.solo;
    let mut x = w - if solo.is_some() { 128. * u } else { 264. * u };
    for (key, title, panel) in [
        ("compose-left", "Maximize tab", left),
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

    if w >= 760. + 504. * u {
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
            .absolute(w - 498. * u, (y - 28. * u) * 0.5),
        );
    }

    if w >= 320. + 384. * u {
        tree = tree.child(
            p.control(
                "compose-move",
                if s.workspace.docking {
                    "Cancel move"
                } else {
                    "Move tab"
                },
                if s.workspace.docking { 110. } else { 80. },
                s.workspace.docking,
                region::toggle_move,
            )
            .disabled(s.automation.active())
            .absolute(w - 380. * u, (y - 28. * u) * 0.5),
        );
        if !s.workspace.docking {
            tree = tree.child(region::grip(s, p, w, height, y));
        }
    }
    tree.child(region::view(s, cx, p, w, height).absolute(0., y))
}
