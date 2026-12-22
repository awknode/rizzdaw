use super::{Saved, Studio, library::Library};
use crate::workspace::{active, can_leave, compose::presets::FACTORY};
use crate::workspace_ui::preset_switcher::{
    self as ui, PresetEntry, PresetIntent, PresetKind, PresetSwitcherHost, PresetSwitcherModel,
    PresetSwitcherUi,
};
use rune::{Align, Cx, El, Key, ScrollSpec, Side, Tx, col};

const TRIGGER: &str = "wui-menu-compose";

#[derive(Default)]
pub(crate) struct State {
    ui: PresetSwitcherUi,
    open: Option<(Library, PresetSwitcherModel)>,
    generation: u64,
    focus: bool,
    mixer: bool,
}

impl State {
    pub(crate) fn visible(&self) -> bool {
        self.open.is_some()
    }
    pub(crate) fn dismiss(&mut self) {
        self.open = None;
        self.ui = Default::default();
        self.focus = false;
        self.mixer = false;
    }
    fn install(&mut self, library: Library) {
        self.generation = self.generation.wrapping_add(1);
        let entries = FACTORY
            .iter()
            .map(|r| (r.name, PresetKind::Factory))
            .chain(library.names().map(|n| (n, PresetKind::Custom)))
            .map(|(n, kind)| PresetEntry {
                preset_id: n.into(),
                name: n.into(),
                kind,
            })
            .collect();
        let model = PresetSwitcherModel {
            key: format!("layouts-{}", self.generation),
            presets: entries,
            active: None,
            last_error: None,
            revision: self.generation,
        };
        self.ui = Default::default();
        self.open = Some((library, model));
        self.focus = true;
    }
}

pub(crate) fn open(s: &mut Studio) {
    if !active(s) || !can_leave(s) {
        return;
    }
    match Library::load(&s.paths.local) {
        Ok(library) => s.workspace.picker.install(library),
        Err(e) => s.notice = format!("Cannot read workspace layouts · {e}"),
    }
}

pub(crate) fn sync(s: &mut Studio, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.workspace.picker.mixer) {
        crate::float::float(s, crate::float::Panel::Mixer, tx);
        return true;
    }
    if std::mem::take(&mut s.workspace.picker.focus) {
        if let Some((_, model)) = &s.workspace.picker.open {
            tx.focus_when_shown(format!("wui-ps-{}-search", model.key), true);
        } else {
            tx.focus(TRIGGER, true);
        }
        return true;
    }
    false
}

impl PresetSwitcherHost for Studio {
    fn preset_switcher_ui(&self) -> &PresetSwitcherUi {
        &self.workspace.picker.ui
    }
    fn preset_switcher_ui_mut(&mut self) -> &mut PresetSwitcherUi {
        &mut self.workspace.picker.ui
    }
    fn preset_switcher_model(&self, key: &str) -> Option<&PresetSwitcherModel> {
        let (_, model) = self.workspace.picker.open.as_ref()?;
        (active(self) && model.key == key).then_some(model)
    }
    fn emit_preset_switcher(&mut self, intent: PresetIntent) {
        if !active(self) {
            return;
        }
        let Some((mut lib, mut model)) = self.workspace.picker.open.take() else {
            return;
        };
        let dir = &self.paths.local;
        let result = match intent {
            PresetIntent::Load { preset, .. } => {
                if let Some((saved, mixer)) = lib.resolve(&preset)
                    && saved.apply(self)
                {
                    self.workspace.picker.mixer = mixer;
                    self.workspace.picker.focus = !mixer;
                    self.notice = format!("{preset} layout loaded");
                    return;
                }
                Err(std::io::Error::other(
                    "Finish the active edit or redock Editor first",
                ))
            }
            PresetIntent::SaveAs { name, .. } => lib.create(dir, name, Saved::current(self)),
            PresetIntent::Rename {
                preset, new_name, ..
            } => lib.rename(dir, &preset, new_name),
            PresetIntent::Delete { preset, .. } => lib.delete(dir, &preset),
            PresetIntent::Reset { .. } => Err(std::io::Error::other(
                "Choose a factory layout to reset the editor",
            )),
        };
        match result {
            Ok(()) => self.workspace.picker.install(lib),
            Err(e) => {
                model.last_error = Some(e.to_string());
                self.workspace.picker.open = Some((lib, model));
            }
        }
    }
}

fn close(s: &mut Studio, tx: &mut Tx) {
    s.workspace.picker.dismiss();
    tx.focus(TRIGGER, true);
    tx.instant();
}

pub(crate) fn overlay(s: &Studio, cx: &mut Cx<Studio>, width: f32) -> El {
    let t = s.direction().tokens();
    let Some((_, model)) = &s.workspace.picker.open else {
        return col();
    };
    let backdrop = col()
        .size(4096., 4096.)
        .anchored_backdrop(TRIGGER)
        .on_press(close);
    let popup = col()
        .key("compose-layout-popup")
        .role("dialog")
        .label("Workspace layouts")
        .a11y_modal()
        .size((width - 16.).clamp(220., 520.), 340.)
        .padding(12.)
        .fill(t.panel)
        .border(1., t.stroke)
        .radius(6.)
        .scroll(ScrollSpec::default())
        .anchored(TRIGGER, Side::Bottom, Align::Start, 2.)
        .anchored_round()
        .on_key_preview(|s: &mut Studio, ev, tx| {
            if ev.key != Key::Escape || s.workspace.picker.ui.pending_confirm.is_some() {
                return false;
            }
            close(s, tx);
            true
        })
        .child(ui::view(s, cx, t, model));
    col()
        .key("compose-layout-layer")
        .child(backdrop)
        .child(popup)
}
