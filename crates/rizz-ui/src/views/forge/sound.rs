use super::*;
use crate::vm::forge::analysis::{EnvelopeShape, Frames, Response};
use rizz_dsp::forge::recipes;
use std::thread::JoinHandle;

#[derive(Default)]
pub(super) struct Cache {
    pub(super) frames: [Option<Frames>; 2],
    workers: [Option<JoinHandle<Frames>>; 2],
    pub(super) filters: [Option<(Response, Vec<f32>)>; 2],
    pub(super) envelopes: [Option<(EnvelopeShape, Vec<f32>)>; 3],
}

impl Editor {
    pub(super) fn sound_page(&mut self, ui: &mut Ui, d: &mut Draft) {
        let osc = self.page == Page::Oscillators;
        let mut section = |ui: &mut Ui, i: usize| {
            let number = i + 1;
            let prefix = if osc { "osc" } else { "filter" };
            let key = |suffix: &str| format!("{prefix}{number}.{suffix}");
            let color = if i == 0 { AQUA } else { LILAC };
            let title = if osc { "OSCILLATOR" } else { "FILTER" };
            card(ui, &format!("{title}  0{number}"), |ui| {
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
                    self.filter_plot(ui, d, number, 202., color);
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
        if osc {
            card(ui, "VOICE  /  ROUTING", |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.control(ui, d, "mode", "Voice mode");
                    self.control(ui, d, "polyphony", "Polyphony");
                    self.control(ui, d, "routing", "Filter routing");
                    self.control(ui, d, "glide.trigger", "Glide trigger");
                    self.control(ui, d, "glide.type", "Glide type");
                    self.control_sized(ui, d, "glide.time", "Glide time", 48.);
                });
            });
        }
    }

    pub(super) fn filter_plot(
        &mut self,
        ui: &mut Ui,
        d: &Draft,
        number: usize,
        height: f32,
        color: Color32,
    ) {
        let i = number - 1;
        let settings = Response::read(d, number);
        let cache = &mut self.sound.filters[i];
        if cache
            .as_ref()
            .is_none_or(|(previous, _)| previous != &settings)
        {
            let curve = settings.curve();
            *cache = Some((settings, curve));
        }
        if let Some((_, curve)) = cache {
            describe(
                plot(ui, curve, height, color),
                &format!("Filter {number} frequency response"),
                "Small-signal frequency response from the canonical Forge filter processor at 48 kHz.",
            );
        }
    }

    pub(super) fn envelope_plot(
        &mut self,
        ui: &mut Ui,
        d: &Draft,
        number: usize,
        height: f32,
        color: Color32,
    ) {
        let i = number - 1;
        let settings = EnvelopeShape::read(d, number);
        let cache = &mut self.sound.envelopes[i];
        if cache
            .as_ref()
            .is_none_or(|(previous, _)| previous != &settings)
        {
            let samples = settings.samples(192);
            *cache = Some((settings, samples));
        }
        if let Some((_, samples)) = cache {
            let response = plot_positive(ui, samples, height, color);
            describe(
                response,
                &format!("Envelope {number} preview"),
                "Gate-on, hold and release preview rendered through the canonical Forge envelope processor.",
            );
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
            describe(
                plot(ui, &frames.samples(x), 84., color),
                &format!("Oscillator {} waveform preview", i + 1),
                recipe.description,
            );
        } else {
            if worker.is_none() {
                *worker = Some(std::thread::spawn(move || Frames::build(recipe)));
            }
            ui.add_sized(
                [ui.available_width(), 84.],
                egui::Label::new("Preparing table…"),
            );
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

#[cfg(test)]
#[test]
fn filter_panels_follow_their_own_mode_and_cutoff() {
    use crate::vm::forge::Target;
    use rizz_core::{DeviceId, TrackId};

    let draft = Draft::new(
        Target {
            track: TrackId::new(),
            slot: DeviceId::new(),
            revision: 1,
        },
        json!({"version":1,"set":{"filter1.mode":"low","filter1.cutoff":0.5,
                                  "filter2.mode":"high","filter2.cutoff":0.25}}),
    )
    .unwrap();
    let editor = Editor {
        page: Page::Filter,
        ..Editor::default()
    };
    let mut h = egui_kittest::Harness::builder()
        .with_size(vec2(1280., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, (e, d): &mut (Editor, Draft)| e.sound_page(ui, d),
            (editor, draft),
        );
    let curve = |e: &Editor, i: usize| e.sound.filters[i].as_ref().unwrap().1.clone();
    h.run_steps(2);
    let low = curve(&h.state().0, 0);
    let high = curve(&h.state().0, 1);
    assert!(low[0] > low[127] && high[0] < high[127]);
    h.state_mut().1.set_plain("filter1.cutoff", 4000.).unwrap();
    h.run_steps(2);
    let moved = curve(&h.state().0, 0);
    assert_ne!(moved, low);
    assert_eq!(curve(&h.state().0, 1), high);
    h.state_mut().1.set_plain("filter2.cutoff", 900.).unwrap();
    h.run_steps(2);
    assert_eq!(curve(&h.state().0, 0), moved);
    assert_ne!(curve(&h.state().0, 1), high);
}
