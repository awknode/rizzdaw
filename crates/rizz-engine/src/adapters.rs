//! Adapter traits the plan compiler uses to obtain media, built-in
//! processors and plugin processors (SPEC §3.5, §11 T-13).
//!
//! The engine depends only on these traits. In Wave 2:
//!
//! - `rizz-media`'s decoded-buffer cache implements [`MediaProvider`]
//!   (and its buffer type implements [`MediaBuffer`]);
//! - `rizz-dsp` implements [`ProcessorFactory`];
//! - the plugin registry / CLAP host (T-23) implements [`PluginProvider`].
//!
//! All three are called on the compiling (non-real-time) thread only and may
//! allocate, block, or do I/O.

use std::sync::Arc;

use rizz_core::plugin_api::PluginProcessor;
use rizz_core::processor::Processor;
use rizz_core::{BuiltinKind, DeviceSlot, MediaRef};

/// Decoded, planar audio at the engine sample rate (R-ENG-01).
///
/// Read on the audio thread: the accessors must be RT-safe (plain slice
/// access; no allocation, locks or I/O). The data must not change while any
/// plan holds the buffer.
pub trait MediaBuffer: Send + Sync {
    /// Number of channels (≥ 1).
    fn channel_count(&self) -> usize;
    /// Number of frames per channel.
    fn frames(&self) -> usize;
    /// Samples of channel `index` (`index < channel_count()`), exactly
    /// `frames()` long.
    fn channel(&self, index: usize) -> &[f32];
}

/// Source of decoded media buffers for the plan compiler (R-ENG-01).
pub trait MediaProvider {
    /// Opt in to verified, same-rate pages for this asset instead of `decoded`.
    /// Return `None` for resident fallback. On reopen, scan with the saved hash;
    /// propagate scan failures before compilation. Use [`crate::StreamWorker`]
    /// or [`crate::PagedRenderer`] for plans with paged clips.
    fn paged(&self, _media: &MediaRef, _sample_rate: u32) -> Option<rizz_media::stream::Source> {
        None
    }

    /// Returns the decoded buffer of `media`, resampled to `sample_rate`, or
    /// `None` if it is not (yet) available. Missing media produces a compile
    /// warning and the clip is silent.
    fn decoded(&self, media: &MediaRef, sample_rate: u32) -> Option<Arc<dyn MediaBuffer>>;
}

/// Creates built-in processors from a device slot (R-DSP).
pub trait ProcessorFactory {
    /// Creates a processor for `slot` (whose kind is `DeviceKind::Builtin(kind)`).
    /// Always return the wet processor: the engine owns bypass and may carry
    /// the instance across enable changes. The engine calls
    /// [`Processor::set_sample_rate`] on the result before reading its latency.
    ///
    /// # Errors
    /// A human-readable reason; the device then passes audio through and a
    /// compile warning is reported.
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String>;

    /// Track identity for Crush's deterministic jitter. Master uses `None`.
    /// Existing custom factories retain control of admission and creation.
    fn create_crush(
        &self,
        slot: &DeviceSlot,
        _owner: Option<rizz_core::TrackId>,
    ) -> Result<Box<dyn Processor>, String> {
        self.create(BuiltinKind::Crush, slot)
    }

    /// Allow a native processor to receive the transport timeline. Custom
    /// factories still control all device creation unless they opt in.
    fn create_clocked(&self, _kind: BuiltinKind) -> Option<rizz_dsp::clocked::Effect> {
        None
    }

    /// Bind a new clocked instance to its slot before scheduling reorders
    /// tracks. Factories without observers keep their existing dispatch.
    fn create_clocked_for(
        &self,
        kind: BuiltinKind,
        _slot: &DeviceSlot,
    ) -> Option<rizz_dsp::clocked::Effect> {
        self.create_clocked(kind)
    }

    /// Resolve the native instrument on a worker. A host opting in must
    /// validate registry keys, render digest and backing media contents.
    ///
    /// # Errors
    /// A refusal selects the whole compatibility print for this track.
    fn forge_patch(
        &self,
        _doc: &rizz_core::Document,
        _track: &rizz_core::Track,
        _score: &crate::forge_score::Prepared,
    ) -> Result<crate::forge_node::Patch, &'static str> {
        Err("Host cannot verify Forge print")
    }
}

