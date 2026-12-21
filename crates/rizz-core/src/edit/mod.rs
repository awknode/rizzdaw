//! Edit commands (SPEC §3.4, R-DOC-01, R-DOC-03).
//!
//! Every user edit is an [`EditCommand`] applied with [`apply`]:
//!
//! ```text
//! fn apply(doc: &Arc<Document>, cmd: &EditCommand) -> Result<Arc<Document>, EditError>
//! ```
//!
//! # Guarantees
//!
//! - **Pure.** `apply` reads only its arguments: no clock, no randomness, no
//!   I/O. Commands that create entities carry the new IDs in the command;
//!   helper constructors such as [`EditCommand::split`] generate fresh IDs
//!   for callers.
//! - **Structural sharing (§2.1).** The result shares every untouched
//!   `Arc` with the input. Editing one clip clones only that clip, its track
//!   and the top-level document. Other tracks, other clips, the master bus
//!   and the media pool entries stay pointer-equal.
//! - **Atomic.** On error the input is untouched (it is never mutated) and no
//!   partial result is returned.
//! - **Invariants (§3.2).** Clip lists stay sorted by start. Clips keep
//!   `length > 0`, `start >= 0`, `source_offset >= 0` and
//!   `fade_in + fade_out <= length`. New IDs must be unused in the whole
//!   document (one shared ID namespace, as in [`crate::validate`]). Clips may
//!   reference only media in the pool.
//!
//! # Tick → frame conversion (split and left-edge trim)
//!
//! `source_offset` is in frames at the **media's native rate** (§3.2). When
//! the clip start moves by `d` ticks relative to the source (left trim, or
//! the second half of a split), the new offset is
//!
//! ```text
//! source_offset' = source_offset + ConstantTempoMap::new(doc.tempo, media.native_rate)
//!                                      .ticks_to_samples(d)
//! ```
//!
//! This is the §3.1 formula `ticks * 60 * rate / (bpm * 960)`, rounded half
//! away from zero. `rate` is the native rate of the clip's media, not the
//! engine rate or `sample_rate_hint`. `d` is the distance from the clip's
//! start to the new start, so the result comes from absolute positions and is
//! never accumulated.
//!
//! # Clipboard (R-DOC-03)
//!
//! - [`copy`] → [`ClipboardContents`]: clips with starts relative to the
//!   earliest copied clip, plus the media they reference.
//! - Cut = [`copy`] followed by [`EditCommand::DeleteClips`].
//! - Paste = [`EditCommand::PasteClips`] at the playhead on one target track,
//!   preserving relative positions.
//! - Duplicate = [`EditCommand::DuplicateClips`]. Each copy goes on its
//!   original's track, shifted by the selection span
//!   (`max end - min start`), so the copies start right after the selection.

mod clipboard;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::Arc;

use uuid::Uuid;

pub use clipboard::{ClipboardContents, copy};

use crate::document::{
    Blob, Clip, Db, DeviceKind, DeviceSlot, DocError, Document, FadeShape, MediaRef, Rgb, Track,
};
use crate::ids::{ClipId, DeviceId, MediaId, TrackId};
use crate::params::is_snake_case;
use crate::time::{ConstantTempoMap, Samples, TempoBpm, Ticks, TimeMap};

