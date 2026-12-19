//! Selected-instrument monitor. The device callback owns the prepared voice;
//! UI publishes by value, then reclaims replaced voices on the document thread.
//! A cancellation counter is independent of both queues: a full queue can
//! never swallow the last key-up and leave a voice sounding indefinitely.
use anyhow::{Result, ensure};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub use rizz_engine::forge_studio::{Event as Input, StudioInstrument as Voice};
pub(super) const BLOCK: usize = rizz_engine::forge_studio::MAX_FRAMES;
const EVENTS: usize = 128;
enum Message {
    Install(Voice),
    Event(Input),
}

pub(super) struct Control {
    tx: Producer<(u64, Message)>,
    returned: Consumer<Voice>,
    cancel: Arc<AtomicU64>,
    installed: bool,
}

pub(super) struct Output {
    rx: Consumer<(u64, Message)>,
    retired: Producer<Voice>,
    cancel: Arc<AtomicU64>,
    epoch: u64,
    voice: Option<Voice>,
    pending_return: Option<Voice>,
    inputs: Vec<Input>,
    left: Vec<f32>,
    right: Vec<f32>,
    sounding: bool,
}

pub(super) fn channel() -> (Control, Output) {
    let (tx, rx) = RingBuffer::new(EVENTS);
    let (retired, returned) = RingBuffer::new(2);
    let cancel = Arc::new(AtomicU64::new(0));
    (
        Control {
            tx,
            returned,
            cancel: cancel.clone(),
            installed: false,
        },
        Output {
            rx,
            retired,
            cancel,
            epoch: 0,
            voice: None,
            pending_return: None,
            inputs: Vec::with_capacity(EVENTS),
            left: vec![0.; BLOCK],
            right: vec![0.; BLOCK],
            sounding: false,
        },
    )
}

impl Control {
    pub(super) fn silence(&self) {
        self.cancel.fetch_add(1, Ordering::Release);
    }

    pub(super) fn install(&mut self, instrument: Voice) -> Result<()> {
        self.silence();
        self.installed = false;
        while self.returned.pop().is_ok() {}
        // Don't let control-side patch churn retain a queue of large voices.
        ensure!(
            self.tx.slots() == EVENTS,
            "Finish the current keyboard block first"
        );
        self.send(Message::Install(instrument))?;
        self.installed = true;
        Ok(())
    }

    pub(super) fn input(&mut self, event: Input) -> Result<()> {
        ensure!(self.installed, "Choose an instrument first");
        self.send(Message::Event(event))
    }

    fn send(&mut self, message: Message) -> Result<()> {
        let epoch = self.cancel.load(Ordering::Relaxed);
        if self.tx.push((epoch, message)).is_err() {
            self.silence();
            anyhow::bail!("Keyboard input full · released held notes");
        }
        Ok(())
    }
}

impl Output {
    fn reset_if_requested(&mut self) {
        let now = self.cancel.load(Ordering::Acquire);
        if now != self.epoch {
            self.epoch = now;
            self.inputs.clear();
            if let Some(voice) = &mut self.voice {
                voice.panic();
            }
        }
    }

    pub(super) fn mix(&mut self, out: &mut [&mut [f32]], frames: usize) {
        if frames == 0 {
            return;
        }
        // Snapshot the producer once. Concurrent new events wait for the next block.
        let count = self.rx.slots().min(EVENTS);
        self.reset_if_requested();
        for _ in 0..count {
            if let Some(old) = self.pending_return.take()
                && let Err(rtrb::PushError::Full(old)) = self.retired.push(old)
            {
                self.pending_return = Some(old);
                break;
            }
            let Ok((epoch, message)) = self.rx.pop() else {
                break;
            };
            match message {
                Message::Install(voice) => {
                    self.pending_return = self.voice.replace(voice);
                    self.inputs.clear();
                    self.sounding = false;
                }
                Message::Event(input) if epoch == self.epoch => {
                    self.inputs.push(input);
                    self.sounding = true;
                }
                _ => {}
            }
        }
        self.reset_if_requested();
        if !self.sounding {
            return;
        }
        let Some(voice) = &mut self.voice else {
            return;
        };
        for start in (0..frames).step_by(BLOCK) {
            let n = (frames - start).min(BLOCK);
            let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
            left.fill(0.);
            right.fill(0.);
            if voice.process(&self.inputs, left, right).is_err() {
                voice.panic();
            }
            self.inputs.clear();
            for (channel, values) in out.iter_mut().zip([left, right]) {
                if let Some(dst) = channel.get_mut(start..start + n) {
                    for (sample, value) in dst.iter_mut().zip(values) {
                        if value.is_finite() {
                            *sample += *value * 0.25;
                        }
                    }
                }
            }
        }
    }
}

impl super::DocumentController {
    /// Accept a worker-prepared voice only on the device it was prepared for.
    pub fn install_monitor(&mut self, instrument: Voice, rate: u32) -> Result<()> {
        self.audio.ensure_ready()?;
        ensure!(
            rate == self.render_rate(),
            "Audio device rate changed · play again"
        );
        self.audio.monitor.install(instrument)
    }

    /// Producer side only. Preparation runs outside the audio owner, with
    /// the negotiated device rate. Input is stamped at the next block edge.
    pub fn arm_monitor(&mut self, patch: &str) -> Result<()> {
        use rizz_core::TimeMap;
        self.audio.ensure_ready()?;
        self.audio.monitor.silence();
        let mut instrument = Voice::prepare(patch, self.audio.map.sample_rate(), BLOCK)
            .map_err(|_| anyhow::anyhow!("Cannot prepare this Forge patch for live input"))?;
        instrument.set_transport(self.project().tempo().get(), 0, 0.);
        self.audio.monitor.install(instrument)
    }

    pub fn monitor_input(&mut self, input: Input) -> Result<()> {
        if input.sample() != 0 {
            self.audio.monitor.silence();
            anyhow::bail!("Live keyboard events must target the next block");
        }
        self.audio.monitor.input(input)
    }

    pub fn panic_monitor(&self) {
        self.audio.monitor.silence();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overflow_cancels_stale_attacks_and_recovers_on_next_block() -> Result<()> {
        let (mut ctl, mut audio) = channel();
        let voice = Voice::prepare(&rizz_engine::forge_live::factory_patch(), 48000, BLOCK)
            .map_err(|_| anyhow::anyhow!("prepare"))?;
        ctl.install(voice)?;
        let on = Input::NoteOn {
            sample: 0,
            channel: 0,
            pitch: 60,
            note_id: 7,
            velocity: 0.8,
        };
        for _ in 1..EVENTS {
            ctl.input(on)?;
        }
        assert!(
            ctl.input(Input::NoteOff {
                sample: 0,
                channel: 0,
                pitch: 60,
                note_id: 7
            })
            .is_err()
        );
        let mut l = [0.; 512];
        let mut r = [0.; 512];
        audio.mix(&mut [&mut l, &mut r], 512);
        assert!(l.iter().chain(&r).all(|&v| v == 0.));
        ctl.input(on)?;
        audio.mix(&mut [&mut l, &mut r], 512);
        assert!(l.iter().chain(&r).any(|&v| v.abs() > 1e-8));
        ctl.silence();
        for _ in 0..3 {
            l.fill(0.);
            r.fill(0.);
            audio.mix(&mut [&mut l, &mut r], 512);
        }
        assert!(l.iter().chain(&r).all(|&v| v == 0.));
        Ok(())
    }
}
