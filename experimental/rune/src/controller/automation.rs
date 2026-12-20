//! Effect lanes are part of the track snapshot, including the master carrier.
//! Resolve the slot and storage owner independently on every commit.
use super::DocumentController;
use anyhow::{Context, Error, Result, ensure};
use rizz_core::edit::DeviceTarget;
use rizz_core::params::{ParamDesc, find_param};
use rizz_core::{DeviceId, DeviceKind, Document, Passthrough, Rgb, Track, TrackId};
use rizz_engine::automation::{Lane, Lanes, MAX_LANES, PER_DEVICE, Parameter, Point, Shape};
use serde_json::{Map, Value};

fn unlocked(data: &Passthrough, legacy: Option<&Map<String, Value>>) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        for key in ["locked", "org.rizzdaw.locked"] {
            ensure!(
                map.get(key).is_none_or(|v| v.as_bool() == Some(false)),
                "Automation is locked"
            );
        }
    }
    Ok(())
}

struct Resolved {
    owner: Option<TrackId>,
    desc: &'static ParamDesc,
    lane: Lane,
    full: bool,
}

impl DocumentController {
    fn resolve_automation(
        &self,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
    ) -> Result<Resolved> {
        let doc = self.project();
        let ext = self.extensions();
        ensure!(ext.newer_schema.is_none(), "Newer project is read-only");
        let (slots, mut owner) = match target {
            DeviceTarget::Track(id) => {
                let track = doc.track(id).context("Track no longer exists")?;
                (track.devices(), Some(id))
            }
            DeviceTarget::Master => {
                unlocked(doc.master().passthrough(), Some(&ext.master))?;
                (doc.master().devices(), None)
            }
        };
        let slot = slots
            .iter()
            .find(|d| d.id() == device)
            .context("Effect no longer in this chain")?;
        unlocked(slot.passthrough(), ext.devices.get(&device))?;
        let DeviceKind::Builtin(kind) = slot.kind() else {
            anyhow::bail!("External automation is read-only");
        };
        let (_, desc) =
            find_param(rizz_dsp::builtin_params(*kind), key).context("Unknown parameter")?;
        ensure!(
            !desc.is_discrete() && key != "bpm",
            "Select a continuous effect control"
        );
        ensure!(
            !ext.params.get(&device).is_some_and(|m| m.contains_key(key)),
            "Unknown parameter data is read-only"
        );
        let parameter = Parameter::Builtin {
            kind: *kind,
            key: key.into(),
        };
        let mut count = 0;
        let mut on_device = 0;
        let mut found = None;
        for track in doc.tracks() {
            let data = Lanes::read(track).map_err(Error::msg)?;
            if owner.is_none() && data.master {
                owner = Some(track.id());
            }
            count += data.lanes.len();
            for lane in data.lanes.into_iter().filter(|l| l.device == device) {
                on_device += 1;
                if lane.parameter == parameter {
                    ensure!(found.is_none(), "Duplicate lane · original preserved");
                    ensure!(
                        target == DeviceTarget::Master || owner == Some(track.id()),
                        "Unexpected lane owner · original preserved"
                    );
                    owner = Some(track.id());
                    found = Some(lane);
                }
            }
        }
        if let Some(id) = owner {
            let track = doc.track(id).context("Missing automation carrier")?;
            rizz_engine::freeze::ensure_editable(track).map_err(Error::msg)?;
            unlocked(track.passthrough(), ext.tracks.get(&id))?;
            if let Some(raw) = ext.tracks.get(&id) {
                let fields: Value =
                    serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
                ensure!(
                    raw.keys().all(|k| fields.get(k).is_some()),
                    "Metadata outside undo snapshot · original preserved"
                );
            }
        }
        let lane = found.unwrap_or(Lane {
            device,
            parameter,
            points: vec![],
        });
        ensure!(
            lane.points
                .iter()
                .all(|p| (desc.min as f64..=desc.max as f64).contains(&p.value)),
            "Unsupported envelope range · original preserved"
        );
        Ok(Resolved {
            owner,
            desc,
            lane,
            full: count >= MAX_LANES || on_device >= PER_DEVICE,
        })
    }

    /// An empty point list is an eligible but as yet unautomated control.
    pub fn automation_lane(
        &self,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
    ) -> Result<Lane> {
        Ok(self.resolve_automation(target, device, key)?.lane)
    }

