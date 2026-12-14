use super::time::TimeOp;
use super::{Change, Db, FadeShape, ModelAction, Session, Ticks, UiModel};
use egui::{DragValue, Ui};
use rizz_ui::model::{
    Selection, TransportCmd,
    folders::FolderEdit,
    sections::{Cue, CueEdit},
};

#[derive(Clone)]
struct Draft {
    delta: i64,
    grid: i64,
    strength: i64,
    bars: i64,
    gain: f32,
    fade_in: i64,
    fade_out: i64,
    shape: FadeShape,
    name: String,
    message: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            delta: 240,
            grid: 240,
            strength: 100,
            bars: 1,
            gain: 0.,
            fade_in: 30,
            fade_out: 30,
            shape: FadeShape::EqualPower,
            name: String::new(),
            message: String::new(),
        }
    }
}

// Snap a single anchor, never each clip independently. Half-grid ties go
// forward; round the weighted correction symmetrically to whole ticks.
pub(super) fn snapped(anchor: i64, delta: i64, grid: i64, strength: i64, bypass: bool) -> i64 {
    if bypass {
        return delta;
    }
    let rem = anchor.saturating_add(delta).rem_euclid(grid);
    let correction = if rem * 2 >= grid { grid - rem } else { -rem };
    delta + (correction * strength + 50 * correction.signum()) / 100
}

enum Intent {
    Clips(Change),
    Duplicate,
    Time(TimeOp),
    Action(ModelAction),
}

impl Draft {
    fn clips(&mut self, ui: &mut Ui, anchor: i64, ids: &Selection, intent: &mut Option<Intent>) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Offset");
            ui.add(
                DragValue::new(&mut self.delta)
                    .range(-3_840_000..=3_840_000)
                    .suffix(" ticks"),
            );
            if ui.button("Reverse").clicked() {
                self.delta = -self.delta;
            }
            ui.label("Grid");
            egui::ComboBox::from_id_salt("flow-grid")
                .selected_text(format!("{} ticks", self.grid))
                .show_ui(ui, |ui| {
                    for n in [60, 120, 240, 320, 480, 960, 1920, 3840] {
                        ui.selectable_value(&mut self.grid, n, format!("{n} ticks"));
                    }
                });
        });
        let bypass = ui.input(|i| i.modifiers.alt);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::Slider::new(&mut self.strength, 0..=100)
                    .suffix("%")
                    .text("Move snap"),
            );
            ui.weak(if bypass {
                "Bypassed"
            } else {
                "Hold Alt to bypass"
            });
        });
        let delta = snapped(anchor, self.delta, self.grid, self.strength, bypass);
        ui.horizontal_wrapped(|ui| {
            ui.monospace(format!("{anchor} → {}", anchor.saturating_add(delta)));
            for (label, ripple) in [("Move", false), ("Ripple move", true)] {
                if ui
                    .button(label)
                    .on_hover_text(if ripple {
                        "Also move every later clip on each affected track"
                    } else {
                        "Move the selection together"
                    })
                    .clicked()
                {
                    *intent = Some(Intent::Clips(Change::Move { delta, ripple }));
                }
            }
            if ui
                .button("Ripple delete")
                .on_hover_text("Delete selected clips and close their time on each selected track")
                .clicked()
            {
                *intent = Some(Intent::Clips(Change::RippleDelete));
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("Slip {:+} ticks",self.delta)).on_hover_text("Positive offsets read later audio without moving the clip. Uses the raw offset.").clicked() { *intent=Some(Intent::Clips(Change::Slip(self.delta))); }
            use rizzdaw_cli::clip_gain::ClipGain;
            ui.add(DragValue::new(&mut self.gain).speed(0.1).range(ClipGain::MIN_DB..=ClipGain::MAX_DB).suffix(" dB"));
            if ui.button("Set gain").clicked() && let Some(db)=Db::new(self.gain) { *intent=Some(Intent::Clips(Change::Gain(db))); }
            if ui.button("Silence clips").clicked() { *intent=Some(Intent::Clips(Change::Gain(Db::NEG_INF))); }
            if ui.button("Silence").clicked() { *intent=Some(Intent::Clips(Change::Gain(Db::NEG_INF))); }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Fades · ticks");
            ui.add(
                DragValue::new(&mut self.fade_in)
                    .range(0..=3_840_000)
                    .prefix("In "),
            );
            ui.add(
                DragValue::new(&mut self.fade_out)
                    .range(0..=3_840_000)
                    .prefix("Out "),
            );
            ui.selectable_value(&mut self.shape, FadeShape::Linear, "Linear");
            ui.selectable_value(&mut self.shape, FadeShape::EqualPower, "Equal power");
            if ui.button("Set fades").clicked() {
                *intent = Some(Intent::Clips(Change::Fades(
                    Ticks(self.fade_in),
                    Ticks(self.fade_out),
                    self.shape,
                )));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (text, enabled) in [("Crossfade overlaps", true), ("Remove crossfades", false)] {
                if ui.button(text).clicked() {
                    *intent = Some(Intent::Action(ModelAction::Crossfade {
                        clips: ids.clips.clone(),
                        enabled,
                    }));
                }
            }
        });
    }
}

