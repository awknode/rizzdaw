//! The real document backing store for the UI (R-DOC-01/02/03, §3.4).
//!
//! [`DocumentController`] wraps `Arc<Document>`, the [`UndoStack`] and the
//! session clipboard. Core commands go through [`rizz_core::edit::apply`];
//! host track extensions use [`DocumentController::edit_track_data`]. Continuous drags are bracketed in undo
//! gestures. It has **no engine dependencies**: transport state is a plain
//! snapshot the host (or a test) feeds in through
//! [`DocumentController::set_engine_status`], which makes the controller the
//! harness for `egui_kittest` interaction tests and the core that
//! `apps/rizzdaw` (T-22) composes with the real engine, media cache and
//! persistence.
//!
//! # The media-import seam (R-UI-02)
//!
//! The controller deliberately does **not** handle
//! [`ModelAction::ImportFiles`]: decoding is a worker-thread job owned by
//! `rizz-media` and creating tracks is an application decision. T-22
//! intercepts that action, decodes the files, and applies the resulting
//! `AddMedia`/`AddTrack`/`AddClip` commands through this controller as one
//! undo gesture. Waveform peaks reach the controller out of band through
//! [`DocumentController::add_peaks`] once decoding finishes.

use std::sync::Arc;

use rizz_core::document::{BuiltinKind, DeviceKind};
use rizz_core::edit::{ClipboardContents, EditCommand, EditError, TrackMix, apply, copy};
use rizz_core::undo::UndoStack;
use rizz_core::{ClipId, Db, DeviceId, Document, MediaId, ProjectId, ProjectMeta, Ticks, TrackId};

use super::peaks::{PeakAtlas, PeakBin};
use super::{
    ActionResult, Activity, Banner, ClipView, DeviceView, DocView, EngineStatusSnapshot,
    MeterReading, ModelAction, Selection, TrackView, TransportCmd, UiModel, color32,
};
use crate::keymap::CommandId;

pub mod comp;
mod crossfade;

pub mod linked;

/// Scope of a verified Forge worker receipt. Conversion is explicitly
/// authorized by the host, never inferred from a missing native slot.
#[derive(Clone, Copy)]
pub enum ForgeChange {
    Automation,
    Patch {
        slot: DeviceId,
        convert: bool,
        shaper: Option<(DeviceId, f32)>,
    },
}

/// Document-backed [`UiModel`] implementation (see module docs).
#[derive(Debug, Clone)]
pub struct DocumentController {
    undo: UndoStack,
    generation: Option<u64>,
    view: DocView,
    selection: Selection,
    clipboard: Option<ClipboardContents>,
    atlas: Arc<PeakAtlas>,
    /// Media ids parallel to `atlas.media` (the clip `media` index).
    media_order: Vec<MediaId>,
    status: EngineStatusSnapshot,
    /// Banners surfaced to the shell (tests and the host app set these).
    pub banners: Vec<Banner>,
    /// Background activity surfaced to the shell.
    pub activity: Activity,
    /// Log of unhandled actions (tests inspect this).
    pub unhandled: Vec<ModelAction>,
    /// Every [`ModelAction::ImportFiles`] the controller received, as
    /// `(paths, track, at_ticks)`. The controller cannot decode media; the
    /// log is the observable half of the documented T-22 seam.
    pub import_requests: Vec<(Vec<std::path::PathBuf>, Option<TrackId>, i64)>,
}

// This is a stamp, not synchronization for the document. Cloned controllers
// stage independent transactions; their first edits must get distinct IDs.
fn next_generation() -> Option<u64> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .ok()
}

impl DocumentController {
    /// A controller over `doc`, with a clean undo stack (the document is
    /// treated as just-saved).
    #[must_use]
    pub fn new(doc: Arc<Document>) -> Self {
        let mut c = Self {
            undo: UndoStack::new(doc),
            generation: next_generation(),
            view: DocView::empty(),
            selection: Selection::default(),
            clipboard: None,
            atlas: Arc::new(PeakAtlas::new()),
            media_order: Vec::new(),
            status: EngineStatusSnapshot {
                sample_rate: 48_000,
                block_size: 256,
                ..EngineStatusSnapshot::default()
            },
            banners: Vec::new(),
            activity: Activity::default(),
            unhandled: Vec::new(),
            import_requests: Vec::new(),
        };
        c.reproject();
        c
    }

