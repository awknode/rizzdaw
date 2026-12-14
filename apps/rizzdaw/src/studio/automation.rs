//! Transient CLAP print editor. Opening a project or a menu never loads a plugin.
use super::{Studio, print};
use crate::{
    Session,
    instrument::{self, Change, Job, Parameter},
};
use egui::{Button, ComboBox, Label, Slider, Ui};
use rizz_core::{
    plugin_api::PluginDescriptor,
    time::{PPQ, TICKS_PER_BAR},
};
use rizz_plugin::FileKey;
use rizz_ui::theme;
use serde_json::Value;
use std::thread::{self, JoinHandle};

pub(super) type Worker = JoinHandle<Result<Vec<Parameter>, String>>;

pub(super) struct Editor {
    key: FileKey,
    id: String,
    title: String,
    patch: Option<Value>,
    revision: u64,
    params: Vec<Parameter>,
    selected: usize,
    levels: Vec<f64>,
}

impl Studio {
    pub(super) fn discover(
        &mut self,
        session: &Session,
        key: &FileKey,
        plugin: &PluginDescriptor,
        patch: Option<&print::Patch<'_>>,
    ) -> Result<(), String> {
        if !self.clap_available(session) || self.discovery.is_some() || self.automation.is_some() {
            return Err("Parameter discovery unavailable".into());
        }
        if self.midi.notes().is_empty() {
            return Err("Add notes to the piano roll first".into());
        }
        let state = patch.map(|p| p.bytes(key, &plugin.id)).transpose()?;
        let saved = if state.is_some() {
            Some(
                session
                    .studio_data()
                    .and_then(|v| v.get(print::PATCH))
                    .ok_or("Saved patch unavailable")?
                    .clone(),
            )
        } else {
            None
        };
        let job = Job {
            key: key.clone(),
            id: plugin.id.clone(),
            notes: vec![],
            ticks: 0,
            bpm: 0.,
            rate: 0,
        };
        let folder = session.paths.local.join("Prints");
        let worker = thread::Builder::new()
            .name("studio-parameters".into())
            .spawn(move || {
                std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                job.parameters(&folder, state.as_deref())
            })
            .map_err(|e| e.to_string())?;
        self.stop();
        self.discovery = Some(worker);
        self.automation = Some(Editor {
            key: key.clone(),
            id: plugin.id.clone(),
            title: format!("{} · {}", plugin.name, plugin.vendor),
            patch: saved,
            revision: self.midi.revision(),
            params: vec![],
            selected: 0,
            levels: vec![],
        });
        Ok(())
    }

    pub(super) fn poll_parameters(&mut self, session: &Session) {
        if self
            .automation
            .as_ref()
            .is_some_and(|editor| !editor.current(self, session))
        {
            self.automation = None;
            self.status = "Instrument, patch or notes changed · Discover parameters again".into();
        }
        // Cancel closes immediately. Keep the single worker slot until the
        // bounded child exits, and never reuse a cancelled result.
        if self.discovery.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.discovery.take()
            && let Some(editor) = &mut self.automation
        {
            match worker
                .join()
                .unwrap_or_else(|_| Err("Parameter worker failed".into()))
            {
                Ok(params) => {
                    if let Some(first) = params.first() {
                        editor.levels.push(first.current);
                    }
                    editor.params = params;
                }
                Err(e) => {
                    self.automation = None;
                    self.status = format!("Could not discover parameters: {e}");
                }
            }
        }
    }

    pub(super) fn parameter_editor(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(mut editor) = self.automation.take() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::unique("clap_print_steps")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 50.).clamp(280., 550.));
            ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
            ui.heading("Instrument · Print automation");
            let patch = if editor.patch.is_some() { "Saved patch" } else { "Default patch" };
            ui.add(Label::new(format!("{patch} · {}", editor.title)).truncate())
                .on_hover_text(format!("{}\n{}", editor.id, editor.key.path.display()));
            ui.separator();
            if self.discovery.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.label("Finding continuous parameters…"); });
            } else if editor.params.is_empty() {
                ui.label("No continuous automatable parameters found. You can still print from the instrument menu.");
            } else {
                editor.controls(ui, self.midi.length_ticks());
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() { ui.close(); }
                ui.add_enabled(!editor.levels.is_empty(), Button::new("Print with automation").fill(theme::ACCENT_A)).clicked()
            }).inner
        });
        if modal.inner {
            if let Err(e) = editor
                .mode(self, session)
                .and_then(|mode| self.print_clap(session, &editor.key, &editor.id, mode))
            {
                self.status = e;
            }
        } else if !modal.should_close() {
            self.automation = Some(editor);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
}

