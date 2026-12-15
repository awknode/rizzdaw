//! Effect automation editor. Gestures stay local until pointer release;
//! only complete edits become project snapshots and rebuild the graph.
use super::{DeviceId, DeviceKind, Session};
use egui::{Color32, Pos2, Stroke, Ui, pos2};
use rizz_core::{Rgb, TrackId};
use rizz_engine::automation::{Lane, Lanes, MAX_LANES, Parameter, Point, Shape};

mod forge;
pub(super) use forge::Id as ForgeId;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Read,
    Touch,
    Latch,
    Write,
}

#[derive(Default)]
pub(super) struct Editor {
    epoch: u64,
    target: Option<Selection>,
    drag_generation: Option<u64>,
    selected: Option<i64>,
    drag: Option<Point>,
    shape: Shape,
    mode: Mode,
    start: i64,
    beats: i64,
    value: Option<f64>,
    observed: Option<f64>,
    take: Option<Take>,
    error: String,
}

struct Target {
    owner: Option<TrackId>,
    device: DeviceId,
    id: u32,
    label: String,
    parameter: Parameter,
    min: f64,
    max: f64,
    value: f64,
    manual: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Effect(DeviceId, u32),
    Forge(forge::Id),
}

struct Axis {
    min: f64,
    max: f64,
    value: f64,
    master: bool,
}

#[derive(Clone)]
struct Curve {
    points: Vec<Point>,
}

impl Curve {
    fn at(&self, tick: i64) -> Option<f64> {
        rizz_engine::automation::evaluate(&self.points, tick)
    }
    fn put(&mut self, point: Point) -> Result<(), String> {
        rizz_engine::automation::put_point(&mut self.points, point)
    }
}

impl Target {
    fn matches(&self, lane: &Lane) -> bool {
        lane.device == self.device && lane.parameter == self.parameter
    }
}

