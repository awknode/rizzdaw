//! Flow projects verified instrument slots separately from inserts. Selector
//! identity never depends on a track's current name or its position.
use super::{Axis, DeviceId, Editor, Point, Session, TrackId, Ui};
use rizz_core::Document;
use rizz_dsp::forge::params::{DESCRIPTORS, DESTINATIONS, V1};
use rizz_engine::forge_node::lanes::{Lane, Lanes, RackInputs};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::session) struct Id {
    owner: TrackId,
    device: DeviceId,
    key: &'static str,
}

pub(super) struct Control {
    pub(super) id: Id,
    pub(super) label: String,
    pub(super) help: &'static str,
    pub(super) points: Vec<Point>,
    axis: Axis,
    unit: &'static str,
}

pub(super) fn controls(doc: &Document) -> Vec<Control> {
    let mut out = Vec::new();
    for (index, track) in doc.tracks().iter().enumerate() {
        let Some(slot) = track.native_instrument().filter(|s| s.enabled) else {
            continue;
        };
        if rizz_engine::freeze::ensure_editable(track).is_err() {
            continue;
        }
        let (Ok(mut lanes), Ok(rack), Ok(patch)) = (
            Lanes::read(track),
            RackInputs::read(track),
            serde_json::from_str::<serde_json::Value>(&slot.patch_json),
        ) else {
            continue;
        };
        for d in &DESCRIPTORS[..DESTINATIONS] {
            let target = format!("forge.{}", d.key);
            if rack.as_ref().is_some_and(|r| r.drives(&target)) {
                continue;
            }
            let value = match patch["set"].get(d.key) {
                Some(raw) => {
                    let Some(v) = raw.as_f64().and_then(|v| d.denormalize(v)) else {
                        continue;
                    };
                    f64::from(v as f32)
                }
                None => f64::from(d.default),
            };
            let points = lanes
                .lanes
                .iter_mut()
                .find(|lane| lane.target == target)
                .map_or_else(Vec::new, |lane| std::mem::take(&mut lane.points));
            out.push(Control {
                id: Id {
                    owner: track.id(),
                    device: slot.id,
                    key: d.key,
                },
                label: format!("{} · {} · Forge / {}", index + 1, track.name(), d.key),
                help: d.help,
                points,
                axis: Axis {
                    min: d.min.into(),
                    max: d.max.into(),
                    value,
                    master: false,
                },
                unit: d.unit,
            });
        }
    }
    out
}

impl Session {
    /// Also used by the instrument editor. Store the canonical key only for
    /// controls the live registry can resolve; never fall back to index zero.
    pub(crate) fn touch_forge_control(&mut self, owner: TrackId, device: DeviceId, key: &str) {
        if let Some(id) = V1::destination(key)
            && self
                .document()
                .track(owner)
                .and_then(|t| t.native_instrument())
                .is_some_and(|slot| slot.id == device && slot.enabled)
        {
            self.last_forge = Some(Id {
                owner,
                device,
                key: DESCRIPTORS[usize::from(id.0)].key,
            });
        }
    }

    fn commit_forge_lane(&mut self, id: Id, points: Vec<Point>) -> Result<(), String> {
        if self.read_only() || self.is_saving() || self.waiting_on_plugins() {
            return Err("Finish saving or open an editable project to edit Forge".into());
        }
        let project = self
            .project_path()
            .ok_or("Save the Forge project first")?
            .to_owned();
        let track = self
            .document()
            .track(id.owner)
            .ok_or("Missing Forge track")?;
        rizz_engine::freeze::ensure_editable(track)?;
        if !track
            .native_instrument()
            .is_some_and(|s| s.enabled && s.id == id.device)
        {
            return Err("Forge instrument changed · select it again".into());
        }
        let target = format!("forge.{}", id.key);
        if RackInputs::read(track)?.is_some_and(|r| r.drives(&target)) {
            return Err("This control is already mapped to a rack macro".into());
        }
        let mut bank = Lanes::read(track)?;
        bank.lanes.retain(|l| l.target != target);
        if !points.is_empty() {
            bank.lanes.push(Lane { target, points });
        }
        // Validate point count, domain and timeline before starting any work.
        bank.apply(track)?;
        self.media
            .print_forge_lanes(&self.editor, &self.audio, project, id.owner, bank)
    }
}

impl Editor {
    pub(super) fn instrument(
        &mut self,
        s: &mut Session,
        ui: &mut Ui,
        id: Id,
        controls: &[Control],
    ) -> Result<(), String> {
        let Some(t) = controls.iter().find(|t| t.id == id) else {
            self.drag = None;
            ui.label("Forge control unavailable · choose a verified instrument control.");
            return Ok(());
        };
        if self.drag.is_some() && self.drag_generation != s.edit_generation() {
            self.drag = None;
            return Err("Project changed during drag · original lane retained".into());
        }
        let tick = s.editor.playhead_ticks().max(0);
        let editable =
            !s.read_only() && !s.is_saving() && !s.waiting_on_plugins() && s.media.pending() == 0;
        if !editable {
            self.drag = None;
            ui.weak("Waiting for an editable project and verified media");
        }
        let result = ui
            .add_enabled_ui(editable, |ui| -> Result<_, String> {
                let displayed = self
                    .value
                    .or_else(|| rizz_engine::automation::evaluate(&t.points, tick))
                    .unwrap_or(t.axis.value);
                let mut value = displayed;
                let slider = egui::Slider::new(&mut value, t.axis.min..=t.axis.max)
                    .text(format!("Point value · {} {}", id.key, t.unit));
                if ui.add(slider).on_hover_text(t.help).changed() {
                    self.value = Some(value);
                    s.touch_forge_control(id.owner, id.device, id.key);
                }
                ui.weak(
                    "Editing a point renders a new Forge backing. Undo restores the previous one.",
                );
                let axis = Axis {
                    value: displayed,
                    ..t.axis
                };
                self.timeline(ui, &axis, &t.points, tick)
            })
            .inner?;
        self.drag_generation = s.edit_generation();
        if editable && let Some(points) = result {
            s.commit_forge_lane(id, points)?;
            s.touch_forge_control(id.owner, id.device, id.key);
            self.value = None;
            self.error.clear();
        }
        Ok(())
    }
}
