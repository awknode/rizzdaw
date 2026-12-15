//! Per-owner write pass. Record the macro base, never the modulated result.
use super::{MusicRack, Session, TrackId};
use rizz_engine::{
    automation::{Point, Shape},
    rack::macro_lanes::{Lane, Lanes},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Read,
    Touch,
    Latch,
    Write,
}

#[derive(Clone)]
struct Pass {
    generation: u64,
    original: Lane,
    written: Lane,
}
impl Pass {
    fn new(generation: u64, lane: &Lane) -> Self {
        Self {
            generation,
            original: lane.clone(),
            written: Lane {
                target: lane.target.clone(),
                points: vec![],
            },
        }
    }
    fn sample(&mut self, p: Point) -> Result<(), String> {
        let points = &mut self.written.points;
        if let [.., a, b] = points.as_slice()
            && a.value == p.value
            && b.value == p.value
            && p.tick > b.tick
        {
            points.pop();
        }
        self.written.put(p)
    }
    fn merged(&self) -> Result<Lane, String> {
        let mut lane = self.original.clone();
        let points = &self.written.points;
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Ok(lane);
        };
        lane.points
            .retain(|p| p.tick < first.tick || p.tick > last.tick);
        for tick in [first.tick - 1, last.tick.saturating_add(1)] {
            if tick >= 0 && tick != last.tick && !lane.points.iter().any(|p| p.tick == tick) {
                let shape = self
                    .original
                    .points
                    .iter()
                    .rev()
                    .find(|p| p.tick <= tick)
                    .map_or(Shape::Step, |p| p.shape);
                lane.put(Point {
                    tick,
                    value: self.original.at(tick).ok_or("Missing macro lane")?,
                    shape,
                })?;
            }
        }
        for &p in points {
            lane.put(p)?;
        }
        Ok(lane)
    }
}

fn commit(s: &mut Session, id: TrackId, generation: u64, lane: Lane) -> Result<(), String> {
    if s.edit_generation() != Some(generation) {
        return Err("Project edited during pass · discard the pass".into());
    }
    let t = s.document().track(id).ok_or("Missing rack track")?;
    super::editable_rack(t)?;
    let mut lanes = Lanes::read(t)?;
    if let Some(i) = lanes.lanes.iter().position(|l| l.target == lane.target) {
        if lane.points.is_empty() {
            lanes.lanes.remove(i);
        } else if lanes.lanes[i] == lane {
            return Ok(());
        } else {
            lanes.lanes[i] = lane;
        }
    } else if !lane.points.is_empty() {
        lanes.lanes.push(lane);
    } else {
        return Ok(());
    }
    lanes.validate()?;
    s.commit_mix("Rack macro automation", None, None, |track| {
        if track.id() != id {
            return Ok(None);
        }
        lanes.apply(track).map(Some)
    })
}

#[derive(Default, Clone)]
struct Editor {
    index: usize,
    mode: Mode,
    shape: Shape,
    value: Option<f64>,
    pass: Option<Pass>,
    message: String,
}

impl Editor {
    fn monitor(&self, s: &Session, id: TrackId, target: &str, v: Option<f64>) {
        if let Some(plan) = &s.audio.plan {
            plan.preview_macro(id, target, v.map(|x| x as f32));
        }
    }
    fn discard(&mut self, s: &Session, id: TrackId) {
        if let Some(pass) = self.pass.take() {
            self.monitor(s, id, &pass.original.target, None);
        }
        self.mode = Mode::Read;
        self.value = None;
        self.message.clear();
    }
    fn record(
        &mut self,
        s: &mut Session,
        id: TrackId,
        lane: &Lane,
        p: Point,
        playing: bool,
        touched: bool,
    ) -> Result<(), String> {
        if self.pass.is_none()
            && playing
            && (self.mode == Mode::Write || (self.mode != Mode::Read && touched))
        {
            self.pass = Some(Pass::new(
                s.edit_generation().ok_or("Missing edit generation")?,
                lane,
            ));
        }
        let Some(pass) = &mut self.pass else {
            return Ok(());
        };
        if pass.original != *lane || Some(pass.generation) != s.edit_generation() {
            self.mode = Mode::Read;
            self.monitor(s, id, &lane.target, None);
            return Err("Project edited during pass · discard the pass".into());
        }
        let backwards = pass.written.points.last().is_some_and(|q| p.tick < q.tick);
        if !playing
            || backwards
            || self.mode == Mode::Read
            || (self.mode == Mode::Touch && !touched)
        {
            let generation = pass.generation;
            let merged = pass.merged();
            self.mode = Mode::Read;
            self.monitor(s, id, &lane.target, None);
            commit(s, id, generation, merged?)?;
            self.pass = None;
            self.value = None;
        } else {
            if let Err(e) = pass.sample(p) {
                self.discard(s, id);
                return Err(e);
            }
            self.value = Some(p.value);
            self.monitor(s, id, &lane.target, Some(p.value));
        }
        Ok(())
    }

