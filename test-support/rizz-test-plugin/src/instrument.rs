//! Deterministic note gate. A short delay and five-sample release make
//! latency compensation and delivery of the final note-off observable.

use super::layout;
use std::cell::Cell;
use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write};

use clack_extensions::audio_ports::*;
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::note_ports::*;
use clack_extensions::params::*;
use clack_extensions::state::{PluginState, PluginStateImpl};
use clack_extensions::tail::{PluginTail, PluginTailImpl, TailLength};
use clack_plugin::events::{Pckn, spaces::CoreEventSpace};
use clack_plugin::plugin::features::INSTRUMENT;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};

const DELAY: usize = 7;
const RELEASE: u32 = 5;
const LEVEL: u32 = 73;

pub struct Pulse;

// No thread-exit destructors: the fixture library may already be unloaded
// when the host's worker thread exits.
fn thread_token() -> *const u8 {
    thread_local! { static TOKEN: u8 = const { 0 }; }
    TOKEN.with(std::ptr::from_ref)
}

pub struct Main {
    owner: *const u8,
    level: Cell<u8>,
    // The editor-capable live host queries/saves while processing. Keep the
    // original strict order checks for the dedicated headless print host.
    live: Option<std::sync::Arc<std::sync::atomic::AtomicU8>>,
    phase: Cell<Phase>,
}

impl Main {
    fn current(&self) -> u8 {
        if self.phase.get() == Phase::Active
            && let Some(level) = &self.live
        {
            return level.load(std::sync::atomic::Ordering::Relaxed);
        }
        self.level.get()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Fresh,
    Active,
    Deactivated,
}

impl PluginMainThread<'_, ()> for Main {}

// Deliberately strict print fixture: a save before deactivation or a load
// after activation must fail even if the audio happens to sound correct.
impl PluginStateImpl for Main {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        if thread_token() != self.owner
            || (self.live.is_none() && self.phase.get() != Phase::Deactivated)
        {
            return Err(PluginError::Message("unexpected pulse save"));
        }
        output.write_all(b"RZP1")?;
        output.write_all(&[self.current()])?;
        Ok(())
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        if thread_token() != self.owner || self.phase.get() != Phase::Fresh {
            return Err(PluginError::Message("unexpected pulse load"));
        }
        let mut bytes = [0; 5];
        input.read_exact(&mut bytes)?;
        if &bytes[..4] != b"RZP1" || bytes[4] > 128 || input.read(&mut [0])? != 0 {
            return Err(PluginError::Message("invalid pulse state"));
        }
        self.level.set(bytes[4]);
        Ok(())
    }
}

impl Plugin for Pulse {
    type AudioProcessor<'a> = Gate;
    type Shared<'a> = ();
    type MainThread<'a> = Main;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _: Option<&()>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginNotePorts>()
            .register::<PluginParams>()
            .register::<PluginLatency>()
            .register::<PluginTail>();
        if !cfg!(feature = "no_state") {
            builder.register::<PluginState>();
        }
    }
}

impl DefaultPluginFactory for Pulse {
    fn get_descriptor() -> PluginDescriptor {
        let id = layout::CASE.map_or_else(
            || "org.rizzdaw.test-pulse".to_owned(),
            |name| format!("org.rizzdaw.layout.{name}"),
        );
        PluginDescriptor::new(&id, "Test Pulse").with_features([INSTRUMENT])
    }

    fn new_shared(_: HostSharedHandle<'_>) -> Result<(), PluginError> {
        Ok(())
    }

    fn new_main_thread<'a>(host: HostMainThreadHandle<'a>, _: &'a ()) -> Result<Main, PluginError> {
        // Opt in per instance so ordinary fixture users need no host extensions.
        let rescan = match host.info().name().map(CStr::to_bytes) {
            Some(b"Note probe: names") => Some(NotePortRescanFlags::NAMES),
            Some(b"Note probe: all") => Some(NotePortRescanFlags::ALL),
            _ => None,
        };
        if let Some(flags) = rescan {
            let ports = host
                .get_extension::<HostNotePorts>()
                .ok_or(PluginError::Message("missing host note ports"))?;
            if ports.supported_dialects(&host) != NoteDialects::CLAP {
                return Err(PluginError::Message("expected native CLAP notes only"));
            }
            ports.rescan(&host, flags);
        }
        Ok(Main {
            live: host
                .get_extension::<clack_extensions::gui::HostGui>()
                .map(|_| std::sync::Arc::new(std::sync::atomic::AtomicU8::new(128))),
            owner: thread_token(),
            level: Cell::new(128),
            phase: Cell::new(Phase::Fresh),
        })
    }
}