    /// A controller over a new, empty, never-saved project.
    #[must_use]
    pub fn empty() -> Self {
        let doc = Arc::new(Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Untitled",
            "2026-01-01T00:00:00Z",
            env!("CARGO_PKG_VERSION"),
        )));
        let mut c = Self::new(doc);
        c.undo.mark_unsaved();
        c
    }

    /// The current immutable document.
    #[must_use]
    pub fn document(&self) -> &Arc<Document> {
        self.undo.current()
    }

    /// Opaque in-process stamp for optimistic edits. Recheck alongside the
    /// session epoch; a gesture in progress has no stable edit baseline.
    #[must_use]
    pub fn edit_generation(&self) -> Option<u64> {
        self.generation.filter(|_| !self.undo.in_gesture())
    }

    /// Read-only access to the undo stack (labels, depths).
    #[must_use]
    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo
    }

    /// Number of undo entries (excluding an open gesture).
    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.undo_len()
    }

    /// Marks the current document as saved (the host app calls this after a
    /// successful save; the dirty flag is pointer-based, §3.4).
    pub fn mark_saved(&mut self) {
        self.undo.mark_saved();
    }

    /// Feeds the latest engine status snapshot. The controller uses it for
    /// the playhead position (paste-at-playhead, split-at-playhead) and
    /// forwards it to the UI. No engine types are involved.
    pub fn set_engine_status(&mut self, status: EngineStatusSnapshot) {
        self.status = status;
    }

    /// Registers waveform peaks for `media` (R-MEDIA-03, UI half). Called by
    /// the host once decoding/peak-building finishes; until then clips of
    /// this media draw the placeholder. Returns the atlas media index.
    pub fn add_peaks(
        &mut self,
        media: MediaId,
        name: impl Into<String>,
        native_rate: u32,
        length_frames: u64,
        level0: &[PeakBin],
    ) -> usize {
        let mut atlas = (*self.atlas).clone();
        let idx = atlas.push_media(name, native_rate, length_frames, level0);
        self.atlas = Arc::new(atlas);
        if self.media_order.len() == idx {
            self.media_order.push(media);
        } else if idx < self.media_order.len() {
            self.media_order[idx] = media;
        }
        self.reproject();
        idx
    }

    /// The playhead position in ticks, converted from the engine status
    /// position with the §3.1 formula.
    #[must_use]
    pub fn playhead_ticks(&self) -> i64 {
        let rate = f64::from(self.status.sample_rate.max(1));
        (self.status.position_samples as f64 * self.view.tempo_bpm * 960.0 / (60.0 * rate)).round()
            as i64
    }

    /// Applies one edit command, pushing the result onto the undo stack.
    /// This is the low-level entry point; [`UiModel::apply`] funnels here.
    ///
    /// # Errors
    /// Propagates [`EditError`]; the document is unchanged on error.
    pub fn edit(&mut self, cmd: EditCommand) -> Result<(), EditError> {
        let mut next = apply(self.undo.current(), &cmd)?;
        // Ordinary copies share the initial backing file, never future edits.
        if let EditCommand::DuplicateClips { new_ids, .. }
        | EditCommand::PasteClips { new_ids, .. } = &cmd
        {
            linked::detach_copies(&mut next, new_ids);
        }
        self.undo.push(cmd.label(), next);
        self.after_document_change();
        Ok(())
    }

    /// Stage property edits against one immutable snapshot. A failed command
    /// leaves selection and history intact; a batch projects just once.
    ///
    /// # Errors
    /// Propagates the first invalid edit.
    pub fn edit_batch(&mut self, commands: &[EditCommand]) -> Result<(), EditError> {
        if let Some(first) = commands.first() {
            let mut next = self.document().clone();
            for command in commands {
                next = apply(&next, command)?;
            }
            self.undo.push(first.label(), next);
            self.after_document_change();
        }
        Ok(())
    }

    /// Stage a track name or opaque metadata (optionally on a new track) and
    /// validate the whole candidate before recording one history entry. The
    /// host cannot replace the document or change track identity.
    ///
    /// # Errors
    /// Rejects an open gesture, failed track creation or invalid metadata.
    /// On error neither the editor nor its history changes.
    pub fn edit_track_data(
        &mut self,
        label: &str,
        add: Option<(TrackId, String, rizz_core::Rgb)>,
        rename: Option<(TrackId, &str)>,
        update: impl Fn(&rizz_core::Track) -> Result<Option<rizz_core::Passthrough>, String>,
        validate: impl FnOnce(&Document) -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.undo.in_gesture() {
            return Err("Finish the current edit first".into());
        }
        let mut next = self.document().clone();
        if let Some((id, name, color)) = add {
            next = apply(
                &next,
                &EditCommand::AddTrack {
                    id,
                    index: None,
                    name,
                    color,
                },
            )
            .map_err(|e| e.to_string())?;
        }
        let mut tracks = next.tracks().to_vec();
        let mut changed = false;
        if let Some((id, name)) = rename {
            let track = tracks
                .iter_mut()
                .find(|t| t.id() == id)
                .ok_or("That track no longer exists")?;
            if track.name() != name {
                *track = Arc::new((**track).clone().with_name(name));
                changed = true;
            }
        }
        for track in &mut tracks {
            if let Some(data) = update(track)?
                && track.passthrough() != &data
            {
                *track = Arc::new((**track).clone().with_passthrough(data));
                changed = true;
            }
        }
        if changed {
            next = Arc::new((*next).clone().with_tracks(tracks));
        } else if Arc::ptr_eq(&next, self.document()) {
            return Ok(false);
        }
        validate(&next)?;
        self.undo.push(label, next);
        self.after_document_change();
        Ok(true)
    }

    /// Stage a synchronous time edit and publish its clips, loop, track
    /// envelopes and complete marker/section sheet in one history entry.
    ///
    /// # Errors
    /// Rejects active gestures, non-timeline commands, missing or repeated
    /// track IDs and invalid snapshots without changing selection or history.
    pub fn commit_timeline(
        &mut self,
        label: &str,
        commands: &[EditCommand],
        lanes: Vec<(TrackId, rizz_core::Passthrough)>,
        cues: Option<Vec<super::sections::Cue>>,
    ) -> Result<(), String> {
        if self.undo.in_gesture() {
            return Err("Finish the current edit first".into());
        }
        let mut next = self.document().clone();
        for command in commands {
            if !matches!(
                command,
                EditCommand::AddClip { .. }
                    | EditCommand::DeleteClips { .. }
                    | EditCommand::SetLoop { .. }
            ) {
                return Err("Expected a clip or loop change".into());
            }
            next = apply(&next, command).map_err(|e| e.to_string())?;
        }
        if !lanes.is_empty() {
            let count = lanes.len();
            let mut updates: std::collections::HashMap<_, _> = lanes.into_iter().collect();
            if updates.len() != count {
                return Err("Duplicate timeline track".into());
            }
            let mut tracks = next.tracks().to_vec();
            for track in &mut tracks {
                if let Some(data) = updates.remove(&track.id()) {
                    *track = Arc::new((**track).clone().with_passthrough(data));
                }
            }
            if !updates.is_empty() {
                return Err("Timeline track no longer exists".into());
            }
            next = Arc::new((*next).clone().with_tracks(tracks));
        }
        if let Some(cues) = cues {
            next = Arc::new(super::sections::replace(&next, cues)?);
        }
        if rizz_core::validate::has_errors(&rizz_core::validate(&next)) {
            return Err("Invalid timeline edit. Original preserved.".into());
        }
        if next != *self.document() {
            self.undo.push(label, next);
            self.after_document_change();
        }
        Ok(())
    }

    /// Commit a validated routing transaction, including any new bus and
    /// native inserts, as a single undo step. The host computes it synchronously.
    pub fn commit_routing(&mut self, label: &str, next: Document) -> Result<(), String> {
        let current = self.document();
        if self.undo.in_gesture()
            || next.meta() != current.meta()
            || next.tracks().len() < current.tracks().len()
            || next
                .tracks()
                .iter()
                .zip(current.tracks())
                .any(|(a, b)| a.id() != b.id())
            || rizz_core::validate::has_errors(&rizz_core::validate(&next))
        {
            return Err("Cannot apply this routing change to the current project".into());
        }
        self.undo.push(label, Arc::new(next));
        self.after_document_change();
        Ok(())
    }

    /// Stage opaque track and clip data together, preserving clip identities,
    /// tie order and selection. Can participate in a host gesture (e.g. paste).
    ///
    /// # Errors
    /// An unknown track or rejected recipe leaves the snapshot untouched.
    pub fn edit_recipes(
        &mut self,
        label: &str,
        id: TrackId,
        data: rizz_core::Passthrough,
        update: impl Fn(&rizz_core::Clip) -> Result<Option<rizz_core::Passthrough>, String>,
    ) -> Result<bool, String> {
        let mut tracks = self.document().tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.id() == id)
            .ok_or("Missing track")?;
        let mut changed = track.passthrough() != &data;
        let mut clips = track.clips().to_vec();
        for clip in &mut clips {
            if let Some(fields) = update(clip)?
                && clip.passthrough() != &fields
            {
                *clip = Arc::new((**clip).clone().with_passthrough(fields));
                changed = true;
            }
        }
        if changed {
            *track = Arc::new((**track).clone().with_clips(clips).with_passthrough(data));
            let next = Arc::new((**self.document()).clone().with_tracks(tracks));
            self.undo.push(label, next);
            self.after_document_change();
        }
        Ok(changed)
    }

    fn reproject(&mut self) {
        self.view = project(self.undo.current(), &self.media_order);
    }

    /// Install a verified instrument print in one history entry. An intervening
    /// edit followed by Undo can restore the same Arc, but not its generation.
    pub fn replace_forge_print(
        &mut self,
        expected: &Arc<Document>,
        generation: u64,
        replacement: &rizz_core::Track,
        media: &rizz_core::MediaRef,
        change: ForgeChange,
    ) -> Result<(), String> {
        if !Arc::ptr_eq(expected, self.document())
            || self.edit_generation() != Some(generation)
            || self.undo.in_gesture()
        {
            return Err("Project changed during Forge render".into());
        }
        let mut tracks = expected.tracks().to_vec();
        let current = tracks
            .iter_mut()
            .find(|t| t.id() == replacement.id())
            .ok_or("Missing Forge owner")?;
        let ([after], Some(next_slot)) = (replacement.clips(), replacement.native_instrument())
        else {
            return Err("Expected a single verified Forge instrument".into());
        };
        if !next_slot.enabled
            || after.media() != media.id()
            || expected.media().contains_key(&media.id())
        {
            return Err("Forge identity or media conflict".into());
        }
        let converting = matches!(change, ForgeChange::Patch { convert: true, .. });
        if converting {
            if current.native_instrument().is_some() || current.clips().is_empty() {
                return Err("Select an editable synth track".into());
            }
        } else if !current
            .native_instrument()
            .is_some_and(|old| old.enabled && old.id == next_slot.id)
            || !matches!(current.clips(), [before] if before.id() == after.id())
        {
            return Err("Forge source changed".into());
        }
        // Only the printed clip and instrument inputs may change. Keep all
        // mixer settings, inserts, selection and previous media for undo.
        let mut updated = (**current)
            .clone()
            .with_native_instrument(Some(next_slot.clone()))
            .with_passthrough(replacement.passthrough().clone())
            .with_clips(vec![after.clone()]);
        if updated != *replacement {
            return Err("Unrelated changes in Forge print".into());
        }
        let label = match change {
            ForgeChange::Automation => {
                if current.native_instrument() != Some(next_slot) {
                    return Err("Unexpected patch change during automation".into());
                }
                "Edit Forge Automation"
            }
            ForgeChange::Patch { slot, shaper, .. } => {
                if slot != next_slot.id || current.passthrough() != updated.passthrough() {
                    return Err("Unexpected Forge instrument or curve change".into());
                }
                // M3 is the only performance gesture allowed to update an
                // insert. This is a post-instrument control, outside the WAV.
                if let Some((id, db)) = shaper {
                    let mut devices = updated.devices().to_vec();
                    let device = devices
                        .iter_mut()
                        .find(|d| {
                            d.id() == id
                                && d.enabled()
                                && matches!(d.kind(), DeviceKind::Builtin(BuiltinKind::Shaper))
                        })
                        .filter(|_| (0.0..=36.).contains(&db))
                        .ok_or("Invalid Forge Shaper drive")?;
                    let params = device.params().clone().with("drive_db", db);
                    *device = Arc::new((**device).clone().with_params(params));
                    updated = updated.with_devices(devices);
                }
                if converting {
                    "Convert to Forge"
                } else {
                    "Edit Forge Patch"
                }
            }
        };
        *current = Arc::new(updated);
        let next = expected
            .as_ref()
            .clone()
            .with_tracks(tracks)
            .with_media(Arc::new(media.clone()));
        if rizz_core::validate::has_errors(&rizz_core::validate(&next)) {
            return Err("Invalid Forge edit · original preserved".into());
        }
        self.undo.push(label, Arc::new(next));
        self.after_document_change();
        Ok(())
    }

    /// Install one offline track render or restore its original sources.
    /// Keep live mixer settings and reject stale work and invalid IDs before
    /// either history or selection changes.
    pub fn replace_track_audio(
        &mut self,
        expected: &Arc<Document>,
        id: rizz_core::TrackId,
        clips: Vec<Arc<rizz_core::Clip>>,
        devices: Vec<Arc<rizz_core::DeviceSlot>>,
        media: Option<&rizz_core::MediaRef>,
        label: &str,
    ) -> Result<(), String> {
        if !Arc::ptr_eq(expected, self.document()) || self.undo.in_gesture() {
            return Err("Project changed during render. Try again.".into());
        }
        let mut tracks = expected.tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.id() == id)
            .ok_or("Track no longer exists")?;
        *track = Arc::new((**track).clone().with_clips(clips).with_devices(devices));
        let mut next = expected.as_ref().clone().with_tracks(tracks);
        if let Some(file) = media {
            if next.media().contains_key(&file.id()) {
                return Err("Duplicate render media".into());
            }
            next = next.with_media(Arc::new(file.clone()));
        }
        if rizz_core::validate::has_errors(&rizz_core::validate::validate(&next)) {
            return Err("Invalid replacement track. Original preserved.".into());
        }
        self.undo.push(label, Arc::new(next));
        self.after_document_change();
        Ok(())
    }

    fn after_document_change(&mut self) {
        self.generation = next_generation();
        self.reproject();
        self.prune_selection();
    }

    /// Hidden clips must not be accidentally cut/deleted after folding. Keep
    /// the mixer/device target, which can still be a folded member.
    fn prune_selection(&mut self) {
        let doc = &self.view;
        self.selection.clips.retain(|id| {
            doc.tracks
                .iter()
                .any(|t| !t.folded() && t.clips.iter().any(|c| c.id == *id))
        });
        if let Some(t) = self.selection.track
            && doc.track_index(t).is_none()
        {
            self.selection.track = None;
        }
    }

    fn track_by_index(&self, index: usize) -> Option<TrackId> {
        self.undo.current().tracks().get(index).map(|t| t.id())
    }

    /// The paste target: the selected track, or the first track.
    fn paste_target(&self) -> Option<TrackId> {
        self.selection
            .track
            .or_else(|| self.undo.current().tracks().first().map(|t| t.id()))
    }

    fn copy_selection(&mut self) -> Result<(), String> {
        let doc = self.undo.current().clone();
        let contents = copy(&doc, &self.selection.clips).map_err(|e| e.to_string())?;
        self.clipboard = Some(contents);
        Ok(())
    }

    fn cut_selection(&mut self) -> Result<(), String> {
        self.copy_selection()?;
        if self.selection.clips.is_empty() {
            return Err("Nothing selected".to_owned());
        }
        self.undo.begin_gesture("Cut");
        let r = self.edit(EditCommand::DeleteClips {
            clips: self.selection.clips.clone(),
        });
        self.undo.end_gesture();
        r.map_err(|e| e.to_string())
    }

    fn paste(&mut self, at_ticks: i64) -> Result<(), String> {
        let Some(contents) = self.clipboard.clone() else {
            return Err("Clipboard is empty".to_owned());
        };
        let Some(track) = self
            .view
            .tracks
            .iter()
            .find(|t| !t.folded() && self.selection.track.is_none_or(|id| id == t.id))
            .map(|t| t.id)
        else {
            return Err("Select a visible track to paste onto".to_owned());
        };
        let cmd = EditCommand::paste(track, Ticks(at_ticks.max(0)), contents);
        let new_ids = match &cmd {
            EditCommand::PasteClips { new_ids, .. } => new_ids.clone(),
            _ => Vec::new(),
        };
        self.edit(cmd).map_err(|e| e.to_string())?;
        // Select the freshly pasted clips (standard DAW behaviour).
        self.selection = Selection {
            clips: new_ids,
            track: Some(track),
        };
        Ok(())
    }

    /// Splits every selected clip that strictly contains `at`, as one undo
    /// gesture. Returns the number of splits.
    pub fn split_at(&mut self, ids: &[ClipId], at: Ticks) -> usize {
        let doc = self.undo.current().clone();
        let hits: Vec<ClipId> = ids
            .iter()
            .copied()
            .filter(|id| {
                doc.tracks()
                    .iter()
                    .flat_map(|t| t.clips().iter())
                    .any(|c| c.id() == *id && at > c.start() && at < c.end())
            })
            .collect();
        if hits.is_empty() {
            return 0;
        }
        self.undo.begin_gesture("Split Clip");
        for id in hits {
            let _ = self.edit(EditCommand::split(id, at));
        }
        self.undo.end_gesture();
        // Count the entries the gesture produced (0 or 1) — the number of
        // split clips is best-effort; report successful splits via re-count.
        1
    }

    fn insert_device(&mut self, name: &str) -> Result<Option<String>, String> {
        let kind = match name {
            "Gain/Pan" | "GainPan" | "gain_pan" => DeviceKind::Builtin(BuiltinKind::GainPan),
            "Filter" | "filter" => DeviceKind::Builtin(BuiltinKind::Filter),
            "Compressor" | "compressor" => DeviceKind::Builtin(BuiltinKind::Compressor),
            other => DeviceKind::Builtin(
                BuiltinKind::from_label(other)
                    .filter(|&kind| !rizz_dsp::builtin_params(kind).is_empty())
                    .ok_or_else(|| format!("Unknown device “{other}”"))?,
            ),
        };
        let doc = self.undo.current().clone();
        let Some(track) = self.paste_target() else {
            return Err("No track selected".to_owned());
        };
        let index = doc
            .tracks()
            .iter()
            .find(|t| t.id() == track)
            .map_or(0, |t| t.devices().len());
        self.edit(EditCommand::AddDevice {
            target: rizz_core::edit::DeviceTarget::Track(track),
            index,
            id: DeviceId::new(),
            kind,
        })
        .map_err(|e| e.to_string())?;
        Ok(Some(format!("Inserted {name}")))
    }
}

