//! Tiny CLAP test plugin for automated tests (T-16; R-PLUG-01..06, R-ENG-05).
//!
//! A stereo-in/stereo-out effect built with `clack-plugin`:
//!
//! - **Gain** ([`PARAM_GAIN`]): linear gain `0.0..=2.0`, default `1.0`. Changes
//!   are sample-accurate (applied at the event's sample offset).
//! - **Latency** ([`PARAM_LATENCY`]): the reported latency in samples
//!   (`0..=8192`). The audio really is delayed by this amount (a delay line),
//!   so plugin delay compensation can be tested end to end (R-ENG-05). The
//!   default comes from the build-time environment variable
//!   `RIZZ_TEST_PLUGIN_LATENCY` (0 if unset). A change while active asks the
//!   host to restart the plugin; the new latency takes effect on the next
//!   activation, which then notifies the host (`latency.changed`).
//! - **Action** ([`PARAM_ACTION`]): every incoming value event fires one host
//!   request (see [`Action`]), so hosts can test R-PLUG-06 callbacks.
//! - **Counter** ([`PARAM_COUNTER`], read-only): the number of processed
//!   blocks. It is part of the state blob and round-trips (R-PLUG-04).
//!
//! The state blob is [`STATE_MAGIC`], a format version, the counter, the gain,
//! and the latency (little-endian).
//!
//! Cargo feature `crash_on_scan` aborts the process while the CLAP entry is
//! initialised (factory creation), to prove scan crash isolation (R-PLUG-01).
//!
//! A tiny Win32 child or floating/embedded X11 window exercises native editor
//! open/close (R-PLUG-05).

use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use clack_extensions::audio_ports::{
    AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPorts,
    PluginAudioPortsImpl,
};
use clack_extensions::latency::{HostLatency, PluginLatency, PluginLatencyImpl};
use clack_extensions::params::{
    HostParams, ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, ParamRescanFlags,
    PluginAudioProcessorParams, PluginMainThreadParams, PluginParams,
};
use clack_extensions::state::{HostState, PluginState, PluginStateImpl};
use clack_plugin::events::event_types::{
    ParamGestureBeginEvent, ParamGestureEndEvent, ParamValueEvent,
};
use clack_plugin::events::spaces::CoreEventSpace;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};

mod gui;
mod layout;
#[cfg(target_os = "linux")]
pub use gui::TestDisplay;

/// CLAP plugin id.
pub const PLUGIN_ID: &str = "org.rizzdaw.test-plugin";
/// Display name.
pub const PLUGIN_NAME: &str = "RizzDAW Test Plugin";
/// Vendor.
pub const PLUGIN_VENDOR: &str = "RizzDAW contributors";
/// Version string reported in the descriptor.
pub const PLUGIN_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Linear gain parameter id.
pub const PARAM_GAIN: u32 = 1;
/// Reported (and applied) latency parameter id, in samples.
pub const PARAM_LATENCY: u32 = 2;
/// Action trigger parameter id; each value event fires one [`Action`].
pub const PARAM_ACTION: u32 = 3;
/// Read-only processed-block counter parameter id (part of the state).
pub const PARAM_COUNTER: u32 = 4;

/// Maximum latency the plugin can report, in samples.
pub const MAX_LATENCY: u32 = 8192;
/// Maximum gain.
pub const MAX_GAIN: f64 = 2.0;
/// Magic prefix of the state blob.
pub const STATE_MAGIC: &[u8; 4] = b"RZTP";
/// State format version.
pub const STATE_VERSION: u32 = 1;
/// Value the plugin sets the gain to for [`Action::EmitGainChange`].
pub const EMITTED_GAIN: f64 = 0.25;

/// Host requests the plugin raises when [`PARAM_ACTION`] receives the matching
/// value (R-PLUG-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Action {
    /// `host.request_restart()`.
    RequestRestart = 1,
    /// `host.request_process()`.
    RequestProcess = 2,
    /// `host_latency.changed()` (from the main thread).
    LatencyChanged = 3,
    /// `host_params.rescan(VALUES | TEXT | INFO)` (from the main thread).
    ParamsRescan = 4,
    /// `host_state.mark_dirty()` (from the main thread).
    MarkStateDirty = 5,
    /// The plugin itself changes [`PARAM_GAIN`] to [`EMITTED_GAIN`] and reports
    /// it as output events: gesture begin, value, gesture end.
    EmitGainChange = 6,
    /// Replace audio with block-start beats (left) and seconds (right).
    MonitorTransport = 7,
}

