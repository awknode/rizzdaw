//! Track insert automation. Only a live host can authorize a parameter; the
//! document stores the stable plugin/parameter identity and plain values.
use super::*;
use rizz_engine::automation::{Lane, Lanes, MAX_LANES, PER_DEVICE, Parameter, Point};
use serde_json::{Map, Value};

fn eligible(ids: &[u32], mut params: Vec<GenericParam>) -> Vec<GenericParam> {
    // Preserve presentation order, but never resolve a duplicate ID by order.
    let ids: HashSet<_> = ids.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut ambiguous = HashSet::new();
    for p in &params {
        if !seen.insert(p.info.id) {
            ambiguous.insert(p.info.id);
        }
    }
    params.retain(|p| {
        let d = &p.info;
        ids.contains(&d.id)
            && !ambiguous.contains(&d.id)
            && p.is_editable()
            && !d.is_hidden
            && !d.is_stepped
            && d.min < d.max
            && (d.max - d.min).is_finite()
            && p.value.is_some_and(|v| (d.min..=d.max).contains(&v))
            && p.normalized.is_some_and(|v| (0.0..=1.0).contains(&v))
    });
    params
}

fn unlocked(fields: &Map<String, Value>) -> Result<()> {
    for key in ["locked", "org.rizzdaw.locked"] {
        ensure!(
            fields.get(key).is_none_or(|v| v.as_bool() == Some(false)),
            "Automation is locked"
        );
    }
    Ok(())
}

struct Selection {
    lane: Lane,
    full: bool,
}

impl Selection {
    fn read(
        doc: &Document,
        track: TrackId,
        device: DeviceId,
        plugin: &str,
        param: &GenericParam,
    ) -> Result<Self> {
        // The renderer gathers lanes across *all* tracks before binding them
        // by device. Never shadow a misplaced lane or displace a later bank.
        let mut count = 0;
        let mut on_device = 0;
        let mut found = None;
        for owner in doc.tracks() {
            let bank = Lanes::read(owner).map_err(anyhow::Error::msg)?;
            count += bank.lanes.len();
            for lane in bank.lanes.into_iter().filter(|l| l.device == device) {
                on_device += 1;
                ensure!(owner.id() == track, "Unexpected plugin lane owner");
                let Parameter::Plugin { plugin_id, id } = &lane.parameter else {
                    anyhow::bail!("Unexpected lane on external insert");
                };
                ensure!(plugin_id == plugin, "Plugin lane identity changed");
                if *id == param.info.id {
                    ensure!(found.is_none(), "Duplicate plugin lane");
                    ensure!(
                        lane.points
                            .iter()
                            .all(|p| (param.info.min..=param.info.max).contains(&p.value)),
                        "Plugin range changed · original lane preserved"
                    );
                    found = Some(lane);
                }
            }
        }
        ensure!(
            count <= MAX_LANES,
            "Project exceeds the automation lane limit"
        );
        Ok(Self {
            lane: found.unwrap_or_else(|| Lane {
                device,
                parameter: Parameter::Plugin {
                    plugin_id: plugin.to_owned(),
                    id: param.info.id,
                },
                points: Vec::new(),
            }),
            full: count >= MAX_LANES || on_device >= PER_DEVICE,
        })
    }

    fn changed(
        mut self,
        param: &GenericParam,
        old: Option<Point>,
        new: Option<Point>,
    ) -> Result<Option<Lane>> {
        let points = &mut self.lane.points;
        if let Some(p) = old {
            let i = points
                .iter()
                .position(|x| *x == p)
                .context("Point changed · select again")?;
            if new == old {
                return Ok(None);
            }
            points.remove(i);
        } else if new.is_none() {
            return Ok(None);
        } else {
            ensure!(
                !points.is_empty() || !self.full,
                "Automation lane limit reached"
            );
        }
        if let Some(p) = new {
            ensure!(
                (param.info.min..=param.info.max).contains(&p.value),
                "Invalid plugin automation value"
            );
            // Lane::put replaces coincident ticks. Only the explicitly supplied
            // old point may be replaced, even when moving to another tick.
            if let Ok(i) = points.binary_search_by_key(&p.tick, |x| x.tick) {
                ensure!(old.is_none() && points[i] == p, "Destination tick occupied");
                return Ok(None);
            }
            self.lane.put(p).map_err(anyhow::Error::msg)?;
        }
        Ok(Some(self.lane))
    }
}