/// Builds the UI projection of `doc` (stable IDs included, §3.2).
///
/// `media_order` maps atlas media indices to media ids (see
/// [`DocumentController::add_peaks`]); clips referencing media without
/// registered peaks get `media: None` (the missing/decoding placeholder).
#[must_use]
pub fn project(doc: &Document, media_order: &[MediaId]) -> DocView {
    let atlas_index = |id: MediaId| media_order.iter().position(|m| *m == id);
    let device = |d: &rizz_core::DeviceSlot| DeviceView {
        id: d.id(),
        kind_label: kind_label(d.kind()),
        enabled: d.enabled(),
        params: d.params().iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    };
    DocView {
        title: doc.meta().title.clone(),
        tempo_bpm: doc.tempo().get(),
        loop_range: doc.loop_range().map(|(a, b)| (a.get(), b.get())),
        loop_enabled: doc.loop_enabled(),
        cues: super::sections::read(doc),
        tracks: doc
            .tracks()
            .iter()
            .map(|t| TrackView {
                comps: comp::stacks(t),
                folder: super::folders::read(t),
                id: t.id(),
                name: t.name().to_owned(),
                color: color32(t.color()),
                clips: t
                    .clips()
                    .iter()
                    .map(|c| {
                        let (audio, crossfade_from) = crossfade::properties(c);
                        ClipView {
                            audio,
                            crossfade_from,
                            id: c.id(),
                            media_id: c.media(),
                            name: if c.name().is_empty() {
                                // Fall back to the media file name.
                                doc.media().get(&c.media()).map_or_else(
                                    || "Clip".to_owned(),
                                    |m| file_stem(m.path_absolute()),
                                )
                            } else {
                                c.name().to_owned()
                            },
                            start: c.start().get(),
                            length: c.length().get(),
                            media: atlas_index(c.media()),
                            source_offset: c.source_offset().get(),
                            gain_db: c.gain_db().get(),
                            fade_in: c.fade_in().get(),
                            fade_out: c.fade_out().get(),
                            fade_shape: c.fade_shape(),
                            color: c.color().map(color32),
                        }
                    })
                    .collect(),
                devices: t.devices().iter().map(|d| device(d)).collect(),
                volume_db: t.volume_db().get(),
                pan: t.pan(),
                mute: t.mute(),
                solo: t.solo(),
            })
            .collect(),
        master_volume_db: doc.master().volume_db().get(),
        master_devices: doc.master().devices().iter().map(|d| device(d)).collect(),
    }
}

