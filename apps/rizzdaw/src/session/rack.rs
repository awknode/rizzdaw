//! Native musical track rack. Drafts are local to the panel and track; the
//! committed snapshot is always read from the undoable project.
use super::{Session, UiModel};
use rizz_core::{BuiltinKind, Passthrough, TrackId};
use rizz_engine::{
    inspire::Tone,
    mix::{MusicRack, RackChain, RackControl, RackStage},
};
use std::{
    io::{Read, Write},
    path::Path,
};

mod controls;
pub(crate) mod factory;
mod lanes;
#[cfg(test)]
mod tests;

fn save(path: &Path, rack: &MusicRack) -> Result<(), String> {
    rack.validate()?;
    let bytes = serde_json::to_vec(rack).map_err(|e| e.to_string())?;
    if bytes.len() > MusicRack::LIMIT {
        return Err("Preset exceeds 128 KiB".into());
    }
    std::fs::File::create_new(path)
        .and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        })
        .map_err(|e| format!("Choose a new rack filename · {e}"))
}

fn load(path: &Path) -> Result<MusicRack, String> {
    if !path.is_file() {
        return Err("Choose a rack JSON file".into());
    }
    let mut bytes = vec![];
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(MusicRack::LIMIT as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|e| e.to_string())?;
    if bytes.len() > MusicRack::LIMIT {
        return Err("Preset exceeds 128 KiB".into());
    }
    let rack: MusicRack =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid rack: {e}"))?;
    rack.validate()?;
    Ok(rack)
}

#[derive(Clone)]
struct Draft {
    base: Option<MusicRack>,
    rack: MusicRack,
    message: String,
}

impl Draft {
    fn new(base: Option<MusicRack>) -> Self {
        Self {
            rack: base.clone().unwrap_or_else(|| factory::example(0)),
            base,
            message: String::new(),
        }
    }

    fn library(&mut self, ui: &mut egui::Ui) -> Result<(), String> {
        let dialog = || rfd::FileDialog::new().add_filter("Rizz Rack", &["json"]);
        ui.menu_button("Factory", |ui| {
            for (index, name) in factory::NAMES.iter().enumerate() {
                if ui.button(*name).clicked() {
                    self.rack = factory::example(index);
                    self.message.clear();
                    ui.close();
                }
            }
        });
        if ui.button("Load…").clicked()
            && let Some(path) = dialog().pick_file()
        {
            self.rack = load(&path)?;
            self.message = "Preset staged · Apply to hear it".into();
        }
        if ui.button("Save preset…").clicked()
            && let Some(path) = dialog().set_file_name("rack.json").save_file()
        {
            save(&path, &self.rack)?;
            self.message = format!("Saved {}", path.display());
        }
        Ok(())
    }
}

// A Forge print includes the rack's manual bases and recorded curves. This
// editor cannot atomically reprint that instrument as part of an undo step.
// Guard opaque slots too: the backing must survive compatibility saves.
fn editable_rack(track: &rizz_core::Track) -> Result<(), String> {
    let fields: serde_json::Value =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
            .map_err(|e| e.to_string())?;
    if track.native_instrument().is_some()
        || fields.get("org.rizzdaw.forge").is_some()
        || fields
            .get(rizz_engine::forge_node::lanes::RACK_KEY)
            .is_some()
    {
        return Err("Forge rack · Edit macros and automation with a Forge recipe to regenerate the backing audio.".into());
    }
    Ok(())
}

impl Session {
    pub(crate) fn rack_draft_pending(&self, ctx: &egui::Context, id: TrackId) -> bool {
        ctx.data(|d| {
            d.get_temp::<bool>(egui::Id::unique(("rack draft", self.studio_epoch(), id)))
                .unwrap_or(false)
        })
    }