impl Action {
    /// The action for a parameter value, if any.
    #[must_use]
    pub fn from_value(value: f64) -> Option<Self> {
        // The parameter is stepped; round to the nearest step.
        match value.round() as i64 {
            1 => Some(Self::RequestRestart),
            2 => Some(Self::RequestProcess),
            3 => Some(Self::LatencyChanged),
            4 => Some(Self::ParamsRescan),
            5 => Some(Self::MarkStateDirty),
            6 => Some(Self::EmitGainChange),
            7 => Some(Self::MonitorTransport),
            _ => None,
        }
    }
}

/// Default latency from the build environment (`RIZZ_TEST_PLUGIN_LATENCY`).
#[must_use]
pub fn default_latency() -> u32 {
    if layout::CASE == Some("key") {
        return 7;
    }
    option_env!("RIZZ_TEST_PLUGIN_LATENCY")
        .and_then(|s| s.trim().parse::<u32>().ok())
        .map_or(0, |v| v.min(MAX_LATENCY))
}

/// An `f64` stored in an atomic.
struct AtomicF64(AtomicU64);

impl AtomicF64 {
    fn new(v: f64) -> Self {
        Self(AtomicU64::new(v.to_bits()))
    }
    fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn store(&self, v: f64) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// The plugin type.
pub struct TestPlugin;

impl Plugin for TestPlugin {
    type AudioProcessor<'a> = TestProcessor<'a>;
    type Shared<'a> = TestShared<'a>;
    type MainThread<'a> = TestMainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&TestShared<'_>>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginLatency>();
        if !cfg!(feature = "no_state") {
            builder.register::<PluginState>();
        }
        gui::declare(builder);
        if matches!(
            layout::CASE,
            Some("key" | "change" | "fail" | "refuse" | "b4stereo" | "b4mono" | "b4refuse")
        ) {
            builder.register::<layout::Activation>();
        }
    }
}

impl DefaultPluginFactory for TestPlugin {
    fn get_descriptor() -> PluginDescriptor {
        // Called while the entry initialises (building the factory).
        if cfg!(feature = "crash_on_scan") {
            std::process::abort();
        }

        use clack_plugin::plugin::features::{AUDIO_EFFECT, STEREO, UTILITY};
        let id = layout::CASE.map_or_else(
            || PLUGIN_ID.to_owned(),
            |name| format!("org.rizzdaw.layout.{name}"),
        );
        PluginDescriptor::new(&id, PLUGIN_NAME)
            .with_vendor(PLUGIN_VENDOR)
            .with_version(PLUGIN_VERSION)
            .with_description("Gain, latency, state and host-request test fixture")
            .with_features([AUDIO_EFFECT, UTILITY, STEREO])
    }

    fn new_shared(host: HostSharedHandle<'_>) -> Result<Self::Shared<'_>, PluginError> {
        let latency = default_latency();
        Ok(TestShared {
            ports: layout::Ports::new(),
            host,
            gain: AtomicF64::new(1.0),
            requested_latency: AtomicU32::new(latency),
            active_latency: AtomicU32::new(latency),
            is_active: AtomicBool::new(false),
            counter: AtomicU64::new(0),
            pending_latency_changed: AtomicBool::new(false),
            pending_rescan: AtomicBool::new(false),
            pending_dirty: AtomicBool::new(false),
        })
    }

    fn new_main_thread<'a>(
        host: HostMainThreadHandle<'a>,
        shared: &'a Self::Shared<'a>,
    ) -> Result<Self::MainThread<'a>, PluginError> {
        Ok(TestMainThread {
            host,
            shared,
            gui: gui::EditorState::default(),
        })
    }
}

/// Data shared by all plugin threads.
pub struct TestShared<'a> {
    ports: layout::Ports,
    host: HostSharedHandle<'a>,
    gain: AtomicF64,
    /// Latency requested through the parameter.
    requested_latency: AtomicU32,
    /// Latency in effect (reported, and applied by the delay line).
    active_latency: AtomicU32,
    is_active: AtomicBool,
    counter: AtomicU64,
    pending_latency_changed: AtomicBool,
    pending_rescan: AtomicBool,
    pending_dirty: AtomicBool,
}

