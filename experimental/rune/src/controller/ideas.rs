//! Use the shipping, UI-independent planner and strict v1 recipe recognizer.
//! Never deserialize a file into an editable patch.
#[path = "../../../../apps/rizzdaw/src/coach/load.rs"]
mod load;
#[path = "../../../../apps/rizzdaw/src/coach/plan.rs"]
mod plan;

use super::DocumentController;
use anyhow::{Context, Error, Result, ensure};
use plan::Shape;
use rizz_core::{Document, TrackId};
use rizz_engine::mix::{Patch, validate_graph};
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

pub struct Preview {
    snapshot: Weak<Document>,
    track: TrackId,
    plans: plan::Proposals,
}

impl Preview {
    pub fn matches(&self, doc: &Arc<Document>, track: TrackId) -> bool {
        self.track == track && self.snapshot.ptr_eq(&Arc::downgrade(doc))
    }

    pub fn active(&self) -> usize {
        self.plans.active
    }

    pub fn choose(&mut self, index: usize) {
        if index < self.plans.choices.len() {
            self.plans.active = index;
        }
    }

    pub fn labels(&self) -> [&str; 3] {
        self.plans.choices.each_ref().map(|p| p.label.as_str())
    }

    pub fn summary(&self) -> &str {
        &self.plans.current().summary
    }

    pub fn plot(&self) -> (&'static str, Plot<'_>) {
        let current = self.plans.current();
        let patch = &current.patch;
        match current.shape {
            Shape::Fade => ("Volume fade", Plot::Curve(&patch.volume, -60., 0., "dB")),
            Shape::Pan => ("Pan offset", Plot::Curve(&patch.pan, -1., 1., "pan")),
            Shape::Filter => (
                "Low-pass sweep",
                Plot::Curve(&patch.cutoff, 300., 16000., "Hz"),
            ),
            Shape::Quieter => ("Volume offset", Plot::Curve(&patch.volume, -6., 0., "dB")),
            Shape::Duck => ("Maximum dip", Plot::Level(-patch.duck_db)),
            Shape::Send => ("Send level", Plot::Level(patch.send_db)),
        }
    }

    /// Publish a complete new sibling only; even a racing writer wins over us.
    pub fn save_recipe(&self, mut path: PathBuf) -> Result<()> {
        if path.extension().is_none() {
            path.set_extension("json");
        }
        ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json")),
            "Choose a new .json file"
        );
        let temp = path.with_file_name(format!(".idea-{}.tmp", TrackId::new()));
        let mut file = File::create_new(&temp)?;
        let result = (|| {
            file.write_all(self.plans.current().recipe.as_bytes())?;
            file.sync_all()?;
            drop(file);
            fs::hard_link(&temp, path)
                .context("Choose a new recipe filename on a volume supporting hard links")
        })();
        let _ = fs::remove_file(temp);
        result
    }
}

pub enum Plot<'a> {
    Curve(&'a [rizz_engine::mix::Point], f32, f32, &'static str),
    Level(f32),
}

impl DocumentController {
    pub fn idea_suggestions(&self, track: TrackId) -> Vec<String> {
        plan::suggestions(self.project(), track)
    }

    pub fn preview_idea(&self, track: TrackId, phrase: &str) -> Result<Preview> {
        ensure!(phrase.chars().count() <= 160, "Use a shorter phrase");
        let plans = plan::preview(self.project(), track, phrase).map_err(Error::msg)?;
        Ok(Preview {
            snapshot: Arc::downgrade(self.project()),
            track,
            plans,
        })
    }

    pub fn load_idea(&self, track: TrackId, path: &Path) -> Result<(String, Preview)> {
        let (phrase, plans) = load::load(path, self.project(), track).map_err(Error::msg)?;
        Ok((
            phrase,
            Preview {
                snapshot: Arc::downgrade(self.project()),
                track,
                plans,
            },
        ))
    }

