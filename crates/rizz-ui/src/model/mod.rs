//! The data seam between the UI and the rest of RizzDAW.
//!
//! The UI never reaches into the engine, media or persistence crates. It
//! reads everything through [`UiModel`] and reports user intent as
//! [`ModelAction`]s. Three implementations exist:
//!
//! - [`MockModel`]: a fake document, fake engine status, fake meters and
//!   synthetic waveform peaks, for demos and shell snapshots.
//! - [`DocumentController`]: the real document backing store. It wraps
//!   `Arc<Document>` + [`rizz_core::undo::UndoStack`] + the clipboard and
//!   applies every edit through [`rizz_core::edit::apply`] (R-DOC-01/02/03).
//!   It has no engine dependencies, so it is the harness for interaction
//!   tests and the core that `apps/rizzdaw` (T-22) reuses.
//!
//! Projections carry the stable document IDs ([`TrackId`], [`ClipId`],
//! [`DeviceId`]) so views can construct [`EditCommand`]s directly.

mod controller;
pub use controller::comp;
pub mod folders;
pub use controller::linked;
mod mock;
pub mod peaks;
pub mod sections;
pub mod take;
pub mod visual;

use std::path::PathBuf;
use std::sync::Arc;

pub use controller::{DocumentController, ForgeChange};
use egui::Color32;
pub use mock::MockModel;
pub use peaks::{PeakAtlas, PeakBin};
use rizz_core::edit::EditCommand;
pub use rizz_core::engine_api::{EngineStatusSnapshot, TransportCmd};
use rizz_core::{ClipId, DeviceId, FadeShape, MediaId, Rgb, TrackId};

use crate::keymap::CommandId;

/// Converts a document colour to egui.
#[must_use]
pub fn color32(rgb: Rgb) -> Color32 {
    Color32::from_rgb(rgb.r, rgb.g, rgb.b)
}

/// A clip as the UI sees it (a projection of `rizz_core::Clip`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipView {
    /// Stable clip identity; used in [`EditCommand`]s.
    pub id: ClipId,
    /// Identity of the referenced media (§3.2).
    pub media_id: MediaId,
    /// Clip name shown in the header strip.
    pub name: String,
    /// Start in ticks (960 PPQ).
    pub start: i64,
    /// Length in ticks (> 0).
    pub length: i64,
    /// Index into [`PeakAtlas::media`]. `None` means missing media (placeholder).
    pub media: Option<usize>,
    /// Offset into the media, in samples at the media's native rate.
    pub source_offset: i64,
    /// Clip gain in dB.
    pub gain_db: f32,
    /// Fade-in length in ticks.
    pub fade_in: i64,
    /// Fade-out length in ticks.
    pub fade_out: i64,
    /// Fade curve.
    pub fade_shape: FadeShape,
    /// Plain audio, rather than an editable instrument or drum recipe.
    pub audio: bool,
    /// Explicit transition from this predecessor (dormant when separated).
    pub crossfade_from: Option<ClipId>,
    /// Optional colour override.
    pub color: Option<Color32>,
}

impl ClipView {
    /// End position (exclusive) in ticks.
    #[must_use]
    pub fn end(&self) -> i64 {
        self.start + self.length
    }
}

/// A device slot as the UI sees it (projection of `rizz_core::DeviceSlot`),
/// sufficient for the mixer/device panels (T-21) to build `SetParam`,
/// `SetDeviceEnabled`, `MoveDevice` and `RemoveDevice` commands.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceView {
    /// Stable device identity.
    pub id: DeviceId,
    /// Human label of the device kind ("Gain/Pan", the plugin name, ...).
    pub kind_label: String,
    /// Whether the device is enabled (not bypassed).
    pub enabled: bool,
    /// Snapshot of the stored parameter values, sorted by key (§3.3).
    /// Keys not present use the device's descriptor defaults.
    pub params: Vec<(String, f32)>,
}

/// A track as the UI sees it (a projection of `rizz_core::Track`).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackView {
    /// Equal-span audio passes and their active regions, in timeline order.
    pub comps: Vec<comp::Stack>,
    /// Arrangement-only folder membership; independent of audio routing.
    pub folder: Option<folders::Folder>,
    /// Stable track identity; used in [`EditCommand`]s.
    pub id: TrackId,
    /// Track name.
    pub name: String,
    /// Track colour.
    pub color: Color32,
    /// Clips sorted by start.
    pub clips: Vec<ClipView>,
    /// Device chain in processing order.
    pub devices: Vec<DeviceView>,
    /// Fader in dB.
    pub volume_db: f32,
    /// Pan in `[-1, 1]`.
    pub pan: f32,
    /// Mute.
    pub mute: bool,
    /// Solo.
    pub solo: bool,
}

