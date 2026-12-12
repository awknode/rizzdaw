//! Deterministic note gate. A short delay and five-sample release make
//! latency compensation and delivery of the final note-off observable.

use std::cell::Cell;
use std::io::{Read, Write};

use clack_extensions::audio_ports::*;
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::note_ports::*;
use clack_extensions::state::{PluginState, PluginStateImpl};
use clack_extensions::tail::{PluginTail, PluginTailImpl, TailLength};
use clack_plugin::events::{Pckn, spaces::CoreEventSpace};
use clack_plugin::plugin::features::INSTRUMENT;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};

const DELAY: usize = 7;
const RELEASE: u32 = 5;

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
    phase: Cell<Phase>,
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
        if thread_token() != self.owner || self.phase.get() != Phase::Deactivated {
            return Err(PluginError::Message("unexpected pulse save"));
        }
        output.write_all(b"RZP1")?;
        output.write_all(&[self.level.get()])?;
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
            .register::<PluginLatency>()
            .register::<PluginTail>();
        if !cfg!(feature = "no_state") {
            builder.register::<PluginState>();
        }
    }
}

impl DefaultPluginFactory for Pulse {
    fn get_descriptor() -> PluginDescriptor {
        PluginDescriptor::new("org.rizzdaw.test-pulse", "Test Pulse").with_features([INSTRUMENT])
    }

    fn new_shared(_: HostSharedHandle<'_>) -> Result<(), PluginError> {
        Ok(())
    }

    fn new_main_thread<'a>(_: HostMainThreadHandle<'a>, _: &'a ()) -> Result<Main, PluginError> {
        Ok(Main {
            owner: thread_token(),
            level: Cell::new(128),
            phase: Cell::new(Phase::Fresh),
        })
    }
}

impl PluginAudioPortsImpl for Main {
    fn count(&self, input: bool) -> u32 {
        u32::from(!input)
    }

    fn get(&self, index: u32, input: bool, writer: &mut AudioPortInfoWriter) {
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
        let out = std::mem::replace(&mut self.delay[self.pos], next);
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
        Ok(Self {
            gain: f32::from(main.level.get()) / 128.,
            ..Self::default()
        })
    }

    fn deactivate(self, main: &Main) {
        main.phase.set(Phase::Deactivated);
    }

    fn process(
        &mut self,
        _: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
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
        let mut notes = events.input.iter().peekable();
        for (frame, (l, r)) in left.iter_mut().zip(right).enumerate() {
            while let Some(note) = notes.next_if(|n| n.header().time() as usize == frame) {
                self.event(note)?;
            }
            *l = self.sample() * self.gain;
            *r = -*l;
        }
        if notes.next().is_some() {
            return Err(PluginError::Message("invalid event timing"));
        }
        Ok(ProcessStatus::Continue)
    }
}