    fn ui(
        &mut self,
        s: &mut Session,
        ui: &mut egui::Ui,
        id: TrackId,
        rack: &MusicRack,
    ) -> Result<(), String> {
        let track = s.document().track(id).ok_or("Missing track")?;
        let lanes = Lanes::read(track)?;
        let generation = s.edit_generation().ok_or("Missing edit generation")?;
        let tick = s.editor.playhead_ticks().max(0);
        ui.horizontal_wrapped(|ui| {
            ui.strong("Macro lanes");
            for i in 0..8 {
                let has = lanes
                    .lanes
                    .iter()
                    .any(|l| l.target == format!("rack.macro.{}", i + 1));
                let label = format!("M{}{}", i + 1, if has { " •" } else { "" });
                if ui
                    .add_enabled(
                        self.pass.is_none(),
                        egui::Button::new(label).selected(self.index == i),
                    )
                    .clicked()
                {
                    self.discard(s, id);
                    self.index = i;
                }
            }
        });
        let target = format!("rack.macro.{}", self.index + 1);
        let mut lane = lanes
            .lanes
            .into_iter()
            .find(|l| l.target == target)
            .unwrap_or(Lane {
                target,
                points: vec![],
            });
        let mut value = self
            .value
            .or_else(|| lane.at(tick))
            .unwrap_or(f64::from(rack.macros[self.index]));
        let mut touched = false;
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} · {tick} ticks · {} pts",
                rack.labels[self.index],
                lane.points.len()
            ));
            let r = ui.add(
                egui::Slider::new(&mut value, 0.0..=1.)
                    .text("Write value")
                    .fixed_decimals(4),
            );
            touched = r.changed() || r.dragged();
            if touched {
                self.value = Some(value);
            }
            for (shape, label) in [
                (Shape::Step, "Step"),
                (Shape::Linear, "Linear"),
                (Shape::Curved, "Curved"),
            ] {
                ui.selectable_value(&mut self.shape, shape, label);
            }
            if self.pass.is_none() && self.mode == Mode::Read {
                if ui
                    .button(if lane.points.is_empty() {
                        "Create lane"
                    } else {
                        "Set point"
                    })
                    .clicked()
                {
                    edit = Some(true);
                }
                if ui
                    .add_enabled(!lane.points.is_empty(), egui::Button::new("Delete lane"))
                    .clicked()
                {
                    edit = Some(false);
                }
            }
        });
        let p = Point {
            tick,
            value,
            shape: self.shape,
        };
        if let Some(add) = edit {
            if add {
                lane.put(p)?;
            } else {
                lane.points.clear();
            }
            commit(s, id, generation, lane)?;
            self.value = None;
            return Ok(());
        }
        if lane.points.is_empty() {
            return Ok(());
        }
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Read, "Read"),
                (Mode::Touch, "Touch"),
                (Mode::Latch, "Latch"),
                (Mode::Write, "Write"),
            ] {
                if ui.selectable_value(&mut self.mode, mode, label).clicked() && self.pass.is_none()
                {
                    self.value = None;
                }
            }
        });
        let playing = s.audio.status().playing && !s.read_only();
        self.record(s, id, &lane, p, playing, touched)?;
        if self.pass.is_some() {
            ui.ctx().request_repaint();
        }
        Ok(())
    }
}