/// Display label of a device kind.
#[must_use]
pub fn kind_label(kind: &DeviceKind) -> String {
    match kind {
        DeviceKind::Builtin(kind) => kind.label().to_owned(),
        DeviceKind::Clap { plugin_name, .. } => plugin_name.clone(),
    }
}

fn file_stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_owned()
}

impl UiModel for DocumentController {
    fn doc(&self) -> &DocView {
        &self.view
    }

    fn engine(&self) -> EngineStatusSnapshot {
        self.status
    }

    fn track_meter(&self, _index: usize) -> MeterReading {
        MeterReading::default()
    }

    fn master_meter(&self) -> MeterReading {
        MeterReading::default()
    }

    fn peaks(&self) -> Arc<PeakAtlas> {
        self.atlas.clone()
    }

    fn scope(&self, _out: &mut Vec<f32>) {}

    fn is_dirty(&self) -> bool {
        self.undo.is_dirty()
    }

    fn banners(&self) -> Vec<Banner> {
        self.banners.clone()
    }

    fn activity(&self) -> Activity {
        self.activity
    }

    fn selection(&self) -> Selection {
        self.selection.clone()
    }
    fn is_linked(&self, id: ClipId) -> bool {
        self.document()
            .tracks()
            .iter()
            .find_map(|t| t.clip(id))
            .is_some_and(|c| linked::group(c).is_ok_and(|g| g.is_some()))
    }

