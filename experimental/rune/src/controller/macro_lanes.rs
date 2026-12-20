//! Rack macro lanes. The same generation-bound snapshot rules as effect
//! automation apply: resolve the owner again at commit time and never let a
//! stale pass or drag overwrite a concurrent edit.

use std::sync::Arc;

use anyhow::{Context, Error, Result, ensure};
use rizz_core::{Document, Passthrough, TrackId};
use rizz_engine::{
    automation::Point,
    mix::MusicRack,
    rack::macro_lanes::{self, Lane, Lanes},
};
use serde_json::{Map, Value};

use super::DocumentController;

fn unlocked(data: &Passthrough, legacy: Option<&Map<String, Value>>) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        for key in ["locked", "org.rizzdaw.locked"] {
            ensure!(
                map.get(key).is_none_or(|v| v.as_bool() == Some(false)),
                "Rack macro automation is locked"
            );
        }
    }
    Ok(())
}

fn target(index: usize) -> Result<String> {
    ensure!((1..=8).contains(&index), "Select macro M1 through M8");
    Ok(format!("rack.macro.{index}"))
}

fn valid_point(point: &Point) -> bool {
    point.tick >= 0 && (0.0..=1.).contains(&point.value)
}

struct Resolved {
    lane: Lane,
}

impl DocumentController {
    /// Read the validated rack recipe for presentation. Edit operations make
    /// their own stricter editability checks at commit time.
    pub fn music_rack(&self, track: TrackId) -> Result<Option<MusicRack>> {
        let track = self
            .project()
            .track(track)
            .context("Track no longer exists")?;
        MusicRack::read(track).map_err(Error::msg)
    }

    /// Read every validated macro lane on this track. Unsupported or malformed
    /// data is reported rather than rewritten.
    pub fn rack_macro_lanes(&self, track: TrackId) -> Result<Lanes> {
        let track = self
            .project()
            .track(track)
            .context("Track no longer exists")?;
        Lanes::read(track).map_err(Error::msg)
    }

    fn resolve_macro_lane(&self, id: TrackId, index: usize) -> Result<Resolved> {
        ensure!(
            self.extensions().newer_schema.is_none(),
            "Newer project is read-only"
        );
        let target = target(index)?;
        let doc = self.project();
        let track = doc.track(id).context("Track no longer exists")?;
        rizz_engine::freeze::ensure_editable(track).map_err(Error::msg)?;
        unlocked(track.passthrough(), self.extensions().tracks.get(&id))?;
        if let Some(raw) = self.extensions().tracks.get(&id) {
            let fields: Value =
                serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
            ensure!(
                raw.keys().all(|k| fields.get(k).is_some()),
                "Metadata outside undo snapshot · original preserved"
            );
        }
        let rack = MusicRack::read(track)
            .map_err(Error::msg)?
            .context("Apply a rack first")?;
        rack.check_track(track).map_err(Error::msg)?;
        let lanes = Lanes::read(track).map_err(Error::msg)?;
        let lane = lanes
            .lanes
            .into_iter()
            .find(|lane| lane.target == target)
            .unwrap_or(Lane {
                target,
                points: vec![],
            });
        Ok(Resolved { lane })
    }

    /// The selected macro lane, or an empty local lane when the control is not
    /// automated yet. Empty lanes are never written to the passthrough.
    pub fn rack_macro_lane(&self, track: TrackId, index: usize) -> Result<Lane> {
        Ok(self.resolve_macro_lane(track, index)?.lane)
    }

    /// Insert, move/reshape or delete one point. `old` must still match exactly;
    /// coincident ticks replace. The commit is one undoable document edit.
    pub fn edit_rack_macro_lane(
        &mut self,
        track: TrackId,
        index: usize,
        old: Option<Point>,
        new: Option<Point>,
    ) -> Result<()> {
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let Resolved { mut lane, .. } = self.resolve_macro_lane(track, index)?;
        let before = lane.points.clone();
        if let Some(point) = old {
            let i = lane
                .points
                .iter()
                .position(|p| *p == point)
                .context("Point changed · select again")?;
            lane.points.remove(i);
        }
        if let Some(point) = new {
            ensure!(valid_point(&point), "Invalid macro automation point");
            lane.put(point).map_err(Error::msg)?;
        }
        if lane.points == before {
            return self.audio.ensure_ready();
        }
        self.store_macro_lane(track, lane, "Edit rack macro automation")
    }

