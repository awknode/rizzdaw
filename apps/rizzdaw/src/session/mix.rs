//! Mix Map edits use the same document, plugin checkpoint and plan lifecycle
//! as arrangement edits, including undo/redo across view changes.

use super::*;
use rizz_core::{Passthrough, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Role, validate_graph};

#[cfg(test)]
mod tests;

/// Stage the key removal against the original chain, where the insert still
/// exists. A failed move must leave both the binding and undo stack intact.
pub(super) fn apply_edit(editor: &mut DocumentController, action: &ModelAction) -> ActionResult {
    let (cmd, id, destination) = match action {
        ModelAction::Edit(cmd @ EditCommand::RemoveDevice { device }) => (cmd, device, None),
        ModelAction::Edit(cmd @ EditCommand::MoveDevice { device, target, .. }) => {
            (cmd, device, Some(*target))
        }
        _ => return track_tone::apply(editor, action),
    };
    let Some(owner) = editor.document().tracks().iter().find(|t| {
        destination != Some(DeviceTarget::Track(t.id()))
            && t.devices().iter().any(|slot| slot.id() == *id)
    }) else {
        return editor.apply(action.clone());
    };
    let mut patch = rizz_engine::mix::v2::Patch::read(owner)?;
    if !patch.device_keys.iter().any(|key| key.device == *id) {
        return editor.apply(action.clone());
    }
    patch.device_keys.retain(|key| key.device != *id);
    let unbound = patch.apply(owner)?;
    let mut next = editor.clone();
    let gesture = !next.undo_stack().in_gesture();
    if gesture {
        next.apply(ModelAction::BeginGesture(cmd.label().into()))?;
    }
    next.edit_recipes(
        cmd.label(),
        owner.id(),
        unbound.passthrough().clone(),
        |_| Ok(None),
    )?;
    let result = next.apply(action.clone())?;
    validate_graph(next.document())?;
    if gesture {
        next.apply(ModelAction::EndGesture)?;
    }
    *editor = next;
    Ok(result)
}

impl Session {
    pub(super) fn commit_mix(
        &mut self,
        label: &str,
        add: Option<(TrackId, String, Rgb)>,
        rename: Option<(TrackId, &str)>,
        edit: impl Fn(&Track) -> Result<Option<Passthrough>, String>,
    ) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.is_saving()
            || self.media.importing()
            || self.waiting.is_some()
            || self.editor.undo_stack().in_gesture()
        {
            return Err("Finish editing, saving or importing before changing the mix".into());
        }
        // These calls must synchronously return the new stable ID or report
        // failure. Never enqueue a speculative edit behind a plugin capture.
        let now = Instant::now();
        self.poll_plugins(now);
        self.plugins.reconcile(self.editor.document());
        if self.plugins.pending()
            || self
                .plugins
                .capture(&mut self.editor, now, Capture::Checkpoint)?
                .is_none()
        {
            return Err("Wait for pending plugin edits to finish, then retry".into());
        }
        if self
            .editor
            .edit_track_data(label, add, rename, edit, validate_graph)?
        {
            // Routing and point data have no fast parameter slots.
            self.audio.rebuild = true;
            self.plugins.reconcile(self.editor.document());
        }
        Ok(())
    }

    pub(crate) fn rename_mix_track(&mut self, id: TrackId, name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            return Err("Enter a name on one line.".into());
        }
        let name = name.trim();
        if name.chars().count() > 128 {
            return Err("Use 128 characters or fewer.".into());
        }
        self.commit_mix("Rename Track", None, Some((id, name)), |_| Ok(None))
    }

    pub(crate) fn set_mix_patch(&mut self, id: TrackId, patch: Patch) -> Result<(), String> {
        let track = self
            .document()
            .tracks()
            .iter()
            .find(|t| t.id() == id)
            .ok_or("Select an existing track")?;
        let old = Patch::read(track)?;
        patch.validate()?;
        // The compiler tolerates legacy dangling links. Don't introduce new
        // ones if a destination disappeared during a pointer gesture.
        for (target, previous) in [
            (patch.output, old.output),
            (patch.send, old.send),
            (patch.duck_from, old.duck_from),
        ] {
            if target != previous
                && let Some(id) = target
                && !self.document().tracks().iter().any(|t| t.id() == id)
            {
                return Err("That track no longer exists. Choose another track.".into());
            }
        }
        let label = if old.volume != patch.volume || old.pan != patch.pan {
            "Edit Automation"
        } else if old.position != patch.position {
            "Move Mix Card"
        } else {
            "Edit Routing"
        };
        self.commit_mix(label, None, None, |t| {
            if t.id() != id || old == patch {
                return Ok(None);
            }
            Ok(Some(patch.apply(t)?.passthrough().clone()))
        })
    }

    pub(crate) fn add_mix_bus(&mut self, role: Role) -> Result<TrackId, String> {
        let base = match role {
            Role::Group => "Group",
            Role::Room => "Room",
            Role::Echo => "Echo",
            Role::Track => return Err("Choose a group, echo or room".into()),
        };
        let tracks = self.document().tracks();
        let names: std::collections::HashSet<_> = tracks.iter().map(|t| t.name()).collect();
        let mut n = 1;
        while names.contains(format!("{base} {n}").as_str()) {
            n += 1;
        }
        let id = TrackId::new();
        let [r, g, b, _] = rizz_ui::theme::track_color(tracks.len()).to_array();
        let add = (id, format!("{base} {n}"), Rgb { r, g, b });
        let patch = Patch {
            role,
            ..Default::default()
        };
        self.commit_mix(&format!("Add {base}"), Some(add), None, |t| {
            if t.id() != id {
                return Ok(None);
            }
            Ok(Some(patch.apply(t)?.passthrough().clone()))
        })?;
        self.editor.apply(ModelAction::Select(Selection {
            track: Some(id),
            clips: vec![],
        }))?;
        Ok(id)
    }

    pub(crate) fn reset_mix_positions(&mut self) -> Result<(), String> {
        self.commit_mix("Reset Mix Layout", None, None, |t| {
            let mut patch = Patch::read(t)?;
            if patch.position.take().is_none() {
                return Ok(None);
            }
            Ok(Some(patch.apply(t)?.passthrough().clone()))
        })
    }

    pub(super) fn check_mix_removal(&self, id: TrackId) -> Result<(), String> {
        for t in self.document().tracks() {
            let p = Patch::read(t)?;
            if [p.output, p.send, p.duck_from].contains(&Some(id)) {
                return Err(format!(
                    "Disconnect {} in Mix Map before removing this track",
                    t.name()
                ));
            }
        }
        Ok(())
    }
}