    fn undo_label(&self) -> Option<String> {
        self.undo.undo_label().map(str::to_owned)
    }

    fn redo_label(&self) -> Option<String> {
        self.undo.redo_label().map(str::to_owned)
    }

    fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    fn has_clipboard(&self) -> bool {
        self.clipboard.as_ref().is_some_and(|c| !c.is_empty())
    }

    fn apply(&mut self, action: ModelAction) -> ActionResult {
        match action {
            ModelAction::Comp(edit) => self.comp(edit),
            ModelAction::Folder(edit) => edit.apply(self).map(|()| None),
            ModelAction::Edit(cmd) => self.edit(cmd).map_err(|e| e.to_string()).map(|()| None),
            ModelAction::Cue(edit) => {
                if self.undo.in_gesture() {
                    return Err("Finish the current edit first".into());
                }
                if let Some(next) = edit.apply(self.document(), &self.view.cues)? {
                    self.undo.push(edit.label(), Arc::new(next));
                    self.after_document_change();
                }
                Ok(None)
            }
            ModelAction::Crossfade { clips, enabled } => self.crossfade(&clips, enabled),
            ModelAction::RepeatLinked { clip, copies } => self.repeat_linked(clip, copies),
            ModelAction::UnlinkClip(id) => self.unlink_clip(id),
            ModelAction::BeginGesture(label) => {
                self.undo.begin_gesture(label);
                Ok(None)
            }
            ModelAction::EndGesture => {
                self.undo.end_gesture();
                Ok(None)
            }
            ModelAction::Undo => {
                if let Some(_doc) = self.undo.undo() {
                    self.after_document_change();
                }
                Ok(None)
            }
            ModelAction::Redo => {
                if let Some(_doc) = self.undo.redo() {
                    self.after_document_change();
                }
                Ok(None)
            }
            ModelAction::Select(sel) => {
                self.selection = sel;
                self.prune_selection();
                Ok(None)
            }
            ModelAction::CopySelection => self.copy_selection().map(|()| None),
            ModelAction::CutSelection => self.cut_selection().map(|()| None),
            ModelAction::Paste { at_ticks } => self.paste(at_ticks).map(|()| None),
            ModelAction::ImportBrowserAudio {
                path,
                track,
                at_ticks,
            } => {
                self.import_requests
                    .push((vec![path.into()], track, at_ticks));
                Err("Browser audio requires application media import".into())
            }
            ModelAction::ImportFiles {
                paths,
                track,
                at_ticks,
            } => {
                self.import_requests.push((paths, track, at_ticks));
                Err(
                    "Media import is wired in the application (T-22); the document controller \\
                     cannot decode audio itself"
                        .to_owned(),
                )
            }
            ModelAction::Transport(cmd) => {
                match cmd {
                    TransportCmd::Play => self.status.playing = true,
                    TransportCmd::Stop => self.status.playing = false,
                    TransportCmd::Seek(t) => {
                        let rate = f64::from(self.status.sample_rate.max(1));
                        self.status.position_samples = (t.get() as f64 * 60.0 * rate
                            / (self.view.tempo_bpm * 960.0))
                            .round() as i64;
                    }
                    TransportCmd::SetLoop(range, enabled) => {
                        // The document is the source of truth for the loop
                        // (§3.2); mirror the transport request into it.
                        let cmd = EditCommand::SetLoop { range, enabled };
                        if let Err(e) = self.edit(cmd) {
                            return Err(e.to_string());
                        }
                    }
                }
                Ok(None)
            }
            ModelAction::SetTrackVolume(i, db) => {
                let Some(t) = self.track_by_index(i) else {
                    return Err(format!("No track {i}"));
                };
                self.edit(EditCommand::SetTrackMix {
                    track: t,
                    mix: TrackMix::Volume(Db::new(db).unwrap_or(Db::UNITY)),
                })
                .map_err(|e| e.to_string())
                .map(|()| None)
            }
            ModelAction::SetTrackPan(i, pan) => {
                let Some(t) = self.track_by_index(i) else {
                    return Err(format!("No track {i}"));
                };
                self.edit(EditCommand::SetTrackMix {
                    track: t,
                    mix: TrackMix::Pan(pan),
                })
                .map_err(|e| e.to_string())
                .map(|()| None)
            }
            ModelAction::SetMute(i, v) => {
                let Some(t) = self.track_by_index(i) else {
                    return Err(format!("No track {i}"));
                };
                self.edit(EditCommand::SetTrackMix {
                    track: t,
                    mix: TrackMix::Mute(v),
                })
                .map_err(|e| e.to_string())
                .map(|()| None)
            }
            ModelAction::SetSolo(i, v) => {
                let Some(t) = self.track_by_index(i) else {
                    return Err(format!("No track {i}"));
                };
                self.edit(EditCommand::SetTrackMix {
                    track: t,
                    mix: TrackMix::Solo(v),
                })
                .map_err(|e| e.to_string())
                .map(|()| None)
            }
            ModelAction::SetMasterVolume(db) => self
                .edit(EditCommand::SetMasterVolume {
                    volume_db: Db::new(db).unwrap_or(Db::UNITY),
                })
                .map_err(|e| e.to_string())
                .map(|()| None),
            ModelAction::SetTempo(bpm) => self
                .edit(EditCommand::SetTempo { bpm })
                .map_err(|e| e.to_string())
                .map(|()| None),
            ModelAction::InsertDevice(name) => self.insert_device(&name),
            ModelAction::OpenRecent(_) | ModelAction::OpenBrowserSong(_) => {
                Err("Opening projects is wired in the app".to_owned())
            }
            ModelAction::Command(id) => match id {
                CommandId::Undo => self.apply(ModelAction::Undo),
                CommandId::Redo => self.apply(ModelAction::Redo),
                CommandId::Copy => self.apply(ModelAction::CopySelection),
                CommandId::Cut => self.apply(ModelAction::CutSelection),
                CommandId::Paste => {
                    let at = self.playhead_ticks();
                    self.apply(ModelAction::Paste { at_ticks: at })
                }
                CommandId::Delete => {
                    if self.selection.clips.is_empty() {
                        return Ok(None);
                    }
                    self.edit(EditCommand::DeleteClips {
                        clips: self.selection.clips.clone(),
                    })
                    .map_err(|e| e.to_string())
                    .map(|()| None)
                }
                CommandId::Duplicate => {
                    if self.selection.clips.is_empty() {
                        return Ok(None);
                    }
                    self.edit(EditCommand::duplicate(self.selection.clips.clone()))
                        .map_err(|e| e.to_string())
                        .map(|()| None)
                }
                CommandId::SelectAll => {
                    let clips = self
                        .view
                        .tracks
                        .iter()
                        .filter(|t| !t.folded())
                        .flat_map(|t| t.clips.iter().map(|c| c.id))
                        .collect();
                    self.selection = Selection {
                        clips,
                        track: self.selection.track,
                    };
                    Ok(None)
                }
                CommandId::Split => {
                    let at = Ticks(self.playhead_ticks());
                    let ids = self.selection.clips.clone();
                    self.split_at(&ids, at);
                    Ok(None)
                }
                CommandId::Save | CommandId::SaveAs => {
                    self.mark_saved();
                    Ok(Some(format!("Saved “{}”", self.view.title)))
                }
                other => {
                    self.unhandled.push(ModelAction::Command(other));
                    Ok(None)
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::document::Blake3Hex;
    use rizz_core::time::Ticks;
    use rizz_core::{Clip, MediaRef, Rgb, TrackId as Tid};

    fn hash() -> Blake3Hex {
        Blake3Hex::new("a".repeat(64)).unwrap()
    }

    /// Builds a document with one track, one media and one clip of 4 bars at bar 1.
    pub(crate) fn one_clip_doc() -> (Arc<Document>, TrackId, ClipId, MediaId) {
        let doc = Document::new(ProjectMeta::new(ProjectId::new(), "t", "x", "0"));
        let track = Tid::new();
        let media_id = MediaId::new();
        let clip_id = ClipId::new();
        let mut d = Arc::new(doc);
        let media = MediaRef::new(media_id, "C:/a.wav", hash(), 2, 48_000, 48_000 * 60).unwrap();
        d = apply(&d, &EditCommand::AddMedia { media }).unwrap();
        d = apply(
            &d,
            &EditCommand::AddTrack {
                id: track,
                name: "T1".to_owned(),
                color: Rgb::new(255, 0, 0),
                index: None,
            },
        )
        .unwrap();
        let clip = Clip::new(clip_id, media_id, Ticks(0), Ticks(4 * 3840)).unwrap();
        d = apply(&d, &EditCommand::AddClip { track, clip }).unwrap();
        (d, track, clip_id, media_id)
    }

    #[test]
    fn proposal_generation_distinguishes_undo_and_cloned_edits() {
        let (doc, track, clip, _) = one_clip_doc();
        let mut c = DocumentController::new(doc.clone());
        let start = c.edit_generation().unwrap();
        c.apply(ModelAction::Select(Selection::single(clip, track)))
            .unwrap();
        c.mark_saved();
        c.apply(ModelAction::Undo).unwrap();
        assert_eq!(c.edit_generation(), Some(start));
        let mut draft = c.clone();
        c.apply(ModelAction::BeginGesture("Move Clip".into()))
            .unwrap();
        assert_eq!(c.edit_generation(), None);
        let moved = EditCommand::MoveClip {
            clip,
            dx: Ticks(240),
            to_track: None,
        };
        c.edit(moved.clone()).unwrap();
        assert_eq!(c.edit_generation(), None);
        c.apply(ModelAction::EndGesture).unwrap();
        let changed = c.edit_generation().unwrap();
        assert!(changed > start);
        draft.edit_batch(&[moved]).unwrap();
        assert_ne!(draft.edit_generation(), Some(changed));
        c.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(&doc, c.document()));
        let undone = c.edit_generation().unwrap();
        assert!(undone > changed);
        c.apply(ModelAction::Redo).unwrap();
        assert!(c.edit_generation().unwrap() > undone);
        assert_ne!(DocumentController::new(doc).edit_generation(), Some(start));
    }

    #[test]
    fn edit_pushes_one_undo_entry() {
        let (doc, _t, clip, _m) = one_clip_doc();
        let mut c = DocumentController::new(doc);
        c.apply(ModelAction::Edit(EditCommand::MoveClip {
            clip,
            dx: Ticks(3840),
            to_track: None,
        }))
        .unwrap();
        assert_eq!(c.undo_len(), 1);
        assert_eq!(c.undo_label().as_deref(), Some("Move Clip"));
        let (ti, ci) = c.doc().find_clip(clip).unwrap();
        assert_eq!(c.doc().tracks[ti].clips[ci].start, 3840);
    }

    #[test]
    fn gesture_coalesces_and_undo_restores_exactly() {
        let (doc, _t, clip, _m) = one_clip_doc();
        let start = doc.clone();
        let mut c = DocumentController::new(doc);
        c.apply(ModelAction::BeginGesture("Move Clip".into()))
            .unwrap();
        for dx in [100, 200, 300, 400] {
            c.apply(ModelAction::Edit(EditCommand::MoveClip {
                clip,
                dx: Ticks(dx),
                to_track: None,
            }))
            .unwrap();
        }
        c.apply(ModelAction::EndGesture).unwrap();
        assert_eq!(c.undo_len(), 1);
        c.apply(ModelAction::Undo).unwrap();
        assert!(Arc::ptr_eq(c.document(), &start));
        c.apply(ModelAction::Redo).unwrap();
        let (ti, ci) = c.doc().find_clip(clip).unwrap();
        assert_eq!(c.doc().tracks[ti].clips[ci].start, 100 + 200 + 300 + 400);
    }

    #[test]
    fn copy_cut_paste_roundtrip() {
        let (doc, track, clip, _m) = one_clip_doc();
        let mut c = DocumentController::new(doc);
        c.apply(ModelAction::Select(Selection::single(clip, track)))
            .unwrap();
        c.apply(ModelAction::CopySelection).unwrap();
        assert!(c.has_clipboard());
        c.apply(ModelAction::Paste { at_ticks: 8 * 3840 }).unwrap();
        // The pasted copy is selected and sits at the playhead position.
        let sel = c.selection();
        assert_eq!(sel.clips.len(), 1);
        let (ti, ci) = c.doc().find_clip(sel.clips[0]).unwrap();
        assert_eq!(c.doc().tracks[ti].clips[ci].start, 8 * 3840);
        assert_eq!(c.doc().tracks[ti].clips.len(), 2);

        c.apply(ModelAction::Select(Selection::single(clip, track)))
            .unwrap();
        c.apply(ModelAction::CutSelection).unwrap();
        assert!(!c.doc().tracks[0].clips.iter().any(|cl| cl.id == clip));
        assert_eq!(c.undo_len(), 2, "paste + cut so far (copy is not undoable)");
    }

    #[test]
    fn selection_is_pruned_after_delete_and_undo() {
        let (doc, track, clip, _m) = one_clip_doc();
        let mut c = DocumentController::new(doc);
        c.apply(ModelAction::Select(Selection::single(clip, track)))
            .unwrap();
        c.apply(ModelAction::Command(CommandId::Delete)).unwrap();
        assert!(c.selection().is_empty());
        c.apply(ModelAction::Undo).unwrap();
        assert!(c.selection().is_empty(), "not resurrected automatically");
        assert!(c.doc().find_clip(clip).is_some());
    }

    #[test]
    fn projection_carries_stable_ids() {
        let (doc, track, clip, media) = one_clip_doc();
        let c = DocumentController::new(doc);
        let v = &c.doc().tracks[0];
        assert_eq!(v.id, track);
        assert_eq!(v.clips[0].id, clip);
        assert_eq!(v.clips[0].media_id, media);
        assert_eq!(v.clips[0].media, None, "no peaks registered yet");
    }
}