    /// Replace a complete lane in one undoable edit. This entry point is for
    /// racks whose data can change without regenerating a Forge print; Forge
    /// callers go through the verified reprint edit instead.
    pub fn replace_macro_points(
        &mut self,
        snapshot: &Arc<Document>,
        track: TrackId,
        index: usize,
        points: Vec<Point>,
    ) -> Result<()> {
        ensure!(
            Arc::ptr_eq(snapshot, self.project()),
            "Project changed · select again"
        );
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let current = self
            .project()
            .track(track)
            .context("Track no longer exists")?;
        ensure!(
            !super::forge::has_forge(current),
            "Forge macro automation requires a verified reprint"
        );
        let Some(next) = self.macro_lane_replacement_document(track, index, points)? else {
            return self.audio.ensure_ready();
        };
        self.audio.rebuild(&next)?;
        self.retire_empty_macro_mirror(track, &next);
        self.history
            .push("Edit macro automation range", next.into());
        Ok(())
    }

    pub(super) fn macro_lane_replacement_document(
        &self,
        track: TrackId,
        index: usize,
        points: Vec<Point>,
    ) -> Result<Option<Document>> {
        let Resolved { mut lane, .. } = self.resolve_macro_lane(track, index)?;
        if points == lane.points {
            return Ok(None);
        }
        ensure!(
            points.len() <= rizz_engine::automation::MAX_POINTS
                && points.windows(2).all(|pair| pair[0].tick < pair[1].tick)
                && points.iter().all(valid_point),
            "Invalid macro automation range"
        );
        lane.points = points;
        self.macro_lane_document(track, lane)
    }

    pub(super) fn macro_lane_edit_document(
        &self,
        track: TrackId,
        index: usize,
        old: Option<Point>,
        new: Option<Point>,
    ) -> Result<Option<Document>> {
        let Resolved { mut lane, .. } = self.resolve_macro_lane(track, index)?;
        let before = lane.points.clone();
        if let Some(point) = old {
            let i = lane
                .points
                .iter()
                .position(|p| *p == point)
                .context("Point changed · select again")?;
            lane.points.remove(i);
        }
        if let Some(point) = new {
            ensure!(valid_point(&point), "Invalid macro automation point");
            lane.put(point).map_err(Error::msg)?;
        }
        if lane.points == before {
            return Ok(None);
        }
        self.macro_lane_document(track, lane)
    }

    /// Delete the whole lane in one undoable edit. An already absent lane is a
    /// validated no-op, matching the other controller edit entry points.
    pub fn clear_rack_macro_lane(&mut self, track: TrackId, index: usize) -> Result<()> {
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let Resolved { mut lane, .. } = self.resolve_macro_lane(track, index)?;
        if lane.points.is_empty() {
            return self.audio.ensure_ready();
        }
        lane.points.clear();
        self.store_macro_lane(track, lane, "Delete rack macro lane")
    }

    /// Renew the engine's short macro monitor lease without editing the rack's
    /// stored manual value. The plan ignores targets with no compiled lane.
    pub fn monitor_rack_macro(&self, track: TrackId, target: &str, value: Option<f64>) {
        self.audio
            .plan
            .preview_macro(track, target, value.map(|v| v as f32));
    }

    /// Commit a completed write pass as exactly one document edit. The lane
    /// arrives already merged by `rizz_engine::rack::macro_lanes::capture`:
    /// guard points and curved-segment refusals are decided inside the shared
    /// pass, never here. The snapshot must still be current, so undo, offline
    /// edits or a project change cancel rather than overwrite concurrent work.
    pub fn commit_rack_macro_pass(
        &mut self,
        snapshot: &Arc<Document>,
        track: TrackId,
        merged: &Lane,
    ) -> Result<()> {
        ensure!(
            Arc::ptr_eq(snapshot, self.project()),
            "Project changed during macro automation pass"
        );
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let index = macro_lanes::index(&merged.target).map_err(Error::msg)? + 1;
        let Resolved { lane, .. } = self.resolve_macro_lane(track, index)?;
        ensure!(
            lane.target == merged.target && !lane.points.is_empty(),
            "Create a macro automation lane first"
        );
        ensure!(
            merged.points.windows(2).all(|w| w[0].tick < w[1].tick)
                && merged.points.iter().all(valid_point),
            "Invalid macro automation pass"
        );
        if *merged == lane {
            return self.audio.ensure_ready();
        }
        self.store_macro_lane(track, merged.clone(), "Record rack macro automation")
    }

