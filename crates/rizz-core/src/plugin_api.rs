//! Format-agnostic plugin host abstraction (SPEC §3.6, R-PLUG-01..06).
//!
//! The in-process CLAP implementation lives in `rizz-plugin-clap` (T-16/T-23).
//! Phase 2's out-of-process sandbox (R-P2-01) implements the same traits.
//!
//! # Threading
//!
//! - [`PluginFormat`] methods run on worker or UI threads (never RT).
//! - [`PluginInstance`] methods run on the **UI (main) thread only**, which is
//!   the plugin "main thread" for formats that have one (CLAP) and runs the
//!   native message loop needed by plugin GUIs. Instances are created and
//!   dropped on that thread; the trait is deliberately **not** `Send`
//!   (CR-draft-T-16: CLAP instances are bound to the thread that created
//!   them).
//! - [`PluginProcessor::process`] runs on the audio thread and is RT-safe on
//!   the host side (R-RT-01, R-PLUG-02).

use std::num::{NonZeroIsize, NonZeroU64, NonZeroUsize};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::PluginInstanceId;

/// Plugin format identifier. Phase 1 supports CLAP only; VST3/LV2 are roadmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFormatId {
    /// CLAP (<https://github.com/free-audio/clap>).
    Clap,
}

/// A plugin found by scanning (§3.6, R-PLUG-01). Serializable for the scan cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginDescriptor {
    /// Format.
    pub format: PluginFormatId,
    /// Format-specific unique plugin id (CLAP: reverse-DNS id).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Vendor.
    pub vendor: String,
    /// Version string.
    pub version: String,
    /// The plugin binary/bundle that contains it.
    pub path: PathBuf,
    /// Format feature tags (CLAP features, e.g. `audio-effect`).
    pub features: Vec<String>,
    /// Instrument plugin.
    pub is_instrument: bool,
    /// Audio effect plugin.
    pub is_effect: bool,
    /// Audio port layout, if it was probed (CLAP: needs an instance, so the
    /// scanner fills it in). Used to enable only supported layouts
    /// (R-PLUG-02). Added by CR-draft-T-16; absent in older cache files.
    #[serde(default)]
    pub audio_ports: Option<AudioPortLayout>,
}

impl PluginDescriptor {
    /// Whether Phase 1 can insert this plugin: a stereo effect with one
    /// stereo main input and one stereo main output (R-PLUG-02). Unknown
    /// layouts are unsupported.
    #[must_use]
    pub fn is_supported_phase1(&self) -> bool {
        self.audio_ports
            .as_ref()
            .is_some_and(AudioPortLayout::is_stereo_effect)
    }

    /// Whether the host can insert this plugin (CR-006). Effects need a
    /// stereo main input and output; instruments a stereo main output.
    /// Additional auxiliary buses are tolerated: the host activates only
    /// the main buses and deactivates the rest. Unknown or unsound layouts
    /// are unsupported.
    #[must_use]
    pub fn is_supported(&self) -> bool {
        let Some(layout) = &self.audio_ports else {
            return false;
        };
        if self.is_instrument {
            layout.is_host_instrument()
        } else {
            self.is_effect && layout.is_host_effect()
        }
    }
}

/// Channel counts of a plugin's audio ports, main port first (R-PLUG-02).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPortLayout {
    /// Channel count of each input port; index 0 is the main port.
    pub inputs: Vec<u32>,
    /// Channel count of each output port; index 0 is the main port.
    pub outputs: Vec<u32>,
}

/// Maximum audio buses per direction the host can host (CR-006). Bounds
/// preallocated bus storage and rejects unsound or corrupt topologies.
pub const MAX_HOST_BUSES: usize = 32;

/// Maximum channel count accepted on any single bus (CR-006). The host only
/// ever uses stereo main buses; this is a sanity bound on reported aux buses.
pub const MAX_BUS_CHANNELS: u32 = 16;

impl AudioPortLayout {
    /// Exactly one stereo input port and one stereo output port.
    #[must_use]
    pub fn is_stereo_effect(&self) -> bool {
        self.inputs == [2] && self.outputs == [2]
    }

    /// Bounded counts with no absurd channel counts (CR-006).
    #[must_use]
    fn is_sound(&self) -> bool {
        self.inputs.len() <= MAX_HOST_BUSES
            && self.outputs.len() <= MAX_HOST_BUSES
            && self
                .inputs
                .iter()
                .chain(&self.outputs)
                .all(|&n| n <= MAX_BUS_CHANNELS)
    }