impl<'a> PluginShared<'a> for TestShared<'a> {}

impl TestShared<'_> {
    /// Applies one input event. Returns the action to perform, if any. Safe to
    /// call from the audio thread (no allocation, no locks).
    fn handle_event(&self, event: &UnknownEvent) -> Option<Action> {
        let Some(CoreEventSpace::ParamValue(ev)) = event.as_core_event() else {
            return None;
        };
        let id = ev.param_id()?.get();
        let value = ev.value();
        match id {
            PARAM_GAIN => {
                self.gain.store(value.clamp(0.0, MAX_GAIN));
                None
            }
            PARAM_LATENCY => {
                let lat = value.round().clamp(0.0, f64::from(MAX_LATENCY)) as u32;
                let old = self.requested_latency.swap(lat, Ordering::Relaxed);
                if old != lat {
                    if self.is_active.load(Ordering::Relaxed) {
                        // Latency may only change during activation (CLAP
                        // latency extension): ask the host for a restart.
                        self.host.request_restart();
                    } else {
                        self.active_latency.store(lat, Ordering::Relaxed);
                        self.pending_latency_changed.store(true, Ordering::Relaxed);
                        self.host.request_callback();
                    }
                }
                None
            }
            PARAM_ACTION => Action::from_value(value),
            _ => None,
        }
    }

    /// Performs an action triggered by [`PARAM_ACTION`]. RT-safe: main-thread
    /// host calls are deferred through `request_callback`.
    fn perform(&self, action: Action, output: &mut OutputEvents) {
        match action {
            Action::MonitorTransport => (), // handled by the processor
            Action::RequestRestart => self.host.request_restart(),
            Action::RequestProcess => self.host.request_process(),
            Action::LatencyChanged => {
                self.pending_latency_changed.store(true, Ordering::Relaxed);
                self.host.request_callback();
            }
            Action::ParamsRescan => {
                self.pending_rescan.store(true, Ordering::Relaxed);
                self.host.request_callback();
            }
            Action::MarkStateDirty => {
                self.pending_dirty.store(true, Ordering::Relaxed);
                self.host.request_callback();
            }
            Action::EmitGainChange => {
                self.gain.store(EMITTED_GAIN);
                let id = ClapId::new(PARAM_GAIN);
                let _ = output.try_push(ParamGestureBeginEvent::new(0, id));
                let _ =
                    output.try_push(ParamValueEvent::new(0, id, Pckn::match_all(), EMITTED_GAIN));
                let _ = output.try_push(ParamGestureEndEvent::new(0, id));
            }
        }
    }

    /// Handles a whole event list outside `process` (`params.flush`).
    fn flush(&self, input: &InputEvents, output: &mut OutputEvents) {
        for event in input {
            if let Some(action) = self.handle_event(event) {
                self.perform(action, output);
            }
        }
    }
}

/// Main-thread data.
pub struct TestMainThread<'a> {
    host: HostMainThreadHandle<'a>,
    shared: &'a TestShared<'a>,
    gui: gui::EditorState,
}

impl<'a> PluginMainThread<'a, TestShared<'a>> for TestMainThread<'a> {
    fn on_main_thread(&self) {
        #[cfg(target_os = "linux")]
        self.poll_editor();
        let s = self.shared;
        if s.pending_latency_changed.swap(false, Ordering::Relaxed)
            && let Some(ext) = self.host.get_extension::<HostLatency>()
        {
            ext.changed(&self.host);
        }
        if s.pending_rescan.swap(false, Ordering::Relaxed)
            && let Some(ext) = self.host.get_extension::<HostParams>()
        {
            ext.rescan(
                &self.host,
                ParamRescanFlags::VALUES | ParamRescanFlags::TEXT | ParamRescanFlags::INFO,
            );
        }
        if s.pending_dirty.swap(false, Ordering::Relaxed)
            && let Some(ext) = self.host.get_extension::<HostState>()
        {
            ext.mark_dirty(&self.host);
        }
    }
}