fn with_lane(doc: &Document, track: TrackId, lane: Lane) -> Result<Document> {
    let mut tracks = doc.tracks().to_vec();
    let owner = tracks
        .iter_mut()
        .find(|t| t.id() == track)
        .context("Track removed")?;
    let mut data = Lanes::read(owner).map_err(anyhow::Error::msg)?;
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
    let payload = data.apply(owner).map_err(anyhow::Error::msg)?;
    *owner = owner.as_ref().clone().with_passthrough(payload).into();
    Ok(doc.clone().with_tracks(tracks))
}

impl DocumentController {
    fn automation_ready(&self, instance: Id, slot: &DeviceSlot) -> bool {
        let rack = &self.audio.plugins;
        slot.enabled()
            && rack.loaded.get(&instance) == Some(slot.kind())
            && !rack.retiring.contains(&instance)
            && !rack.restart.contains(&instance)
            && self.audio.plan.device_available(slot.id()) == Some(true)
            && !rack.host.is_instrument(instance)
    }

    /// One pass over the polled generic list. The UI must not call into an
    /// effect for every displayed row or treat writable as automatable.
    pub fn plugin_automation_ids(&self, instance: Id, rows: &[GenericParam]) -> Vec<u32> {
        // An effect stays hosted in bypass and during a dirty restart. Don't
        // advertise lanes that the corresponding edit would reject.
        let slot = self
            .project()
            .tracks()
            .iter()
            .flat_map(|track| track.devices())
            .find(|d| matches!(d.kind(), DeviceKind::Clap { instance: id, .. } if *id == instance));
        if !slot.is_some_and(|slot| self.automation_ready(instance, slot)) {
            return Vec::new();
        }
        let supported = self.audio.plugins.host.effect_automation_ids(instance);
        eligible(&supported, rows.to_vec())
            .into_iter()
            .map(|p| p.info.id)
            .collect()
    }

    fn automation_effect(
        &self,
        (track, device, instance): (TrackId, DeviceId, Id),
    ) -> Result<(&str, Vec<GenericParam>)> {
        let ext = self.extensions();
        ensure!(ext.newer_schema.is_none(), "Newer project is read-only");
        // editable_chain checks freeze; track_locked also rejects legacy
        // metadata that is not carried by the undoable track snapshot.
        let slot = self
            .editable_chain(DeviceTarget::Track(track))?
            .iter()
            .find(|slot| slot.id() == device)
            .context("Insert no longer on this track")?;
        ensure!(!self.track_locked(track)?, "Track is locked");
        unlocked(&serde_json::from_str(
            slot.passthrough().as_json().unwrap_or("{}"),
        )?)?;
        for fields in ext
            .tracks
            .get(&track)
            .into_iter()
            .chain(ext.devices.get(&device))
        {
            unlocked(fields)?;
        }
        let DeviceKind::Clap {
            instance: actual,
            plugin_id,
            ..
        } = slot.kind()
        else {
            anyhow::bail!("Select an external effect");
        };
        ensure!(
            *actual == instance && slot.enabled(),
            "Insert changed or bypassed"
        );
        let host = &self.audio.plugins.host;
        ensure!(
            self.automation_ready(instance, slot)
                && host.instance_plugin_id(instance).as_deref() == Some(plugin_id.as_str()),
            "Activate this effect first"
        );
        let params = eligible(
            &host.effect_automation_ids(instance),
            host.generic_params(instance)?,
        );
        Ok((plugin_id, params))
    }

