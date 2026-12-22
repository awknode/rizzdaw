//! Single UI-thread snapshot boundary for the native inspector and library.
//! No plugin calls during row layout. Never use a visible row or insert index
//! as a write address: both can change while the pointer is down.
use super::Studio;
use rizz_core::{DeviceId, DeviceKind, PluginInstanceId, ProjectId, edit::DeviceTarget};
use rizz_plugin_clap::param_ui::GenericParam;
use std::time::{Duration, Instant};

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
    error: Option<String>,
}

impl Inspector {
    pub(super) fn retire(&mut self) {
        self.target = None;
        self.generation = self.generation.wrapping_add(1);
        self.next = None;
        self.rows.clear();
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
                rows.retain(|p| !p.info.is_hidden);
                (rows, None)
            }
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        if !switched && self.rows == rows && self.error == error {
            return false;
        }
        self.rows = rows;
        self.error = error;
        true
    }
}

pub(super) fn poll(s: &mut Studio) -> bool {
    let target = selected(s);
    if target.map(|t| t.instance) != s.plugins.inspector.target.map(|t| t.instance) {
        s.plugins.param = 0;
    }
    let ctl = &s.song.ctl;
    s.plugins
        .inspector
        .refresh(target, Instant::now(), |instance| {
            ctl.effect_params(instance)
        })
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
    pub fn begin(&self, row: &GenericParam) -> Gesture {
        Gesture {
            target: self.target,
            generation: self.generation,
            before: row.clone(),
        }
    }
}

impl Gesture {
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

    fn target() -> Target {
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