    /// Stereo main input and stereo main output, with any auxiliary buses
    /// the host can deactivate (CR-006). Index 0 is the main port.
    #[must_use]
    pub fn is_host_effect(&self) -> bool {
        self.is_sound() && self.inputs.first() == Some(&2) && self.outputs.first() == Some(&2)
    }

    /// Stereo main output, with any auxiliary buses the host can deactivate
    /// (CR-006). Input buses of an instrument are never activated.
    #[must_use]
    pub fn is_host_instrument(&self) -> bool {
        self.is_sound() && self.outputs.first() == Some(&2)
    }
}

/// Format-specific parameter id (CLAP `clap_id`).
pub type PluginParamId = u32;

/// Parameter metadata reported by a plugin (§3.6, R-PLUG-03).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginParamInfo {
    /// Stable id.
    pub id: PluginParamId,
    /// Display name.
    pub name: String,
    /// Grouping path (CLAP `module`), may be empty.
    pub module: String,
    /// Minimum plain value.
    pub min: f64,
    /// Maximum plain value.
    pub max: f64,
    /// Default plain value.
    pub default: f64,
    /// Takes integer values only.
    pub is_stepped: bool,
    /// Hidden from generic UIs.
    pub is_hidden: bool,
    /// Read-only (reported by the plugin, not settable).
    pub is_read_only: bool,
}

/// Errors from plugin operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PluginError {
    /// No plugin with this id in this format/binary.
    #[error("plugin not found: {0}")]
    NotFound(String),
    /// The binary could not be loaded.
    #[error("failed to load plugin: {0}")]
    LoadFailed(String),
    /// The plugin refused to instantiate.
    #[error("failed to instantiate plugin: {0}")]
    InstantiateFailed(String),
    /// The plugin refused to activate.
    #[error("failed to activate plugin: {0}")]
    ActivateFailed(String),
    /// The operation requires an activated instance.
    #[error("plugin is not activated")]
    NotActivated,
    /// The operation requires a deactivated instance.
    #[error("plugin is activated")]
    AlreadyActivated,
    /// The audio processor was already taken.
    #[error("plugin audio processor already taken")]
    ProcessorTaken,
    /// The plugin has an unsupported layout or lacks a required extension
    /// (e.g. not a stereo effect, R-PLUG-02).
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Saving or loading state failed (R-PLUG-04).
    #[error("plugin state error: {0}")]
    State(String),
    /// Editor (GUI) operation failed (R-PLUG-05).
    #[error("plugin editor error: {0}")]
    Editor(String),
    /// Anything else.
    #[error("{0}")]
    Other(String),
}

/// Options for [`PluginFormat::instantiate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstantiateConfig {
    /// Identity of the instance in the document.
    pub instance_id: PluginInstanceId,
    /// Path of the binary to load (from the descriptor).
    pub path: PathBuf,
}

/// A plugin format backend (§3.6).
pub trait PluginFormat: Send + Sync {
    /// Which format this backend handles.
    fn format_id(&self) -> PluginFormatId;

    /// Scans the given files/folders and returns every plugin found (non-RT,
    /// may be slow). Crash isolation of scanning is the caller's job
    /// (child process, R-PLUG-01).
    fn scan(&self, paths: &[PathBuf]) -> Vec<PluginDescriptor>;

    /// Creates an inactive instance of plugin `plugin_id`.
    ///
    /// # Errors
    /// [`PluginError`] if loading or instantiation fails.
    fn instantiate(
        &self,
        plugin_id: &str,
        cfg: &InstantiateConfig,
    ) -> Result<Box<dyn PluginInstance>, PluginError>;
}

/// Host-side requests raised by the plugin, collected by
/// [`PluginInstance::poll_main_thread`] (R-PLUG-06). Refinement of §3.6.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostRequests {
    /// The plugin asked to be deactivated and reactivated.
    pub restart: bool,
    /// The plugin asked to be processed (e.g. while transport is stopped).
    pub process: bool,
    /// Reported latency changed: recompile the plan (R-ENG-05).
    pub latency_changed: bool,
    /// Parameter list or values changed: re-read [`PluginInstance::params`].
    pub params_rescan: bool,
    /// The plugin's state changed (e.g. edited in its own GUI): capture an
    /// undo entry after a quiet period (R-DOC-02).
    pub state_dirty: bool,
}