/// Errors returned by [`apply`] and [`copy`]. The input document is never
/// modified.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EditError {
    /// No track with this id.
    #[error("track {0} not found")]
    TrackNotFound(TrackId),
    /// No clip with this id.
    #[error("clip {0} not found")]
    ClipNotFound(ClipId),
    /// No device with this id (track chains and master).
    #[error("device {0} not found")]
    DeviceNotFound(DeviceId),
    /// The media pool has no entry with this id.
    #[error("media {0} not found")]
    MediaNotFound(MediaId),
    /// A new id is already used in the document, or appears twice in the command.
    #[error("id {0} is already in use")]
    DuplicateId(Uuid),
    /// An in-place instrument edit must preserve its device identity.
    #[error("native instrument edit must retain device id {0}")]
    NativeIdentity(DeviceId),
    /// Opaque source data is bounded on the control thread before decoding.
    #[error("native patch must contain 1 to 131072 UTF-8 bytes")]
    NativePatchSize,
    /// An insert or move index is past the end of the list.
    #[error("index {index} is out of range (len {len})")]
    IndexOutOfRange {
        /// Requested index.
        index: usize,
        /// Valid indices are `0..=len` for inserts and `0..len` for moves.
        len: usize,
    },
    /// The resulting clip length would be `<= 0` (R-DOC-01 example).
    #[error("clip length must be greater than zero (got {0} ticks)")]
    InvalidLength(i64),
    /// Fades are negative or exceed the clip length.
    #[error("fades ({fade_in} + {fade_out} ticks) do not fit the clip length {length}")]
    InvalidFades {
        /// Fade-in ticks.
        fade_in: i64,
        /// Fade-out ticks.
        fade_out: i64,
        /// Clip length ticks.
        length: i64,
    },
    /// The resulting clip start would be negative.
    #[error("clip start must be >= 0 (got {0} ticks)")]
    NegativeStart(i64),
    /// A left-edge trim would move the source offset before the media start.
    #[error("source offset must be >= 0 (got {0} frames)")]
    NegativeSourceOffset(i64),
    /// The split position is not strictly inside the clip.
    #[error("split position {at} is not inside the clip [{start}, {end})")]
    SplitOutOfRange {
        /// Requested split position.
        at: i64,
        /// Clip start.
        start: i64,
        /// Clip end (exclusive).
        end: i64,
    },
    /// The command needs a non-empty clip selection or clipboard.
    #[error("the selection is empty")]
    EmptySelection,
    /// The number of new ids does not match the number of items.
    #[error("expected {expected} new ids, got {got}")]
    IdCountMismatch {
        /// Required count.
        expected: usize,
        /// Supplied count.
        got: usize,
    },
    /// Parameter key is not snake_case (§3.3).
    #[error("parameter key {0:?} is not snake_case")]
    InvalidParamKey(String),
    /// Parameter value is NaN or infinite.
    #[error("parameter {key:?} value {value} is not finite")]
    InvalidParamValue {
        /// Key.
        key: String,
        /// Rejected value.
        value: f32,
    },
    /// `SetPluginState` on a device that is not a plugin.
    #[error("device {0} is not a plugin")]
    NotAPlugin(DeviceId),
    /// Tempo outside `[20, 999]` BPM or not finite.
    #[error("tempo {0} BPM is outside [20, 999]")]
    InvalidTempo(f64),
    /// Loop range must satisfy `0 <= start < end`, and enabling the loop needs a range.
    #[error("invalid loop setting")]
    InvalidLoop,
    /// Any other document-level validation failure (gain, volume, pan ranges, ...).
    #[error(transparent)]
    Doc(DocError),
}

impl From<DocError> for EditError {
    fn from(e: DocError) -> Self {
        match e {
            DocError::InvalidLength(l) => Self::InvalidLength(l),
            DocError::InvalidFades {
                fade_in,
                fade_out,
                length,
            } => Self::InvalidFades {
                fade_in,
                fade_out,
                length,
            },
            DocError::NegativeStart(s) => Self::NegativeStart(s),
            DocError::NegativeSourceOffset(o) => Self::NegativeSourceOffset(o),
            DocError::InvalidLoop(..) => Self::InvalidLoop,
            other => Self::Doc(other),
        }
    }
}

/// Which clip edge a [`EditCommand::TrimClip`] moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrimEdge {
    /// Left edge: moves `start` and adjusts `source_offset` so audio stays
    /// anchored to the timeline.
    Start,
    /// Right edge: changes `length` only.
    End,
}

/// Owner of a device chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceTarget {
    /// A track's device chain.
    Track(TrackId),
    /// The master bus chain.
    Master,
}

/// One track mixer property for [`EditCommand::SetTrackMix`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackMix {
    /// Fader in dB, `[-inf, +6]`.
    Volume(Db),
    /// Pan, `[-1, 1]`.
    Pan(f32),
    /// Mute.
    Mute(bool),
    /// Solo.
    Solo(bool),
}

