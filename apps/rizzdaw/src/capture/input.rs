use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use cpal::traits::DeviceTrait;
use cpal::{Device, FromSample, SizedSample};
use rtrb::{Consumer, Producer};

use super::{Frame, Live, device};

pub(super) struct Tap {
    pub live: Arc<Live>,
    pub disk: Producer<Frame>,
    pub monitor: Option<Producer<Frame>>,
    pub first: usize,
    pub stereo: bool,
    pub skip: u64,
    pub remaining: u64,
}

impl Tap {
    pub fn capture<T: SizedSample>(&mut self, data: &[T], channels: usize)
    where
        f32: FromSample<T>,
    {
        let live = &self.live;
        if live.stop.load(Relaxed) || live.failed.load(Relaxed) || !live.running.load(Relaxed) {
            return;
        }
        let mut peaks = [0.0f32; 2];
        let mut count = 0u64;
        for frame in data.chunks_exact(channels.max(1)) {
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
            if let Some(tx) = &mut self.monitor
                && tx.push([l, r]).is_err()
            {
                live.monitor_gap.store(true, Relaxed);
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
    let (report, errors) = device::errors(failed.clone());
    let channels = usize::from(config.channels);
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| tap.capture(data, channels),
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
    pub queue: Consumer<Frame>,
    pub live: Arc<Live>,
}

impl device::Source for Monitor {
    fn next(&mut self) -> Frame {
        if self.live.stop.load(Relaxed) || self.live.monitor_muted.load(Relaxed) {
            return [0.0; 2];
        }
        self.queue
            .pop()
            .unwrap_or_default()
            .map(|x| x.clamp(-1.0, 1.0) * 0.125)
    }
}