impl PluginAudioPortsImpl for Main {
    fn count(&self, input: bool) -> u32 {
        if input {
            u32::from(layout::CASE == Some("aux"))
        } else if layout::CASE == Some("multi") {
            3
        } else {
            1
        }
    }

    fn get(&self, index: u32, input: bool, writer: &mut AudioPortInfoWriter) {
        if index >= PluginAudioPortsImpl::count(self, input) {
            return;
        }
        if input || index != 0 {
            layout::aux(writer, index);
            return;
        }
        if !input && index == 0 {
            writer.set(&AudioPortInfo {
                id: ClapId::new(23),
                name: b"out",
                channel_count: 2,
                flags: AudioPortFlags::IS_MAIN,
                port_type: Some(AudioPortType::STEREO),
                in_place_pair: None,
            });
        }
    }
}

impl PluginNotePortsImpl for Main {
    fn count(&self, input: bool) -> u32 {
        u32::from(input)
    }

    fn get(&self, index: u32, input: bool, writer: &mut NotePortInfoWriter) {
        if input && index == 0 {
            writer.set(&NotePortInfo {
                id: ClapId::new(42),
                name: b"keys",
                supported_dialects: NoteDialects::CLAP,
                preferred_dialect: Some(NoteDialect::Clap),
            });
        }
    }
}

// Only Level is supported for printing. Include otherwise plausible IDs to
// catch hosts that assume indices, or ignore the automation and visibility flags.
impl PluginMainThreadParams for Main {
    fn count(&self) -> u32 {
        5
    }

    fn get_info(&self, index: u32, info: &mut ParamInfoWriter) {
        if thread_token() != self.owner || (self.live.is_none() && self.phase.get() != Phase::Fresh)
        {
            return;
        }
        let auto = ParamInfoFlags::IS_AUTOMATABLE;
        let (id, name, flags): (_, &[u8], _) = match index {
            0 => (74, b"Hidden", auto | ParamInfoFlags::IS_HIDDEN),
            1 => (LEVEL, b"Level", auto),
            2 => (75, b"Discrete", auto | ParamInfoFlags::IS_STEPPED),
            3 => (76, b"Meter", auto | ParamInfoFlags::IS_READONLY),
            4 => (77, b"Manual", ParamInfoFlags::empty()),
            _ => return,
        };
        info.set(&ParamInfo {
            id: ClapId::new(id),
            flags,
            cookie: Default::default(),
            name,
            module: b"",
            min_value: 0.,
            max_value: 128.,
            default_value: 128.,
        });
    }

    fn get_value(&self, id: ClapId) -> Option<f64> {
        if thread_token() != self.owner || (self.live.is_none() && self.phase.get() != Phase::Fresh)
        {
            return None;
        }
        match id.get() {
            LEVEL => Some(f64::from(self.current())),
            74..=77 => Some(128.),
            _ => None,
        }
    }

    fn value_to_text(
        &self,
        _: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        write!(writer, "{value}")
    }

    fn text_to_value(&self, _: ClapId, text: &CStr) -> Option<f64> {
        text.to_str().ok()?.parse().ok()
    }

    fn flush(&self, _: &InputEvents, _: &mut OutputEvents) {}
}

impl PluginAudioProcessorParams for Gate {
    fn flush(&mut self, _: &InputEvents, _: &mut OutputEvents) {}
}

impl PluginLatencyImpl for Main {
    fn get(&self) -> u32 {
        DELAY as u32
    }
}

impl PluginTailImpl for Gate {
    fn get(&self) -> TailLength {
        TailLength::Finite(RELEASE)
    }
}

#[derive(Default)]
pub struct Gate {
    steady: u64,
    live: Option<std::sync::Arc<std::sync::atomic::AtomicU8>>,
    gain: f32,
    voices: [Option<(Pckn, f32)>; 16],
    release: u32,
    delay: [f32; DELAY],
    pos: usize,
}

