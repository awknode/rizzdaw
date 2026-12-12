//! The data seam between the UI and the rest of RizzDAW.
//!
//! The UI never reaches into the engine, media or persistence crates. It
//! reads everything through [`UiModel`] and reports user intent as
//! [`ModelAction`]s. In Wave 1 the [`MockModel`] supplies a fake document,
//! fake engine status, fake meters and synthetic waveform peaks. In Wave 2,
//! `apps/rizzdaw` implements [`UiModel`] over `EditorState`, `EngineHandle`
//! and the media cache.

mod mock;
pub mod peaks;

use std::sync::Arc;

use egui::Color32;
pub use mock::MockModel;
pub use peaks::{PeakAtlas, PeakBin};
pub use rizz_core::engine_api::{EngineStatusSnapshot, TransportCmd};

use crate::keymap::CommandId;

/// A clip as the UI sees it (a projection of `rizz_core::Clip`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClipView {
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
    /// Optional colour override.
    pub color: Option<Color32>,
}

/// A track as the UI sees it (a projection of `rizz_core::Track`).
#[derive(Debug, Clone, PartialEq)]
pub struct TrackView {
    /// Track name.
    pub name: String,
    /// Track colour.
    pub color: Color32,
    /// Clips sorted by start.
    pub clips: Vec<ClipView>,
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
    /// Tracks in display order.
    pub tracks: Vec<TrackView>,
    /// Master fader in dB.
    pub master_volume_db: f32,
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
            tracks: Vec::new(),
            master_volume_db: 0.0,
        }
    }

    /// The end of the last clip, in ticks.
    #[must_use]
    pub fn end_ticks(&self) -> i64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter().map(|c| c.start + c.length))
            .max()
            .unwrap_or(0)
    }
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
    /// Transport control.
    Transport(TransportCmd),
    /// Set a track fader (dB).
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
    /// Insert a device or plugin on the selected track (from the palette).
    InsertDevice(String),
    /// A document-level command from the keymap or palette (save, undo, ...).
    Command(CommandId),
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
        vec![
            "Gain/Pan".to_owned(),
            "Filter".to_owned(),
            "Compressor".to_owned(),
        ]
    }
    /// Applies a user action.
    fn apply(&mut self, action: ModelAction) -> ActionResult;
    /// Advances time-based mock state. Real models ignore it.
    fn advance(&mut self, _dt: f64) {}
}