    pub(super) fn retire_empty_macro_mirror(&mut self, id: TrackId, doc: &Document) {
        let empty = doc
            .track(id)
            .is_some_and(|track| Lanes::read(track).is_ok_and(|lanes| lanes.lanes.is_empty()));
        if empty && let Some(fields) = self.extensions.tracks.get_mut(&id) {
            fields.remove(macro_lanes::KEY);
        }
    }

    fn macro_lane_document(&self, id: TrackId, lane: Lane) -> Result<Option<Document>> {
        let mut tracks = self.project().tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|track| track.id() == id)
            .context("Missing rack track")?;
        let mut lanes = Lanes::read(track).map_err(Error::msg)?;
        if let Some(i) = lanes.lanes.iter().position(|l| l.target == lane.target) {
            if lane.points.is_empty() {
                lanes.lanes.remove(i);
            } else {
                lanes.lanes[i] = lane;
            }
        } else if !lane.points.is_empty() {
            lanes.lanes.push(lane);
        } else {
            return Ok(None);
        }
        lanes.validate().map_err(Error::msg)?;
        let payload = lanes.apply(track).map_err(Error::msg)?;
        *track = track.as_ref().clone().with_passthrough(payload).into();
        Ok(Some(self.project().as_ref().clone().with_tracks(tracks)))
    }

    fn store_macro_lane(&mut self, id: TrackId, lane: Lane, label: &'static str) -> Result<()> {
        let Some(next) = self.macro_lane_document(id, lane)? else {
            return self.audio.ensure_ready();
        };
        self.audio.rebuild(&next)?;
        self.retire_empty_macro_mirror(id, &next);
        self.history.push(label, next.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{BuiltinKind, ProjectId, Rgb, Track};
    use rizz_engine::automation::Shape;
    use rizz_engine::mix::{RackChain, RackControl, RackStage};
    use serde_json::json;
    use std::{fs, path::PathBuf};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn point(tick: i64, value: f64) -> Point {
        Point {
            tick,
            value,
            shape: Shape::Linear,
        }
    }

    fn rack() -> MusicRack {
        MusicRack {
            version: 1,
            name: "Lane test".into(),
            bypass: false,
            instrument: false,
            labels: [
                "Open", "Peak", "Heat", "Distance", "Swirl", "Echo", "Repeats", "Space",
            ]
            .map(String::from),
            macros: [0.5; 8],
            chains: vec![RackChain {
                name: "Layer".into(),
                mute: false,
                gain_db: 0.,
                pan: 0.,
                tone: serde_json::from_value(json!("Silk")).unwrap(),
                keys: [0, 127],
                velocities: [1, 127],
                transpose: 0,
                swing: 0.,
                beats: 1,
                stages: vec![RackStage {
                    kind: BuiltinKind::GainPan,
                    enabled: true,
                    params: [(
                        "pan".into(),
                        RackControl {
                            value: 0.,
                            mapping: Some((0, -1., 1.)),
                        },
                    )]
                    .into(),
                }],
            }],
        }
    }

    fn session() -> Result<(Folder, DocumentController, TrackId)> {
        let dir = Folder(std::env::temp_dir().join(format!("macro-lanes-{}", ProjectId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("lane.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let old = ctl.project().tracks()[0].as_ref().clone();
        let id = old.id();
        let fields = json!({
            MusicRack::KEY: rack(),
            "vendor": {"payload": [3, true]}
        });
        let track = old.with_passthrough(Passthrough::from_json(fields.to_string()));
        let doc = ctl
            .project()
            .as_ref()
            .clone()
            .with_tracks(vec![track.into()]);
        ctl.audio.rebuild(&doc)?;
        ctl.history = super::super::History::new(doc.into());
        Ok((dir, ctl, id))
    }

    fn lane(ctl: &DocumentController, id: TrackId, index: usize) -> Result<Lane> {
        ctl.rack_macro_lane(id, index)
    }

    #[test]
    fn lane_crud_is_one_undo_per_committed_edit_and_round_trips() -> Result<()> {
        let (_dir, mut ctl, id) = session()?;
        assert!(lane(&ctl, id, 1)?.points.is_empty());
        ctl.edit_rack_macro_lane(id, 1, None, Some(point(240, 0.25)))?;
        ctl.edit_rack_macro_lane(id, 1, None, Some(point(480, 0.75)))?;
        assert_eq!(ctl.undo_stack().undo_len(), 2);
        let moved = Point {
            tick: 720,
            shape: Shape::Curved,
            ..point(240, 0.5)
        };
        ctl.edit_rack_macro_lane(id, 1, Some(point(240, 0.25)), Some(moved))?;
        assert_eq!(ctl.undo_stack().undo_len(), 3);
        assert_eq!(lane(&ctl, id, 1)?.points, [point(480, 0.75), moved]);
        assert_eq!(lane(&ctl, id, 1)?.at(480), Some(0.75));
        assert!(ctl.undo()?);
        assert_eq!(
            lane(&ctl, id, 1)?.points,
            [point(240, 0.25), point(480, 0.75)]
        );
        assert!(ctl.redo()?);
        let saved = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(lane(&saved, id, 1)?.points, [point(480, 0.75), moved]);
        let raw: Value = serde_json::from_str(
            saved
                .project()
                .track(id)
                .unwrap()
                .passthrough()
                .as_json()
                .unwrap(),
        )?;
        assert_eq!(raw["vendor"], json!({"payload": [3, true]}));
        assert!(raw.get("org.rizzdaw.rack-macro-lanes").is_some());
        let depth = ctl.undo_stack().undo_len();
        ctl.clear_rack_macro_lane(id, 1)?;
        assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
        assert!(lane(&ctl, id, 1)?.points.is_empty());
        assert!(ctl.rack_macro_lanes(id)?.lanes.is_empty());
        let cleared: Value = serde_json::from_str(
            ctl.project()
                .track(id)
                .unwrap()
                .passthrough()
                .as_json()
                .unwrap(),
        )?;
        assert!(cleared.get("org.rizzdaw.rack-macro-lanes").is_none());
        assert_eq!(cleared["vendor"], json!({"payload": [3, true]}));
        Ok(())
    }

    #[test]
    fn deleting_last_reopened_macro_cannot_resurrect_it_on_save() -> Result<()> {
        let (_dir, mut original, id) = session()?;
        let p = point(120, 0.75);
        original.edit_rack_macro_lane(id, 3, None, Some(p))?;
        let mut reopened = DocumentController::open(original.save_copy()?, true)?;
        let before = reopened.project().clone();
        reopened.replace_macro_points(&before, id, 3, vec![])?;
        let cleared = DocumentController::open(reopened.save_copy()?, true)?;
        assert!(lane(&cleared, id, 3)?.points.is_empty());
        let data: Value = serde_json::from_str(
            cleared
                .project()
                .track(id)
                .unwrap()
                .passthrough()
                .as_json()
                .unwrap(),
        )?;
        assert_eq!(data["vendor"], json!({"payload":[3,true]}));
        assert!(reopened.undo()?);
        assert_eq!(lane(&reopened, id, 3)?.points, [p]);
        assert!(reopened.redo()?);
        reopened.edit_rack_macro_lane(id, 3, None, Some(point(480, 0.5)))?;
        assert_eq!(lane(&reopened, id, 3)?.points, [point(480, 0.5)]);
        Ok(())
    }

    #[test]
    fn invalid_points_missing_racks_and_locks_do_not_write_history() -> Result<()> {
        let (_dir, mut ctl, id) = session()?;
        let before = ctl.project().clone();
        for point in [
            point(-1, 0.5),
            point(0, -0.1),
            point(0, 1.1),
            point(0, f64::NAN),
        ] {
            assert!(ctl.edit_rack_macro_lane(id, 1, None, Some(point)).is_err());
        }
        assert!(
            ctl.edit_rack_macro_lane(id, 0, None, Some(point(0, 0.5)))
                .is_err()
        );
        assert!(
            ctl.edit_rack_macro_lane(id, 9, None, Some(point(0, 0.5)))
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(!ctl.undo_stack().can_undo());

        let locked = before.tracks()[0]
            .as_ref()
            .clone()
            .with_passthrough(Passthrough::from_json(
                json!({MusicRack::KEY: rack(), "org.rizzdaw.locked": true}).to_string(),
            ));
        let doc = Arc::new(before.as_ref().clone().with_tracks(vec![locked.into()]));
        ctl.history.push("fixture", doc.clone());
        assert!(
            ctl.edit_rack_macro_lane(id, 1, None, Some(point(0, 0.5)))
                .is_err()
        );
        assert!(Arc::ptr_eq(&doc, ctl.project()));
        Ok(())
    }

    #[test]
    fn malformed_lane_payload_is_read_only_and_preserved() -> Result<()> {
        let (_dir, mut ctl, id) = session()?;
        let track = ctl.project().track(id).unwrap().as_ref().clone();
        let malformed = track.with_passthrough(Passthrough::from_json(
            json!({
                MusicRack::KEY: rack(),
                "org.rizzdaw.rack-macro-lanes": {
                    "version": 1,
                    "lanes": [{"target": "rack.macro.01", "points": [{"tick": 0, "value": 0.5, "shape": "linear"}]}]
                },
                "vendor": {"payload": [3, true]}
            })
            .to_string(),
        ));
        let doc = Arc::new(
            ctl.project()
                .as_ref()
                .clone()
                .with_tracks(vec![malformed.into()]),
        );
        ctl.history.push("fixture", doc.clone());
        let depth = ctl.undo_stack().undo_len();
        assert!(ctl.rack_macro_lanes(id).is_err());
        assert!(ctl.rack_macro_lane(id, 1).is_err());
        assert!(
            ctl.edit_rack_macro_lane(id, 1, None, Some(point(0, 0.5)))
                .is_err()
        );
        assert!(ctl.clear_rack_macro_lane(id, 1).is_err());
        assert_eq!(ctl.undo_stack().undo_len(), depth);
        assert!(Arc::ptr_eq(&doc, ctl.project()));
        let raw: Value = serde_json::from_str(
            ctl.project()
                .track(id)
                .unwrap()
                .passthrough()
                .as_json()
                .unwrap(),
        )?;
        assert!(raw.get("org.rizzdaw.rack-macro-lanes").is_some());
        assert_eq!(raw["vendor"], json!({"payload": [3, true]}));
        Ok(())
    }

    #[test]
    fn punch_merge_restores_edges_and_commits_once() -> Result<()> {
        // The shared capture pass owns merging: a write over the interior of
        // an existing lane restores the original curve at guard ticks just
        // outside the punch and commits as exactly one undoable edit.
        use rizz_engine::rack::macro_lanes::capture::{Action, Mode, Outcome, Pass};
        let original = Lane {
            target: "rack.macro.1".into(),
            points: vec![point(0, 0.), point(100, 1.)],
        };
        let owner = TrackId::new();
        let frame = |tick, value, playing| Action::Frame {
            mode: Mode::Write,
            point: point(tick, value),
            playing,
            touched: true,
        };
        // Drive the shared pass: two streamed samples preview, the stop
        // finishes the pass without sampling the terminating point.
        let merged = {
            let mut slot = None;
            for (tick, value) in [(25, 0.75), (50, 0.75)] {
                let outcome =
                    Pass::update(&mut slot, owner, 1, &original, frame(tick, value, true))
                        .map_err(Error::msg)?;
                assert!(matches!(outcome, Outcome::Preview(v) if v == 0.75));
            }
            let outcome = Pass::update(&mut slot, owner, 1, &original, frame(51, 0.75, false))
                .map_err(Error::msg)?;
            let Outcome::Commit(lane) = outcome else {
                panic!("stop must commit the pass");
            };
            lane
        };
        assert_eq!(merged.at(24), Some(0.24));
        assert_eq!(merged.at(40), Some(0.75));
        assert_eq!(merged.at(51), Some(0.51));

        let (_dir, mut ctl, id) = session()?;
        ctl.edit_rack_macro_lane(id, 1, None, Some(point(0, 0.)))?;
        ctl.edit_rack_macro_lane(id, 1, None, Some(point(100, 1.)))?;
        let depth = ctl.undo_stack().undo_len();
        let snapshot = ctl.project().clone();
        ctl.commit_rack_macro_pass(&snapshot, id, &merged)?;
        assert_eq!(ctl.undo_stack().undo_len(), depth + 1);
        let recorded = lane(&ctl, id, 1)?;
        assert_eq!(recorded.at(24), Some(0.24));
        assert_eq!(recorded.at(40), Some(0.75));
        assert_eq!(recorded.at(51), Some(0.51));
        assert!(ctl.commit_rack_macro_pass(&snapshot, id, &merged).is_err());
        assert!(ctl.undo()?);
        assert_eq!(lane(&ctl, id, 1)?.points, original.points);
        assert!(ctl.redo()?);
        let reopened = DocumentController::open(ctl.save_copy()?, true)?;
        assert_eq!(lane(&reopened, id, 1)?, recorded);
        Ok(())
    }

    #[test]
    fn curved_segment_punch_is_refused_without_reshaping() -> Result<()> {
        // A punch whose guard tick would split a changing Curved segment must
        // be refused: the pass stays available for discard and the original
        // lane is never reshaped.
        use rizz_engine::rack::macro_lanes::capture::{Action, Mode, Outcome, Pass};
        let curved = Lane {
            target: "rack.macro.1".into(),
            points: vec![
                Point {
                    tick: 0,
                    value: 0.,
                    shape: Shape::Curved,
                },
                point(100, 1.),
            ],
        };
        let owner = TrackId::new();
        let mut slot = None;
        let frame = |tick, value, playing| Action::Frame {
            mode: Mode::Write,
            point: point(tick, value),
            playing,
            touched: true,
        };
        let outcome = Pass::update(&mut slot, owner, 1, &curved, frame(40, 0.5, true));
        assert!(matches!(outcome, Ok(Outcome::Preview(_))));
        // The stop attempts the commit; the merge must refuse the split.
        let outcome = Pass::update(&mut slot, owner, 1, &curved, frame(60, 0.5, false));
        let Err(error) = outcome else {
            panic!("curved-splitting punch must be refused");
        };
        assert!(error.contains("Curved"), "unexpected refusal: {error}");
        // Unmergeable passes stay available for discard: the slot is retained.
        assert!(slot.is_some());
        Ok(())
    }

    #[test]
    fn empty_or_nonmonotonic_passes_and_stale_points_are_rejected() -> Result<()> {
        let (_dir, mut ctl, id) = session()?;
        ctl.edit_rack_macro_lane(id, 1, None, Some(point(0, 0.25)))?;
        let before = ctl.project().clone();
        assert!(
            ctl.edit_rack_macro_lane(id, 1, Some(point(0, 0.5)), None)
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, ctl.project()));
        let snapshot = ctl.project().clone();
        for points in [vec![point(20, 0.5), point(10, 0.5)], vec![point(20, 1.5)]] {
            let written = Lane {
                target: "rack.macro.1".into(),
                points,
            };
            assert!(ctl.commit_rack_macro_pass(&snapshot, id, &written).is_err());
            assert!(Arc::ptr_eq(&snapshot, ctl.project()));
        }
        Ok(())
    }

    #[test]
    fn track_without_a_rack_is_not_writable() -> Result<()> {
        let dir = Folder(std::env::temp_dir().join(format!("macro-empty-{}", ProjectId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("plain.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let id = ctl.project().tracks()[0].id();
        let before = ctl.project().clone();
        assert!(ctl.rack_macro_lane(id, 1).is_err());
        assert!(
            ctl.edit_rack_macro_lane(id, 1, None, Some(point(0, 0.5)))
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(Track::new(id, "copy", Rgb::new(1, 2, 3)).clips().is_empty());
        Ok(())
    }
}
