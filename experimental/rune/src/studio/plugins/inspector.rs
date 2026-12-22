//! Single UI-thread snapshot boundary for the native inspector and library.
//! No plugin calls during row layout. Never use a visible row or insert index
//! as a write address: both can change while the pointer is down.
use super::Studio;
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId, ProjectId, edit::DeviceTarget};
use rizz_engine::automation::{Lanes, Parameter, Point, Shape};
use rizz_plugin_clap::param_ui::GenericParam;
use std::time::{Duration, Instant};

#[cfg(feature = "workspace-experimental")]
#[path = "paging.rs"]
mod paging;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    session: ProjectId,
    revision: u64,
    owner: DeviceTarget,
    device: DeviceId,
    instance: PluginInstanceId,
    enabled: bool,
    library: bool,
}

fn selected(s: &Studio) -> Option<Target> {
    if s.welcome.is_some() || s.prompt.is_some() || s.project_path.active() {
        return None;
    }
    if s.page != crate::Page::Plugins {
        let (owner, slot, locked) = crate::fx::external_selection(s)?;
        let DeviceKind::Clap { instance, .. } = slot.kind() else {
            return None;
        };
        return s.song.ctl.plugin_live(*instance).then_some(Target {
            session: s.session_id,
            revision: s.song.ctl.document_revision(),
            owner,
            device: slot.id(),
            instance: *instance,
            enabled: slot.enabled() && !locked,
            library: false,
        });
    }
    let doc = s.song.doc();
    let (owner, slots) = match doc.tracks().get(s.track).filter(|_| !s.plugins.master) {
        Some(t) => (DeviceTarget::Track(t.id()), t.devices()),
        None => (DeviceTarget::Master, doc.master().devices()),
    };
    // Same clamped external-insert order as the library, including the
    // usize::MAX sentinel used immediately after an insert.
    let mut selected = None;
    for (i, slot) in slots
        .iter()
        .filter(|d| matches!(d.kind(), DeviceKind::Clap { .. }))
        .enumerate()
    {
        selected = Some(slot);
        if i == s.plugins.index {
            break;
        }
    }
    let slot = selected?;
    let DeviceKind::Clap { instance, .. } = slot.kind() else {
        return None;
    };
    s.song.ctl.plugin_live(*instance).then_some(Target {
        session: s.session_id,
        revision: s.song.ctl.document_revision(),
        owner,
        device: slot.id(),
        instance: *instance,
        enabled: slot.enabled(),
        library: true,
    })
}

#[derive(Default)]
pub(super) struct Inspector {
    target: Option<Target>,
    generation: u64,
    next: Option<Instant>,
    rows: Vec<GenericParam>,
    automation: Vec<u32>,
    bank: Option<Lanes>,
    error: Option<String>,
}

impl Inspector {
    pub(super) fn retire(&mut self) {
        self.target = None;
        self.generation = self.generation.wrapping_add(1);
        self.next = None;
        self.rows.clear();
        self.automation.clear();
        self.bank = None;
        self.error = None;
    }

