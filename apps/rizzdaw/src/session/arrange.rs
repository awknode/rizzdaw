//! Flow edits the live timeline selection. Draft controls never touch history.
use super::{Capture, DocumentController, ModelAction, Session, UiModel};
use rizz_core::edit::EditCommand as Edit;
use rizz_core::{
    Clip, ClipId, ConstantTempoMap, Db, Document, FadeShape, Samples, Ticks, TimeMap, Track,
};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

mod duplicate;
mod panel;
#[cfg(test)]
mod tests;
mod time;
#[cfg(test)]
mod time_tests;

pub(super) const CROSSFADE: &str = "org.rizzdaw.crossfade.v1";

#[derive(Clone, Copy)]
enum Change {
    Move { delta: i64, ripple: bool },
    RippleDelete,
    Slip(i64),
    Gain(Db),
    Fades(Ticks, Ticks, FadeShape),
}

impl Change {
    fn label(self) -> &'static str {
        match self {
            Self::Move { ripple: false, .. } => "Move clips",
            Self::Move { ripple: true, .. } => "Ripple move",
            Self::RippleDelete => "Ripple delete",
            Self::Slip(_) => "Slip audio",
            Self::Gain(_) => "Clip gain",
            Self::Fades(..) => "Clip fades",
        }
    }

    fn plan(self, doc: &Document, selected: &[ClipId]) -> Result<Vec<Edit>, String> {
        let ids: HashSet<_> = selected.iter().copied().collect();
        let mut found = 0;
        let mut commands = Vec::new();
        for track in doc.tracks() {
            let clips: Vec<_> = track
                .clips()
                .iter()
                .filter(|c| ids.contains(&c.id()))
                .collect();
            let Some(first) = clips.first() else { continue };
            rizz_engine::freeze::ensure_editable(track)?;
            found += clips.len();
            match self {
                Self::RippleDelete => ripple_delete(track, &ids, &mut commands)?,
                Self::Move { delta, ripple } => {
                    for c in track.clips() {
                        if delta != 0
                            && (ids.contains(&c.id()) || (ripple && c.start() >= first.start()))
                        {
                            move_by(c, delta, &mut commands)?;
                        }
                    }
                }
                Self::Slip(delta) => slip(doc, track, &ids, delta, &mut commands)?,
                Self::Gain(gain_db) => {
                    for c in clips {
                        let gain = rizzdaw_cli::clip_gain::ClipGain::plan(track, c.id(), gain_db)?;
                        commands.extend(gain.command());
                    }
                }
                Self::Fades(fade_in, fade_out, shape) => {
                    for c in clips {
                        if (c.fade_in(), c.fade_out(), c.fade_shape()) != (fade_in, fade_out, shape)
                        {
                            commands.push(Edit::SetFade {
                                clip: c.id(),
                                fade_in,
                                fade_out,
                                shape,
                            });
                        }
                    }
                }
            }
        }
        if found == 0 || found != ids.len() {
            return Err("Select clips on the timeline first.".into());
        }
        Ok(commands)
    }
}

fn move_by(c: &Clip, delta: i64, commands: &mut Vec<Edit>) -> Result<(), String> {
    if c.start()
        .get()
        .checked_add(delta)
        .is_none_or(|s| s < 0 || s.checked_add(c.length().get()).is_none())
    {
        return Err("Move would go outside the timeline. Choose a smaller offset.".into());
    }
    commands.push(Edit::MoveClip {
        clip: c.id(),
        dx: Ticks(delta),
        to_track: None,
    });
    Ok(())
}

// Close the union of selected intervals per track, keeping gaps. Reject
// ambiguous cuts through unselected layers instead of masking or trimming them.
fn ripple_delete(
    track: &Track,
    ids: &HashSet<ClipId>,
    commands: &mut Vec<Edit>,
) -> Result<(), String> {
    let mut cuts: Vec<(Ticks, Ticks)> = Vec::new();
    let mut clips = Vec::new();
    for c in track.clips().iter().filter(|c| ids.contains(&c.id())) {
        clips.push(c.id());
        if let Some((_, end)) = cuts.last_mut()
            && c.start() <= *end
        {
            *end = (*end).max(c.end());
        } else {
            cuts.push((c.start(), c.end()));
        }
    }
    commands.push(Edit::DeleteClips { clips });
    let mut cuts = cuts.into_iter().peekable();
    let mut removed = 0;
    for c in track.clips().iter().filter(|c| !ids.contains(&c.id())) {
        while let Some((start, end)) = cuts.next_if(|&(_, end)| end <= c.start()) {
            removed += (end - start).get();
        }
        if cuts.peek().is_some_and(|&(start, _)| start < c.end()) {
            return Err(format!(
                "Select all overlapping clips on {} before ripple delete.",
                track.name()
            ));
        }
        if removed > 0 {
            move_by(c, -removed, commands)?;
        }
    }
    Ok(())
}