    pub fn apply_idea(&mut self, selected: TrackId, preview: &Preview) -> Result<()> {
        let doc = self.project();
        ensure!(
            preview.matches(doc, selected),
            "Project or track changed · preview again"
        );
        ensure!(
            !self.history.in_gesture() && !self.plugin_changes_pending(),
            "Finish pending edits first"
        );
        ensure!(
            self.extensions.newer_schema.is_none(),
            "Newer project is read-only"
        );
        let mut tracks = doc.tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.id() == selected)
            .context("Missing track")?;
        rizz_engine::freeze::ensure_editable(track).map_err(Error::msg)?;
        let fields: Map<String, Value> =
            serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        let legacy = self.extensions.tracks.get(&selected);
        for map in std::iter::once(&fields).chain(legacy) {
            for key in ["locked", "org.rizzdaw.locked"] {
                ensure!(
                    map.get(key).is_none_or(|v| v.as_bool() == Some(false)),
                    "Track is locked"
                );
            }
        }
        ensure!(
            legacy.is_none_or(|m| m.keys().all(|k| fields.contains_key(k))),
            "Metadata outside undo snapshot · original preserved"
        );
        let patch: &Patch = &preview.plans.current().patch;
        *track = patch.apply(track).map_err(Error::msg)?.into();
        let next = doc.as_ref().clone().with_tracks(tracks);
        validate_graph(&next).map_err(Error::msg)?;
        self.audio.rebuild(&next)?;
        self.history.push("Apply Idea", next.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_engine::mix::Role;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn song() -> Result<(Folder, DocumentController, TrackId)> {
        let dir = Folder(std::env::temp_dir().join(format!("ideas-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let file = DocumentController::create(&dir.0.join("song.rizz"))?;
        let ctl = DocumentController::open(file, true)?;
        let id = ctl.project().tracks()[0].id();
        Ok((dir, ctl, id))
    }

    #[test]
    fn recipes_round_trip_without_editing_or_overwriting() -> Result<()> {
        let (dir, mut c, id) = song()?;
        let before = c.project().clone();
        let mut preview = c.preview_idea(id, "Fade in")?;
        preview.choose(2);
        let path = dir.0.join("fade.json");
        preview.save_recipe(path.clone())?;
        preview.choose(1);
        assert!(preview.save_recipe(path.clone()).is_err());
        let (_, loaded) = c.load_idea(id, &path)?;
        assert_eq!(loaded.active(), 2);
        fs::write(&path, fs::read_to_string(&path)?.replace("-60", "-58"))?;
        assert!(c.load_idea(id, &path).is_err());
        assert!(Arc::ptr_eq(&before, c.project()));
        c.apply_idea(id, &loaded)?;
        let p = crate::controller::routing::map_fields(
            &rizz_engine::mix::v2::Patch::read(c.project().track(id).unwrap())
                .map_err(Error::msg)?,
        );
        assert_eq!(p.volume[0].value, -60.);
        assert_eq!(p.volume[1].tick, 4 * rizz_core::time::TICKS_PER_BAR);
        assert!(c.preview_idea(id, "Quieter").is_err());
        assert!(c.undo()?);
        assert!(Arc::ptr_eq(&before, c.project()));
        Ok(())
    }

    #[test]
    fn changed_selection_snapshot_and_failed_swap_cannot_apply() -> Result<()> {
        let (_dir, mut c, id) = song()?;
        let bus = c.add_mix_bus(Role::Room)?;
        let preview = c.preview_idea(id, "Send to Room 1")?;
        assert!(c.apply_idea(bus, &preview).is_err());
        c.set_pan(id, 0.2)?;
        let before = c.project().clone();
        assert!(c.apply_idea(id, &preview).is_err());
        let ready = c.preview_idea(id, "Send to Room 1")?;
        c.audio.inject_fault(true);
        assert!(c.apply_idea(id, &ready).is_err());
        assert!(Arc::ptr_eq(&before, c.project()));
        Ok(())
    }
}