    /// Insert, move/reshape or delete a point. The original point must still
    /// match; a stale drag may not erase another edit. Coincident ticks replace.
    pub fn edit_automation(
        &mut self,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
        old: Option<Point>,
        new: Option<Point>,
    ) -> Result<()> {
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let Resolved {
            owner,
            desc,
            mut lane,
            full,
        } = self.resolve_automation(target, device, key)?;
        let before = lane.points.clone();
        if let Some(p) = old {
            let i = lane
                .points
                .iter()
                .position(|x| *x == p)
                .context("Point changed · select again")?;
            lane.points.remove(i);
        }
        if let Some(p) = new {
            ensure!(
                !before.is_empty() || !full,
                "Automation limit · 64 lanes per project, 8 per device"
            );
            ensure!(
                (desc.min as f64..=desc.max as f64).contains(&p.value),
                "Invalid automation value"
            );
            lane.put(p).map_err(Error::msg)?;
        }
        if lane.points == before {
            return self.audio.ensure_ready();
        }
        self.store_lane(target, owner, lane, "Edit effect automation")
    }

    /// Replace a complete lane in one undoable edit. The caller supplies the
    /// immutable snapshot it edited so a stale range cannot overwrite a newer
    /// project. Points must already be sorted and inside the descriptor range.
    pub fn replace_automation_points(
        &mut self,
        snapshot: &std::sync::Arc<Document>,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
        points: Vec<Point>,
    ) -> Result<()> {
        ensure!(
            std::sync::Arc::ptr_eq(snapshot, self.project()),
            "Project changed · select again"
        );
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let Resolved {
            owner,
            desc,
            mut lane,
            full,
        } = self.resolve_automation(target, device, key)?;
        if points == lane.points {
            return self.audio.ensure_ready();
        }
        ensure!(
            !lane.points.is_empty() || !full,
            "Automation limit · 64 lanes per project, 8 per device"
        );
        ensure!(
            points.len() <= rizz_engine::automation::MAX_POINTS
                && points.windows(2).all(|pair| pair[0].tick < pair[1].tick)
                && points.iter().all(|p| p.tick >= 0
                    && (f64::from(desc.min)..=f64::from(desc.max)).contains(&p.value)),
            "Invalid effect automation range"
        );
        lane.points = points;
        self.store_lane(target, owner, lane, "Edit effect automation range")
    }

    /// Renew the engine's short monitoring lease without editing the base
    /// parameter or compiling a plan for each sample.
    pub fn monitor_automation(&self, lane: &Lane, value: Option<f64>) {
        if let Parameter::Builtin { kind, key } = &lane.parameter
            && let Some((id, _)) = find_param(rizz_dsp::builtin_params(*kind), key)
        {
            self.audio.plan.preview_lane(lane.device, id as u32, value);
        }
    }

    /// Punch a completed monotonic pass into an existing envelope. Resolve
    /// locks and ownership again, then submit exactly one plan/history entry.
    pub fn record_automation(
        &mut self,
        snapshot: &std::sync::Arc<Document>,
        target: DeviceTarget,
        written: &Lane,
    ) -> Result<()> {
        ensure!(
            std::sync::Arc::ptr_eq(snapshot, self.project()),
            "Project changed during automation pass"
        );
        ensure!(
            !self.history.in_gesture(),
            "Finish the current gesture first"
        );
        let Parameter::Builtin { key, .. } = &written.parameter else {
            anyhow::bail!("External automation is read-only");
        };
        let Resolved {
            owner, desc, lane, ..
        } = self.resolve_automation(target, written.device, key)?;
        ensure!(
            lane.parameter == written.parameter && !lane.points.is_empty(),
            "Create an automation lane first"
        );
        let Some(first) = written.points.first() else {
            return Ok(());
        };
        let last = written.points.last().context("Empty pass")?;
        ensure!(
            first.tick >= 0
                && written.points.windows(2).all(|w| w[0].tick < w[1].tick)
                && written
                    .points
                    .iter()
                    .all(|p| (desc.min as f64..=desc.max as f64).contains(&p.value)),
            "Invalid automation pass"
        );
        let mut merged = lane.clone();
        merged
            .points
            .retain(|p| p.tick < first.tick || p.tick > last.tick);
        // Return to the original curve immediately outside the punch, even
        // when the interval replaces the first or last point in the lane.
        for tick in [Some(first.tick - 1), last.tick.checked_add(1)]
            .into_iter()
            .flatten()
            .filter(|&t| t >= 0)
        {
            // Smoothstep is parameterized by both endpoints. Inserting a
            // guard strictly inside it changes even the unpunched side.
            // Existing knots and complete replacement of a curve are safe.
            let i = lane.points.partition_point(|p| p.tick <= tick);
            let previous = i.checked_sub(1).map(|j| lane.points[j]);
            ensure!(
                i == lane.points.len()
                    || !previous.is_some_and(|p| p.tick < tick && p.shape == Shape::Curved),
                "Punch would split a curved segment · record across the complete curve"
            );
            let shape = previous.map_or(Shape::Step, |p| p.shape);
            let value = lane
                .at(tick)
                .context("Missing lane")?
                .clamp(desc.min.into(), desc.max.into());
            merged
                .put(Point { tick, value, shape })
                .map_err(Error::msg)?;
        }
        for &point in &written.points {
            merged.put(point).map_err(Error::msg)?;
        }
        if merged == lane {
            return self.audio.ensure_ready();
        }
        self.store_lane(target, owner, merged, "Record effect automation")
    }