fn slipped(doc: &Document, c: &Clip, delta: i64) -> Result<Clip, String> {
    let media = doc
        .media()
        .get(&c.media())
        .ok_or("Missing media reference")?;
    let map = ConstantTempoMap::new(doc.tempo(), media.native_rate()).map_err(|e| e.to_string())?;
    let frames = map.ticks_to_samples(Ticks(delta)).get();
    let length = map.ticks_to_samples(c.length()).get().max(1);
    let offset = c
        .source_offset()
        .get()
        .checked_add(frames)
        .filter(|&o| {
            o >= 0
                && o.checked_add(length)
                    .is_some_and(|end| end as u64 <= media.length_frames())
        })
        .ok_or_else(|| {
            format!(
                "{} has insufficient source audio. Trim first or slip less.",
                c.name()
            )
        })?;
    c.clone()
        .with_source_offset(Samples(offset))
        .map_err(|e| e.to_string())
}

// Core has no offset-only command. Replace in one batch, retaining IDs and
// the complete equal-start stack in insertion order (later clips win).
fn slip(
    doc: &Document,
    track: &Track,
    ids: &HashSet<ClipId>,
    delta: i64,
    commands: &mut Vec<Edit>,
) -> Result<(), String> {
    if delta == 0 {
        return Ok(());
    }
    for stack in track.clips().chunk_by(|a, b| a.start() == b.start()) {
        if !stack.iter().any(|c| ids.contains(&c.id())) {
            continue;
        }
        commands.push(Edit::DeleteClips {
            clips: stack.iter().map(|c| c.id()).collect(),
        });
        for c in stack {
            let clip = if ids.contains(&c.id()) {
                slipped(doc, c, delta)?
            } else {
                (**c).clone()
            };
            commands.push(Edit::AddClip {
                track: track.id(),
                clip,
            });
        }
    }
    Ok(())
}

fn batch(editor: &mut DocumentController, change: Change) -> Result<(), String> {
    let selected = editor.selection().clips;
    if matches!(change, Change::Slip(_))
        && editor
            .doc()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .any(|c| !c.audio && selected.contains(&c.id))
    {
        return Err("Slip works on audio clips. Print patterns to audio first.".into());
    }
    let commands = change.plan(editor.document(), &selected)?;
    if commands.is_empty() {
        return Err("No change. Adjust the values or bypass snap with Alt.".into());
    }
    editor.apply(ModelAction::BeginGesture(change.label().into()))?;
    let result = editor.edit_batch(&commands);
    editor.apply(ModelAction::EndGesture)?;
    result.map_err(|e| e.to_string())
}

impl Session {
    fn arrange_ready(&self) -> Result<(), String> {
        if self.read_only {
            return Err(rizz_persist::project::READ_ONLY_BANNER.into());
        }
        if self.waiting.is_some()
            || self.is_saving()
            || self.media.importing()
            || self.editor.undo_stack().in_gesture()
        {
            return Err("Finish the pending edit, import or save first.".into());
        }
        Ok(())
    }

    fn arrange_change(&mut self, change: Change) -> Result<(), String> {
        self.arrange_ready()?;
        batch(&mut self.editor, change)?;
        self.audio.rebuild = true;
        Ok(())
    }

    pub(super) fn time_edit(&mut self, op: time::TimeOp) -> Result<(), String> {
        self.arrange_ready()?;
        time::apply(&mut self.editor, op)?;
        self.audio.rebuild = true;
        self.plugins.reconcile(self.editor.document());
        Ok(())
    }

    fn duplicate_track(&mut self) -> Result<(), String> {
        self.arrange_ready()?;
        let now = Instant::now();
        self.poll_plugins(now);
        self.plugins.reconcile(self.editor.document());
        if self.plugins.pending()
            || self
                .plugins
                .capture(&mut self.editor, now, Capture::Checkpoint)?
                .is_none()
        {
            return Err("Wait for pending plugin edits, then retry.".into());
        }
        duplicate::track(&mut self.editor)?;
        self.audio.rebuild = true;
        self.plugins.reconcile(self.editor.document());
        Ok(())
    }

    fn arrange_action(&mut self, action: ModelAction) -> Result<(), String> {
        if !matches!(
            action,
            ModelAction::Transport(super::TransportCmd::Seek(_)) | ModelAction::Select(_)
        ) {
            self.arrange_ready()?;
        }
        let crossfade = matches!(action, ModelAction::Crossfade { .. });
        let old = self.document().clone();
        self.apply(action)?;
        if crossfade && Arc::ptr_eq(&old, self.document()) {
            return Err(
                "No change. Use two partially overlapping audio clips on one track.".into(),
            );
        }
        Ok(())
    }
}