/// A pure document edit (SPEC §3.4, R-DOC-01). See [`apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum EditCommand {
    /// Inserts an empty audio track at `index` (`None` = append).
    AddTrack {
        /// New track id (must be unused).
        id: TrackId,
        /// Display name.
        name: String,
        /// Track colour.
        color: Rgb,
        /// Insert position in `0..=len`; `None` appends.
        index: Option<usize>,
    },
    /// Removes a track and everything on it.
    RemoveTrack {
        /// Track to remove.
        track: TrackId,
    },
    /// Moves a track to `to_index` (`0..len`) in display order.
    MoveTrack {
        /// Track to move.
        track: TrackId,
        /// Final index.
        to_index: usize,
    },
    /// Adds a media reference to the pool (its id must be unused).
    AddMedia {
        /// The media reference.
        media: MediaRef,
    },
    /// Adds a clip to a track. Its id must be unused and its media must be in the pool.
    AddClip {
        /// Target track.
        track: TrackId,
        /// The clip (built with [`Clip::new`], so its own invariants hold).
        clip: Clip,
    },
    /// Moves a clip by `dx` ticks, optionally onto another track.
    MoveClip {
        /// Clip to move.
        clip: ClipId,
        /// Timeline delta; the resulting start must be `>= 0`.
        dx: Ticks,
        /// Destination track; `None` keeps the current track.
        to_track: Option<TrackId>,
    },
    /// Moves one clip edge by `delta` ticks (positive = rightwards).
    TrimClip {
        /// Clip to trim.
        clip: ClipId,
        /// Which edge.
        edge: TrimEdge,
        /// Tick delta.
        delta: Ticks,
    },
    /// Splits a clip at `at` (strictly inside it) into two clips.
    ///
    /// The left part keeps the clip id and its fade-in. The right part gets
    /// `new_id` and the fade-out. Each fade is clamped to its part's length.
    SplitClip {
        /// Clip to split.
        clip: ClipId,
        /// Absolute timeline position.
        at: Ticks,
        /// Id for the right part (must be unused).
        new_id: ClipId,
    },
    /// Deletes clips (all ids must exist).
    DeleteClips {
        /// Clips to delete.
        clips: Vec<ClipId>,
    },
    /// Sets clip gain, `[-inf, +24]` dB.
    SetClipGain {
        /// Clip.
        clip: ClipId,
        /// Gain.
        gain_db: Db,
    },
    /// Sets clip fades; `fade_in + fade_out <= length`.
    SetFade {
        /// Clip.
        clip: ClipId,
        /// Fade-in length.
        fade_in: Ticks,
        /// Fade-out length.
        fade_out: Ticks,
        /// Fade curve.
        shape: FadeShape,
    },
    /// Adds, edits or clears the single native source before the track inserts.
    SetNativeInstrument {
        /// Owning track. The master cannot have an instrument.
        track: TrackId,
        /// New state with the same id for an edit, or `None` to remove.
        slot: Option<crate::NativeInstrumentSlot>,
    },
    /// Inserts a new enabled device with default parameters into a chain.
    AddDevice {
        /// Chain owner.
        target: DeviceTarget,
        /// Insert position in `0..=len`.
        index: usize,
        /// New device id (must be unused; a plugin instance id must be unused too).
        id: DeviceId,
        /// What to insert.
        kind: DeviceKind,
    },
    /// Removes a device from whichever chain holds it.
    RemoveDevice {
        /// Device.
        device: DeviceId,
    },
    /// Moves a device within its chain or to another chain.
    MoveDevice {
        /// Device.
        device: DeviceId,
        /// Destination chain.
        target: DeviceTarget,
        /// Final index in the destination chain (`0..=len` after removal).
        index: usize,
    },
    /// Sets the enabled (non-bypassed) flag of a device.
    SetDeviceEnabled {
        /// Device.
        device: DeviceId,
        /// Enabled.
        enabled: bool,
    },
    /// Stores a parameter value. Wave 1 checks only that the key is snake_case
    /// and the value is finite. Range clamping is up to the device's descriptors.
    SetParam {
        /// Device.
        device: DeviceId,
        /// Stable parameter key (§3.3).
        key: String,
        /// Plain value.
        value: f32,
    },
    /// Sets one track mixer property.
    SetTrackMix {
        /// Track.
        track: TrackId,
        /// Property and value.
        mix: TrackMix,
    },
    /// Sets the master fader, `[-inf, +6]` dB.
    SetMasterVolume {
        /// Volume.
        volume_db: Db,
    },
    /// Sets the project tempo in BPM, `[20, 999]`.
    SetTempo {
        /// BPM.
        bpm: f64,
    },
    /// Sets the loop range and enable flag. Enabling requires a range.
    SetLoop {
        /// `[start, end)` with `0 <= start < end`, or `None`.
        range: Option<(Ticks, Ticks)>,
        /// Loop on or off.
        enabled: bool,
    },
    /// Replaces a plugin device's saved state blob.
    SetPluginState {
        /// Plugin device.
        device: DeviceId,
        /// New state (`None` clears it).
        state: Option<Blob>,
    },
    /// Pastes clipboard clips onto one track at `at` (the playhead), keeping
    /// their relative positions. Media missing from the pool is added from
    /// the clipboard.
    PasteClips {
        /// Target track.
        track: TrackId,
        /// Position of the earliest clip.
        at: Ticks,
        /// Clipboard contents from [`copy`].
        contents: ClipboardContents,
        /// One unused id per clipboard clip, in clipboard order.
        new_ids: Vec<ClipId>,
    },
    /// Duplicates clips on their own tracks, shifted by the selection span so
    /// the copies start right after the selection (R-DOC-03).
    DuplicateClips {
        /// Selection.
        clips: Vec<ClipId>,
        /// One unused id per selected clip, in the same order.
        new_ids: Vec<ClipId>,
    },
}