impl Editor {
    fn current(&self, studio: &Studio, session: &Session) -> bool {
        studio.clap_available(session)
            && studio.midi.revision() == self.revision
            && self.patch.as_ref().is_none_or(|p| {
                session
                    .studio_data()
                    .and_then(|data| data.get(print::PATCH))
                    == Some(p)
            })
            && instrument::candidates(session.host().cache())
                .any(|(k, p)| *k == self.key && p.id == self.id)
    }

    fn mode(&self, studio: &Studio, session: &Session) -> Result<print::Mode, String> {
        if !self.current(studio, session) || self.levels.is_empty() {
            return Err("Selection changed · Discover parameters again".into());
        }
        let state = if self.patch.is_some() {
            Some(
                print::Patch::saved(session.studio_data())?
                    .ok_or("Saved patch unavailable")?
                    .bytes(&self.key, &self.id)?,
            )
        } else {
            None
        };
        let param = self.params.get(self.selected).ok_or("Choose a parameter")?;
        let step = studio.midi.length_ticks() / self.levels.len() as u32;
        let steps: Vec<Change> = self
            .levels
            .iter()
            .enumerate()
            .map(|(i, &level)| (step * i as u32, param.id, level))
            .collect();
        Ok(print::Mode::Automated(state, steps))
    }

    fn controls(&mut self, ui: &mut Ui, ticks: u32) {
        let params = &self.params;
        if ComboBox::from_label("Parameter")
            .width(ui.available_width() - 100.)
            .truncate()
            .show_index(ui, &mut self.selected, params.len(), |i| {
                format!("#{} · {}", params[i].id, params[i].name)
            })
            .changed()
        {
            self.levels.fill(params[self.selected].current);
        }
        let param = &params[self.selected];
        ui.horizontal_wrapped(|ui| {
            ui.label("Equal steps");
            for count in [1, 2, 4, 8, 16] {
                let len = self.levels.len();
                if ui
                    .selectable_label(count == len, count.to_string())
                    .clicked()
                {
                    self.levels = (0..count).map(|i| self.levels[i * len / count]).collect();
                }
            }
            if ui
                .button(format!("Reset to {:.1}%", param.current * 100.))
                .clicked()
            {
                self.levels.fill(param.current);
            }
        });
        ui.label("Each value holds until the next step. Changing parameter resets all steps.");
        let step = ticks / self.levels.len() as u32;
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 340.).clamp(64., 280.))
            .show(ui, |ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 260.).max(100.);
                for (i, level) in self.levels.iter_mut().enumerate() {
                    let mut percent = *level * 100.;
                    let time = position(i as u32 * step);
                    if ui
                        .add(
                            Slider::new(&mut percent, 0.0..=100.)
                                .suffix("%")
                                .fixed_decimals(1)
                                .text(time),
                        )
                        .changed()
                    {
                        *level = percent / 100.;
                    }
                }
            });
        ui.colored_label(
            theme::TEXT_DIM,
            "Adds a stereo track at the cursor. Steps apply only to this print.",
        );
    }
}

fn position(tick: u32) -> String {
    let tick = i64::from(tick);
    let bar = tick / TICKS_PER_BAR + 1;
    let beat = tick % TICKS_PER_BAR / PPQ + 1;
    let part = match tick % PPQ * 4 / PPQ {
        1 => " + ¼",
        2 => " + ½",
        3 => " + ¾",
        _ => "",
    };
    format!("Bar {bar} · Beat {beat}{part}")
}