impl Editor {
    fn graph(
        &mut self,
        ui: &mut Ui,
        t: &Axis,
        lane: &mut Curve,
        playhead: i64,
    ) -> Result<(), String> {
        let (outer, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(100.), 184.),
            egui::Sense::click_and_drag(),
        );
        let area = outer.shrink(9.);
        let paint = ui.painter_at(outer);
        paint.rect_filled(outer, 5., ui.visuals().extreme_bg_color);
        let start = self.start;
        let span = self.beats.max(1) * 960;
        let x = |tick: i64| area.left() + ((tick - start) as f32 / span as f32) * area.width();
        let xy = |tick: i64, v: f64| {
            pos2(
                x(tick),
                area.bottom() - ((v - t.min) / (t.max - t.min)) as f32 * area.height(),
            )
        };
        let at = |p: Pos2| {
            start.saturating_add(
                (((p.x - area.left()) / area.width()).clamp(0., 1.) * span as f32).round() as i64,
            )
        };
        let value = |p: Pos2| {
            t.min
                + f64::from(((area.bottom() - p.y) / area.height()).clamp(0., 1.)) * (t.max - t.min)
        };
        let hit = |pos: Pos2| {
            lane.points
                .iter()
                .filter(|p| xy(p.tick, p.value).distance(pos) < 9.)
                .min_by(|a, b| {
                    xy(a.tick, a.value)
                        .distance(pos)
                        .total_cmp(&xy(b.tick, b.value).distance(pos))
                })
                .copied()
        };
        if response.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin()).and_then(hit)
        {
            self.selected = Some(p.tick);
            self.shape = p.shape;
            self.drag = Some(p);
        }
        if let Some(p) = response.interact_pointer_pos() {
            if let Some(drag) = &mut self.drag {
                drag.tick = at(p);
                drag.value = value(p);
            } else if response.clicked() || response.secondary_clicked() {
                if let Some(old) = hit(p) {
                    self.selected = Some(old.tick);
                    self.shape = old.shape;
                    if response.secondary_clicked() {
                        lane.points.retain(|x| x.tick != old.tick);
                        self.selected = None;
                    }
                } else if response.clicked() {
                    lane.put(Point {
                        tick: at(p),
                        value: value(p),
                        shape: self.shape,
                    })?;
                    self.selected = Some(at(p));
                }
            }
        }
        if response.drag_stopped()
            && let Some(point) = self.drag.take()
        {
            lane.points.retain(|x| Some(x.tick) != self.selected);
            lane.put(point)?;
            self.selected = Some(point.tick);
        }
        let mut view = lane.clone();
        if let Some(p) = self.drag {
            view.points.retain(|x| Some(x.tick) != self.selected);
            view.put(p)?;
        }
        let grid = ui.visuals().widgets.noninteractive.bg_stroke;
        for beat in 0..=self.beats {
            let tick = start.saturating_add(960 * beat);
            paint.line_segment([xy(tick, t.min), xy(tick, t.max)], grid);
        }
        for j in 0..=4 {
            let y = area.top() + area.height() * j as f32 / 4.;
            paint.line_segment([pos2(area.left(), y), pos2(area.right(), y)], grid);
        }
        let accent = Color32::from_rgb(78, 211, 192);
        let n = area.width().ceil().min(4096.) as usize;
        let path = (0..=n)
            .filter_map(|i| {
                let tick = start.saturating_add(i as i64 * span / n as i64);
                view.at(tick).map(|v| xy(tick, v))
            })
            .collect::<Vec<_>>();
        if !path.is_empty() {
            paint.add(egui::Shape::line(path, Stroke::new(2., accent)));
        }
        paint.line_segment(
            [xy(playhead, t.min), xy(playhead, t.max)],
            Stroke::new(1.5, Color32::LIGHT_RED),
        );
        for p in view.points {
            let active = Some(p.tick) == self.drag.map(|d| d.tick).or(self.selected);
            paint.circle_filled(
                xy(p.tick, p.value),
                if active { 6. } else { 4. },
                if active { Color32::WHITE } else { accent },
            );
        }
        if let Some(pos) = response.hover_pos() {
            response.on_hover_text(format!("Tick {} · {:.4}", at(pos), value(pos)));
        }
        Ok(())
    }

    fn buttons(
        &mut self,
        ui: &mut Ui,
        lane: &mut Curve,
        t: &Axis,
        tick: i64,
    ) -> Result<(), String> {
        ui.horizontal_wrapped(|ui| -> Result<(), String> {
            if ui
                .button(if lane.points.is_empty() {
                    "Create lane"
                } else {
                    "Add at playhead"
                })
                .clicked()
            {
                lane.put(Point {
                    tick,
                    value: self.value.unwrap_or(t.value),
                    shape: self.shape,
                })?;
                self.selected = Some(tick);
            }
            let selected = lane
                .points
                .iter()
                .position(|p| Some(p.tick) == self.selected);
            for (shape, label) in [
                (Shape::Step, "Step"),
                (Shape::Linear, "Linear"),
                (Shape::Curved, "Curved"),
            ] {
                if ui.selectable_value(&mut self.shape, shape, label).clicked()
                    && let Some(i) = selected
                {
                    lane.points[i].shape = shape;
                }
            }
            if let Some(i) = selected {
                let mut p = lane.points[i];
                ui.label(format!("{} · {:.4}", p.tick, p.value));
                if ui.button("Duplicate +1 beat").clicked() {
                    p.tick = p.tick.saturating_add(960);
                    if lane.points.iter().any(|x| x.tick == p.tick) {
                        return Err("Destination occupied".into());
                    }
                    self.selected = Some(p.tick);
                    lane.put(p)?;
                } else if ui.button("Delete").clicked() {
                    lane.points.remove(i);
                    self.selected = None;
                }
            }
            if !lane.points.is_empty() && ui.button("Remove lane").clicked() {
                lane.points.clear();
                self.mode = Mode::Read;
                self.selected = None;
            }
            Ok(())
        })
        .inner?;
        ui.weak("Click to add · drag to move · right-click a point to delete · shape applies to next segment");
        if t.master {
            ui.weak(
                "Master lanes live on the Master automation track. Keep that track to retain them.",
            );
        }
        Ok(())
    }

    fn timeline(
        &mut self,
        ui: &mut Ui,
        t: &Axis,
        points: &[Point],
        tick: i64,
    ) -> Result<Option<Vec<Point>>, String> {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut self.start)
                    .range(0..=i64::MAX / 2)
                    .prefix("Start tick "),
            );
            ui.add(
                egui::DragValue::new(&mut self.beats)
                    .range(1..=512)
                    .prefix("Beats "),
            );
            if ui.button("At playhead").clicked() {
                self.start = tick / 960 * 960;
            }
            ui.label(format!("{} pts · {tick} ticks", points.len()));
        });
        if let Some(take) = &self.take {
            let mut preview = Curve {
                points: take.merge()?.points,
            };
            ui.add_enabled_ui(false, |ui| self.graph(ui, t, &mut preview, tick))
                .inner?;
            return Ok(None);
        }
        let mut lane = Curve {
            points: points.to_vec(),
        };
        self.graph(ui, t, &mut lane, tick)?;
        self.buttons(ui, &mut lane, t, tick)?;
        Ok((points != lane.points).then_some(lane.points))
    }

    fn record(
        &mut self,
        ui: &mut Ui,
        s: &mut Session,
        t: &Target,
        lane: &Lane,
        tick: i64,
    ) -> Result<(), String> {
        let playing = s.audio.status().playing && !s.read_only();
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Read, "Read"),
                (Mode::Touch, "Touch"),
                (Mode::Latch, "Latch"),
                (Mode::Write, "Write"),
            ] {
                ui.selectable_value(&mut self.mode, mode, label);
            }
        });
        let mut value = self.value.or_else(|| lane.at(tick)).unwrap_or(t.value);
        let knob = ui.add_enabled(
            self.mode != Mode::Read,
            egui::Slider::new(&mut value, t.min..=t.max).text("Write value"),
        );
        let mut touched = knob.dragged() || knob.changed();
        if let Some(v) = t.manual
            && self.observed != Some(v)
            && self.mode != Mode::Read
            && !touched
            && (self.observed.is_some() || matches!(t.parameter, Parameter::Plugin { .. }))
        {
            value = v.clamp(t.min, t.max);
            touched = true;
        }
        self.observed = t.manual;
        if self.mode == Mode::Read {
            self.value = None;
        } else if touched {
            self.value = Some(value);
        }
        if playing
            && self.mode != Mode::Read
            && (touched || self.mode == Mode::Write)
            && self.take.is_none()
        {
            self.take = Some(Take::new(lane));
        }
        let Some(take) = &mut self.take else {
            return Ok(());
        };
        if self.mode == Mode::Touch
            && !touched
            && ui.input(|i| i.pointer.primary_down())
            && self.value.is_some()
        {
            touched = true;
        }
        take.finished |= !playing
            || self.mode == Mode::Read
            || (self.mode == Mode::Touch && !touched)
            || take.written.points.last().is_some_and(|p| tick < p.tick);
        if !take.finished {
            self.value = Some(value);
            if let Err(e) = take.sample(tick, value) {
                take.finished = true;
                return Err(e);
            }
            if let Some(plan) = &s.audio.plan {
                plan.preview_lane(t.device, t.id, Some(value));
            }
            ui.colored_label(
                Color32::LIGHT_RED,
                "Recording · choose Read or stop to finish",
            );
            ui.ctx().request_repaint();
        } else {
            if let Some(plan) = &s.audio.plan {
                plan.preview_lane(t.device, t.id, None);
            }
            if lane != &take.original {
                return Err("Lane changed during pass · discard to resume".into());
            }
            if self.mode != Mode::Touch {
                self.mode = Mode::Read;
            }
            s.commit_lane(t, take.merge()?)?;
            self.take = None;
            self.value = None;
            self.error.clear();
        }
        Ok(())
    }

    fn edit(
        &mut self,
        s: &mut Session,
        ui: &mut Ui,
        old: Option<Selection>,
        targets: &[Target],
        lanes: &[Lane],
        instruments: &[forge::Control],
    ) -> Result<(), String> {
        if old != self.target {
            self.mode = Mode::Read;
            self.observed = None;
            self.selected = None;
            self.drag = None;
            self.drag_generation = None;
            self.value = None;
            self.error.clear();
        }
        if self.take.is_some() && ui.button("Discard pass").clicked() {
            self.take = None;
            self.mode = Mode::Read;
            self.error.clear();
        }
        if let Some(Selection::Forge(id)) = self.target {
            return self.instrument(s, ui, id, instruments);
        }
        let Some(t) = targets
            .iter()
            .find(|t| Some(Selection::Effect(t.device, t.id)) == self.target)
        else {
            ui.label("Select a continuous Forge or effect control.");
            return Ok(());
        };
        let tick = s.editor.playhead_ticks().max(0);
        let mut lane = lanes
            .iter()
            .find(|l| t.matches(l))
            .cloned()
            .unwrap_or_else(|| Lane {
                device: t.device,
                parameter: t.parameter.clone(),
                points: Vec::new(),
            });
        if !lane.points.is_empty() {
            self.record(ui, s, t, &lane, tick)?;
        }
        let axis = Axis {
            min: t.min,
            max: t.max,
            value: t.value,
            master: t.owner.is_none(),
        };
        if let Some(points) = self.timeline(ui, &axis, &lane.points, tick)? {
            lane.points = points;
            s.commit_lane(t, lane)?;
            self.error.clear();
        }
        Ok(())
    }

    fn show(&mut self, s: &mut Session, ui: &mut Ui) -> Result<(), String> {
        let targets = s.lane_targets();
        let instruments = forge::controls(s.document());
        let mut lanes = Vec::new();
        for track in s.document().tracks() {
            lanes.extend(Lanes::read(track)?.lanes);
        }
        let old = self.target;
        if old.is_none() {
            self.target = targets
                .iter()
                .find(|t| lanes.iter().any(|l| t.matches(l)))
                .map(|t| Selection::Effect(t.device, t.id))
                .or_else(|| {
                    instruments
                        .iter()
                        .find(|t| !t.points.is_empty())
                        .map(|t| Selection::Forge(t.id))
                })
                .or_else(|| targets.first().map(|t| Selection::Effect(t.device, t.id)))
                .or_else(|| instruments.first().map(|t| Selection::Forge(t.id)));
        }
        if let Some(id) = s
            .last_forge
            .filter(|id| instruments.iter().any(|t| t.id == *id))
            && ui
                .add_enabled(
                    self.take.is_none(),
                    egui::Button::new("Use last touched Forge control"),
                )
                .clicked()
        {
            self.target = Some(Selection::Forge(id));
        }
        let label = targets
            .iter()
            .find(|t| Some(Selection::Effect(t.device, t.id)) == self.target)
            .map(|t| t.label.as_str())
            .or_else(|| {
                instruments
                    .iter()
                    .find(|t| Some(Selection::Forge(t.id)) == self.target)
                    .map(|t| t.label.as_str())
            })
            .unwrap_or("Choose a control");
        ui.add_enabled_ui(self.take.is_none(), |ui| {
            egui::ComboBox::new("effect-target", "Control")
                .selected_text(label)
                .width((ui.available_width() - 76.).max(120.))
                .truncate()
                .show_ui(ui, |ui| {
                    for t in &instruments {
                        let mark = if t.points.is_empty() { "" } else { "● " };
                        ui.selectable_value(
                            &mut self.target,
                            Some(Selection::Forge(t.id)),
                            format!("{mark}{}", t.label),
                        )
                        .on_hover_text(t.help);
                    }
                    for t in &targets {
                        let mark = if lanes.iter().any(|l| t.matches(l)) {
                            "● "
                        } else {
                            ""
                        };
                        ui.selectable_value(
                            &mut self.target,
                            Some(Selection::Effect(t.device, t.id)),
                            format!("{mark}{}", t.label),
                        );
                    }
                });
        });
        self.edit(s, ui, old, &targets, &lanes, &instruments)
    }
}

