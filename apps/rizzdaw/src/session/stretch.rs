//! Offline transforms of the selected native trim. Drafts are local to the
//! selected clip; only a successful print enters the project and undo stack.
use super::*;
use crate::media::stretch::{Edit, Native};
use egui::{Button, DragValue, Ui};
use rizz_core::{Clip, MediaId, MediaRef, TempoBpm, TrackId};
use rizz_media::stretch::{Estimate, Marker, Mode, Transform};
use rizz_ui::views::arrange::Stretch;

mod listen;

#[derive(PartialEq)]
struct Target {
    track: TrackId,
    clip: Arc<Clip>,
    tempo: TempoBpm,
    media: Arc<MediaRef>,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Panel {
    target: Option<Target>,
    draft: Draft,
    result: Option<Estimate>,
    job: Option<listen::Job>,
    visible: bool,
    message: String,
}

impl Panel {
    pub(super) fn begin_frame(&mut self) {
        if !std::mem::take(&mut self.visible)
            && let Some(job) = &mut self.job
        {
            job.stop();
        }
    }

    fn select(&mut self, target: Option<Target>) {
        if self.target != target {
            if let Some(job) = &mut self.job {
                job.stop();
            }
            self.draft = Draft::default();
            self.target = target;
            self.result = None;
            self.message.clear();
        }
    }
}

struct Draft {
    percent: f64,
    bpm: f64,
    transform: Transform,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            percent: 100.,
            bpm: 120.,
            transform: Transform::default(),
        }
    }
}

impl Session {
    fn stretch_source(&self, id: MediaId) -> Option<Native> {
        self.paged_source(id)
            .map(Native::Paged)
            .or_else(|| self.audio.cache.native(id).map(Native::Resident))
    }

    fn stretch_target(&self) -> Option<Target> {
        let &[id] = self.selection().clips.as_slice() else {
            return None;
        };
        let doc = self.document();
        let (track, clip) = doc
            .tracks()
            .iter()
            .find_map(|t| t.clip(id).map(|c| (t.id(), c)))?;
        Some(Target {
            track,
            clip: clip.clone(),
            tempo: doc.tempo(),
            media: doc.media().get(&clip.media())?.clone(),
            generation: self.paged_generation(),
        })
    }

    // Session calls this immediately before Media::poll, including frames
    // with no stretch panel. A stale ticket must never become valid again.
    pub(super) fn refresh_stretch(&mut self) {
        let generation = self.paged_generation();
        self.media
            .refresh_stretch(self.editor.document(), generation);
        if self.stretch_panel.job.is_some() {
            let target = self.stretch_target();
            self.stretch_panel.select(target);
        }
    }

    pub(super) fn stretch_request(&mut self, request: Stretch) -> Result<(), String> {
        let edit = Edit::new(
            self.document(),
            request.clip,
            f64::from(request.percent) / 100.,
            Transform {
                semitones: request.semitones,
                ..Default::default()
            },
        )?;
        let source = self
            .stretch_source(edit.media_id())
            .ok_or("Wait for audio to load or locate the missing file.")?;
        let generation = self.paged_generation();
        self.media.print_stretch(
            edit,
            source,
            generation,
            self.paths.local.join("Prints"),
            &self.audio,
        )
    }