/// Audio-thread processor.
pub struct TestProcessor<'a> {
    shared: &'a TestShared<'a>,
    /// Per-channel delay lines of exactly `latency` samples (allocated in
    /// `activate`, never on the audio thread).
    delay: [Vec<f32>; 2],
    key: [Vec<f32>; 2],
    delay_pos: usize,
    monitor_transport: bool,
}

impl<'a> PluginAudioProcessor<'a, TestShared<'a>, TestMainThread<'a>> for TestProcessor<'a> {
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        main_thread: &TestMainThread<'a>,
        shared: &'a TestShared<'a>,
        audio_config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        shared.ports.activate()?;
        let capacity = if layout::b4() {
            audio_config.max_frames_count as usize
        } else {
            0
        };
        let requested = shared.requested_latency.load(Ordering::Relaxed);
        let previous = shared.active_latency.swap(requested, Ordering::Relaxed);
        shared.is_active.store(true, Ordering::Relaxed);
        if previous != requested
            && let Some(ext) = main_thread.host.get_extension::<HostLatency>()
        {
            // Allowed during activate (CLAP latency extension).
            ext.changed(&main_thread.host);
        }
        let len = requested as usize;
        Ok(Self {
            shared,
            delay: [vec![0.0; len], vec![0.0; len]],
            key: [vec![0.; capacity], vec![0.; capacity]],
            delay_pos: 0,
            monitor_transport: false,
        })
    }

    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let shared = self.shared;
        let keyed = layout::CASE.is_some() && shared.ports.check(&mut audio, &mut self.key)?;
        shared.counter.fetch_add(1, Ordering::Relaxed);

        let mut port_pair = audio
            .port_pair(0)
            .ok_or(PluginError::Message("no main audio port pair"))?;
        let mut channels = port_pair
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("expected f32 audio"))?;

        let mut bufs: [Option<&mut [f32]>; 2] = [None, None];
        for (pair, slot) in channels.iter_mut().zip(bufs.iter_mut()) {
            *slot = match pair {
                ChannelPair::InPlace(b) => Some(b),
                ChannelPair::InputOutput(i, o) => {
                    o.copy_from_slice(i);
                    Some(o)
                }
                ChannelPair::OutputOnly(o) => {
                    o.fill(0.0);
                    Some(o)
                }
                ChannelPair::InputOnly(_) => None,
            };
        }
        let frames = bufs
            .iter()
            .flatten()
            .map(|b| b.len())
            .min()
            .unwrap_or_default();

        let delay_len = self.delay[0].len();
        let start_pos = self.delay_pos;
        for batch in events.input.batch() {
            for event in batch.events() {
                if let Some(action) = shared.handle_event(event) {
                    self.monitor_transport |= action == Action::MonitorTransport;
                    shared.perform(action, events.output);
                }
            }
            let gain = shared.gain.load() as f32;
            let from = batch.first_sample().min(frames);
            let to = batch
                .next_batch_first_sample()
                .unwrap_or(frames)
                .min(frames);
            for (ch, buf) in bufs.iter_mut().enumerate() {
                let Some(buf) = buf else { continue };
                if self.monitor_transport {
                    use clack_plugin::events::event_types::TransportFlags as F;
                    let t = process
                        .transport
                        .ok_or(PluginError::Message("missing transport"))?;
                    let value = if ch == 0 {
                        t.song_pos_beats
                    } else {
                        t.song_pos_seconds
                    };
                    buf[from..to].fill(value.to_float() as f32);
                    if !t.flags.contains(
                        F::IS_PLAYING
                            | F::HAS_TEMPO
                            | F::HAS_BEATS_TIMELINE
                            | F::HAS_SECONDS_TIMELINE,
                    ) {
                        buf[from..to].fill(0.0);
                    }
                    continue;
                }
                let line = &mut self.delay[ch];
                let mut pos = (start_pos + from) % delay_len.max(1);
                for (i, s) in buf[from..to].iter_mut().enumerate() {
                    let mut wet = *s * gain;
                    if keyed {
                        wet += self.key[ch][from + i] * 0.25;
                    }
                    if delay_len == 0 {
                        *s = wet;
                    } else {
                        *s = line[pos];
                        line[pos] = wet;
                        pos += 1;
                        if pos == delay_len {
                            pos = 0;
                        }
                    }
                }
            }
        }
        if delay_len > 0 {
            self.delay_pos = (start_pos + frames) % delay_len;
        }
        Ok(ProcessStatus::Continue)
    }

    fn deactivate(self, _main_thread: &TestMainThread<'a>) {
        self.shared.is_active.store(false, Ordering::Relaxed);
    }

    fn reset(&mut self) {
        for line in &mut self.delay {
            line.fill(0.0);
        }
        self.delay_pos = 0;
    }
}

