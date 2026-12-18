//! Persistent default-output synth monitor. Only small Copy messages cross
//! into the callback; the controller retains the producer through teardown.
use super::device;
use rizz_engine::inspire::{Tone, Voice as Native};
use rtrb::{Consumer, Producer, RingBuffer};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy, Default)]
pub(crate) struct Wheels {
    pub bend: i16,
    pub modulation: u8,
}

#[derive(Clone, Copy)]
pub(crate) enum Message {
    On(u8, u8, u8, Sound),
    Off(u8, u8),
    Wheels(u8, Wheels),
    Silence(u8),
}

#[derive(Clone, Copy)]
pub(crate) struct Sound {
    partials: (f64, f64),
    native: Option<Native>,
    release: u64,
}

impl Message {
    pub fn on(ch: u8, key: u8, v: u8, tone: Tone, bpm: f64, monitor: Option<&Monitor>) -> Self {
        let rate = monitor.map_or(48000, |m| m.rate);
        Self::On(
            ch,
            key,
            v,
            Sound {
                partials: tone.partials().unwrap_or_default(),
                native: Native::prepare(tone, key, v, rate, bpm),
                release: tone.release_frames(rate) as u64,
            },
        )
    }
}

pub(crate) struct Monitor {
    rate: u32,
    stream: device::Playing,
    tx: Producer<Message>,
}

impl Monitor {
    pub fn open(wheels: [Wheels; 17]) -> Result<Self, String> {
        let (output, config) = device::output()?;
        let (tx, rx) = RingBuffer::new(1024);
        let rate = config.sample_rate();
        let synth = Synth::new(rx, rate, wheels);
        let stream = device::speaker(&output, config, synth)?.play()?;
        Ok(Self { stream, tx, rate })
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
    native: Option<Native>,
    age: u64,
    off: Option<u64>,
    tail: u64,
    offset: f64,
    bend: f64,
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
            Message::On(channel, key, velocity, sound) => {
                self.serial = self.serial.wrapping_add(1);
                if let Some(v) = self.voices.iter_mut().min_by_key(|v| {
                    // Scale lock can map multiple physical attacks to one
                    // monitored pitch with a single final Off. Retrigger
                    // that held voice before consuming another slot.
                    let held = v.serial != 0 && !v.released && v.id == (channel, key);
                    (!held, v.serial != 0, !v.released, v.serial)
                }) {
                    *v = Voice {
                        id: (channel, key),
                        serial: self.serial,
                        partials: sound.partials,
                        native: sound.native,
                        tail: sound.release,
                        gain: 0.13 * f32::from(velocity) / 127.,
                        ..Voice::default()
                    };
                }
            }
            Message::Off(channel, key) => {
                for v in &mut self.voices {
                    if v.id == (channel, key) {
                        v.released = true;
                        v.off.get_or_insert(v.age);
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
            v.bend = ((bend + modulation) / 12.).exp2() - 1.;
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
            if let Some(voice) = &v.native {
                let elapsed = v.age - v.off.unwrap_or(v.age);
                if elapsed >= v.tail {
                    *v = Voice::default();
                    continue;
                }
                let fall = 1. - elapsed as f32 / v.tail as f32;
                sample += voice.at(v.age, v.off, v.offset) * fall * fall;
                v.age = v.age.saturating_add(1);
                v.offset += v.bend;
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
fn scale_collisions_do_not_steal_unrelated_held_monitor_voices() {
    use rizz_engine::alloc_guard::{assert_no_alloc, is_installed};
    assert!(is_installed());
    let (_tx, rx) = RingBuffer::new(32);
    let mut synth = Synth::new(rx, 48000, [Wheels::default(); 17]);
    let on = |channel, key| Message::on(channel, key, 96, Tone::SILK, 120., None);
    synth.apply(on(2, 67));
    synth.apply(on(3, 60));
    // C stays down while repeated C# attacks also snap to C major's C.
    // The raw gates close independently, but the monitor gets one final Off.
    let snapped = on(2, 60);
    assert_no_alloc(|| {
        for _ in 0..32 {
            synth.apply(snapped);
        }
    });
    let held = |s: &Synth, id| {
        s.voices
            .iter()
            .filter(|v| v.serial != 0 && !v.released && v.id == id)
            .count()
    };
    assert_eq!(held(&synth, (2, 67)), 1, "held G was stolen");
    assert_eq!(held(&synth, (3, 60)), 1);
    assert_eq!(held(&synth, (2, 60)), 1);
    synth.apply(Message::Off(2, 60));
    assert_eq!(held(&synth, (2, 60)), 0);
    assert_eq!(held(&synth, (3, 60)), 1);
    // Ordinary released tails must not be mistaken for a held collision.
    synth.apply(snapped);
    assert_eq!(held(&synth, (2, 60)), 1);
    assert!(synth.voices.iter().any(|v| v.id == (2, 60) && v.released));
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
        tx.push(Message::on(ch, 69, 100, Tone::SILK, 120., None))
            .ok()
            .unwrap();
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