impl Session {
    /// Contents for the desktop Flow window. Uses the main editor selection.
    pub(crate) fn arrange_ui(&mut self, ui: &mut Ui) {
        let key = ui.make_persistent_id(("flow-arrange", self.studio_epoch()));
        let mut draft = ui
            .data_mut(|d| d.get_temp::<Draft>(key))
            .unwrap_or_default();
        let mut intent = None;
        let sel = self.selection();
        let doc = self.doc();
        let mut tracks = Vec::new();
        let mut start = i64::MAX;
        let mut end = 0;
        let selected_ids: std::collections::HashSet<_> = sel.clips.iter().copied().collect();
        for t in &doc.tracks {
            for c in t.clips.iter().filter(|c| selected_ids.contains(&c.id)) {
                if tracks.last() != Some(&t.id) {
                    tracks.push(t.id);
                }
                start = start.min(c.start);
                end = end.max(c.end());
            }
        }
        let selected = !tracks.is_empty();
        let active = sel
            .track
            .and_then(|id| doc.tracks.iter().find(|t| t.id == id));
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} clips · {} tracks",
                sel.clips.len(),
                tracks.len()
            ));
            if let Some(t) = active {
                ui.label(&t.name);
                if ui
                    .add_enabled(!t.folded(), egui::Button::new("Select track clips"))
                    .clicked()
                {
                    intent = Some(Intent::Action(ModelAction::Select(Selection {
                        track: Some(t.id),
                        clips: t.clips.iter().map(|c| c.id).collect(),
                    })));
                }
                if ui
                    .button("Duplicate track")
                    .on_hover_text("Copy devices and routes, share audio files, clear solo")
                    .clicked()
                {
                    intent = Some(Intent::Duplicate);
                }
            }
        });
        if !selected {
            ui.weak("Select clips on the timeline. Shift-click to add to the selection.");
        }
        ui.add_enabled_ui(selected, |ui| {
            draft.clips(ui, if selected { start } else { 0 }, &sel, &mut intent)
        });
        let at_bar = self.editor.playhead_ticks().max(0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Timeline bars");
            ui.add(egui::DragValue::new(&mut draft.bars).range(1..=64));
            let len = draft.bars * 3840;
            if ui
                .button("Insert bars")
                .on_hover_text("Insert this many bars at the playhead across every track")
                .clicked()
            {
                intent = Some(Intent::Time(TimeOp::Insert { at: at_bar, len }));
            }
            if ui
                .button("Delete bars")
                .on_hover_text("Delete this many bars at the playhead across every track")
                .clicked()
            {
                intent = Some(Intent::Time(TimeOp::Delete { at: at_bar, len }));
            }
        });
        ui.separator();
        let at = self.editor.playhead_ticks().max(0);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut draft.name)
                    .hint_text("Name")
                    .desired_width(144.)
                    .char_limit(64),
            );
            let label = draft.name.trim();
            for (text, section) in [("Marker at playhead", false), ("Section from clips", true)] {
                if ui
                    .add_enabled(
                        !label.is_empty() && (!section || selected),
                        egui::Button::new(text),
                    )
                    .clicked()
                {
                    let cue = Cue {
                        label: label.to_owned(),
                        color: doc.cues.as_ref().map_or(0, |c| (c.len() % 12) as u8),
                        start_ticks: if section { start } else { at },
                        end_ticks: section.then_some(end),
                    };
                    intent = Some(Intent::Action(ModelAction::Cue(CueEdit::Add(cue))));
                }
            }
            if !selected && let Some(t) = active {
                tracks.push(t.id);
            }
            if ui
                .add_enabled(
                    !label.is_empty() && !tracks.is_empty(),
                    egui::Button::new("New folder"),
                )
                .on_hover_text("Group tracks containing selected clips, or the active track")
                .clicked()
            {
                intent = Some(Intent::Action(ModelAction::Folder(FolderEdit::Set {
                    previous: None,
                    name: label.to_owned(),
                    tracks,
                })));
            }
            if let Some(f) = active.and_then(|t| t.folder.as_ref())
                && ui
                    .button(format!(
                        "{} {}",
                        if f.collapsed { "Expand" } else { "Fold" },
                        f.name
                    ))
                    .clicked()
            {
                intent = Some(Intent::Action(ModelAction::Folder(FolderEdit::Toggle(
                    f.name.clone(),
                ))));
            }
        });
        match &doc.cues {
            Ok(cues) if !cues.is_empty() => {
                egui::ScrollArea::vertical()
                    .max_height(120.)
                    .show(ui, |ui| {
                        for cue in cues {
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .button(&cue.label)
                                    .on_hover_text("Jump to start")
                                    .clicked()
                                {
                                    intent = Some(Intent::Action(ModelAction::Transport(
                                        TransportCmd::Seek(Ticks(cue.start_ticks)),
                                    )));
                                }
                                ui.monospace(cue.start_ticks.to_string());
                                if let Some(stop) = cue.end_ticks {
                                    ui.monospace(format!("– {stop}"));
                                    if ui.button("Loop").clicked() {
                                        intent = Some(Intent::Action(ModelAction::Transport(
                                            TransportCmd::SetLoop(
                                                Some((Ticks(cue.start_ticks), Ticks(stop))),
                                                true,
                                            ),
                                        )));
                                    }
                                    if ui
                                        .button("Duplicate")
                                        .on_hover_text(
                                            "Duplicate this section's time and contents after it",
                                        )
                                        .clicked()
                                    {
                                        intent = Some(Intent::Time(TimeOp::Duplicate {
                                            start: cue.start_ticks,
                                            end: stop,
                                        }));
                                    }
                                }
                                if ui.button("Remove").clicked() {
                                    intent = Some(Intent::Action(ModelAction::Cue(
                                        CueEdit::Delete(cue.clone()),
                                    )));
                                }
                            });
                        }
                    });
            }
            Err(error) => {
                ui.label(*error);
            }
            _ => {}
        }
        if let Some(intent) = intent {
            let result = match intent {
                Intent::Clips(change) => self.arrange_change(change),
                Intent::Duplicate => self.duplicate_track(),
                Intent::Time(op) => self.time_edit(op),
                Intent::Action(action) => self.arrange_action(action),
            };
            draft.message = result.err().unwrap_or_default();
        }
        if !draft.message.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &draft.message);
        }
        ui.data_mut(|d| d.insert_temp(key, draft));
    }
}