impl EditCommand {
    /// Short human label for undo menus ("Undo Move Clip", R-DOC-02).
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::AddTrack { .. } => "Add Track",
            Self::RemoveTrack { .. } => "Remove Track",
            Self::MoveTrack { .. } => "Move Track",
            Self::AddMedia { .. } => "Import Media",
            Self::AddClip { .. } => "Add Clip",
            Self::MoveClip { .. } => "Move Clip",
            Self::TrimClip { .. } => "Trim Clip",
            Self::SplitClip { .. } => "Split Clip",
            Self::DeleteClips { .. } => "Delete Clips",
            Self::SetClipGain { .. } => "Clip Gain",
            Self::SetFade { .. } => "Clip Fade",
            Self::AddDevice { .. } => "Add Device",
            Self::SetNativeInstrument { slot: Some(_), .. } => "Set Instrument",
            Self::SetNativeInstrument { slot: None, .. } => "Remove Instrument",
            Self::RemoveDevice { .. } => "Remove Device",
            Self::MoveDevice { .. } => "Move Device",
            Self::SetDeviceEnabled { .. } => "Toggle Device",
            Self::SetParam { .. } => "Change Parameter",
            Self::SetTrackMix { mix, .. } => match mix {
                TrackMix::Volume(_) => "Track Volume",
                TrackMix::Pan(_) => "Track Pan",
                TrackMix::Mute(_) => "Mute",
                TrackMix::Solo(_) => "Solo",
            },
            Self::SetMasterVolume { .. } => "Master Volume",
            Self::SetTempo { .. } => "Change Tempo",
            Self::SetLoop { .. } => "Set Loop",
            Self::SetPluginState { .. } => "Plugin Change",
            Self::PasteClips { .. } => "Paste",
            Self::DuplicateClips { .. } => "Duplicate",
        }
    }

    /// [`Self::SplitClip`] with a freshly generated id for the right part.
    #[must_use]
    pub fn split(clip: ClipId, at: Ticks) -> Self {
        Self::SplitClip {
            clip,
            at,
            new_id: ClipId::new(),
        }
    }

    /// [`Self::PasteClips`] with freshly generated clip ids.
    #[must_use]
    pub fn paste(track: TrackId, at: Ticks, contents: ClipboardContents) -> Self {
        let new_ids = (0..contents.len()).map(|_| ClipId::new()).collect();
        Self::PasteClips {
            track,
            at,
            contents,
            new_ids,
        }
    }

    /// [`Self::DuplicateClips`] with freshly generated clip ids.
    #[must_use]
    pub fn duplicate(clips: Vec<ClipId>) -> Self {
        let new_ids = clips.iter().map(|_| ClipId::new()).collect();
        Self::DuplicateClips { clips, new_ids }
    }
}