    pub(crate) fn commit_rack(
        &mut self,
        id: TrackId,
        rack: Option<&MusicRack>,
    ) -> Result<(), String> {
        let track = self.document().track(id).ok_or("Missing track")?;
        editable_rack(track)?;
        let previous = MusicRack::read(track)?;
        if let Some(rack) = rack {
            rack.validate()?;
            rack.check_track(track)?;
        }
        if previous.as_ref() == rack {
            return Ok(());
        }
        self.commit_mix("Edit Rizz Rack", None, None, |track| {
            if track.id() != id {
                return Ok(None);
            }
            let mut fields: serde_json::Map<String, serde_json::Value> =
                serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))
                    .map_err(|e| e.to_string())?;
            if let Some(rack) = rack {
                let value = serde_json::to_value(rack).map_err(|e| e.to_string())?;
                if value.to_string().len() > MusicRack::LIMIT {
                    return Err("Rack exceeds 128 KiB".into());
                }
                fields.insert(MusicRack::KEY.into(), value);
            } else {
                fields.remove(MusicRack::KEY);
            }
            let text = serde_json::to_string(&fields).map_err(|e| e.to_string())?;
            if text.len() > 1024 * 1024 {
                return Err("Track metadata exceeds 1 MiB".into());
            }
            Ok(Some(Passthrough::from_json(text)))
        })
    }

    pub(crate) fn rack_ui(&mut self, ui: &mut egui::Ui) {
        let Some(track) = self
            .selection()
            .track
            .and_then(|id| self.document().track(id))
            .cloned()
        else {
            ui.label("Select a track in Arrange to edit its Rizz Rack.");
            return;
        };
        if let Err(reason) = editable_rack(&track) {
            ui.label(reason);
            return;
        }
        let stored = match MusicRack::read(&track) {
            Ok(rack) => rack,
            Err(e) => {
                ui.label(format!("{e} · Original rack retained"));
                return;
            }
        };
        let id = track.id();
        let ranges = self
            .audio
            .plan
            .as_ref()
            .filter(|_| !self.audio.rebuild && stored.is_some())
            .map(|p| p.rack_macro_ranges(id))
            .unwrap_or_default();
        let key = ui.make_persistent_id(("music-rack", self.studio_epoch(), id));
        let mut draft = ui
            .data(|data| data.get_temp::<Draft>(key))
            .filter(|d| d.base == stored)
            .unwrap_or_else(|| Draft::new(stored));
        ui.push_id(key, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Rizz Rack · {}", track.name()));
                if let Err(e) = draft.library(ui) { draft.message = e; }
                if ui.button("Revert").clicked() { draft = Draft::new(draft.base.clone()); }
                if ui.add_enabled(draft.base.is_some(), egui::Button::new("Remove")).clicked() {
                    match self.commit_rack(id, None) {
                        Ok(()) => draft = Draft::new(None),
                        Err(e) => draft.message = e,
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut draft.rack.name).desired_width(155.).char_limit(48));
                ui.checkbox(&mut draft.rack.bypass, "Bypass");
                ui.selectable_value(&mut draft.rack.instrument, false, "Clip FX");
                ui.selectable_value(&mut draft.rack.instrument, true, "Synth layers");
                let pending = draft.base.as_ref() != Some(&draft.rack);
                if ui.add_enabled(pending, egui::Button::new(if pending { "Apply rack" } else { "Applied" })).clicked() {
                    match self.commit_rack(id, Some(&draft.rack)) {
                        Ok(()) => { draft.base = Some(draft.rack.clone()); draft.message.clear(); }
                        Err(e) => draft.message = e,
                    }
                }
            });
            if let Err(e) = draft.rack.check_track(&track) {
                ui.label(format!("Inactive · {e}"));
            } else if draft.rack.instrument {
                ui.small("Native synth clips → matching zones → track devices. Other audio passes through.");
            } else {
                ui.small("Track clips → parallel chains → track devices. Apply to hear changes.");
            }
            if !draft.message.is_empty() { ui.label(&draft.message); }
            if let Some(applied)=&draft.base{
                lanes::show(self,ui,id,applied);
            }
            controls::edit(ui, &mut draft.rack,ranges);
        });
        ui.data_mut(|data| {
            let pending = draft.base.is_none() && draft.rack != factory::example(0);
            data.insert_temp(
                egui::Id::unique(("rack draft", self.studio_epoch(), id)),
                pending,
            );
            data.insert_temp(key, draft);
        });
    }
}
