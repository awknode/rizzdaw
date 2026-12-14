//! Live instruments are ordinary device slots. Only an explicit choice here can
//! authorize a locally scanned instrument for this instance of this project.
use super::{Studio, cursor};
use crate::{Session, instrument::candidates};
use egui::Ui;
use rizz_core::{
    DeviceId, DeviceKind, PluginInstanceId, Track, TrackId,
    edit::{DeviceTarget, EditCommand},
};
use rizz_ui::model::{ModelAction, UiModel};

fn selected(s: &Session) -> Option<&Track> {
    let selection = s.selection();
    let id = match selection.clips.as_slice() {
        [clip] => s.doc().find_clip(*clip).map(|(t, _)| s.doc().tracks[t].id),
        [] => selection.track,
        _ => None,
    }?;
    s.document()
        .tracks()
        .iter()
        .find(|t| t.id() == id)
        .map(AsRef::as_ref)
}

#[cfg(test)]
#[path = "../../../../crates/rizz-plugin-clap/tests/common/mod.rs"]
mod fixture;

#[cfg(test)]
#[test]
fn live_assignment_round_trip_requires_fresh_approval() {
    use crate::{AppOptions, AppPaths};
    use rizz_core::Rgb;
    use rizz_plugin::{CacheEntry, EntryStatus, FileKey, ScanCache};
    use rizz_ui::model::Selection;
    use rizzdaw_cli::Staging;
    let fixture = fixture::plugin_path(fixture::Variant::Instrument);
    let root = Staging::new(&std::env::temp_dir()).unwrap();
    let mut s = Session::new(&AppOptions {
        paths: Some(AppPaths::under(root.path())),
        null_audio: true,
        ..Default::default()
    })
    .unwrap();
    let path = std::path::Path::new(&fixture).canonicalize().unwrap();
    let plugins = rizz_plugin_clap::scan_one(&path).unwrap();
    let id = plugins[0].id.clone();
    let mut cache = ScanCache::new();
    cache.upsert(CacheEntry {
        key: FileKey::from_file(&path).unwrap(),
        status: EntryStatus::Ok { plugins },
    });
    s.plugins.host.adopt_cache(cache);
    let track = TrackId::new();
    s.apply(ModelAction::Edit(EditCommand::AddTrack {
        id: track,
        name: "Keys".into(),
        color: Rgb { r: 3, g: 42, b: 76 },
        index: None,
    }))
    .unwrap();
    s.apply(ModelAction::Select(Selection {
        track: Some(track),
        ..Default::default()
    }))
    .unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.busy() {
        assert!(std::time::Instant::now() < until);
        s.tick().unwrap();
    }
    insert(&mut s, track, &id, "Fixture").unwrap();
    let (instance, _, _) = assigned(&s, selected(&s).unwrap()).unwrap();
    assert!(!s.host().is_missing(instance));
    let params = s.host().generic_params(instance).unwrap();
    let p = params.iter().find(|p| p.info.id == 73).unwrap();
    let value = p.info.min + (p.info.max - p.info.min) * 0.25;
    s.write_parameter_step(instance, 240, p.info.id, Some(value))
        .unwrap();
    s.apply(ModelAction::Undo).unwrap();
    assert!(s.parameter_steps(instance).unwrap().is_empty());
    s.apply(ModelAction::Redo).unwrap();
    let project = root.path().join("live.rizz");
    s.save_as(&project).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while s.is_saving() {
        assert!(std::time::Instant::now() < deadline);
        s.tick().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    s.open(&project).unwrap();
    assert!(!s.host().instrument_authorized(instance, &id));
    // Reopening reuses the project UUIDs. Let the old processor retire before
    // checking the placeholder for the newly opened project.
    while s.busy() {
        assert!(std::time::Instant::now() < deadline);
        s.tick().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(
        s.parameter_steps(instance).unwrap(),
        vec![(240, p.info.id, value)]
    );
    assert!(s.host().is_missing(instance));
    s.plugins.host.authorize_instrument(instance, &id).unwrap();
    s.retry_plugin_restore(instance).unwrap();
    assert!(!s.host().is_missing(instance));
}

fn assigned(s: &Session, track: &Track) -> Option<(PluginInstanceId, String, String)> {
    track.devices().iter().find_map(|slot| {
        let DeviceKind::Clap {
            instance,
            plugin_id,
            plugin_name,
            ..
        } = slot.kind()
        else {
            return None;
        };
        candidates(s.host().cache())
            .any(|(_, p)| p.id == *plugin_id)
            .then(|| (*instance, plugin_id.clone(), plugin_name.clone()))
    })
}

fn insert(s: &mut Session, track: TrackId, id: &str, name: &str) -> Result<(), String> {
    let target = selected(s)
        .filter(|t| t.id() == track)
        .ok_or("Select one track")?;
    rizz_engine::freeze::ensure_editable(target)?;
    if s.read_only() || s.busy() || assigned(s, target).is_some() {
        return Err("Finish editing and select a track without a live instrument".into());
    }
    let instance = PluginInstanceId::new();
    s.plugins
        .host
        .authorize_instrument(instance, id)
        .map_err(|e| e.to_string())?;
    s.apply(ModelAction::Edit(EditCommand::AddDevice {
        target: DeviceTarget::Track(track),
        index: 0,
        id: DeviceId::new(),
        kind: DeviceKind::Clap {
            instance,
            plugin_id: id.to_owned(),
            plugin_name: name.to_owned(),
            state: None,
        },
    }))?;
    Ok(())
}

impl Studio {
    pub(super) fn monitor_keys(&mut self, s: &Session) -> Result<(), String> {
        if self.comparison {
            self.pending_audio = Some(super::LocalAudio::Monitor);
            return Ok(());
        }
        if let Some(slot) = selected(s).and_then(|t| t.devices().first())
            && let DeviceKind::Clap { instance, .. } = slot.kind()
            && slot.enabled()
            && s.host().is_instrument(*instance)
        {
            self.midi.use_instrument();
            self.instrument_monitor = Some((*instance, [0; 128]));
            return Ok(());
        }
        self.midi.open_monitor()
    }

    pub(super) fn monitor_instrument(&mut self, s: &Session) {
        let Some((id, last)) = self.instrument_monitor.as_mut() else {
            return;
        };
        let valid = selected(s)
            .and_then(|t| t.devices().first())
            .is_some_and(|d| {
                d.enabled() && matches!(d.kind(), DeviceKind::Clap{instance,..} if instance==id)
            });
        if valid
            && s.host().is_instrument(*id)
            && let Some(keys) = self.midi.plugin_keys()
        {
            for (key, &velocity) in keys.iter().enumerate() {
                if last[key] != velocity {
                    let _ = s.host().instrument_note(*id, key as u8, velocity);
                }
            }
            *last = keys;
        } else {
            s.host().instrument_panic(*id);
            self.instrument_monitor = None;
            self.midi.close_monitor();
        }
    }

    pub(super) fn live_menu(&mut self, ui: &mut Ui, s: &mut Session) {
        ui.set_max_width(365.);
        let Some(track) = selected(s) else {
            ui.label("Select one track or open a MIDI clip first.");
            return;
        };
        let target = track.id();
        ui.strong(format!("Instrument · {}", track.name()));
        if s.host().scan_running() {
            ui.label("Scanning plugins…");
            return;
        }
        if let Some((instance, id, name)) = assigned(s, track) {
            ui.label(name);
            if s.host().is_missing(instance) {
                ui.label("Enable only if you trust this project and the installed plugin. It runs inside RizzDAW.");
                if let Some((key, _)) = candidates(s.host().cache()).find(|(_, p)| p.id == id) {
                    ui.weak(key.path.display().to_string());
                }
                if ui.button("Enable for this session").clicked() {
                    let result = s
                        .plugins
                        .host
                        .authorize_instrument(instance, &id)
                        .map_err(|e| e.to_string())
                        .and_then(|()| s.retry_plugin_restore(instance));
                    self.status = result.map_or_else(|e| e, |()| "Live instrument enabled".into());
                    ui.close();
                }
            } else {
                ui.label("Play the arrangement to hear this instrument. Draft preview uses the built-in voice.");
                if ui.button("Release all keys").clicked() {
                    s.host().instrument_panic(instance);
                }
                ui.separator();
                if let Err(e) = automation(ui, s, instance) {
                    ui.label(e);
                }
            }
            return;
        }
        ui.label("Use one instrument for the MIDI clips on this track. Choose only plugins you trust: live instruments run inside RizzDAW.");
        ui.separator();
        let mut choice = None;
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                let mut count = 0;
                for (key, p) in candidates(s.host().cache()).filter(|(_, p)| {
                    p.audio_ports
                        .as_ref()
                        .is_some_and(|a| a.outputs.as_slice() == [2])
                }) {
                    count += 1;
                    let suffix = if p.id.starts_with("vst3:") {" · VST3"} else {""};
                    if ui
                        .button(format!("Load {} · {}{suffix}", p.name, p.vendor))
                        .on_hover_text(format!("{}\n{}", p.id, key.path.display()))
                        .clicked()
                    {
                        choice = Some((p.id.clone(), p.name.clone()));
                    }
                }
                if count == 0 {
                    ui.label("No stereo CLAP or VST3 instruments found. Scan a plugin folder in Settings.");
                }
            });
        if let Some((id, name)) = choice {
            self.status = insert(s, target, &id, &name)
                .map_or_else(|e| e, |()| format!("Live instrument · {name}"));
            ui.close();
        }
    }
}