impl HostRequests {
    /// Whether no request is pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A plugin-initiated parameter change (from its processor output events or
/// its own GUI), surfaced on the main thread (R-PLUG-03). Added by
/// CR-draft-T-16.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PluginParamChange {
    /// The user started dragging the control (begin an undo gesture).
    GestureBegin(PluginParamId),
    /// New plain value.
    Value(PluginParamId, f64),
    /// The user released the control (end the undo gesture).
    GestureEnd(PluginParamId),
}

/// A hosted plugin instance; main-thread side (§3.6). Not `Send`: it lives on
/// the UI (main) thread for its whole life (CR-draft-T-16).
pub trait PluginInstance {
    /// Activates for a sample rate and maximum block size.
    ///
    /// # Errors
    /// [`PluginError::ActivateFailed`] and similar.
    fn activate(&mut self, sample_rate: u32, max_block: u32) -> Result<(), PluginError>;

    /// Deactivates. The processor must have been returned to the host side
    /// (dropped off the audio thread) first.
    fn deactivate(&mut self);

    /// Takes the RT-side processor (after `activate`). It is moved into the
    /// next `RenderPlan`. Refinement of §3.6: returns `Result` because it can
    /// only succeed once per activation.
    ///
    /// # Errors
    /// [`PluginError::NotActivated`] or [`PluginError::ProcessorTaken`].
    fn audio_processor(&mut self) -> Result<Box<dyn PluginProcessor>, PluginError>;

    /// Current parameter list.
    fn params(&self) -> Vec<PluginParamInfo>;

    /// Current plain value of a parameter, if known (R-PLUG-03).
    fn param_value(&self, id: PluginParamId) -> Option<f64>;

    /// Plugin-provided display text for a value (R-PLUG-03).
    fn param_value_text(&self, id: PluginParamId, value: f64) -> Option<String>;

    /// Sets a parameter from the host. Delivered to the processor as an event
    /// with sample offset 0 at the next block (R-PLUG-03).
    fn set_param(&self, id: PluginParamId, value: f64);

    /// Reported processing latency in samples (R-ENG-05).
    fn latency_samples(&self) -> u32;

    /// Serializes the plugin state (R-PLUG-04).
    ///
    /// # Errors
    /// [`PluginError::State`].
    fn save_state(&mut self) -> Result<Vec<u8>, PluginError>;

    /// Restores plugin state; called before activation on load (R-PLUG-04).
    ///
    /// # Errors
    /// [`PluginError::State`].
    fn load_state(&mut self, state: &[u8]) -> Result<(), PluginError>;

    /// Services pending plugin callbacks; call at least once per UI frame
    /// (R-PLUG-06). Refinement of §3.6.
    fn poll_main_thread(&mut self) -> HostRequests;

    /// Drains plugin-initiated parameter changes received since the last call
    /// (R-PLUG-03), oldest first. Call after [`Self::poll_main_thread`].
    /// Added by CR-draft-T-16; the default reports none.
    fn take_param_changes(&mut self) -> Vec<PluginParamChange> {
        Vec::new()
    }

    /// Whether the plugin has its own editor GUI.
    fn has_editor(&self) -> bool;

    /// Opens the editor GUI (R-PLUG-05).
    ///
    /// # Errors
    /// [`PluginError::Editor`] or [`PluginError::Unsupported`].
    fn open_editor(&mut self, parent: EditorParent) -> Result<(), PluginError>;

    /// Closes the editor GUI if open.
    fn close_editor(&mut self);
}

/// A parameter change delivered to the processor (R-PLUG-03).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamEvent {
    /// Frame offset within the block.
    pub sample_offset: u32,
    /// Parameter id.
    pub param_id: PluginParamId,
    /// New plain value.
    pub value: f64,
}

/// The RT-side half of a plugin (§3.6). Lives inside a `RenderPlan`.
///
/// Plugin-initiated parameter changes (output events) are forwarded by the
/// implementation to its main-thread side through a preallocated wait-free
/// queue; they surface via [`PluginInstance::poll_main_thread`] /
/// [`PluginInstance::param_value`].
pub trait PluginProcessor: Send {
    /// Processes one block (RT-safe on the host side, R-RT-01).
    ///
    /// `inputs` and `outputs` are planar channel slices (Phase 1: two each,
    /// R-PLUG-02), each at least `frames` long. `events` are sorted by
    /// `sample_offset`.
    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        frames: usize,
        events: &[ParamEvent],
    );
}

