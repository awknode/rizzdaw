//! Mix Map edits use the same document, plugin checkpoint and plan lifecycle
//! as arrangement edits, including undo/redo across view changes.

use super::*;
use rizz_core::{Passthrough, Rgb, Track, TrackId};
use rizz_engine::mix::{Patch, Role, v2, validate_graph};
use rizz_ui::vm::mixer::{Action, Duck, Intent, ReturnKind, SendSlot, Strip};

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
    /// Decode once per document revision. Share picker labels across channels.
    pub(crate) fn mixer_strips(&self) -> Vec<Strip> {
        let Some(revision) = self.edit_generation() else {
            return vec![];
        };
        let patches: Vec<_> = self
            .document()
            .tracks()
            .iter()
            .filter_map(|t| Some((t, v2::Patch::read(t).ok()?)))
            .collect();
        let sources: Arc<[_]> = patches
            .iter()
            .map(|(t, _)| (t.id(), t.name().to_owned()))
            .collect();
        let destinations: Arc<[_]> = patches
            .iter()
            .filter(|(_, p)| p.role != v2::Role::Track)
            .map(|(t, _)| (t.id(), t.name().to_owned()))
            .collect();
        patches
            .into_iter()
            .map(|(t, p)| Strip {
                revision,
                track: t.id(),
                output: p.output,
                sends: p
                    .sends
                    .iter()
                    .map(|s| SendSlot {
                        target: s.target,
                        db: s.db,
                        pre: s.tap == v2::Tap::PreFader,
                    })
                    .collect(),
                duck: Duck {
                    source: p.duck_from,
                    amount_db: p.duck.amount_db,
                    attack_ms: p.duck.attack_ms,
                    release_ms: p.duck.release_ms,
                    muted_trigger: p.duck.key_tap == v2::Tap::PreFader,
                },
                keys: t
                    .devices()
                    .iter()
                    .filter_map(|d| match d.kind() {
                        DeviceKind::Builtin(kind) if rizz_dsp::key::supports_key(*kind) => Some((
                            d.id(),
                            p.device_keys
                                .iter()
                                .find(|k| k.device == d.id())
                                .map(|k| k.source),
                        )),
                        _ => None,
                    })
                    .collect(),
                sources: sources.clone(),
                destinations: destinations.clone(),
            })
            .collect()
    }

    pub(crate) fn apply_mixer_intent(&mut self, intent: Intent) -> Result<(), String> {
        if self.edit_generation() != Some(intent.revision)
            || !self
                .mixer_strips()
                .iter()
                .any(|s| s.track == intent.track && s.accepts(intent))
        {
            return Err("Routing changed; reopen the mixer controls and retry".into());
        }
        let id = intent.track;
        let mut p = v2::Patch::read(self.document().track(id).ok_or("Missing channel")?)?;
        let tap = |pre| {
            if pre {
                v2::Tap::PreFader
            } else {
                v2::Tap::PostFader
            }
        };
        let label = match intent.action {
            Action::Add(kind) => return self.add_return(kind).map(|_| ()),
            Action::Send { index, value } => {
                if let Some(s) = value {
                    let send = v2::Send {
                        target: s.target,
                        db: s.db,
                        tap: tap(s.pre),
                    };
                    if index == p.sends.len() {
                        p.sends.push(send)
                    } else {
                        p.sends[index] = send
                    }
                } else {
                    let removed = p.sends.remove(index);
                    if p.sends.is_empty() {
                        p.idle_send_db = removed.db.min(0.);
                    }
                }
                "Edit Send"
            }
            Action::Duck(d) => {
                p.duck_from = d.source;
                p.duck.amount_db = d.amount_db;
                p.duck.attack_ms = d.attack_ms;
                p.duck.release_ms = d.release_ms;
                p.duck.key_tap = tap(d.muted_trigger);
                "Edit Duck"
            }
            Action::Key { device, source } => {
                if let Some(source) = source {
                    if let Some(k) = p.device_keys.iter_mut().find(|k| k.device == device) {
                        k.source = source;
                    } else {
                        p.device_keys.push(v2::DeviceKey {
                            device,
                            source,
                            tap: v2::Tap::PostFader,
                        });
                    }
                } else {
                    p.device_keys.retain(|k| k.device != device);
                }
                "Edit Device Key"
            }
        };
        self.commit_mix(label, None, None, |t| {
            if t.id() != id {
                return Ok(None);
            }
            Ok(Some(p.apply(t)?.passthrough().clone()))
        })
    }

    pub(super) fn commit_mix(
        &mut self,
        label: &str,
        add: Option<(TrackId, String, Rgb)>,
        rename: Option<(TrackId, &str)>,
        edit: impl Fn(&Track) -> Result<Option<Passthrough>, String>,
    ) -> Result<(), String> {
        self.prepare_mix_edit()?;
        self.commit_prepared_mix(label, add, rename, edit)
    }

    fn commit_prepared_mix(
        &mut self,
        label: &str,
        add: Option<(TrackId, String, Rgb)>,
        rename: Option<(TrackId, &str)>,
        edit: impl Fn(&Track) -> Result<Option<Passthrough>, String>,
    ) -> Result<(), String> {
        if self
            .editor
            .edit_track_data(label, add, rename, edit, validate_graph)?
        {
            self.finish_mix_edit();
        }
        Ok(())
    }

    pub(super) fn commit_mix_at_generation(
        &mut self,
        label: &str,
        generation: u64,
        edit: impl Fn(&Track) -> Result<Option<Passthrough>, String>,
    ) -> Result<(), String> {
        // Preparation may checkpoint dirty plugin state into its own undo step.
        self.prepare_mix_edit()?;
        if self.edit_generation() != Some(generation) {
            return Err("Project edited during pass · discard the pass".into());
        }
        self.commit_prepared_mix(label, None, None, edit)
    }

    pub(crate) fn apply_routing_recipe(
        &mut self,
        name: &str,
        selected: TrackId,
        revision: u64,
    ) -> Result<(), String> {
        let recipe = rizz_engine::mix::recipes::ALL
            .iter()
            .find(|r| r.name == name)
            .ok_or("Unknown routing recipe")?;
        self.prepare_mix_edit()?;
        if self.selection().track != Some(selected) || self.edit_generation() != Some(revision) {
            return Err(
                "Selection or routing changed. Reopen the recipe to review its targets.".into(),
            );
        }
        let ids = rizz_ui::vm::mixer::recipe_targets(
            name,
            selected,
            self.document().tracks().iter().filter_map(|t| {
                let patch = v2::Patch::read(t).ok()?;
                (patch.role == v2::Role::Track).then_some((t.id(), t.name()))
            }),
        );
        let next = rizzdaw_cli::patch::routing_recipe::apply(self.document(), name, &ids)?;
        self.editor.commit_routing(recipe.label, next)?;
        self.finish_mix_edit();
        Ok(())
    }

    fn finish_mix_edit(&mut self) {
        // Routing and point data have no fast parameter slots.
        self.audio.rebuild = true;
        self.plugins.reconcile(self.editor.document());
    }

    fn prepare_mix_edit(&mut self) -> Result<(), String> {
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

    /// The existing map editor addresses only the first send. The full patch
    /// remains authoritative, including extra sends, tap points and key routes.
    pub(crate) fn map_fields(p: &v2::Patch) -> Patch {
        Patch {
            role: match p.role {
                v2::Role::Track => Role::Track,
                v2::Role::Room => Role::Room,
                v2::Role::Echo => Role::Echo,
                v2::Role::Group | v2::Role::Return => Role::Group,
            },
            output: p.output,
            send: p.sends.first().map(|s| s.target),
            send_db: p.sends.first().map_or(p.idle_send_db, |s| s.db),
            duck_from: p.duck_from,
            duck_db: p.duck.amount_db,
            volume: p.volume.clone(),
            pan: p.pan.clone(),
            cutoff: p.cutoff.clone(),
            position: p.position,
            ..Default::default()
        }
    }

    pub(crate) fn set_mix_patch(&mut self, id: TrackId, patch: Patch) -> Result<(), String> {
        let track = self
            .document()
            .tracks()
            .iter()
            .find(|t| t.id() == id)
            .ok_or("Select an existing track")?;
        let mut full = v2::Patch::read(track)?;
        let old = Self::map_fields(&full);
        if old.send_db <= 0. {
            patch.validate()?;
        } else if patch.version != 1 {
            return Err("Unsupported routing settings".into());
        }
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
        if old == patch {
            return self.commit_mix(label, None, None, |_| Ok(None));
        }
        if old.role != patch.role {
            full.role = v2::Patch::from(patch.clone()).role;
        }
        full.output = patch.output;
        match (full.sends.first_mut(), patch.send) {
            (Some(s), Some(target)) => {
                s.target = target;
                s.db = patch.send_db;
            }
            (None, Some(target)) => full.sends.push(v2::Send {
                target,
                db: patch.send_db,
                tap: v2::Tap::PostFader,
            }),
            (Some(_), None) => {
                full.sends.remove(0);
                if full.sends.is_empty() {
                    full.idle_send_db = patch.send_db.min(0.);
                }
            }
            (None, None) => full.idle_send_db = patch.send_db,
        }
        full.duck_from = patch.duck_from;
        full.duck.amount_db = patch.duck_db;
        full.position = patch.position;
        full.volume = patch.volume;
        full.pan = patch.pan;
        full.cutoff = patch.cutoff;
        self.commit_mix(label, None, None, |t| {
            if t.id() != id {
                return Ok(None);
            }
            Ok(Some(full.apply(t)?.passthrough().clone()))
        })
    }

    pub(crate) fn add_mix_bus(&mut self, role: Role) -> Result<TrackId, String> {
        self.add_return(match role {
            Role::Group => ReturnKind::Group,
            Role::Room => ReturnKind::Reverb,
            Role::Echo => ReturnKind::Delay,
            Role::Track => return Err("Choose a group, echo or room".into()),
        })
    }

    pub(crate) fn add_return(&mut self, kind: ReturnKind) -> Result<TrackId, String> {
        let (base, role) = match kind {
            ReturnKind::Reverb => ("Room", v2::Role::Room),
            ReturnKind::Delay => ("Echo", v2::Role::Echo),
            ReturnKind::Group => ("Group", v2::Role::Group),
            ReturnKind::Empty => ("Return", v2::Role::Return),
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
        let patch = v2::Patch {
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
            let mut patch = v2::Patch::read(t)?;
            if patch.position.take().is_none() {
                return Ok(None);
            }
            Ok(Some(patch.apply(t)?.passthrough().clone()))
        })
    }

    pub(super) fn check_mix_removal(&self, id: TrackId) -> Result<(), String> {
        for t in self.document().tracks() {
            let p = v2::Patch::read(t)?;
            if [p.output, p.duck_from].contains(&Some(id))
                || p.sends.iter().any(|s| s.target == id)
                || p.device_keys.iter().any(|k| k.source == id)
            {
                return Err(format!(
                    "Disconnect {} in Mix Map before removing this track",
                    t.name()
                ));
            }
        }
        Ok(())
    }
}