#[test]
fn discovered_steps_use_selected_id_and_reject_stale_notes_or_patch() {
    use crate::{AppOptions, AppPaths, studio::Tab};
    use egui_kittest::{Harness, kittest::Queryable};
    use rizz_plugin::{CacheEntry, EntryStatus, ScanCache};
    use serde_json::json;

    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let mut session = Session::new(&AppOptions {
        paths: Some(AppPaths::under(dir.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let key = FileKey {
        path: dir.path().join("pulse.clap"),
        size: 12,
        mtime_ns: 34,
    };
    let id = "org.rizzdaw.test-pulse";
    let plugin = serde_json::from_value(json!({
        "format":"clap", "id":id, "name":"Pulse", "vendor":"Test", "version":"1",
        "path":key.path, "features":["instrument"], "is_instrument":true, "is_effect":false,
        "audio_ports":{"inputs":[], "outputs":[2]}
    }))
    .unwrap();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: key.clone(),
        status: EntryStatus::Ok {
            plugins: vec![plugin],
        },
    });
    session.plugins.host.adopt_cache(cache);
    let mut studio = Studio::default();
    studio.poll(&mut session);
    studio.switch(Some(Tab::Midi));
    let mut notes = studio.midi.save();
    notes["bars"] = json!(1);
    notes["notes"] = json!([{"start":0,"duration":3840,"key":60,"velocity":127}]);
    studio.midi.restore(&notes).unwrap();
    let patch =
        json!({"id":id,"path":key.path,"size":12,"mtime_ns":34,"version":1,"hex":"525a503140"});
    studio
        .update_patch(&mut session, Some(patch.clone()))
        .unwrap();
    studio.automation = Some(Editor {
        key,
        id: id.into(),
        title: "Pulse".into(),
        patch: Some(patch),
        revision: studio.midi.revision(),
        params: vec![],
        selected: 0,
        levels: vec![],
    });
    // The native fixture runs in the instrument_print integration test. Feed
    // this editor an isolated worker result without invoking the test binary.
    studio.discovery = Some(thread::spawn(|| {
        Ok(vec![
            Parameter {
                id: 20,
                name: "Pan".into(),
                min: -1.,
                max: 1.,
                current: 0.25,
            },
            Parameter {
                id: 73,
                name: "Level".into(),
                min: 0.,
                max: 128.,
                current: 0.5,
            },
        ])
    }));
    let mut h = Harness::builder()
        .with_context_setup(theme::install)
        .with_size(egui::vec2(1280., 720.))
        .build_ui_state(
            |ui, (studio, session): &mut (Studio, Session)| {
                studio.poll(session);
                studio.ui(ui, session);
            },
            (studio, session),
        );
    h.run_steps(5);
    h.get_by_label("4").click();
    h.run_steps(4);
    h.get_by_label("Parameter").click();
    h.run_steps(4);
    h.get_by_label("#73 · Level").click();
    h.run_steps(4);
    h.get_by_label("Reset to 50.0%");
    // Slider and numeric spin button share the same musical time label.
    h.query_all_by_label("Bar 1 · Beat 2")
        .next()
        .unwrap()
        .set_value_accesskit(75.);
    h.run_steps(3);
    assert!(h.get_by_label("Print with automation").rect().bottom() < 720.);
    let (studio, session) = h.state_mut();
    let mut editor = studio.automation.take().unwrap();
    assert!(studio.printing.is_none());
    let print::Mode::Automated(Some(bytes), steps) = editor.mode(studio, session).unwrap() else {
        panic!()
    };
    assert_eq!(bytes, b"RZP1\x40");
    assert_eq!(
        steps,
        [
            (0, 73, 0.5),
            (960, 73, 0.75),
            (1920, 73, 0.5),
            (2880, 73, 0.5)
        ]
    );
    studio.update_patch(session, None).unwrap();
    assert!(editor.mode(studio, session).is_err());
    editor.patch = None;
    assert!(matches!(
        editor.mode(studio, session),
        Ok(print::Mode::Automated(None, _))
    ));
    studio.automation = Some(editor);
    studio.midi.restore(&notes).unwrap();
    studio.poll(session);
    assert!(studio.automation.is_none() && studio.printing.is_none());
}