fn automation(ui: &mut Ui, s: &mut Session, instance: PluginInstanceId) -> Result<(), String> {
    let tick = cursor(s);
    let steps = s.parameter_steps(instance)?;
    let ids = s.host().instrument_automation_ids(instance);
    ui.strong(format!("Parameter steps · tick {tick}"));
    ui.label("Set the value in Plugins, then write it at the playhead.");
    let params = s
        .host()
        .generic_params(instance)
        .map_err(|e| e.to_string())?;
    let mut edit = None;
    egui::ScrollArea::vertical()
        .max_height(230.)
        .show(ui, |ui| {
            for p in params
                .iter()
                .filter(|p| ids.contains(&p.info.id) && !p.info.is_stepped)
            {
                let id = p.info.id;
                if let Some(value) = p.value {
                    ui.push_id(id, |ui| {
                        if ui
                            .button(format!("Write {} · {value:.3}", p.info.name))
                            .clicked()
                        {
                            edit = Some((tick, id, Some(value)));
                        }
                    });
                }
            }
            if !steps.is_empty() {
                ui.separator();
            }
            for &(at, id, value) in &steps {
                let name = params
                    .iter()
                    .find(|p| p.info.id == id)
                    .map_or("Unknown", |p| p.info.name.as_str());
                ui.horizontal(|ui| {
                    if ui.small_button("Remove").clicked() {
                        edit = Some((at, id, None));
                    }
                    ui.label(format!("{at} · {name} · {value:.3}"));
                });
            }
        });
    if let Some((at, id, value)) = edit {
        s.write_parameter_step(instance, at, id, value)?;
    }
    Ok(())
}