    /// Continuous automatable controls on this exact track/device/instance.
    /// Query on the host thread. Use info.id, never a row index, for identity.
    pub fn plugin_automation_params(
        &self,
        target: (TrackId, DeviceId, Id),
    ) -> Result<Vec<GenericParam>> {
        Ok(self.automation_effect(target)?.1)
    }

    fn plugin_selection(
        &self,
        target: (TrackId, DeviceId, Id),
        param: &GenericParam,
    ) -> Result<Selection> {
        let (plugin, params) = self.automation_effect(target)?;
        validate_param(&params, param.info.id, Some(param))?;
        Selection::read(self.project(), target.0, target.1, plugin, param)
    }

    /// Empty points mean a supported control with no recorded lane yet.
    pub fn plugin_automation_lane(
        &self,
        target: (TrackId, DeviceId, Id),
        param: &GenericParam,
    ) -> Result<Lane> {
        Ok(self.plugin_selection(target, param)?.lane)
    }

    /// Capture project(), document_revision() and the unmodified GenericParam
    /// at gesture start. Point values are plain plugin units. Supply the exact
    /// previous point for replacement/deletion, or None to insert at a free tick.
    pub fn edit_plugin_automation(
        &mut self,
        snapshot: &Arc<Document>,
        revision: u64,
        target: (TrackId, DeviceId, Id),
        param: &GenericParam,
        old: Option<Point>,
        new: Option<Point>,
    ) -> Result<()> {
        ensure!(
            Arc::ptr_eq(self.project(), snapshot) && revision == self.document_revision(),
            "Project changed · select the lane again"
        );
        ensure!(
            !self.history.in_gesture() && !self.plugin_changes_pending(),
            "Finish the current edit first"
        );
        let selected = self.plugin_selection(target, param)?;
        let Some(lane) = selected.changed(param, old, new)? else {
            return Ok(());
        };
        let next = with_lane(snapshot, target.0, lane)?;
        self.audio.rebuild(&next)?;
        self.history.push("Edit plugin automation", next.into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{Passthrough, plugin_api::PluginParamInfo};
    use rizz_engine::automation::Shape;
    use std::fs;

    const PLUGIN: &str = "org.rizzdaw.test-plugin";
    const A: Point = Point {
        tick: 0,
        value: 1.5,
        shape: Shape::Curved,
    };
    const B: Point = Point {
        tick: 960,
        value: 0.25,
        shape: Shape::Step,
    };

    fn gain() -> GenericParam {
        GenericParam {
            info: PluginParamInfo {
                id: 1,
                name: "Gain".into(),
                module: String::new(),
                min: 0.,
                max: 2.,
                default: 1.,
                is_stepped: false,
                is_hidden: false,
                is_read_only: false,
            },
            value: Some(1.),
            normalized: Some(0.5),
            value_text: None,
        }
    }

    #[test]
    fn only_unambiguous_continuous_host_ids_are_offered() {
        let mut params = vec![gain(); 7];
        for (p, id) in params.iter_mut().zip([20, 1, 8, 9, 10, 11, 11]) {
            p.info.id = id;
        }
        params[2].info.is_hidden = true;
        params[3].info.is_stepped = true;
        params[4].info.is_read_only = true;
        params[6].value = None;
        assert_eq!(eligible(&[11, 10, 9, 8, 1], params), vec![gain()]);
    }

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn session() -> Result<(Dir, Controller)> {
        let dir = Dir(std::env::temp_dir().join(format!("plugin-lanes-{}", Id::new())));
        fs::create_dir(&dir.0)?;
        let source = Controller::create(&dir.0.join("Effect.rizz"))?;
        Ok((dir, Controller::open(source, true)?))
    }

    #[test]
    fn point_edits_preserve_foreign_fields_other_lanes_and_master_flag() -> Result<()> {
        let (_dir, ctl) = session()?;
        let device = DeviceId::new();
        let param = gain();
        let mut track =
            ctl.project().tracks()[0]
                .as_ref()
                .clone()
                .with_passthrough(Passthrough::from_json(
                    r#"{"future":[9007199254740993,true]}"#.to_owned(),
                ));
        let id = track.id();
        let mut bank = Lanes::default();
        bank.master = true;
        bank.lanes.push(Lane {
            device: DeviceId::new(),
            parameter: Parameter::Plugin {
                plugin_id: PLUGIN.into(),
                id: 1,
            },
            points: vec![B],
        });
        let payload = bank.apply(&track).map_err(anyhow::Error::msg)?;
        track = track.with_passthrough(payload);
        let original = ctl
            .project()
            .as_ref()
            .clone()
            .with_tracks(vec![track.into()]);
        let select = |doc: &Document| Selection::read(doc, id, device, PLUGIN, &param);
        let edit = |doc: &Document, old, new| -> Result<Document> {
            let lane = select(doc)?
                .changed(&param, old, new)?
                .context("Expected change")?;
            with_lane(doc, id, lane)
        };
        let first = edit(&original, None, Some(B))?;
        let both = edit(&first, None, Some(A))?;
        assert_eq!(select(&both)?.lane.points, [A, B]);
        assert!(select(&both)?.changed(&param, None, Some(A))?.is_none());
        let moved = Point {
            tick: 240,
            value: 1.75,
            ..A
        };
        assert!(edit(&both, Some(moved), None).is_err());
        assert!(edit(&both, Some(A), Some(B)).is_err());
        assert!(edit(&both, None, Some(Point { value: 1., ..B })).is_err());
        assert!(edit(&both, Some(A), Some(Point { tick: -1, ..A })).is_err());
        for value in [f64::NAN, f64::INFINITY, -0.1, 2.1] {
            assert!(edit(&both, Some(A), Some(Point { value, ..A })).is_err());
        }
        assert!(Selection::read(&both, id, device, "other", &param).is_err());
        let updated = edit(&both, Some(A), Some(moved))?;
        assert_eq!(select(&updated)?.lane.points, [moved, B]);
        let last = edit(&updated, Some(B), None)?;
        let removed = edit(&last, Some(moved), None)?;
        assert_eq!(removed.tracks(), original.tracks());
        Ok(())
    }

    #[test]
    fn locked_offline_and_frozen_targets_cannot_record() -> Result<()> {
        let (_dir, mut ctl) = session()?;
        let target = (ctl.project().tracks()[0].id(), DeviceId::new(), Id::new());
        ctl.edit(EditCommand::AddDevice {
            target: DeviceTarget::Track(target.0),
            index: 0,
            id: target.1,
            kind: DeviceKind::Clap {
                plugin_id: PLUGIN.into(),
                plugin_name: "Offline".into(),
                instance: target.2,
                state: None,
            },
        })?;
        let reject = |ctl: &mut Controller, reason: &str| -> Result<()> {
            let doc = ctl.project().clone();
            let revision = ctl.document_revision();
            let err = ctl
                .edit_plugin_automation(&doc, revision, target, &gain(), None, Some(A))
                .unwrap_err();
            assert!(err.to_string().contains(reason), "{err}");
            assert!(Arc::ptr_eq(ctl.project(), &doc));
            assert_eq!(ctl.document_revision(), revision);
            Ok(())
        };
        reject(&mut ctl, "Activate")?;
        ctl.set_track_locked(target.0, true)?;
        reject(&mut ctl, "locked")?;
        assert!(ctl.undo()?);
        let clip = rizz_core::Clip::new(ClipId::new(), MediaId::new(), Ticks(0), Ticks(960))?
            .with_passthrough(Passthrough::from_json(
                r#"{"org.rizzdaw.freeze":{}}"#.to_owned(),
            ));
        let track = ctl.project().tracks()[0]
            .as_ref()
            .clone()
            .with_clips(vec![clip.into()]);
        let frozen = ctl
            .project()
            .as_ref()
            .clone()
            .with_tracks(vec![track.into()]);
        ctl.history.push("Offline freeze fixture", frozen.into());
        reject(&mut ctl, "Frozen")
    }

    #[test]
    #[ignore = "requires RIZZ_TEST_PLUGIN pointing to the built project-owned CLAP fixture"]
    fn live_gain_lane_round_trips_history_and_reactivation() -> Result<()> {
        let (dir, mut ctl) = session()?;
        let path = dir.0.join("effect.clap");
        fs::copy(
            std::env::var_os("RIZZ_TEST_PLUGIN").context("RIZZ_TEST_PLUGIN")?,
            &path,
        )?;
        let mut cache = ScanCache::new();
        cache.upsert(rizz_plugin::CacheEntry {
            key: FileKey::from_file(&path)?,
            status: rizz_plugin::EntryStatus::Ok {
                plugins: rizz_plugin_clap::scan_one(&path)?,
            },
        });
        ctl.adopt_scan(cache.clone());
        let track = ctl.project().tracks()[0].id();
        let device = ctl.add_effect(DeviceTarget::Track(track), PLUGIN)?;
        let slot = ctl.project().tracks()[0].devices()[0].clone();
        let DeviceKind::Clap { instance, .. } = slot.kind() else {
            unreachable!()
        };
        let target = (track, device, *instance);
        let params = ctl.plugin_automation_params(target)?;
        assert_eq!(params.len(), 1);
        let p = &params[0];
        assert_eq!(p.info.id, 1);
        assert_eq!(ctl.plugin_automation_ids(*instance, &params), [1]);
        ctl.change_effect(DeviceTarget::Track(track), device, Some(false))?;
        assert!(ctl.plugin_live(*instance));
        assert!(ctl.plugin_automation_ids(*instance, &params).is_empty());
        assert!(ctl.plugin_automation_params(target).is_err());
        assert!(ctl.undo()?);
        assert_eq!(ctl.plugin_automation_ids(*instance, &params), [1]);
        assert!(
            ctl.plugin_automation_params((track, device, Id::new()))
                .is_err()
        );
        let before = ctl.project().clone();
        let revision = ctl.document_revision();
        let mut stale = p.clone();
        stale.value = Some(0.125);
        assert!(
            ctl.edit_plugin_automation(&before, revision, target, &stale, None, Some(A))
                .is_err()
        );
        let copy = Arc::new(before.as_ref().clone());
        assert!(
            ctl.edit_plugin_automation(&copy, revision, target, p, None, Some(A))
                .is_err()
        );
        ctl.edit_plugin_automation(&before, revision, target, p, None, Some(A))?;
        assert_eq!(ctl.document_revision(), revision + 1);
        assert_eq!(ctl.plugin_automation_lane(target, p)?.points, [A]);
        assert_eq!(ctl.project().tracks()[0].devices()[0], slot);
        assert!(ctl.undo()?);
        assert!(Arc::ptr_eq(&before, ctl.project()));
        assert!(
            ctl.edit_plugin_automation(&before, revision, target, p, None, Some(B))
                .is_err()
        );
        assert!(ctl.redo()?);
        let edit = |ctl: &mut Controller, old, new| {
            let doc = ctl.project().clone();
            ctl.edit_plugin_automation(&doc, ctl.document_revision(), target, p, old, new)
        };
        let plan = ctl.audio.plan.clone();
        let rev = ctl.document_revision();
        edit(&mut ctl, Some(A), Some(A))?;
        assert!(Arc::ptr_eq(&plan, &ctl.audio.plan));
        assert_eq!(ctl.document_revision(), rev);
        drop(plan);
        edit(&mut ctl, Some(A), Some(B))?;
        edit(&mut ctl, Some(B), None)?;
        assert!(ctl.plugin_automation_lane(target, p)?.points.is_empty());
        assert!(ctl.undo()?);
        let saved = ctl.save_copy()?;
        drop(ctl);
        let mut ctl = Controller::open_preserving(&saved, true)?;
        assert!(ctl.plugin_automation_params(target).is_err());
        ctl.adopt_scan(cache);
        ctl.activate_effect(device)?;
        let live = ctl.plugin_automation_params(target)?;
        assert_eq!(ctl.plugin_automation_lane(target, &live[0])?.points, [B]);
        Ok(())
    }
}