struct Take {
    original: Lane,
    written: Lane,
    finished: bool,
}

impl Take {
    fn new(lane: &Lane) -> Self {
        let mut written = lane.clone();
        written.points.clear();
        Self {
            original: lane.clone(),
            written,
            finished: false,
        }
    }

    fn sample(&mut self, tick: i64, value: f64) -> Result<(), String> {
        // Keep the ends of a flat hold, not one redundant point per frame.
        let p = &mut self.written.points;
        if p.len() >= 2 && p[p.len() - 1].value == value && p[p.len() - 2].value == value {
            p.pop();
        }
        self.written.put(Point {
            tick,
            value,
            shape: Shape::Linear,
        })
    }

    fn merge(&self) -> Result<Lane, String> {
        let mut merged = self.original.clone();
        let p = &self.written.points;
        let (Some(a), Some(b)) = (p.first(), p.last()) else {
            return Ok(merged);
        };
        merged.points.retain(|x| x.tick < a.tick || x.tick > b.tick);
        // Protect the old envelope outside the punched interval.
        for tick in [a.tick - 1, b.tick.saturating_add(1)] {
            if tick >= 0 && !merged.points.iter().any(|x| x.tick == tick) {
                let shape = self
                    .original
                    .points
                    .iter()
                    .rev()
                    .find(|x| x.tick <= tick)
                    .map_or(Shape::Step, |x| x.shape);
                merged.put(Point {
                    tick,
                    value: self.original.at(tick).unwrap_or_default(),
                    shape,
                })?;
            }
        }
        for point in p {
            merged.put(*point)?;
        }
        Ok(merged)
    }
}