impl PluginAudioPortsImpl for TestMainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        self.shared.ports.count(is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        if is_input
            && ((index == 1 && self.shared.ports.count(true) == 2)
                || (layout::CASE == Some("b4stereo") && matches!(index, 1 | 2)))
        {
            layout::aux(writer, index);
        }
        if index == 0 {
            writer.set(&AudioPortInfo {
                id: ClapId::new(0),
                name: b"main",
                channel_count: 2,
                flags: AudioPortFlags::IS_MAIN,
                port_type: Some(AudioPortType::STEREO),
                in_place_pair: None,
            });
        }
    }
}

impl PluginLatencyImpl for TestMainThread<'_> {
    fn get(&self) -> u32 {
        self.shared.active_latency.load(Ordering::Relaxed)
    }
}

impl PluginMainThreadParams for TestMainThread<'_> {
    fn count(&self) -> u32 {
        4
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        let automatable = ParamInfoFlags::IS_AUTOMATABLE;
        let (id, name, min, max, default, flags): (u32, &[u8], f64, f64, f64, ParamInfoFlags) =
            match param_index {
                0 => (PARAM_GAIN, b"Gain", 0.0, MAX_GAIN, 1.0, automatable),
                1 => (
                    PARAM_LATENCY,
                    b"Latency",
                    0.0,
                    f64::from(MAX_LATENCY),
                    f64::from(default_latency()),
                    ParamInfoFlags::IS_STEPPED,
                ),
                2 => (
                    PARAM_ACTION,
                    b"Action",
                    0.0,
                    7.0,
                    0.0,
                    ParamInfoFlags::IS_STEPPED,
                ),
                3 => (
                    PARAM_COUNTER,
                    b"Counter",
                    0.0,
                    1.0e15,
                    0.0,
                    ParamInfoFlags::IS_STEPPED | ParamInfoFlags::IS_READONLY,
                ),
                _ => return,
            };
        info.set(&ParamInfo {
            id: ClapId::new(id),
            flags,
            cookie: Default::default(),
            name,
            module: b"",
            min_value: min,
            max_value: max,
            default_value: default,
        });
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        let s = self.shared;
        match param_id.get() {
            PARAM_GAIN => Some(s.gain.load()),
            PARAM_LATENCY => Some(f64::from(s.requested_latency.load(Ordering::Relaxed))),
            PARAM_ACTION => Some(0.0),
            PARAM_COUNTER => Some(s.counter.load(Ordering::Relaxed) as f64),
            _ => None,
        }
    }

    fn value_to_text(
        &self,
        param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        match param_id.get() {
            PARAM_GAIN => write!(writer, "{value:.3} x"),
            PARAM_LATENCY => write!(writer, "{} smp", value.round()),
            PARAM_ACTION | PARAM_COUNTER => write!(writer, "{}", value.round()),
            _ => Err(std::fmt::Error),
        }
    }

    fn text_to_value(&self, param_id: ClapId, text: &CStr) -> Option<f64> {
        let text = text.to_str().ok()?;
        let number = text
            .trim()
            .trim_end_matches(|c: char| c.is_alphabetic())
            .trim();
        match param_id.get() {
            PARAM_GAIN | PARAM_LATENCY | PARAM_ACTION => number.parse().ok(),
            _ => None,
        }
    }

    fn flush(&self, input: &InputEvents, output: &mut OutputEvents) {
        self.shared.flush(input, output);
    }
}

impl PluginAudioProcessorParams for TestProcessor<'_> {
    fn flush(&mut self, input: &InputEvents, output: &mut OutputEvents) {
        self.shared.flush(input, output);
    }
}

