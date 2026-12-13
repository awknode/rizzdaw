use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use cpal::traits::DeviceTrait;
use cpal::{Device, FromSample, SizedSample};
use rtrb::{Consumer, Producer, RingBuffer};

use super::{
    Frame, Live, device,
    guide::Guide,
    metronome::{Click, CountIn},
};

pub(super) struct Tap {
    pub live: Arc<Live>,
    pub disk: Producer<Frame>,
    pub monitor: Option<Producer<Frame>>,
    pub first: usize,
    pub stereo: bool,
    pub count_in: CountIn,
    pub skip: u64,
    pub remaining: u64,
    pub previous: Option<(u64, usize)>,
}

impl Tap {
    pub fn capture<T: SizedSample>(&mut self, data: &[T], channels: usize, capture_ns: u64)
    where
        f32: FromSample<T>,
    {
        let live = &self.live;
        if live.stop.load(Relaxed) || live.failed.load(Relaxed) || !live.armed.load(Relaxed) {
            return;
        }
        let channels = channels.max(1);
        let frames = data.len() / channels;
        if frames == 0 {
            return;
        }
        let rate = u64::from(live.rate.load(Relaxed)).max(1);
        if let Some((previous, n)) = self.previous {
            // WASAPI timestamps come from the packet QPC. ALSA can derive
            // capture from wall clock and delay; allow scheduling jitter.
            let tolerance = if cfg!(windows) { 5_000_000 } else { 50_000_000 };
            let expected = (n as u64).saturating_mul(1_000_000_000) / rate;
            if capture_ns > previous.saturating_add(expected).saturating_add(tolerance) {
                live.discontinuity.store(true, Relaxed);
                live.stop.store(true, Relaxed);
                return;
            }
        } else {
            live.first_capture_ns.store(capture_ns, Relaxed);
        }
        self.previous = Some((capture_ns, frames));
        live.packet.store(frames as u64, Relaxed);
        let base = live.received.fetch_add(frames as u64, Relaxed);
        if base <= self.count_in.frames {
            live.beats_left.store(
                self.count_in
                    .beats_left(base.saturating_add(frames.saturating_sub(1) as u64)),
                Relaxed,
            );
        }
        let mut peaks = [0.0f32; 2];
        let mut count = 0u64;
        let mut monitor = self
            .monitor
            .as_mut()
            .filter(|_| !live.monitor_muted.load(Relaxed));
        for (index, frame) in data.chunks_exact(channels).enumerate() {
            let read = |index| {
                frame
                    .get(index)
                    .copied()
                    .map_or(0.0, |value| device::finite(f32::from_sample_(value)))
            };
            let l = read(self.first);
            let r = if self.stereo {
                read(self.first.saturating_add(1))
            } else {
                l
            };
            peaks[0] = peaks[0].max(l.abs());
            peaks[1] = peaks[1].max(r.abs());
            if let Some(tx) = &mut monitor
                && tx.push([l, r]).is_err()
            {
                live.monitor_overruns.fetch_add(1, Relaxed);
            }
            let position = base.saturating_add(index as u64);
            if position < self.count_in.frames {
                continue;
            }
            if position == self.count_in.frames && !live.begin_take() {
                live.stop.store(true, Relaxed);
                break;
            }
            if self.skip != 0 {
                self.skip = self.skip.saturating_sub(1);
                continue;
            }
            if self.disk.push([l, r]).is_err() {
                // Preserve a contiguous prefix. Never splice across a gap.
                live.overflow.store(true, Relaxed);
                live.stop.store(true, Relaxed);
                break;
            }
            count = count.saturating_add(1);
            self.remaining = self.remaining.saturating_sub(1);
            if self.remaining == 0 {
                live.stop.store(true, Relaxed);
                break;
            }
        }
        live.frames.fetch_add(count, Relaxed);
        for (meter, peak) in live.peaks.iter().zip(peaks) {
            meter.fetch_max(peak.to_bits(), Relaxed);
        }
    }
}