impl Session {
    fn commit_lane(&mut self, target: &Target, lane: Lane) -> Result<(), String> {
        let mut owner = target.owner;
        let mut count = 0;
        let mut existing = false;
        for t in self.document().tracks() {
            let lanes = Lanes::read(t)?;
            count += lanes.lanes.len();
            if lanes.lanes.iter().any(|l| target.matches(l)) {
                owner = Some(t.id());
                existing = true;
            } else if owner.is_none() && lanes.master {
                owner = Some(t.id());
            }
        }
        if !existing && count >= MAX_LANES {
            return Err("Project full · 64 effect lanes".into());
        }
        let id = match owner {
            Some(id) => id,
            None => TrackId::new(),
        };
        let add = owner
            .is_none()
            .then(|| (id, "Master automation".into(), Rgb::new(54, 178, 183)));
        self.commit_mix("Edit Effect Automation", add, None, |t| {
            if t.id() != id {
                return Ok(None);
            }
            let mut data = Lanes::read(t)?;
            data.master |= target.owner.is_none();
            data.lanes.retain(|l| !target.matches(l));
            if !lane.points.is_empty() {
                data.lanes.push(lane.clone());
            }
            Ok(Some(data.apply(t)?))
        })
    }

    pub(crate) fn arm_lane(&mut self, device: DeviceId, param: u32) {
        if self.lanes.epoch == self.studio_epoch() && self.lanes.take.is_some() {
            self.lanes.error = "Finish the current pass before switching controls".into();
            return;
        }
        self.lanes = Editor {
            epoch: self.studio_epoch(),
            target: Some(Selection::Effect(device, param)),
            beats: 16,
            ..Editor::default()
        };
    }