/// A plugin's real-time half plus its reported latency (R-ENG-05).
pub struct PluginDevice {
    /// The RT processor, already activated for the engine rate and block.
    pub processor: Box<dyn PluginProcessor>,
    /// Reported latency in samples at activation time.
    pub latency_samples: u32,
}

impl std::fmt::Debug for PluginDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginDevice")
            .field("latency_samples", &self.latency_samples)
            .finish_non_exhaustive()
    }
}

/// A transient checkout conflict must not become a dry, zero-latency device.
#[derive(Debug)]
pub enum PluginCheckoutError {
    /// The previous processor must be retired before compiling again.
    Busy(String),
    /// The plugin cannot be used; compile a pass-through with a warning.
    Unavailable(String),
}

/// Supplies plugin processors for `DeviceKind::Clap` slots (§3.6).
///
/// Implementations own the main-thread `PluginInstance`s; the engine only
/// ever holds the `PluginProcessor`.
pub trait PluginProvider {
    /// Native effect and instrument host, borrowed only during compilation.
    /// When present the compiler checks out managed processors directly so
    /// that the format-specific transport interface is not erased.
    fn instrument_host(&self) -> Option<&rizz_plugin_clap::host_service::PluginHostService> {
        None
    }

    /// Returns an activated processor for `slot` at `sample_rate` /
    /// `max_block`.
    ///
    /// The compiler calls this only for plugin devices that are not carried
    /// over from the previous plan (see [`crate::recompile`]).
    ///
    /// # Errors
    /// A human-readable reason (missing plugin, activation failure, …); the
    /// device then passes audio through and a compile warning is reported.
    fn processor(
        &self,
        slot: &DeviceSlot,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<PluginDevice, String>;

    /// Checks out the device for plan compilation. Providers with exclusive
    /// ownership should override this to identify retryable checkout errors.
    ///
    /// # Errors
    /// [`PluginCheckoutError::Busy`] blocks compilation. By default a failure
    /// from [`Self::processor`] is treated as unavailable.
    fn checkout(
        &self,
        slot: &DeviceSlot,
        sample_rate: u32,
        max_block: usize,
    ) -> Result<PluginDevice, PluginCheckoutError> {
        self.processor(slot, sample_rate, max_block)
            .map_err(PluginCheckoutError::Unavailable)
    }
}

/// A [`PluginProvider`] with no plugins: every plugin slot passes audio
/// through with a warning.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPlugins;

impl PluginProvider for NoPlugins {
    fn processor(&self, slot: &DeviceSlot, _: u32, _: usize) -> Result<PluginDevice, String> {
        Err(format!(
            "plugin host not available for device {}",
            slot.id()
        ))
    }
}

/// Simple planar in-memory [`MediaBuffer`] (tests, fixtures, offline tools).
#[derive(Debug, Clone, PartialEq)]
pub struct VecMediaBuffer {
    channels: Vec<Vec<f32>>,
    frames: usize,
}

impl VecMediaBuffer {
    /// Wraps planar channels. Channels are truncated to the shortest one;
    /// an empty channel list becomes one empty channel.
    #[must_use]
    pub fn new(mut channels: Vec<Vec<f32>>) -> Self {
        if channels.is_empty() {
            channels.push(Vec::new());
        }
        let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
        for c in &mut channels {
            c.truncate(frames);
        }
        Self { channels, frames }
    }

    /// A mono buffer.
    #[must_use]
    pub fn mono(samples: Vec<f32>) -> Self {
        Self::new(vec![samples])
    }
}

impl MediaBuffer for VecMediaBuffer {
    fn channel_count(&self) -> usize {
        self.channels.len()
    }
    fn frames(&self) -> usize {
        self.frames
    }
    fn channel(&self, index: usize) -> &[f32] {
        self.channels.get(index).map_or(&[], Vec::as_slice)
    }
}