impl Gate {
    fn event(&mut self, event: &UnknownEvent) -> Result<(), PluginError> {
        let bad = PluginError::Message("unexpected note address");
        match event.as_core_event() {
            Some(CoreEventSpace::NoteOn(on)) => {
                let key = on.pckn();
                if key.raw_port_index() != 0
                    || key.raw_channel() != 0
                    || key.raw_note_id() < 0
                    || self
                        .voices
                        .iter()
                        .flatten()
                        .any(|(k, _)| k.note_id == key.note_id)
                {
                    return Err(bad);
                }
                let slot = self.voices.iter_mut().find(|v| v.is_none()).ok_or(bad)?;
                *slot = Some((key, on.velocity() as f32));
                self.release = 0;
            }
            Some(CoreEventSpace::NoteOff(off)) => {
                let slot = self
                    .voices
                    .iter_mut()
                    .find(|v| v.is_some_and(|(k, _)| k == off.pckn()))
                    .ok_or(bad)?;
                *slot = None;
                if self.voices.iter().all(Option::is_none) {
                    self.release = RELEASE;
                }
            }
            _ => return Err(bad),
        }
        Ok(())
    }

    fn sample(&mut self) -> f32 {
        let next = if self.release > 0 {
            self.release -= 1;
            0.125
        } else {
            self.voices.iter().flatten().map(|(_, level)| level).sum()
        };
        let out = std::mem::replace(&mut self.delay[self.pos], next * self.gain);
        self.pos = (self.pos + 1) % DELAY;
        out
    }
}

impl<'a> PluginAudioProcessor<'a, (), Main> for Gate {
    fn activate(
        _: HostAudioProcessorHandle<'a>,
        main: &Main,
        _: &'a (),
        _: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        main.phase.set(Phase::Active);
        if let Some(level) = &main.live {
            level.store(main.level.get(), std::sync::atomic::Ordering::Relaxed);
        }
        Ok(Self {
            live: main.live.clone(),
            gain: f32::from(main.level.get()) / 128.,
            ..Self::default()
        })
    }

    fn deactivate(self, main: &Main) {
        main.level.set((self.gain * 128.).round() as u8);
        main.phase.set(Phase::Deactivated);
    }

    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        // Check the actual CLAP boundary for both live and headless hosts.
        if layout::CASE.is_some() {
            layout::synth(&mut audio)?;
        }
        // Looping and seeking must never rewind the steady sample counter.
        use clack_plugin::events::event_types::TransportFlags as F;
        let t = process
            .transport
            .ok_or(PluginError::Message("missing transport"))?;
        if !t
            .flags
            .contains(F::HAS_TEMPO | F::HAS_BEATS_TIMELINE | F::HAS_SECONDS_TIMELINE)
            || process.steady_time != Some(self.steady)
            || (t.song_pos_seconds.to_float() * t.tempo / 60. - t.song_pos_beats.to_float()).abs()
                > 1e-7
        {
            return Err(PluginError::Message("invalid instrument transport"));
        }
        let mut port = audio
            .output_port(0)
            .ok_or(PluginError::Message("no port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("expected f32"))?;
        let mut iter = channels.iter_mut();
        let left = iter.next().ok_or(PluginError::Message("missing left"))?;
        let right = iter.next().ok_or(PluginError::Message("missing right"))?;
        self.steady += left.len() as u64;
        let mut pending = events.input.iter().peekable();
        for (frame, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let mut saw_note = false;
            while let Some(event) = pending.next_if(|n| n.header().time() as usize == frame) {
                if let Some(CoreEventSpace::ParamValue(param)) = event.as_core_event() {
                    if saw_note
                        || param.param_id() != Some(ClapId::new(LEVEL))
                        || param.pckn() != Pckn::match_all()
                        || !(0.0..=128.0).contains(&param.value())
                    {
                        return Err(PluginError::Message("unexpected pulse parameter"));
                    }
                    self.gain = param.value() as f32 / 128.;
                    if let Some(level) = &self.live {
                        level.store(param.value() as u8, std::sync::atomic::Ordering::Relaxed);
                    }
                } else {
                    saw_note = true;
                    self.event(event)?;
                }
            }
            *l = self.sample();
            *r = -*l;
        }
        if pending.next().is_some() {
            return Err(PluginError::Message("invalid event timing"));
        }
        Ok(ProcessStatus::Continue)
    }
}