    pub(crate) fn stretch_ui(&mut self, ui: &mut egui::Ui) {
        let doc = self.document().clone();
        let target = self.stretch_target();
        let source = target
            .as_ref()
            .and_then(|t| self.stretch_source(t.clip.media()));
        let locked = self.read_only
            || self.waiting.is_some()
            || self.is_saving()
            || self.editor.undo_stack().in_gesture();
        let panel = &mut self.stretch_panel;
        panel.select(target);
        panel.visible = true;
        if !self.media.stretch_workers.listen.busy()
            && let Some(job) = panel.job.take()
        {
            match job.finish(&mut self.media.stretch_workers) {
                Ok(Some(result)) => panel.result = Some(result),
                Ok(None) => (),
                Err(e) => panel.message = e,
            }
        }
        ui.strong("Stretch & pitch");
        if self.media.printing_stretch() && ui.button("Cancel print").clicked() {
            self.media.stop_stretch();
        }
        let Some(Target {
            clip,
            tempo,
            generation,
            ..
        }) = &panel.target
        else {
            ui.label("Select one audio clip in the arrangement.");
            return;
        };
        let id = clip.id();
        let Some(source) = source else {
            ui.label("Wait for audio to load or locate the missing file.");
            return;
        };
        if matches!(&source, Native::Paged(scan) if scan.is_invalidated()) {
            // A cached estimate can outlive its job and the generation may
            // not advance until the user locates a replacement.
            panel.result = None;
            ui.label(listen::CHANGED);
            return;
        }
        ui.label(format!("{} · {:.2} BPM project", clip.name(), tempo.get()));
        if let Some(job) = &mut panel.job {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(job.status());
                if ui.button("Stop").clicked() {
                    job.stop();
                }
            });
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            return;
        }
        let original = match Edit::new(&doc, id, 1., Transform::default()) {
            Ok(edit) => edit,
            Err(e) => {
                ui.label(e);
                return;
            }
        };
        let mut analyze = false;
        ui.horizontal_wrapped(|ui| {
            analyze = ui.button("Estimate BPM & key").clicked();
            if let Some(result) = &panel.result {
                let bpm = result
                    .bpm
                    .map_or_else(|| "?".to_string(), |x| format!("{x:.1}"));
                ui.label(format!(
                    "≈ {bpm} BPM · {}",
                    result.key.as_deref().unwrap_or("key unknown")
                ));
                if let Some(bpm) = result.bpm
                    && ui.button("Use BPM").clicked()
                {
                    panel.draft.bpm = bpm;
                }
            }
        });
        let draft = &mut panel.draft;
        draft.controls(ui, tempo.get());
        let mut preview = false;
        let mut print = false;
        ui.horizontal_wrapped(|ui| {
            preview = ui
                .add_enabled(!self.audio.null, Button::new("Preview"))
                .on_hover_text("First 12 seconds · dry · default output")
                .clicked();
            print = ui
                .add_enabled(
                    !locked && !self.media.importing(),
                    Button::new("Print to clip"),
                )
                .on_hover_text("Write a new WAV and replace just this clip in one undo step")
                .clicked();
            if ui.button("Reset").clicked() {
                *draft = Draft::default();
                panel.message.clear();
            }
        });
        let action = || -> Result<(), String> {
            if analyze {
                panel.job = Some(listen::Job::start(
                    &mut self.media.stretch_workers,
                    original,
                    source,
                    true,
                )?);
            } else if print || preview {
                let edit = Edit::new(&doc, id, draft.percent / 100., draft.transform.clone())?;
                if print {
                    self.media.print_stretch(
                        edit,
                        source,
                        *generation,
                        self.paths.local.join("Prints"),
                        &self.audio,
                    )?;
                } else {
                    panel.job = Some(listen::Job::start(
                        &mut self.media.stretch_workers,
                        edit,
                        source,
                        false,
                    )?);
                }
            }
            Ok(())
        };
        if analyze || preview || print {
            panel.message = action().err().unwrap_or_default();
        }
        if self.media.importing() {
            ui.label("Rendering / importing…");
        }
        if !panel.message.is_empty() {
            ui.label(&panel.message);
        }
    }
}

impl Draft {
    fn controls(&mut self, ui: &mut Ui, tempo: f64) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Source BPM");
            ui.add(DragValue::new(&mut self.bpm).range(20.0..=400.0).speed(0.1));
            let matched = 100. * self.bpm / tempo;
            if ui
                .add_enabled(
                    (50.0..=200.0).contains(&matched),
                    Button::new("Match project"),
                )
                .on_disabled_hover_text("Match requires 50–200% duration")
                .clicked()
            {
                self.percent = matched;
            }
        });
        let t = &mut self.transform;
        ui.horizontal_wrapped(|ui| {
            ui.label("Duration");
            ui.add(
                DragValue::new(&mut self.percent)
                    .range(50.0..=200.0)
                    .suffix("%")
                    .speed(0.1),
            );
            ui.checkbox(&mut t.reverse, "Reverse");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Pitch");
            ui.add(
                DragValue::new(&mut t.semitones)
                    .range(-12..=12)
                    .suffix(" st"),
            );
            ui.add(
                DragValue::new(&mut t.cents)
                    .range(-99..=99)
                    .suffix(" cents"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for (mode, name) in [
                (Mode::Beats, "Beats"),
                (Mode::Balanced, "Balanced"),
                (Mode::Tonal, "Tonal"),
            ] {
                ui.selectable_value(&mut t.mode, mode, name);
            }
        });
        ui.collapsing("Warp markers", |ui| {
            ui.small("Source → output · after reverse · keep both columns increasing");
            let mut remove = None;
            for (i, m) in t.markers.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    position(ui, &mut m.source);
                    ui.label("→");
                    position(ui, &mut m.destination);
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                t.markers.remove(i);
            }
            if ui
                .add_enabled(t.markers.len() < 8, Button::new("Add marker"))
                .clicked()
            {
                let prev = t.markers.last().copied().unwrap_or(Marker {
                    source: 0,
                    destination: 0,
                });
                t.markers.push(Marker {
                    source: (1000 + prev.source) / 2,
                    destination: (1000 + prev.destination) / 2,
                });
            }
        });
    }
}

fn position(ui: &mut Ui, x: &mut u16) {
    let mut pct = f64::from(*x) / 10.;
    if ui
        .add(
            DragValue::new(&mut pct)
                .range(0.1..=99.9)
                .speed(0.1)
                .suffix("%"),
        )
        .changed()
    {
        *x = (pct * 10.).round() as u16;
    }
}
