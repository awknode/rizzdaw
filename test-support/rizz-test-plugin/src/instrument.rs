//! Deterministic note gate. A short delay and five-sample release make
//! latency compensation and delivery of the final note-off observable.

use clack_extensions::audio_ports::*;
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::note_ports::*;
use clack_extensions::tail::{PluginTail, PluginTailImpl, TailLength};
use clack_plugin::events::{Pckn, spaces::CoreEventSpace};
use clack_plugin::plugin::features::INSTRUMENT;
use clack_plugin::prelude::*;

const DELAY: usize = 7;
const RELEASE: u32 = 5;

pub struct Pulse;
pub struct Main;
impl PluginMainThread<'_, ()> for Main {}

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
        Ok(Main)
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
        _: &Main,
        _: &'a (),
        _: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        Ok(Self::default())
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
            *l = self.sample();
            *r = -*l;
        }
        if notes.next().is_some() {
            return Err(PluginError::Message("invalid event timing"));
        }
        Ok(ProcessStatus::Continue)
    }
}