    fn refresh(
        &mut self,
        target: Option<Target>,
        now: Instant,
        read: impl FnOnce(PluginInstanceId) -> anyhow::Result<Vec<GenericParam>>,
    ) -> bool {
        let switched = target != self.target;
        if switched {
            self.retire();
            self.target = target;
        }
        let Some(target) = target else {
            return switched;
        };
        if self.next.is_some_and(|next| next > now) {
            return false;
        }
        self.next = Some(now + Duration::from_millis(200));
        let (rows, error) = match read(target.instance) {
            Ok(mut rows) => {
                // A hidden duplicate can be just as ambiguous to the host as
                // two visible parameters. Never offer edits for such a bank.
                let mut ids = std::collections::HashSet::with_capacity(rows.len());
                let duplicate = rows.iter().find(|row| !ids.insert(row.info.id));
                if let Some(row) = duplicate {
                    (
                        Vec::new(),
                        Some(format!(
                            "Duplicate plug-in parameter ID {} · editing disabled",
                            row.info.id
                        )),
                    )
                } else {
                    rows.retain(|p| !p.info.is_hidden);
                    (rows, None)
                }
            }
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        if !switched && self.rows == rows && self.error == error {
            return false;
        }
        if !switched
            && !self
                .rows
                .iter()
                .map(|p| &p.info)
                .eq(rows.iter().map(|p| &p.info))
        {
            self.generation = self.generation.wrapping_add(1);
        }
        self.rows = rows;
        self.error = error;
        true
    }
}

pub(super) fn poll(s: &mut Studio) -> bool {
    let target = selected(s);
    let same_instance = target.map(|t| (t.session, t.instance))
        == s.plugins.inspector.target.map(|t| (t.session, t.instance));
    if !same_instance {
        s.plugins.param = 0;
    }
    let ctl = &s.song.ctl;
    let inspector = &mut s.plugins.inspector;
    let old_generation = inspector.generation;
    let anchor = inspector
        .rows
        .get(s.plugins.param)
        .filter(|_| same_instance)
        .map(|p| p.info.id);
    let mut eligible = None;
    let changed = inspector.refresh(target, Instant::now(), |instance| {
        let rows = ctl.effect_params(instance)?;
        if let Some(Target {
            owner: DeviceTarget::Track(track),
            enabled: true,
            library: false,
            ..
        }) = target
        {
            if !ctl.track_locked(track)? {
                eligible = Some(ctl.plugin_automation_ids(instance, &rows));
            }
        }
        Ok(rows)
    });
    if old_generation != inspector.generation {
        #[cfg(feature = "workspace-experimental")]
        {
            s.plugins.param = paging::reanchor(&inspector.rows, anchor);
        }
        #[cfg(not(feature = "workspace-experimental"))]
        {
            s.plugins.param = inspector
                .rows
                .iter()
                .position(|row| Some(row.info.id) == anchor)
                .unwrap_or(0);
        }
    }
    if let Some(ids) = eligible
        && (changed || ids != inspector.automation)
    {
        if let Some(Target {
            owner: DeviceTarget::Track(track),
            ..
        }) = target
        {
            inspector.bank = s.song.doc().track(track).and_then(|t| Lanes::read(t).ok());
        }
        inspector.automation = ids;
        return true;
    }
    changed
}

pub(super) struct Snapshot<'a> {
    pub rows: &'a [GenericParam],
    pub generation: u64,
    pub target: Target,
}

pub(super) fn snapshot(s: &Studio) -> Result<Snapshot<'_>, &str> {
    let state = &s.plugins.inspector;
    let target = selected(s)
        .filter(|t| Some(*t) == state.target)
        .ok_or("Reading plugin parameters…")?;
    if let Some(message) = &state.error {
        return Err(message);
    }
    Ok(Snapshot {
        rows: &state.rows,
        generation: state.generation,
        target,
    })
}

/// Begin captures the original value and scope. Local previews don't touch
/// the host. Dropping the gesture cancels it without compensating writes.
#[derive(Clone)]
pub(super) struct Gesture {
    target: Target,
    generation: u64,
    before: GenericParam,
}

