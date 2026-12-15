use super::*;
use crate::vm::forge::analysis::{Frames, Response};
use rizz_dsp::forge::recipes;
use std::thread::JoinHandle;

#[derive(Default)]
pub(super) struct Cache {
    pub(super) frames: [Option<Frames>; 2],
    workers: [Option<JoinHandle<Frames>>; 2],
    filters: [Option<(Response, Vec<f32>)>; 2],
}

impl Editor {
    pub(super) fn sound_page(&mut self, ui: &mut Ui, d: &mut Draft) {
        let osc = self.page == Page::Oscillators;
        let mut section = |ui: &mut Ui, i: usize| {
            let prefix = if osc { "osc" } else { "filter" };
            let key = |suffix: &str| format!("{prefix}{}.{suffix}", i + 1);
            let color = if i == 0 { AQUA } else { LILAC };
            let title = if osc { "OSCILLATOR" } else { "FILTER" };
            card(ui, &format!("{title}  0{}", i + 1), |ui| {
                if osc {
                    ui.horizontal_wrapped(|ui| {
                        self.control(ui, d, &key("table"), "Wavetable");
                        self.control(ui, d, &key("warp.mode"), "Warp mode");
                    });
                    let table = d.value(&key("table")).unwrap_or_default();
                    if let Some(recipe) = table.as_str().and_then(recipes::find) {
                        let x = d.plain(&key("pos")).unwrap_or_default() as f32;
                        self.frame(ui, i, recipe, x, color);
                        ui.colored_label(theme::TEXT_DIM, recipe.description);
                    }
                    self.control(ui, d, &key("unison"), "Unison");
                    ui.horizontal_wrapped(|ui| {
                        for (k, label) in [
                            ("pos", "Position"),
                            ("warp.amount", "Warp"),
                            ("level", "Level"),
                            ("detune", "Detune"),
                            ("curve", "Curve"),
                            ("spread", "Spread"),
                            ("blend", "Blend"),
                            ("random", "Random"),
                        ] {
                            self.control(ui, d, &key(k), label);
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        self.control(ui, d, &key("mode"), "Response");
                        self.control(ui, d, &key("cascade"), "Cascade");
                        self.control(ui, d, &key("negative"), "Negative feedback");
                    });
                    let settings = Response::read(d, i);
                    let cache = &mut self.sound.filters[i];
                    if cache
                        .as_ref()
                        .is_none_or(|(previous, _)| previous != &settings)
                    {
                        let curve = settings.curve();
                        *cache = Some((settings, curve));
                    }
                    if let Some((_, curve)) = cache {
                        plot(ui, curve, 202., color);
                    }
                    ui.colored_label(
                        theme::TEXT_DIM,
                        "20 Hz – 20 kHz   /   ±36 dB   /   small signal at 48 kHz",
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (k, label) in [
                            ("cutoff", "Cutoff"),
                            ("resonance", "Resonance"),
                            ("drive", "Drive"),
                            ("vowel", "Vowel"),
                        ] {
                            self.control(ui, d, &key(k), label);
                        }
                    });
                }
            });
        };
        if ui.available_width() >= 930. {
            ui.columns(2, |cols| {
                section(&mut cols[0], 0);
                section(&mut cols[1], 1);
            });
        } else {
            section(ui, 0);
            section(ui, 1);
        }
    }

    fn frame(
        &mut self,
        ui: &mut Ui,
        i: usize,
        recipe: &'static recipes::Recipe,
        x: f32,
        color: Color32,
    ) {
        let worker = &mut self.sound.workers[i];
        let cache = &mut self.sound.frames[i];
        if worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(job) = worker.take()
        {
            *cache = job.join().ok();
        }
        if let Some(frames) = cache.as_ref().filter(|f| f.name == recipe.name) {
            plot(ui, &frames.samples(x), 124., color);
        } else {
            if worker.is_none() {
                *worker = Some(std::thread::spawn(move || Frames::build(recipe)));
            }
            ui.add_sized(
                [ui.available_width(), 124.],
                egui::Label::new("Preparing table…"),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}