/// Applies `cmd` to `doc` and returns the new document (SPEC §3.4, R-DOC-01).
///
/// Pure and atomic: on error, `doc` is unchanged and nothing is returned.
/// Untouched subtrees of the result are pointer-equal to `doc`'s.
///
/// # Errors
/// See [`EditError`]; each command documents its preconditions.
pub fn apply(doc: &Arc<Document>, cmd: &EditCommand) -> Result<Arc<Document>, EditError> {
    // Shallow clone: copies the top-level struct; every child `Arc` is shared.
    let mut d: Document = (**doc).clone();
    apply_mut(&mut d, cmd)?;
    Ok(Arc::new(d))
}

fn apply_mut(d: &mut Document, cmd: &EditCommand) -> Result<(), EditError> {
    match cmd {
        EditCommand::SetNativeInstrument { track, slot } => {
            let i = track_index(d, *track)?;
            if let Some(new) = slot {
                if !new.bounded() {
                    return Err(EditError::NativePatchSize);
                }
                if let Some(old) = d.tracks[i].native_instrument() {
                    if old.id != new.id {
                        return Err(EditError::NativeIdentity(old.id));
                    }
                } else {
                    ensure_unused(d, new.id.as_uuid())?;
                }
            }
            Arc::make_mut(&mut d.tracks[i]).native_instrument = slot.clone().map(Arc::new);
        }
        EditCommand::AddTrack {
            id,
            name,
            color,
            index,
        } => {
            ensure_unused(d, id.as_uuid())?;
            let at = index.unwrap_or(d.tracks.len());
            check_insert(at, d.tracks.len())?;
            d.tracks
                .insert(at, Arc::new(Track::new(*id, name.clone(), *color)));
        }
        EditCommand::RemoveTrack { track } => {
            let i = track_index(d, *track)?;
            d.tracks.remove(i);
        }
        EditCommand::MoveTrack { track, to_index } => {
            let i = track_index(d, *track)?;
            if *to_index >= d.tracks.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *to_index,
                    len: d.tracks.len(),
                });
            }
            let t = d.tracks.remove(i);
            d.tracks.insert(*to_index, t);
        }
        EditCommand::AddMedia { media } => {
            ensure_unused(d, media.id.as_uuid())?;
            d.media.insert(media.id, Arc::new(media.clone()));
        }
        EditCommand::AddClip { track, clip } => {
            let ti = track_index(d, *track)?;
            ensure_unused(d, clip.id.as_uuid())?;
            ensure_media(d, clip.media)?;
            check_clip(clip)?;
            insert_sorted(Arc::make_mut(&mut d.tracks[ti]), Arc::new(clip.clone()));
        }
        EditCommand::MoveClip { clip, dx, to_track } => {
            let (ti, ci) = clip_index(d, *clip)?;
            let dest = match to_track {
                Some(t) => track_index(d, *t)?,
                None => ti,
            };
            let old = &d.tracks[ti].clips[ci];
            let start = old
                .start
                .get()
                .checked_add(dx.get())
                .ok_or(EditError::NegativeStart(i64::MIN))?;
            if start < 0 {
                return Err(EditError::NegativeStart(start));
            }
            let mut moved = Arc::clone(old);
            Arc::make_mut(&mut moved).start = Ticks(start);
            Arc::make_mut(&mut d.tracks[ti]).clips.remove(ci);
            insert_sorted(Arc::make_mut(&mut d.tracks[dest]), moved);
        }
        EditCommand::TrimClip { clip, edge, delta } => {
            let (ti, ci) = clip_index(d, *clip)?;
            let old = &d.tracks[ti].clips[ci];
            let trimmed = trim(d, old, *edge, *delta)?;
            replace_clip(d, ti, ci, trimmed);
        }
        EditCommand::SplitClip { clip, at, new_id } => {
            let (ti, ci) = clip_index(d, *clip)?;
            ensure_unused(d, new_id.as_uuid())?;
            let (left, right) = split(d, &d.tracks[ti].clips[ci], *at, *new_id)?;
            let track = Arc::make_mut(&mut d.tracks[ti]);
            track.clips[ci] = Arc::new(left);
            insert_sorted(track, Arc::new(right));
        }
        EditCommand::DeleteClips { clips } => {
            if clips.is_empty() {
                return Err(EditError::EmptySelection);
            }
            let set: HashSet<ClipId> = clips.iter().copied().collect();
            for id in &set {
                clip_index(d, *id)?;
            }
            for t in &mut d.tracks {
                if t.clips.iter().any(|c| set.contains(&c.id)) {
                    Arc::make_mut(t).clips.retain(|c| !set.contains(&c.id));
                }
            }
        }
        EditCommand::SetClipGain { clip, gain_db } => {
            let (ti, ci) = clip_index(d, *clip)?;
            let c = (*d.tracks[ti].clips[ci]).clone().with_gain_db(*gain_db)?;
            replace_clip(d, ti, ci, c);
        }
        EditCommand::SetFade {
            clip,
            fade_in,
            fade_out,
            shape,
        } => {
            let (ti, ci) = clip_index(d, *clip)?;
            let c = (*d.tracks[ti].clips[ci])
                .clone()
                .with_fades(*fade_in, *fade_out, *shape)?;
            replace_clip(d, ti, ci, c);
        }
        EditCommand::AddDevice {
            target,
            index,
            id,
            kind,
        } => {
            ensure_unused(d, id.as_uuid())?;
            if let DeviceKind::Clap { instance, .. } = kind {
                ensure_unused(d, instance.as_uuid())?;
            }
            let chain = chain_mut(d, *target)?;
            check_insert(*index, chain.len())?;
            chain.insert(*index, Arc::new(DeviceSlot::new(*id, kind.clone())));
        }
        EditCommand::RemoveDevice { device } => {
            let loc = device_loc(d, *device)?;
            chain_mut(d, loc.0)?.remove(loc.1);
        }
        EditCommand::MoveDevice {
            device,
            target,
            index,
        } => {
            let (src, i) = device_loc(d, *device)?;
            let dest_len = chain_ref(d, *target)?.len() - usize::from(src == *target);
            check_insert(*index, dest_len)?;
            let slot = chain_mut(d, src)?.remove(i);
            chain_mut(d, *target)?.insert(*index, slot);
        }
        EditCommand::SetDeviceEnabled { device, enabled } => {
            Arc::make_mut(device_mut(d, *device)?).enabled = *enabled;
        }
        EditCommand::SetParam { device, key, value } => {
            if !is_snake_case(key) {
                return Err(EditError::InvalidParamKey(key.clone()));
            }
            if !value.is_finite() {
                return Err(EditError::InvalidParamValue {
                    key: key.clone(),
                    value: *value,
                });
            }
            let slot = Arc::make_mut(device_mut(d, *device)?);
            slot.params = std::mem::take(&mut slot.params).with(key.clone(), *value);
        }
        EditCommand::SetTrackMix { track, mix } => {
            let ti = track_index(d, *track)?;
            let old = &d.tracks[ti];
            let t = match *mix {
                TrackMix::Volume(v) => (**old).clone().with_volume_db(v)?,
                TrackMix::Pan(p) => (**old).clone().with_pan(p)?,
                TrackMix::Mute(m) => (**old).clone().with_mute(m),
                TrackMix::Solo(s) => (**old).clone().with_solo(s),
            };
            d.tracks[ti] = Arc::new(t);
        }
        EditCommand::SetMasterVolume { volume_db } => {
            d.master = Arc::new((*d.master).clone().with_volume_db(*volume_db)?);
        }
        EditCommand::SetTempo { bpm } => {
            d.tempo = TempoBpm::new(*bpm).map_err(|_| EditError::InvalidTempo(*bpm))?;
        }
        EditCommand::SetLoop { range, enabled } => {
            if *enabled && range.is_none() {
                return Err(EditError::InvalidLoop);
            }
            if let Some((s, e)) = range
                && (s.get() < 0 || s >= e)
            {
                return Err(EditError::InvalidLoop);
            }
            d.loop_range = *range;
            d.loop_enabled = *enabled;
        }
        EditCommand::SetPluginState { device, state } => {
            let slot = device_mut(d, *device)?;
            if !matches!(slot.kind, DeviceKind::Clap { .. }) {
                return Err(EditError::NotAPlugin(*device));
            }
            if let DeviceKind::Clap { state: s, .. } = &mut Arc::make_mut(slot).kind {
                s.clone_from(state);
            }
        }
        EditCommand::PasteClips {
            track,
            at,
            contents,
            new_ids,
        } => clipboard::paste(d, *track, *at, contents, new_ids)?,
        EditCommand::DuplicateClips { clips, new_ids } => {
            clipboard::duplicate(d, clips, new_ids)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Clip math
// ---------------------------------------------------------------------------

/// Tick → frame map at the native rate of `media` (see module docs).
fn native_map(d: &Document, media: MediaId) -> Result<ConstantTempoMap, EditError> {
    let m = d.media.get(&media).ok_or(EditError::MediaNotFound(media))?;
    ConstantTempoMap::new(d.tempo, m.native_rate)
        .map_err(|_| EditError::Doc(DocError::InvalidMedia))
}

/// Frames at the media's native rate covered by `ticks` of timeline.
pub(crate) fn ticks_to_native_frames(
    d: &Document,
    media: MediaId,
    ticks: Ticks,
) -> Result<Samples, EditError> {
    Ok(native_map(d, media)?.ticks_to_samples(ticks))
}

fn trim(d: &Document, old: &Clip, edge: TrimEdge, delta: Ticks) -> Result<Clip, EditError> {
    let mut c = old.clone();
    let delta = delta.get();
    match edge {
        TrimEdge::End => {
            let len = old.length.get().saturating_add(delta);
            if len <= 0 {
                return Err(EditError::InvalidLength(len));
            }
            c.length = Ticks(len);
        }
        TrimEdge::Start => {
            let len = old.length.get().saturating_sub(delta);
            if len <= 0 {
                return Err(EditError::InvalidLength(len));
            }
            let start = old.start.get().saturating_add(delta);
            if start < 0 {
                return Err(EditError::NegativeStart(start));
            }
            let shift = ticks_to_native_frames(d, old.media, Ticks(delta))?;
            let offset = old.source_offset.get().saturating_add(shift.get());
            if offset < 0 {
                return Err(EditError::NegativeSourceOffset(offset));
            }
            c.start = Ticks(start);
            c.length = Ticks(len);
            c.source_offset = Samples(offset);
        }
    }
    // Shrink fades that no longer fit, taking from the trimmed edge first.
    let excess = c.fade_in.get() + c.fade_out.get() - c.length.get();
    if excess > 0 {
        let (first, second) = match edge {
            TrimEdge::Start => (&mut c.fade_in, &mut c.fade_out),
            TrimEdge::End => (&mut c.fade_out, &mut c.fade_in),
        };
        let take = excess.min(first.get());
        *first = Ticks(first.get() - take);
        *second = Ticks(second.get() - (excess - take));
    }
    Ok(c)
}

fn split(d: &Document, old: &Clip, at: Ticks, new_id: ClipId) -> Result<(Clip, Clip), EditError> {
    if at <= old.start || at >= old.end() {
        return Err(EditError::SplitOutOfRange {
            at: at.get(),
            start: old.start.get(),
            end: old.end().get(),
        });
    }
    let left_len = at - old.start;
    let right_len = old.end() - at;
    let shift = ticks_to_native_frames(d, old.media, left_len)?;

    let mut left = old.clone();
    left.length = left_len;
    left.fade_in = old.fade_in.min(left_len);
    left.fade_out = Ticks::ZERO;

    let mut right = old.clone();
    right.id = new_id;
    right.start = at;
    right.length = right_len;
    right.source_offset = old.source_offset + shift;
    right.fade_in = Ticks::ZERO;
    right.fade_out = old.fade_out.min(right_len);
    Ok((left, right))
}

fn check_clip(c: &Clip) -> Result<(), EditError> {
    if c.length.get() <= 0 {
        return Err(EditError::InvalidLength(c.length.get()));
    }
    if c.start.get() < 0 {
        return Err(EditError::NegativeStart(c.start.get()));
    }
    if c.source_offset.get() < 0 {
        return Err(EditError::NegativeSourceOffset(c.source_offset.get()));
    }
    crate::document::check_fades(c.fade_in, c.fade_out, c.length)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Lookup helpers
// ---------------------------------------------------------------------------

fn track_index(d: &Document, id: TrackId) -> Result<usize, EditError> {
    d.tracks
        .iter()
        .position(|t| t.id == id)
        .ok_or(EditError::TrackNotFound(id))
}

pub(crate) fn clip_index(d: &Document, id: ClipId) -> Result<(usize, usize), EditError> {
    d.tracks
        .iter()
        .enumerate()
        .find_map(|(ti, t)| t.clips.iter().position(|c| c.id == id).map(|ci| (ti, ci)))
        .ok_or(EditError::ClipNotFound(id))
}

fn ensure_media(d: &Document, id: MediaId) -> Result<(), EditError> {
    if d.media.contains_key(&id) {
        Ok(())
    } else {
        Err(EditError::MediaNotFound(id))
    }
}

/// Whether `id` is used by any entity (tracks, clips, devices, plugin
/// instances, media, project); the same namespace as [`crate::validate`].
fn id_in_use(d: &Document, id: Uuid) -> bool {
    let chain_has = |chain: &[Arc<DeviceSlot>]| {
        chain.iter().any(|s| {
            s.id.as_uuid() == id
                || matches!(&s.kind, DeviceKind::Clap { instance, .. } if instance.as_uuid() == id)
        })
    };
    d.meta.id.as_uuid() == id
        || d.media.keys().any(|m| m.as_uuid() == id)
        || chain_has(&d.master.devices)
        || d.tracks.iter().any(|t| {
            t.id.as_uuid() == id
                || t.native_instrument()
                    .is_some_and(|slot| slot.id.as_uuid() == id)
                || t.clips.iter().any(|c| c.id.as_uuid() == id)
                || chain_has(&t.devices)
        })
}

pub(crate) fn ensure_unused(d: &Document, id: Uuid) -> Result<(), EditError> {
    if id_in_use(d, id) {
        Err(EditError::DuplicateId(id))
    } else {
        Ok(())
    }
}

/// Checks that new ids are pairwise distinct and unused in `d`.
pub(crate) fn ensure_fresh_ids(d: &Document, ids: &[ClipId]) -> Result<(), EditError> {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(*id) {
            return Err(EditError::DuplicateId(id.as_uuid()));
        }
        ensure_unused(d, id.as_uuid())?;
    }
    Ok(())
}

fn check_insert(index: usize, len: usize) -> Result<(), EditError> {
    if index > len {
        Err(EditError::IndexOutOfRange { index, len })
    } else {
        Ok(())
    }
}

/// Inserts after any clips with the same start (same rule as `Track::with_clip`).
pub(crate) fn insert_sorted(track: &mut Track, clip: Arc<Clip>) {
    let at = track.clips.partition_point(|c| c.start <= clip.start);
    track.clips.insert(at, clip);
}

/// Replaces clip `ci` of track `ti` and restores sort order.
fn replace_clip(d: &mut Document, ti: usize, ci: usize, clip: Clip) {
    let track = Arc::make_mut(&mut d.tracks[ti]);
    let same_start = track.clips[ci].start == clip.start;
    if same_start {
        track.clips[ci] = Arc::new(clip);
    } else {
        track.clips.remove(ci);
        insert_sorted(track, Arc::new(clip));
    }
}

fn chain_ref(d: &Document, target: DeviceTarget) -> Result<&Vec<Arc<DeviceSlot>>, EditError> {
    Ok(match target {
        DeviceTarget::Master => &d.master.devices,
        DeviceTarget::Track(t) => &d.tracks[track_index(d, t)?].devices,
    })
}

fn chain_mut(
    d: &mut Document,
    target: DeviceTarget,
) -> Result<&mut Vec<Arc<DeviceSlot>>, EditError> {
    Ok(match target {
        DeviceTarget::Master => &mut Arc::make_mut(&mut d.master).devices,
        DeviceTarget::Track(t) => {
            let ti = track_index(d, t)?;
            &mut Arc::make_mut(&mut d.tracks[ti]).devices
        }
    })
}

fn device_loc(d: &Document, id: DeviceId) -> Result<(DeviceTarget, usize), EditError> {
    if let Some(i) = d.master.devices.iter().position(|s| s.id == id) {
        return Ok((DeviceTarget::Master, i));
    }
    d.tracks
        .iter()
        .find_map(|t| {
            t.devices
                .iter()
                .position(|s| s.id == id)
                .map(|i| (DeviceTarget::Track(t.id), i))
        })
        .ok_or(EditError::DeviceNotFound(id))
}

fn device_mut(d: &mut Document, id: DeviceId) -> Result<&mut Arc<DeviceSlot>, EditError> {
    let (target, i) = device_loc(d, id)?;
    Ok(&mut chain_mut(d, target)?[i])
}