    fn store_lane(
        &mut self,
        target: DeviceTarget,
        owner: Option<TrackId>,
        lane: Lane,
        label: &'static str,
    ) -> Result<()> {
        let mut tracks = self.project().tracks().to_vec();
        let track = if let Some(id) = owner {
            tracks
                .iter_mut()
                .find(|t| t.id() == id)
                .context("Missing automation carrier")?
        } else {
            tracks.push(
                Track::new(TrackId::new(), "Master automation", Rgb::new(54, 178, 183)).into(),
            );
            tracks.last_mut().context("Missing master track")?
        };
        let mut data = Lanes::read(track).map_err(Error::msg)?;
        data.master |= target == DeviceTarget::Master;
        if let Some(i) = data
            .lanes
            .iter()
            .position(|l| l.device == lane.device && l.parameter == lane.parameter)
        {
            if lane.points.is_empty() {
                data.lanes.remove(i);
            } else {
                data.lanes[i] = lane;
            }
        } else {
            data.lanes.push(lane);
        }
        let payload = data.apply(track).map_err(Error::msg)?;
        *track = track.as_ref().clone().with_passthrough(payload).into();
        let next = self.project().as_ref().clone().with_tracks(tracks);
        self.audio.rebuild(&next)?;
        self.history.push(label, next.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::BuiltinKind;
    use std::{fs, path::PathBuf, sync::Arc};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn session() -> Result<(Folder, DocumentController)> {
        let dir = Folder(std::env::temp_dir().join(format!("automation-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("lane.rizz"))?;
        Ok((dir, DocumentController::open(path, true)?))
    }

    const A: Point = Point {
        tick: 0,
        value: 500.,
        shape: Shape::Linear,
    };
    const B: Point = Point {
        tick: 960,
        value: 1500.,
        shape: Shape::Step,
    };

    #[test]
    fn either_guard_inside_a_curve_rejects_the_whole_punch() -> Result<()> {
        let (_dir, mut c) = session()?;
        let target = DeviceTarget::Track(c.project().tracks()[0].id());
        let id = c.insert_builtin(target, 0, BuiltinKind::Filter)?;
        let key = "freq_hz";
        c.edit_automation(
            target,
            id,
            key,
            None,
            Some(Point {
                shape: Shape::Curved,
                ..A
            }),
        )?;
        c.edit_automation(target, id, key, None, Some(B))?;
        let doc = c.project().clone();
        let mut pass = c.automation_lane(target, id, key)?;
        assert_eq!(pass.at(240), Some(656.25));
        for (start, end) in [(0, 480), (480, 960), (240, 720)] {
            pass.points = vec![Point { tick: start, ..A }, Point { tick: end, ..B }];
            let error = c.record_automation(&doc, target, &pass).unwrap_err();
            assert!(error.to_string().contains("curved segment"));
            assert!(Arc::ptr_eq(&doc, c.project()));
            assert_eq!(c.automation_lane(target, id, key)?.at(240), Some(656.25));
        }
        // Guard exactly on the last knot must leave the curve untouched.
        pass.points = vec![Point { tick: 961, ..A }];
        c.record_automation(&doc, target, &pass)?;
        assert_eq!(c.automation_lane(target, id, key)?.at(240), Some(656.25));
        Ok(())
    }

    #[test]
    fn pass_punches_only_covered_ticks_and_undo_restores_snapshot() -> Result<()> {
        let (_dir, mut c) = session()?;
        let t = DeviceTarget::Master;
        let id = c.insert_builtin(t, 0, BuiltinKind::Filter)?;
        let key = "freq_hz";
        c.edit_automation(t, id, key, None, Some(A))?;
        c.edit_automation(t, id, key, None, Some(B))?;
        let doc = c.project().clone();
        let mut pass = c.automation_lane(t, id, key)?;
        pass.points = vec![
            Point {
                tick: 241,
                value: 2000.,
                ..A
            },
            Point {
                tick: 719,
                value: 3000.,
                ..A
            },
        ];
        c.record_automation(&doc, t, &pass)?;
        let lane = c.automation_lane(t, id, key)?;
        assert_eq!(lane.at(240), Some(750.));
        assert_eq!(lane.at(480), Some(2500.));
        assert_eq!(lane.at(720), Some(1250.));
        assert_eq!(lane.points.last(), Some(&B));
        assert!(c.record_automation(&doc, t, &pass).is_err());
        assert!(c.undo()?);
        assert!(Arc::ptr_eq(&doc, c.project()));
        pass.points.reverse();
        assert!(c.record_automation(&doc, t, &pass).is_err());
        pass.points = vec![Point {
            value: f64::NAN,
            ..A
        }];
        assert!(c.record_automation(&doc, t, &pass).is_err());
        assert!(Arc::ptr_eq(&doc, c.project()));
        assert!(c.redo()?);
        assert_eq!(c.automation_lane(t, id, key)?, lane);
        Ok(())
    }

    #[test]
    fn track_and_master_edits_are_atomic_and_survive_save() -> Result<()> {
        let (_dir, mut c) = session()?;
        let t = DeviceTarget::Track(c.project().tracks()[0].id());
        let m = DeviceTarget::Master;
        let id = c.insert_builtin(t, 0, BuiltinKind::Filter)?;
        let master = c.insert_builtin(m, 0, BuiltinKind::Filter)?;
        let key = "freq_hz";
        c.edit_automation(t, id, key, None, Some(B))?;
        c.edit_automation(t, id, key, None, Some(A))?;
        assert_eq!(c.automation_lane(t, id, key)?.at(480), Some(1000.));
        let before = c.project().clone();
        c.edit_automation(m, master, key, None, Some(A))?;
        assert_eq!(c.project().tracks().len(), 2);
        assert!(
            Lanes::read(&c.project().tracks()[1])
                .map_err(Error::msg)?
                .master
        );
        assert!(c.undo()?);
        assert!(Arc::ptr_eq(&before, c.project()));
        c.edit_automation(t, id, key, None, Some(A))?;
        assert!(c.redo()?);
        let moved = Point {
            tick: B.tick,
            shape: Shape::Curved,
            ..A
        };
        c.edit_automation(t, id, key, Some(A), Some(moved))?;
        assert_eq!(c.automation_lane(t, id, key)?.points, [moved]);
        assert!(c.edit_automation(t, id, key, Some(A), None).is_err());
        c.edit_automation(t, id, key, Some(moved), None)?;
        assert!(c.automation_lane(t, id, key)?.points.is_empty());
        assert!(c.undo()?);
        let reopened = DocumentController::open(c.save_copy()?, true)?;
        assert_eq!(reopened.automation_lane(t, id, key)?.points, [moved]);
        assert_eq!(reopened.automation_lane(m, master, key)?.points, [A]);
        Ok(())
    }

    #[test]
    fn invalid_controls_locks_and_unknown_versions_do_not_change_history() -> Result<()> {
        let (_dir, mut c) = session()?;
        let t = DeviceTarget::Track(c.project().tracks()[0].id());
        let id = c.insert_builtin(t, 0, BuiltinKind::Filter)?;
        let before = c.project().clone();
        for (key, point) in [
            ("mode", A),
            (
                "freq_hz",
                Point {
                    value: f64::NAN,
                    ..A
                },
            ),
            ("freq_hz", Point { value: 19., ..A }),
            ("freq_hz", Point { tick: -1, ..A }),
        ] {
            assert!(c.edit_automation(t, id, key, None, Some(point)).is_err());
        }
        assert!(
            c.edit_automation(DeviceTarget::Master, id, "freq_hz", None, Some(A))
                .is_err()
        );
        assert!(Arc::ptr_eq(&before, c.project()));
        for raw in [
            r#"{"locked":true}"#,
            r#"{"org.rizzdaw.locked":true}"#,
            r#"{"org.rizzdaw.effect-lanes":{"version":99,"lanes":[],"master":false}}"#,
        ] {
            let track = before.tracks()[0]
                .as_ref()
                .clone()
                .with_passthrough(Passthrough::from_json(raw));
            let doc = Arc::new(before.as_ref().clone().with_tracks(vec![track.into()]));
            c.history.push("fixture", doc.clone());
            assert!(c.edit_automation(t, id, "freq_hz", None, Some(A)).is_err());
            assert!(Arc::ptr_eq(&doc, c.project()));
        }
        Ok(())
    }
}