pub(super) fn show(s: &mut Session, ui: &mut egui::Ui, id: TrackId, rack: &MusicRack) {
    let key = ui.make_persistent_id(("rack automation", id, s.studio_epoch()));
    let mut editor = ui
        .data_mut(|d| d.remove_temp::<Editor>(key))
        .unwrap_or_default();
    if editor.pass.is_some() && ui.button("Discard pass").clicked() {
        editor.discard(s, id);
    }
    if let Err(e) = editor.ui(s, ui, id, rack) {
        editor.message = e;
    }
    if !editor.message.is_empty() {
        ui.label(&editor.message);
    }
    ui.data_mut(|d| d.insert_temp(key, editor));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppOptions, AppPaths};
    use rizz_core::{Passthrough, Rgb};
    use rizz_ui::model::{ModelAction, UiModel};
    use rizzdaw_cli::Staging;
    use serde_json::{Value, json};
    fn point(tick: i64, value: f64) -> Point {
        Point {
            tick,
            value,
            shape: Shape::Linear,
        }
    }

    #[test]
    fn forge_compatibility_rack_protects_backing_and_undo_from_unprinted_edits() {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let mut s = Session::new(&AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(root.path())),
            ..Default::default()
        })
        .unwrap();
        for extension in [
            "org.rizzdaw.forge",
            rizz_engine::forge_node::lanes::RACK_KEY,
        ] {
            let id = TrackId::new();
            let rack = super::super::factory::example(0);
            let fields = json!({(extension):{"version":2},(MusicRack::KEY):rack});
            s.commit_mix(
                "Opaque",
                Some((id, "Protected".into(), Rgb::new(1, 2, 3))),
                None,
                |_| Ok(Some(Passthrough::from_json(fields.to_string()))),
            )
            .unwrap();
            let old = s.document().clone();
            let generation = s.edit_generation().unwrap();
            let undo = s.undo_len();
            let lane = Lane {
                target: "rack.macro.1".into(),
                points: vec![point(0, 0.5)],
            };
            assert!(
                commit(&mut s, id, generation, lane)
                    .unwrap_err()
                    .contains("Forge")
            );
            assert!(s.commit_rack(id, None).unwrap_err().contains("Forge"));
            assert!(
                s.commit_rack(id, Some(&super::super::factory::example(1)))
                    .unwrap_err()
                    .contains("Forge")
            );
            assert_eq!(s.undo_len(), undo);
            assert_eq!(s.edit_generation(), Some(generation));
            assert!(std::sync::Arc::ptr_eq(&old, s.document()));
        }
    }

    #[test]
    fn macro_write_modes_discard_revision_undo_and_reopen() {
        let root = Staging::new(&std::env::temp_dir()).unwrap();
        let mut s = Session::new(&AppOptions {
            null_audio: true,
            paths: Some(AppPaths::under(root.path())),
            ..Default::default()
        })
        .unwrap();
        let id = TrackId::new();
        let fields = json!({"vendor":{"payload":[3,true]},"org.rizzdaw.effect-lanes":{"version":1,"master":false,"lanes":[]}});
        s.commit_mix(
            "Track",
            Some((id, "Rack".into(), Rgb::new(1, 2, 3))),
            None,
            |_| Ok(Some(Passthrough::from_json(fields.to_string()))),
        )
        .unwrap();
        s.commit_rack(id, Some(&super::super::factory::example(0)))
            .unwrap();
        let lane = Lane {
            target: "rack.macro.1".into(),
            points: vec![point(0, 0.), point(100, 1.)],
        };
        let generation = s.edit_generation().unwrap();
        commit(&mut s, id, generation, lane.clone()).unwrap();
        let depth = s.undo_len();
        let mut editor = Editor::default();
        editor
            .record(&mut s, id, &lane, point(1, 0.4), true, true)
            .unwrap();
        assert!(editor.pass.is_none());
        editor.mode = Mode::Touch;
        editor
            .record(&mut s, id, &lane, point(10, 0.8), true, false)
            .unwrap();
        assert!(editor.pass.is_none());
        editor
            .record(&mut s, id, &lane, point(10, 0.8), true, true)
            .unwrap();
        editor
            .record(&mut s, id, &lane, point(11, 0.8), true, false)
            .unwrap();
        assert_eq!(s.undo_len(), depth + 1);
        s.apply(ModelAction::Undo).unwrap();
        editor.mode = Mode::Write;
        editor
            .record(&mut s, id, &lane, point(10, 0.4), true, false)
            .unwrap();
        assert!(editor.pass.is_some());
        editor.discard(&s, id);
        assert_eq!(s.undo_len(), depth);
        editor.mode = Mode::Latch;
        for (tick, touched) in [(25, true), (30, false), (50, false), (2, false)] {
            editor
                .record(&mut s, id, &lane, point(tick, 0.75), true, touched)
                .unwrap();
        }
        assert_eq!(s.undo_len(), depth + 1);
        let read = |s: &Session| {
            Lanes::read(s.document().track(id).unwrap())
                .unwrap()
                .lanes
                .remove(0)
        };
        let written = read(&s);
        assert_eq!(written.at(24), Some(0.24));
        assert_eq!(written.at(40), Some(0.75));
        assert_eq!(written.at(51), Some(0.51));
        editor.mode = Mode::Write;
        editor
            .record(&mut s, id, &written, point(90, 0.1), true, false)
            .unwrap();
        s.apply(ModelAction::Undo).unwrap();
        assert_eq!(read(&s), lane);
        assert!(
            editor
                .record(&mut s, id, &written, point(92, 0.1), false, false)
                .is_err()
        );
        editor.discard(&s, id);
        s.apply(ModelAction::Redo).unwrap();
        let path = root.path().join("pass.rizz");
        s.save_as(&path).unwrap();
        s.finish_save().unwrap();
        s.open(&path).unwrap();
        assert_eq!(read(&s), written);
        let saved: Value = serde_json::from_str(
            s.document()
                .track(id)
                .unwrap()
                .passthrough()
                .as_json()
                .unwrap(),
        )
        .unwrap();
        for key in ["vendor", "org.rizzdaw.effect-lanes"] {
            assert_eq!(saved[key], fields[key]);
        }
        // Reopening the same bytes preserves the owner and lane, but the
        // new controller has its own edit generation and UI session epoch.
        let ctx = egui::Context::default();
        rizz_ui::theme::install(&ctx);
        let epoch = s.studio_epoch();
        let mut pending = Editor {
            mode: Mode::Write,
            ..Default::default()
        };
        pending
            .record(&mut s, id, &written, point(40, 0.125), true, false)
            .unwrap();
        assert!(pending.pass.is_some());
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let key = ui.make_persistent_id(("rack automation", id, epoch));
            ui.data_mut(|d| d.insert_temp(key, pending.clone()));
        });
        output.textures_delta.clear();
        let generation = s.edit_generation().unwrap();
        s.open(&path).unwrap();
        assert_ne!(s.studio_epoch(), epoch);
        assert_ne!(s.edit_generation().unwrap(), generation);
        let reopened = read(&s);
        assert_eq!(reopened, written);
        assert!(
            pending
                .record(&mut s, id, &reopened, point(41, 0.125), false, false)
                .is_err()
        );
        let rack = MusicRack::read(s.document().track(id).unwrap())
            .unwrap()
            .unwrap();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            show(&mut s, ui, id, &rack);
            let key = ui.make_persistent_id(("rack automation", id, s.studio_epoch()));
            let fresh = ui.data(|d| d.get_temp::<Editor>(key)).unwrap();
            assert!(fresh.pass.is_none() && fresh.message.is_empty() && fresh.mode == Mode::Read);
        });
        output.textures_delta.clear();
        assert_eq!(s.undo_len(), 0);
        assert_eq!(read(&s), written);
        // The legacy extension map must not resurrect the final deleted lane.
        let mut cleared = written.clone();
        cleared.points.clear();
        let generation = s.edit_generation().unwrap();
        commit(&mut s, id, generation, cleared).unwrap();
        s.apply(ModelAction::Undo).unwrap();
        assert_eq!(read(&s), written);
        s.apply(ModelAction::Redo).unwrap();
        s.save_as(&path).unwrap();
        s.finish_save().unwrap();
        s.open(&path).unwrap();
        let track = s.document().track(id).unwrap();
        assert!(Lanes::read(track).unwrap().lanes.is_empty());
        let remaining: Value =
            serde_json::from_str(track.passthrough().as_json().unwrap()).unwrap();
        assert!(remaining.get(rizz_engine::rack::macro_lanes::KEY).is_none());
        assert_eq!(remaining["vendor"], fields["vendor"]);
    }
}