pub(super) fn microphone<T: SizedSample>(
    device: &Device,
    config: cpal::StreamConfig,
    mut tap: Tap,
) -> Result<device::Stream, String>
where
    f32: FromSample<T>,
{
    let failed = tap.live.failed.clone();
    let (report, errors) = device::errors(failed.clone(), None);
    let channels = usize::from(config.channels);
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], info| {
                tap.capture(data, channels, info.timestamp().capture.as_nanos() as u64)
            },
            report,
            device::TIMEOUT,
        )
        .map_err(|e| format!("Cannot open input: {e}"))?;
    Ok(device::Stream {
        stream,
        errors,
        failed,
    })
}

pub(super) struct Monitor {
    pub guide: Option<Arc<Guide>>,
    click: Option<Click>,
    queue: Option<Consumer<Frame>>,
    retire: Producer<Consumer<Frame>>,
    live: Arc<Live>,
    target: usize,
    primed: bool,
    xruns: u64,
}

impl Monitor {
    pub fn new(
        queue: Option<Consumer<Frame>>,
        click: Option<Click>,
        live: Arc<Live>,
        target: usize,
    ) -> (Self, Consumer<Consumer<Frame>>) {
        let (retire, retired) = RingBuffer::new(1);
        (
            Self {
                guide: None,
                queue,
                click,
                retire,
                live,
                target,
                primed: false,
                xruns: 0,
            },
            retired,
        )
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // Exactly one sender, one reserved slot, one send on destruction.
        // Worker retains the receiver until BOTH streams have joined.
        if let Some(queue) = self.queue.take() {
            let _ = self.retire.push(queue);
        }
    }
}

impl device::Source for Monitor {
    fn output_xruns(&self) -> Option<Arc<AtomicU64>> {
        Some(self.live.output_xruns.clone())
    }

    fn next(&mut self) -> Frame {
        let received = self.live.received.load(Relaxed);
        if self.live.stop.load(Relaxed)
            || self.live.failed.load(Relaxed)
            || self.live.monitor_muted.load(Relaxed)
            || received == 0
        {
            return [0.0; 2];
        }
        // Neither monitor priming nor queue catch-up changes the click clock.
        let xruns = self.live.output_xruns.load(Relaxed);
        if xruns != self.xruns {
            self.xruns = xruns;
            if let Some(click) = self.click.as_mut() {
                click.catch_up(received, self.live.rate.load(Relaxed));
            }
        }
        let [left, right] = self.input();
        let Some(clock) = self.click.as_mut() else {
            return [left, right];
        };
        let [a, b] = if let Some(guide) = &self.guide {
            // Separate devices can drift without reporting xruns. Coast
            // across packet jitter, but never let the guide run unbounded
            // ahead of the input, or replay missed passages after a stall.
            let rate = self.live.rate.load(Relaxed).max(1);
            let output_rate = u64::from(clock.rate());
            let convert = |n: u64| n.saturating_mul(output_rate) / u64::from(rate);
            let slack = output_rate / 100;
            let base = received.saturating_sub(self.live.packet.load(Relaxed));
            if clock.frame() > convert(received).saturating_add(slack) {
                return [left, right];
            }
            if clock.frame().saturating_add(slack) < convert(base) {
                clock.catch_up(base, rate);
            }
            guide.sample(clock.frame())
        } else {
            [0.; 2]
        };
        let click = clock.next();
        [left + a + click, right + b + click]
    }
}

impl Monitor {
    fn input(&mut self) -> Frame {
        let Some(queue) = self.queue.as_mut() else {
            return [0.0; 2];
        };
        let depth = queue.slots();
        if !self.primed && depth < self.target {
            return [0.0; 2];
        }
        self.primed = true;
        if depth > self.target.saturating_mul(4) {
            // Bound catch-up at one discarded monitor frame per output
            // frame; never skip recorded frames or drain in a loop.
            let _ = queue.pop();
            self.live.monitor_overruns.fetch_add(1, Relaxed);
        }
        match queue.pop() {
            Ok(frame) => frame.map(|x| x.clamp(-1.0, 1.0) * 0.125),
            Err(_) => {
                self.primed = false;
                self.live.monitor_underruns.fetch_add(1, Relaxed);
                [0.0; 2]
            }
        }
    }
}