/// Native windowing handle for embedding a plugin editor (R-PLUG-05).
///
/// Plain integers rather than pointers so [`EditorParent`] is `Send + Sync`
/// and needs no `unsafe`. Values map one-to-one onto
/// `raw-window-handle` 0.6 handles (e.g. `Win32WindowHandle::hwnd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RawEditorParent {
    /// Windows `HWND` of the host-created top-level window.
    Win32 {
        /// The window handle.
        hwnd: NonZeroIsize,
    },
    /// macOS `NSView*` (roadmap).
    AppKit {
        /// The view pointer as an integer.
        ns_view: NonZeroUsize,
    },
    /// X11 window id (roadmap).
    X11 {
        /// The window id.
        window: NonZeroU64,
    },
    /// No parent: the plugin opens its own floating window (used when that is
    /// the plugin's only mode).
    Floating,
}

/// Where and how to open a plugin editor (§3.6, R-PLUG-05). Opaque newtype
/// over a [`RawEditorParent`] plus the window title.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditorParent {
    raw: RawEditorParent,
    title: String,
}

impl EditorParent {
    /// Embed into a Win32 window.
    #[must_use]
    pub fn win32(hwnd: NonZeroIsize, title: impl Into<String>) -> Self {
        Self::from_raw(RawEditorParent::Win32 { hwnd }, title)
    }

    /// Let the plugin open a floating window.
    #[must_use]
    pub fn floating(title: impl Into<String>) -> Self {
        Self::from_raw(RawEditorParent::Floating, title)
    }

    /// From any raw parent.
    #[must_use]
    pub fn from_raw(raw: RawEditorParent, title: impl Into<String>) -> Self {
        Self {
            raw,
            title: title.into(),
        }
    }

    /// The raw handle.
    #[must_use]
    pub fn raw(&self) -> RawEditorParent {
        self.raw
    }

    /// Window title, e.g. `"<Track> — <Plugin>"` (R-PLUG-05).
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn editor_parent_is_send_sync_plain_data() {
        assert_send_sync::<EditorParent>();
        let p = EditorParent::win32(NonZeroIsize::new(0x1234).unwrap(), "Drums — Gain");
        assert_eq!(
            p.raw(),
            RawEditorParent::Win32 {
                hwnd: NonZeroIsize::new(0x1234).unwrap()
            }
        );
        assert_eq!(p.title(), "Drums — Gain");
        assert_eq!(EditorParent::floating("x").raw(), RawEditorParent::Floating);
    }

    #[test]
    fn descriptor_serde_round_trip() {
        let d = PluginDescriptor {
            format: PluginFormatId::Clap,
            id: "org.example.gain".into(),
            name: "Gain".into(),
            vendor: "Example".into(),
            version: "1.0".into(),
            path: PathBuf::from("gain.clap"),
            features: vec!["audio-effect".into()],
            is_instrument: false,
            is_effect: true,
            audio_ports: Some(AudioPortLayout {
                inputs: vec![2],
                outputs: vec![2],
            }),
        };
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains("\"format\":\"clap\""));
        assert_eq!(serde_json::from_str::<PluginDescriptor>(&json).unwrap(), d);
        assert!(d.is_supported_phase1());
        assert!(HostRequests::default().is_empty());
        // Cache files written before CR-draft-T-16 have no `audio_ports`.
        let old = json.replace(",\"audio_ports\":{\"inputs\":[2],\"outputs\":[2]}", "");
        assert!(!old.contains("audio_ports"));
        let parsed = serde_json::from_str::<PluginDescriptor>(&old).unwrap();
        assert_eq!(parsed.audio_ports, None);
        assert!(!parsed.is_supported_phase1());
    }

    struct Passthrough;
    impl PluginProcessor for Passthrough {
        fn process(
            &mut self,
            inputs: &[&[f32]],
            outputs: &mut [&mut [f32]],
            frames: usize,
            _events: &[ParamEvent],
        ) {
            for (i, o) in inputs.iter().zip(outputs.iter_mut()) {
                o[..frames].copy_from_slice(&i[..frames]);
            }
        }
    }

    #[test]
    fn processor_trait_object() {
        let mut p: Box<dyn PluginProcessor> = Box::new(Passthrough);
        let (l, r) = ([0.5f32; 8], [0.25f32; 8]);
        let (mut ol, mut or) = ([0.0f32; 8], [0.0f32; 8]);
        p.process(&[&l, &r], &mut [&mut ol, &mut or], 8, &[]);
        assert_eq!((ol[7], or[0]), (0.5, 0.25));
    }
}