/// The document projection the shell renders.
#[derive(Debug, Clone, PartialEq)]
pub struct DocView {
    /// Project title.
    pub title: String,
    /// Tempo in BPM.
    pub tempo_bpm: f64,
    /// Loop range in ticks.
    pub loop_range: Option<(i64, i64)>,
    /// Whether looping is on.
    pub loop_enabled: bool,
    /// Ordered arrangement annotations, or a protected unsupported extension.
    pub cues: Result<Vec<sections::Cue>, &'static str>,
    /// Tracks in display order.
    pub tracks: Vec<TrackView>,
    /// Master fader in dB.
    pub master_volume_db: f32,
    /// Master bus device chain.
    pub master_devices: Vec<DeviceView>,
}

impl DocView {
    /// An empty, untitled project.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            title: "Untitled".to_owned(),
            tempo_bpm: 120.0,
            loop_range: None,
            loop_enabled: false,
            cues: Ok(Vec::new()),
            tracks: Vec::new(),
            master_volume_db: 0.0,
            master_devices: Vec::new(),
        }
    }

    /// The end of the arrangement, including markers beyond the last clip.
    #[must_use]
    pub fn end_ticks(&self) -> i64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(ClipView::end))
            .chain(
                self.cues
                    .iter()
                    .flatten()
                    .map(|c| c.end_ticks.unwrap_or(c.start_ticks)),
            )
            .max()
            .unwrap_or(0)
    }

    /// Track index of `id`, if present.
    #[must_use]
    pub fn track_index(&self, id: TrackId) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    /// Finds a clip view by id, as `(track_index, clip_index)`.
    #[must_use]
    pub fn find_clip(&self, id: ClipId) -> Option<(usize, usize)> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(ti, t)| t.clips.iter().position(|c| c.id == id).map(|ci| (ti, ci)))
    }
}

/// The current edit selection (R-DOC-03).
///
/// Selection is model state, not view state: the device chain panel (§6.3)
/// follows the selected track, and copy/cut/paste act on the selected clips.
/// It is never undoable.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Selection {
    /// Selected clips.
    pub clips: Vec<ClipId>,
    /// The selected track (paste target, device-chain panel target).
    pub track: Option<TrackId>,
}

impl Selection {
    /// Whether nothing is selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }

    /// Whether `clip` is selected.
    #[must_use]
    pub fn contains(&self, clip: ClipId) -> bool {
        self.clips.contains(&clip)
    }

    /// One clip selected.
    #[must_use]
    pub fn single(clip: ClipId, track: TrackId) -> Self {
        Self {
            clips: vec![clip],
            track: Some(track),
        }
    }
}

/// Payload of a file dragged out of the browser's Files tab (R-UI-02).
///
/// The browser panel is a shell concern; the arrange view accepts the drop.
/// `path` is a display path in Wave 1 mock data; T-22 wires real filesystem
/// paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDragPayload {
    /// Path or display name of the dragged file.
    pub path: String,
}

/// One stereo meter reading (linear amplitudes).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MeterReading {
    /// Left peak.
    pub peak_l: f32,
    /// Right peak.
    pub peak_r: f32,
    /// Left RMS.
    pub rms_l: f32,
    /// Right RMS.
    pub rms_r: f32,
}

/// A persistent banner (R-UI-07), shown under the transport bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    /// The audio device was lost.
    DeviceLost,
    /// The project was written by a newer version and is read-only.
    ReadOnlyNewerVersion,
    /// The null audio device is in use (`--null-audio`, §2.3).
    NullAudio,
}

/// Background activity indicators (R-UI-07 "Saving…", "Decoding…").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Activity {
    /// A save is in progress.
    pub saving: bool,
    /// Number of files being decoded.
    pub decoding: u32,
}