impl PluginStateImpl for TestMainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        let s = self.shared;
        let mut blob = Vec::with_capacity(28);
        blob.extend_from_slice(STATE_MAGIC);
        blob.extend_from_slice(&STATE_VERSION.to_le_bytes());
        blob.extend_from_slice(&s.counter.load(Ordering::Relaxed).to_le_bytes());
        blob.extend_from_slice(&s.gain.load().to_le_bytes());
        blob.extend_from_slice(&s.requested_latency.load(Ordering::Relaxed).to_le_bytes());
        output.write_all(&blob)?;
        Ok(())
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        let mut blob = Vec::new();
        input.read_to_end(&mut blob)?;
        let state = decode_state(&blob).ok_or(PluginError::Message("invalid state blob"))?;
        let s = self.shared;
        if layout::CASE == Some("change") && s.is_active.load(Ordering::Relaxed) {
            return Err(PluginError::Message("active port change"));
        }
        s.ports.restore(&self.host);
        s.counter.store(state.counter, Ordering::Relaxed);
        s.gain.store(state.gain);
        s.requested_latency.store(state.latency, Ordering::Relaxed);
        if !s.is_active.load(Ordering::Relaxed) {
            s.active_latency.store(state.latency, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// Decoded state blob (exposed for tests).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestState {
    /// Processed-block counter.
    pub counter: u64,
    /// Linear gain.
    pub gain: f64,
    /// Requested latency in samples.
    pub latency: u32,
}

/// Decodes a state blob written by the plugin.
#[must_use]
pub fn decode_state(blob: &[u8]) -> Option<TestState> {
    if blob.len() != 28 || &blob[0..4] != STATE_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(blob[4..8].try_into().ok()?);
    if version != STATE_VERSION {
        return None;
    }
    Some(TestState {
        counter: u64::from_le_bytes(blob[8..16].try_into().ok()?),
        gain: f64::from_le_bytes(blob[16..24].try_into().ok()?).clamp(0.0, MAX_GAIN),
        latency: u32::from_le_bytes(blob[24..28].try_into().ok()?).min(MAX_LATENCY),
    })
}

#[cfg(not(feature = "instrument"))]
clack_export_entry!(SinglePluginEntry<TestPlugin>);

#[cfg(feature = "instrument")]
mod instrument;
#[cfg(feature = "instrument")]
clack_export_entry!(SinglePluginEntry<instrument::Pulse>);

#[cfg(test)]
mod tests {
    use super::*;

    fn blob(counter: u64, gain: f64, latency: u32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(STATE_MAGIC);
        b.extend_from_slice(&STATE_VERSION.to_le_bytes());
        b.extend_from_slice(&counter.to_le_bytes());
        b.extend_from_slice(&gain.to_le_bytes());
        b.extend_from_slice(&latency.to_le_bytes());
        b
    }

    #[test]
    fn state_blob_decodes_and_validates() {
        assert_eq!(
            decode_state(&blob(7, 0.5, 64)),
            Some(TestState {
                counter: 7,
                gain: 0.5,
                latency: 64
            })
        );
        assert_eq!(decode_state(&blob(1, 9.0, 99_999)).unwrap().gain, MAX_GAIN);
        assert_eq!(
            decode_state(&blob(1, 1.0, 99_999)).unwrap().latency,
            MAX_LATENCY
        );
        let mut bad = blob(1, 1.0, 0);
        bad[0] = b'X';
        assert_eq!(decode_state(&bad), None);
        assert_eq!(decode_state(&blob(1, 1.0, 0)[..20]), None);
        let mut v2 = blob(1, 1.0, 0);
        v2[4] = 2;
        assert_eq!(decode_state(&v2), None);
    }

    #[test]
    fn actions_map_from_values() {
        assert_eq!(Action::from_value(0.0), None);
        assert_eq!(Action::from_value(1.0), Some(Action::RequestRestart));
        assert_eq!(Action::from_value(2.2), Some(Action::RequestProcess));
        assert_eq!(Action::from_value(6.0), Some(Action::EmitGainChange));
        assert_eq!(Action::from_value(8.0), None);
        for a in [
            Action::RequestRestart,
            Action::RequestProcess,
            Action::LatencyChanged,
            Action::ParamsRescan,
            Action::MarkStateDirty,
            Action::EmitGainChange,
            Action::MonitorTransport,
        ] {
            assert_eq!(Action::from_value(f64::from(a as u32)), Some(a));
        }
    }

    #[test]
    fn default_latency_is_bounded() {
        assert!(default_latency() <= MAX_LATENCY);
    }
}
