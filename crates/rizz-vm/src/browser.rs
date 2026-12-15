//! Browser activation and insert planning. The host owns gestures, frozen
//! track checks and the single history transaction for the returned commands.
pub mod audition;
pub mod catalog;
use rizz_core::{
    BuiltinKind, DeviceId, DeviceKind, Document, TrackId,
    edit::{DeviceTarget, EditCommand},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundKind {
    Device(BuiltinKind),
    Chain(&'static str),
    Inspire(&'static str),
    Forge(&'static str),
    MusicRack(&'static str),
    DrumKit(&'static str),
    Style(&'static str),
    Audio,
    Midi,
    Rack,
    Project,
}

/// Resolve `Selected` at dispatch. For a slot drop, retain the identity of
/// the device immediately after the drop point, or `None` at the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTarget {
    Selected,
    Track(TrackId),
    Slot(DeviceTarget, usize, Option<DeviceId>),
    NewSong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibraryAction {
    pub kind: SoundKind,
    pub target: LibraryTarget,
}

/// Bind the action to the projection that supplied the drop target. A new
/// project may start at the same generation, and Undo can restore the same
/// slot neighbors. Neither permits a queued drop to cross revisions.
#[derive(Debug)]
pub struct QueuedActivation {
    epoch: u64,
    generation: u64,
    action: LibraryAction,
}

impl QueuedActivation {
    pub fn new(epoch: u64, generation: u64, action: LibraryAction) -> Self {
        Self {
            epoch,
            generation,
            action,
        }
    }

    /// Consume once, just before dispatch. An open edit gesture has no
    /// stable generation. A successful check still requires `plan_insert`
    /// for device and chain actions and the usual session edit guards.
    #[must_use]
    pub fn resolve(self, epoch: u64, generation: Option<u64>) -> Option<LibraryAction> {
        (self.epoch == epoch && Some(self.generation) == generation).then_some(self.action)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertError {
    TrackRemoved,
    OrderChanged,
    Unsupported,
}

impl SoundKind {
    /// Plan against the current document. Append when `slot` is absent.
    /// The caller dispatches immediately within the same checked revision.
    ///
    /// # Errors
    /// Missing track, stale slot anchor, or unavailable item or chain stage.
    pub fn plan_insert(
        self,
        document: &Document,
        target: DeviceTarget,
        slot: Option<(usize, Option<DeviceId>)>,
    ) -> Result<Vec<EditCommand>, InsertError> {
        let devices = match target {
            DeviceTarget::Track(id) => document
                .track(id)
                .ok_or(InsertError::TrackRemoved)?
                .devices(),
            DeviceTarget::Master => document.master().devices(),
        };
        let (index, next) = slot.unwrap_or((devices.len(), None));
        if index > devices.len() || devices.get(index).map(|d| d.id()) != next {
            return Err(InsertError::OrderChanged);
        }
        self.insert_at(target, index)
            .ok_or(InsertError::Unsupported)
    }

    /// Expand at an already validated position. Use `plan_insert` for drops.
    pub fn insert_at(self, target: DeviceTarget, index: usize) -> Option<Vec<EditCommand>> {
        let mut commands = Vec::new();
        let stage = |commands: &mut Vec<EditCommand>, kind, index| {
            if rizz_dsp::builtin_params(kind).is_empty() {
                return None;
            }
            let id = DeviceId::new();
            commands.push(EditCommand::AddDevice {
                target,
                index,
                id,
                kind: DeviceKind::Builtin(kind),
            });
            Some(id)
        };
        match self {
            Self::Device(kind) => {
                stage(&mut commands, kind, index)?;
            }
            Self::Chain(name) => {
                let stages = rizz_dsp::chains::FACTORY.iter().find(|c| c.1 == name)?.2;
                for (offset, &(kind, settings)) in stages.iter().enumerate() {
                    let id = stage(&mut commands, kind, index.checked_add(offset)?)?;
                    commands.extend(settings.iter().map(|&(key, value)| EditCommand::SetParam {
                        device: id,
                        key: key.into(),
                        value,
                    }));
                }
            }
            _ => return None,
        }
        Some(commands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{DeviceSlot, ProjectId, ProjectMeta, Rgb, Track};
    use std::sync::Arc;

    fn document() -> Document {
        Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Test",
            "2026-12-15T00:00:00Z",
            "test",
        ))
    }

    #[test]
    fn browser_insertion_rechecks_the_track_and_the_adjacent_device() {
        let id = TrackId::new();
        let target = DeviceTarget::Track(id);
        let kind = SoundKind::Device(BuiltinKind::Filter);
        let next = DeviceId::new();
        let slot = Arc::new(DeviceSlot::new(
            next,
            DeviceKind::Builtin(BuiltinKind::GainPan),
        ));
        let t = Track::new(id, "Bass", Rgb::new(2, 3, 4)).with_devices(vec![slot]);
        let doc = document().with_track(Arc::new(t));
        assert_eq!(
            kind.plan_insert(&document(), target, None).unwrap_err(),
            InsertError::TrackRemoved
        );
        for stale in [
            (0, None),
            (0, Some(DeviceId::new())),
            (1, Some(next)),
            (2, None),
        ] {
            assert_eq!(
                kind.plan_insert(&doc, target, Some(stale)).unwrap_err(),
                InsertError::OrderChanged
            );
        }
        for (anchor, position) in [(Some((0, Some(next))), 0), (Some((1, None)), 1), (None, 1)] {
            let commands = kind.plan_insert(&doc, target, anchor).unwrap();
            assert!(
                matches!(commands.as_slice(), [EditCommand::AddDevice { target: t, id, index, .. }]
                if *t == target && *index == position && *id != next)
            );
        }
        assert_eq!(doc.track(id).unwrap().devices().len(), 1);
    }

    #[test]
    fn queued_drop_rejects_reopen_edit_undo_and_open_gesture_even_at_the_same_slot() {
        let drop = LibraryAction {
            kind: SoundKind::Chain("Slate Punch"),
            target: LibraryTarget::Slot(DeviceTarget::Master, 0, None),
        };
        let queued = || QueuedActivation::new(3, 9, drop);
        assert_eq!(queued().resolve(4, Some(9)), None);
        assert_eq!(queued().resolve(3, Some(11)), None);
        assert_eq!(queued().resolve(3, None), None);
        assert_eq!(queued().resolve(3, Some(9)), Some(drop));
    }

    #[test]
    fn browser_unavailable_slots_are_never_new_devices() {
        let doc = document();
        let registered = rizz_dsp::available_builtins().count();
        assert!(matches!(registered, 21 | 24));
        for kind in BuiltinKind::ALL {
            let result = SoundKind::Device(kind).plan_insert(&doc, DeviceTarget::Master, None);
            let reserved = matches!(
                kind,
                BuiltinKind::FreqShift | BuiltinKind::Transient | BuiltinKind::Formant
            );
            if registered == 24 || !reserved {
                assert!(
                    matches!(result.unwrap().as_slice(), [EditCommand::AddDevice {
                    target: DeviceTarget::Master, index: 0, kind: DeviceKind::Builtin(k), ..
                }] if *k == kind)
                );
            } else {
                assert_eq!(result.unwrap_err(), InsertError::Unsupported);
            }
        }
        for item in [
            SoundKind::Forge("Crosswalk"),
            SoundKind::Chain("unknown"),
            SoundKind::Midi,
        ] {
            assert_eq!(
                item.plan_insert(&doc, DeviceTarget::Master, None)
                    .unwrap_err(),
                InsertError::Unsupported
            );
        }
    }
}