/// User intent reported by the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelAction {
    /// Select a region from a take, or return a stack to its latest pass.
    Comp(comp::Edit),
    /// One undoable arrangement organization change.
    Folder(folders::FolderEdit),
    /// Transport control.
    Transport(TransportCmd),
    /// Set a track fader (dB) by display index. Real models translate the
    /// index to the stable [`TrackId`].
    SetTrackVolume(usize, f32),
    /// Set a track pan.
    SetTrackPan(usize, f32),
    /// Set mute.
    SetMute(usize, bool),
    /// Set solo.
    SetSolo(usize, bool),
    /// Set the master fader (dB).
    SetMasterVolume(f32),
    /// Set the tempo.
    SetTempo(f64),
    /// Open a recent project file (after the unsaved-changes guard).
    OpenRecent(String),
    /// Open a song selected in Files; remember it there only on success.
    OpenBrowserSong(String),
    /// Insert a device or plugin on the selected track (from the palette).
    InsertDevice(String),
    /// A document-level command from the keymap or palette (save, undo, ...).
    Command(CommandId),

    // -- Document editing (R-DOC-01/02/03) -----------------------------------
    /// Applies one pure edit command through `rizz_core::edit::apply`.
    Edit(EditCommand),
    /// A single undoable project annotation edit (CR-002).
    Cue(sections::CueEdit),
    /// Pair or unpair isolated audio crossings touching these clips.
    Crossfade {
        /// Edited or selected clip IDs.
        clips: Vec<ClipId>,
        /// Create pairs when true, remove them otherwise.
        enabled: bool,
    },
    /// Add consecutive copies sharing the selected clip's source.
    RepeatLinked { clip: ClipId, copies: u8 },
    /// Stop sharing source edits, retaining the current render.
    UnlinkClip(ClipId),
    /// Starts an undo gesture: every [`Self::Edit`] until [`Self::EndGesture`]
    /// coalesces into one undo entry labelled with this label (§3.4).
    BeginGesture(String),
    /// Ends the open undo gesture.
    EndGesture,
    /// Undo one step.
    Undo,
    /// Redo one step.
    Redo,
    /// Replaces the selection (never undoable).
    Select(Selection),
    /// Copies the current selection to the session clipboard (R-DOC-03).
    CopySelection,
    /// Copies the selection, then deletes it as one undo entry.
    CutSelection,
    /// Pastes the clipboard at `at_ticks` (the playhead) on the selected
    /// track, preserving relative positions (R-DOC-03).
    Paste {
        /// Playhead position in ticks.
        at_ticks: i64,
    },
    /// One browser result, retaining its index key through admission and decode.
    ImportBrowserAudio {
        /// Original indexed path.
        path: String,
        /// Destination lane or a new track.
        track: Option<TrackId>,
        /// Drop or playhead position.
        at_ticks: i64,
    },
    /// Audio files dropped on the timeline (R-UI-02).
    ///
    /// **Seam:** [`DocumentController`] cannot import media itself (decoding
    /// is a worker-thread job owned by `rizz-media`, and creating tracks is
    /// an app decision). It therefore reports this action as unhandled;
    /// `apps/rizzdaw` (T-22) intercepts it, decodes the files, and applies
    /// the resulting `AddMedia`/`AddTrack`/`AddClip` commands as one undo
    /// gesture. `track: None` means the drop landed on empty space and new
    /// tracks must be created, one per file, at the same position.
    ImportFiles {
        /// Dropped file paths.
        paths: Vec<PathBuf>,
        /// Target track, or `None` for "create new tracks" (R-UI-02).
        track: Option<TrackId>,
        /// Drop position in ticks.
        at_ticks: i64,
    },
}

/// Result of a [`ModelAction`] the shell shows as a toast.
pub type ActionResult = Result<Option<String>, String>;

/// Everything the UI reads, plus one entry point for intent.
pub trait UiModel {
    /// The current document projection.
    fn doc(&self) -> &DocView;
    /// Latest engine status.
    fn engine(&self) -> EngineStatusSnapshot;
    /// Interpolation-ready meter reading of track `index`.
    fn track_meter(&self, index: usize) -> MeterReading;
    /// Master meter reading.
    fn master_meter(&self) -> MeterReading;
    /// Peak pyramids of all media.
    fn peaks(&self) -> Arc<PeakAtlas>;
    /// Appends the latest master scope samples (mono) to `out`.
    fn scope(&self, out: &mut Vec<f32>);
    /// Whether the document has unsaved changes (R-UI-09).
    fn is_dirty(&self) -> bool;
    /// Active banners.
    fn banners(&self) -> Vec<Banner> {
        Vec::new()
    }
    /// Background activity.
    fn activity(&self) -> Activity {
        Activity::default()
    }
    /// Recent project files for the palette (R-UI-05).
    fn recent_files(&self) -> Vec<String> {
        Vec::new()
    }
    /// Devices and plugins that can be inserted (R-UI-05).
    fn insertable_devices(&self) -> Vec<String> {
        rizz_dsp::available_builtins()
            .map(|k| k.label().to_owned())
            .collect()
    }

    // -- Editing state (T-20); defaults keep Wave-1 implementors working -----
    /// The current selection (R-DOC-03).
    fn selection(&self) -> Selection {
        Selection::default()
    }
    /// Whether source edits propagate for this clip.
    fn is_linked(&self, _id: ClipId) -> bool {
        false
    }
    /// Label of the next undo, for the Edit menu ("Undo Move Clip", R-DOC-02).
    fn undo_label(&self) -> Option<String> {
        None
    }
    /// Label of the next redo.
    fn redo_label(&self) -> Option<String> {
        None
    }
    /// Whether undo is available.
    fn can_undo(&self) -> bool {
        false
    }
    /// Whether redo is available.
    fn can_redo(&self) -> bool {
        false
    }
    /// Whether the session clipboard holds clips (paste is available).
    fn has_clipboard(&self) -> bool {
        false
    }
    /// Applies a user action.
    fn apply(&mut self, action: ModelAction) -> ActionResult;
    /// Advances time-based mock state. Real models ignore it.
    fn advance(&mut self, _dt: f64) {}
}