    pub(crate) fn lanes_ui(&mut self, ui: &mut Ui) {
        let mut editor = std::mem::take(&mut self.lanes);
        if editor.epoch != self.studio_epoch() {
            editor = Editor {
                epoch: self.studio_epoch(),
                beats: 16,
                ..Editor::default()
            };
        }
        if let Err(e) = editor.show(self, ui) {
            editor.error = e;
        }
        if !editor.error.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &editor.error);
        }
        self.lanes = editor;
    }

    fn lane_targets(&self) -> Vec<Target> {
        let mut out = Vec::new();
        let doc = self.document();
        for (owner, name, slots) in doc
            .tracks()
            .iter()
            .map(|t| (Some(t.id()), t.name(), t.devices()))
            .chain(std::iter::once((None, "Master", doc.master().devices())))
        {
            for (idx, slot) in slots.iter().enumerate() {
                let device = slot.id();
                let prefix = format!("{name} · {}", idx + 1);
                match slot.kind() {
                    DeviceKind::Builtin(kind) => {
                        for (i, d) in rizz_dsp::builtin_params(*kind).iter().enumerate() {
                            if d.is_discrete() || d.key == "bpm" {
                                continue;
                            }
                            let value =
                                f64::from(d.clamp(slot.params().get(d.key).unwrap_or(d.default)));
                            out.push(Target {
                                owner,
                                device,
                                id: i as u32,
                                label: format!("{prefix} {} / {}", kind.label(), d.name),
                                parameter: Parameter::Builtin {
                                    kind: *kind,
                                    key: d.key.into(),
                                },
                                min: f64::from(d.min),
                                max: f64::from(d.max),
                                value,
                                manual: Some(value),
                            });
                        }
                    }
                    DeviceKind::Clap {
                        instance,
                        plugin_id,
                        plugin_name,
                        ..
                    } => {
                        if self.host().is_instrument(*instance) {
                            continue;
                        }
                        let ids = self.host().effect_automation_ids(*instance);
                        for p in self.host().generic_params(*instance).unwrap_or_default() {
                            if !ids.contains(&p.info.id)
                                || !p.is_editable()
                                || p.info.is_hidden
                                || p.info.is_stepped
                            {
                                continue;
                            }
                            let d = p.info;
                            if !(d.min < d.max && (d.max - d.min).is_finite()) {
                                continue;
                            }
                            out.push(Target {
                                owner,
                                device,
                                id: d.id,
                                label: format!(
                                    "{prefix} {plugin_name} / {} {} #{}",
                                    d.module, d.name, d.id
                                ),
                                parameter: Parameter::Plugin {
                                    plugin_id: plugin_id.clone(),
                                    id: d.id,
                                },
                                min: d.min,
                                max: d.max,
                                value: p
                                    .value
                                    .filter(|v| v.is_finite())
                                    .unwrap_or(d.default)
                                    .clamp(d.min, d.max),
                                manual: self.plugins.requested_value(*instance, d.id),
                            });
                        }
                    }
                }
            }
        }
        out
    }
}