impl Snapshot<'_> {
    pub fn page(&self, first: usize, delta: i32) -> impl Fn(&mut Studio) + use<> {
        let generation = self.generation;
        let target = self.target;
        move |s| {
            let inspector = &s.plugins.inspector;
            if selected(s) != Some(target)
                || inspector.generation != generation
                || s.plugins.param != first
            {
                return;
            }
            #[cfg(feature = "workspace-experimental")]
            {
                s.plugins.param = paging::step(&inspector.rows, first, delta);
            }
            #[cfg(not(feature = "workspace-experimental"))]
            {
                s.plugins.param = first
                    .saturating_add_signed(delta as isize)
                    .min(inspector.rows.len().saturating_sub(1));
            }
        }
    }

    pub fn point_controls(
        &self,
        s: &Studio,
        row: &GenericParam,
        p: &super::Palette,
        u: f32,
    ) -> Option<rune::El> {
        let inspector = &s.plugins.inspector;
        if !inspector.automation.contains(&row.info.id) {
            return None;
        }
        let bank = inspector.bank.as_ref()?;
        let tick = s.position.max(0);
        let point = bank
            .lanes
            .iter()
            .find(|lane| {
                lane.device == self.target.device
                    && matches!(lane.parameter, Parameter::Plugin {id,..} if id == row.info.id)
            })
            .and_then(|lane| {
                lane.points
                    .binary_search_by_key(&tick, |point| point.tick)
                    .ok()
                    .map(|index| lane.points[index])
            });
        let value = row.value?;
        let next = Point {
            tick,
            value,
            shape: point.map_or(Shape::Linear, |p| p.shape),
        };
        let write = self.begin(row);
        let remove = write.clone();
        let key = format!("param-lane-{}-{}-{tick}", write.key(), self.target.revision);
        let ready = !s.playing && !s.song.ctl.plugin_changes_pending();
        let label = if point.is_some() { "Replace" } else { "Write" };
        let hint = if s.playing {
            "Stop playback to edit a point".into()
        } else if !ready {
            "Waiting for the last plugin edit to commit".into()
        } else {
            format!(
                "{label} {} automation at tick {tick} with the current setting",
                row.info.name
            )
        };
        let mut controls = rune::el().key(key.clone()).size(110. * u, 29. * u).child(
            p.control(
                &format!("{key}-write"),
                label,
                70.,
                point.is_some(),
                move |s| write.point(s, tick, point, Some(next)),
            )
            .press_on_return()
            .disabled(!ready || point == Some(next))
            .label(hint.clone())
            .help(hint)
            .absolute(0., 0.),
        );
        if let Some(old) = point {
            controls = controls.child(
                p.control(&format!("{key}-remove"), "×", 30., false, move |s| {
                    remove.point(s, tick, Some(old), None)
                })
                .press_on_return()
                .disabled(!ready)
                .label(format!("Remove {} point at tick {tick}", row.info.name))
                .help(format!("Remove point · {tick} ticks · value {}", old.value))
                .absolute(75. * u, 0.),
            );
        }
        Some(controls)
    }

    pub fn begin(&self, row: &GenericParam) -> Gesture {
        Gesture {
            target: self.target,
            generation: self.generation,
            before: row.clone(),
        }
    }
}

impl Gesture {
    fn point(&self, s: &mut Studio, tick: i64, old: Option<Point>, new: Option<Point>) {
        let DeviceTarget::Track(track) = self.target.owner else {
            return;
        };
        if selected(s) != Some(self.target)
            || !self.target.enabled
            || s.playing
            || s.position.max(0) != tick
            || self.generation != s.plugins.inspector.generation
        {
            return;
        }
        let doc = s.song.doc().clone();
        s.run(|ctl| {
            ctl.edit_plugin_automation(
                &doc,
                self.target.revision,
                (track, self.target.device, self.target.instance),
                &self.before,
                old,
                new,
            )
        });
    }

    pub fn key(&self) -> String {
        format!(
            "{}-{}-{}-{}-{}",
            self.target.session,
            self.target.instance,
            self.generation,
            self.before.info.id,
            self.before.normalized.map_or(0, f64::to_bits)
        )
    }

    pub fn commit(&self, s: &mut Studio, normalized: f64) {
        if selected(s) != Some(self.target)
            || s.plugins.inspector.generation != self.generation
            || !self.target.enabled
        {
            return;
        }
        s.run(|ctl| {
            ctl.commit_effect_param(
                self.target.owner,
                self.target.device,
                self.target.instance,
                &self.before,
                normalized,
            )
        });
        s.plugins.inspector.next = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn target() -> Target {
        Target {
            session: ProjectId::new(),
            revision: 1,
            owner: DeviceTarget::Master,
            device: DeviceId::new(),
            instance: PluginInstanceId::new(),
            enabled: true,
            library: true,
        }
    }

    #[test]
    fn hidden_inspector_never_queries_and_reselection_retires_old_gestures() {
        let mut state = Inspector::default();
        let a = target();
        let b = Target {
            instance: PluginInstanceId::new(),
            ..a
        };
        let now = Instant::now();
        assert!(!state.refresh(None, now, |_| panic!("hidden")));
        assert!(state.refresh(Some(a), now, |id| {
            assert_eq!(id, a.instance);
            Ok(vec![])
        }));
        let first = state.generation;
        assert!(!state.refresh(Some(a), now, |_| panic!("read twice in one tick")));
        assert!(state.refresh(Some(b), now, |id| {
            assert_eq!(id, b.instance);
            anyhow::bail!("offline")
        }));
        assert_eq!(state.error.as_deref(), Some("offline"));
        assert!(state.refresh(Some(a), now, |_| Ok(vec![])));
        assert_ne!(state.generation, first);
        assert!(state.error.is_none());
        assert!(state.refresh(None, now, |_| panic!("unmounted")));
        assert!(state.target.is_none());
    }
}
