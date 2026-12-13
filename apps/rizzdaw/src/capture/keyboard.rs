//! Persistent default-output synth monitor. Only small Copy messages cross
//! into the callback; the controller retains the producer through teardown.
use super::device;
use rtrb::{Consumer, Producer, RingBuffer};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(crate) struct Wheels {
    pub bend: i16,
    pub modulation: u8,
}

#[derive(Clone, Copy)]
pub(crate) enum Message {
    On(u8, u8, u8, (f64, f64)),
    Off(u8, u8),
    Wheels(u8, Wheels),
    Silence(u8),
}

pub(crate) struct Monitor {
    stream: device::Playing,
    tx: Producer<Message>,
}

impl Monitor {
    pub fn open(wheels: [Wheels; 17]) -> Result<Self, String> {
        let (output, config) = device::output()?;
        let (tx, rx) = RingBuffer::new(1024);
        let synth = Synth::new(rx, config.sample_rate(), wheels);
        let stream = device::speaker(&output, config, synth)?.play()?;
        Ok(Self { stream, tx })
    }

    pub fn send(&mut self, msg: Message) -> bool {
        self.tx.push(msg).is_ok()
    }

    pub fn fault(&mut self) -> Option<String> {
        self.stream.fault()
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    id: (u8, u8),
    serial: u64,
    phase: f64,
    step: f64,
    partials: (f64, f64),
    gain: f32,
    envelope: f32,
    released: bool,
}

struct Synth {
    rx: Consumer<Message>,
    rate: f64,
    voices: [Voice; 16],
    wheels: [Wheels; 17],
    serial: u64,
    clock: u64,
}

impl Synth {
    fn new(rx: Consumer<Message>, rate: u32, wheels: [Wheels; 17]) -> Self {
        Self {
            rx,
            rate: rate.into(),
            voices: [Voice::default(); 16],
            wheels,
            serial: 0,
            clock: 0,
        }
    }

    fn apply(&mut self, msg: Message) {
        match msg {
            Message::On(channel, key, velocity, partials) => {
                self.serial = self.serial.wrapping_add(1);
                if let Some(v) = self
                    .voices
                    .iter_mut()
                    .min_by_key(|v| (v.serial != 0, !v.released, v.serial))
                {
                    *v = Voice {
                        id: (channel, key),
                        serial: self.serial,
                        partials,
                        gain: 0.13 * f32::from(velocity) / 127.,
                        ..Voice::default()
                    };
                }
            }
            Message::Off(channel, key) => {
                for v in &mut self.voices {
                    if v.id == (channel, key) {
                        v.released = true;
                    }
                }
            }
            Message::Silence(channel) => {
                for v in &mut self.voices {
                    if v.id.0 == channel {
                        *v = Voice::default();
                    }
                }
            }
            Message::Wheels(channel, w) => {
                if let Some(slot) = self.wheels.get_mut(channel as usize) {
                    *slot = w;
                }
            }
        }
    }

    fn control(&mut self) {
        for _ in 0..32 {
            let Ok(msg) = self.rx.pop() else { break };
            self.apply(msg);
        }
        let vibrato = (TAU * 5. * self.clock as f64 / self.rate).sin();
        for v in &mut self.voices {
            if v.serial == 0 {
                continue;
            }
            let w = self
                .wheels
                .get(v.id.0 as usize)
                .copied()
                .unwrap_or_default();
            let bend = 2. * f64::from(w.bend) / 8192.;
            let modulation = 0.5 * vibrato * f64::from(w.modulation) / 127.;
            let pitch = f64::from(v.id.1) - 69. + bend + modulation;
            v.step = TAU * 440. * (pitch / 12.).exp2() / self.rate;
        }
    }
}

impl device::Source for Synth {
    fn next(&mut self) -> [f32; 2] {
        if self.clock.is_multiple_of(32) {
            self.control();
        }
        self.clock = self.clock.wrapping_add(1);
        let mut sample = 0.;
        for v in &mut self.voices {
            if v.serial == 0 {
                continue;
            }
            if v.released {
                v.envelope -= 1. / (0.08 * self.rate) as f32;
                if v.envelope <= 0. {
                    *v = Voice::default();
                    continue;
                }
            } else {
                v.envelope = (v.envelope + 1. / (0.006 * self.rate) as f32).min(1.);
            }
            if v.step >= PI {
                continue;
            }
            let (s, c) = v.phase.sin_cos();
            let mut wave = s;
            if 2. * v.step < PI {
                wave += v.partials.0 * 2. * s * c;
            }
            if 3. * v.step < PI {
                wave += v.partials.1 * s * (3. - 4. * s * s);
            }
            v.phase += v.step;
            if v.phase >= TAU {
                v.phase -= TAU;
            }
            sample += wave as f32 * v.gain * v.envelope;
        }
        [sample; 2]
    }
}

#[test]
fn live_monitor_holds_chords_and_tracks_per_channel_wheels_without_allocation() {
    use rizz_engine::alloc_guard::{assert_no_alloc, is_installed};
    assert!(is_installed());
    let (mut tx, rx) = RingBuffer::new(1024);
    let mut synth = Synth::new(rx, 48000, [Wheels::default(); 17]);
    let mut audio = [0f32; 4800];
    let mut run = |synth: &mut Synth| {
        assert_no_alloc(|| device::render(synth, &mut audio, 1));
        audio.iter().any(|x| x.abs() > 0.01)
    };
    for ch in [0, 1] {
        tx.push(Message::On(ch, 69, 100, (0., 0.))).ok().unwrap();
    }
    for _ in 0..5 {
        assert!(run(&mut synth));
    }
    let hz = |s: &Synth, i: usize| s.voices[i].step * 48000. / TAU;
    assert!((hz(&synth, 0) - 440.).abs() < 0.001);
    tx.push(Message::Wheels(
        0,
        Wheels {
            bend: -8192,
            modulation: 0,
        },
    ))
    .ok()
    .unwrap();
    run(&mut synth);
    assert!((hz(&synth, 0) - 391.995).abs() < 0.01);
    assert!((hz(&synth, 1) - 440.).abs() < 0.001);
    tx.push(Message::Wheels(
        1,
        Wheels {
            bend: 0,
            modulation: 127,
        },
    ))
    .ok()
    .unwrap();
    assert_no_alloc(|| device::render(&mut synth, &mut [0f32; 2400], 1));
    assert!((hz(&synth, 1) - 452.89).abs() < 0.1);
    tx.push(Message::Off(0, 69)).ok().unwrap();
    tx.push(Message::Silence(1)).ok().unwrap();
    run(&mut synth);
    assert!(!run(&mut synth));
}
