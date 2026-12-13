//! A zero-offset, memory-only take. Like the recording click, output starts
//! when the first input packet arrives. Measure the delay on that grid, not
//! the time between opening two streams (nor unrelated device timestamps).

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait};
use rizz_engine::alignment::{Alignment, align_mono};
use rtrb::RingBuffer;

use super::Report;
use crate::capture::{
    Frame, Live, Preferences, device,
    input::{Event, Tap, microphone},
};

#[derive(Clone)]
pub(super) struct Route {
    input: String,
    channel: u16,
    output: String,
    pub name: String,
}

impl Route {
    pub fn prepare(prefs: &Preferences) -> Result<Self, String> {
        let input = prefs
            .device
            .clone()
            .ok_or("Choose a named loopback input first.")?;
        if prefs.monitor {
            return Err("Turn off monitoring before testing a loopback.".into());
        }
        let (output, _) = device::output()?;
        Ok(Self {
            input,
            channel: prefs.channel,
            output: output.id().map_err(|e| e.to_string())?.to_string(),
            name: output
                .description()
                .map_err(|e| e.to_string())?
                .name()
                .to_owned(),
        })
    }

    pub fn matches(&self, prefs: &Preferences) -> bool {
        !prefs.monitor
            && prefs.device.as_ref() == Some(&self.input)
            && self.channel == prefs.channel
    }

    pub fn run(self, live: Arc<Live>) -> Report {
        let input = device::host()?
            .input_devices()
            .map_err(|e| e.to_string())?
            .find(|d| d.id().is_ok_and(|id| id.to_string() == self.input))
            .ok_or("Loopback input disappeared. Refresh inputs.")?;
        let config = input.default_input_config().map_err(|e| e.to_string())?;
        device::validate(&config)?;
        let (output, format) = device::output()?;
        if output.id().map_err(|e| e.to_string())?.to_string() != self.output {
            return Err("Default output changed. Check the route again.".into());
        }
        let rate = config.sample_rate();
        if config.channels() <= self.channel {
            return Err("Choose an input channel in the default device layout.".into());
        }
        if rate > 192000 || rate != format.sample_rate() {
            return Err("Match the input and output rates at 8–192 kHz.".into());
        }
        let reference = cues(rate);
        let len = reference.len();
        live.rate.store(rate, Relaxed);
        live.strict.store(true, Relaxed);
        let (disk, mut samples) = RingBuffer::new(len + 32);
        let tap = Tap {
            live: live.clone(),
            disk,
            monitor: None,
            first: self.channel.into(),
            stereo: false,
            count_in: Default::default(),
            skip: 0,
            remaining: len as u64,
            previous: None,
        };
        let source = Cue {
            live: live.clone(),
            reference: reference.clone(),
            frame: 0,
        };
        if live.stop.load(Relaxed) {
            return Err("Test cancelled.".into());
        }
        let mut speaker = device::speaker(&output, format, source)?.play()?;
        let stream = device::build!(&input, config, microphone, tap)?;
        live.armed.store(true, Relaxed);
        let mut mic = stream.play()?;
        let start = Instant::now();
        while !live.stop.load(Relaxed) {
            if let Some(error) = mic.fault().or_else(|| speaker.fault()) {
                return Err(error);
            }
            if start.elapsed() > Duration::from_secs(6) {
                return Err("Loopback test timed out.".into());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let failed = speaker.failed.clone();
        drop(mic);
        drop(speaker);
        if failed.load(Relaxed)
            || live.failed.load(Relaxed)
            || live.discontinuity.load(Relaxed)
            || live.input_xruns.load(Relaxed) > 0
            || live.overflow.load(Relaxed)
            || samples.slots() != len
        {
            return Err("Incomplete loopback test. Check for audio gaps and retry.".into());
        }
        let captured: Vec<_> = std::iter::from_fn(|| match samples.pop() {
            Ok(Event::Audio(_, frame)) => Some(frame[0]),
            _ => None,
        })
        .collect();
        compare(rate, &reference, &captured)
    }
}

struct Cue {
    live: Arc<Live>,
    reference: Arc<[f32]>,
    frame: usize,
}

impl device::Source for Cue {
    fn next(&mut self) -> Frame {
        if self.live.stop.load(Relaxed)
            || self.live.failed.load(Relaxed)
            || self.live.received.load(Relaxed) == 0
        {
            return [0.; 2];
        }
        let value = self.reference.get(self.frame).copied().unwrap_or_default();
        self.frame = self.frame.saturating_add(1);
        [value; 2]
    }
}

// Two distinct, tapered 50 ms noise bursts, peak <= -24 dBFS. Leave enough
// silence in each half to measure a full second of delay independently.
fn cues(rate: u32) -> Arc<[f32]> {
    let rate = rate as usize;
    let window = rate * 3 / 2;
    let mut data = vec![0.; window * 2];
    let mut seed = 129_619_u32;
    let length = rate / 20;
    for half in data.chunks_exact_mut(window) {
        for (i, value) in half[rate / 5..].iter_mut().take(length).enumerate() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let envelope = (std::f32::consts::PI * i as f32 / length as f32).sin();
            *value = (seed as f32 / u32::MAX as f32 - 0.5) * 0.125 * envelope;
        }
    }
    data.into()
}

fn compare(rate: u32, reference: &[f32], captured: &[f32]) -> Report {
    if captured.iter().any(|x| x.abs() >= 1.) {
        return Err("Clipped return. Lower the loopback level and retry.".into());
    }
    let (a, b) = reference.split_at(reference.len() / 2);
    let (x, y) = captured.split_at(captured.len() / 2);
    let first = align_mono(rate, a, x).map_err(|e| e.to_string())?;
    let second = align_mono(rate, b, y).map_err(|e| e.to_string())?;
    if first.lag_frames < 0
        || second.lag_frames < 0
        || first.inverted != second.inverted
        || first.lag_frames.abs_diff(second.lag_frames) > rate / 1000
    {
        return Err(
            "Unstable return. Both delays must agree within 1 ms. Check routing and rates.".into(),
        );
    }
    Ok(Alignment {
        lag_frames: (first.lag_frames + second.lag_frames + 1) / 2,
        confidence: first.confidence.min(second.confidence),
        ..first
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use device::Source;

    #[test]
    fn default_input_and_monitoring_cannot_start_a_test() {
        let mut prefs = Preferences::default();
        assert!(Route::prepare(&prefs).err().unwrap().contains("named"));
        prefs.device = Some("explicit".into());
        prefs.monitor = true;
        assert!(Route::prepare(&prefs).err().unwrap().contains("monitoring"));
    }

    #[test]
    fn output_follows_first_input_packet_and_falls_silent_on_stop() {
        let live = Arc::<Live>::default();
        let mut cue = Cue {
            live: live.clone(),
            reference: Arc::from([0.05, 0.04]),
            frame: 0,
        };
        assert_eq!(cue.next(), [0.; 2]);
        live.received.store(480, Relaxed);
        assert_eq!(cue.next(), [0.05; 2]);
        live.stop.store(true, Relaxed);
        assert_eq!(cue.next(), [0.; 2]);
    }

    #[test]
    fn two_inverted_returns_confirm_the_recorder_delay_and_sign() {
        let reference = cues(48000);
        assert_eq!(reference.len(), 144000);
        assert!(reference.iter().all(|x| x.abs() < 0.063));
        let mut capture = vec![0.02; 144000];
        for (x, y) in reference.iter().zip(&mut capture[5576..]) {
            *y -= x * 0.5;
        }
        let result = compare(48000, &reference, &capture).unwrap();
        assert!(result.inverted && result.confidence > 0.999);
        assert_eq!(result.lag_frames, 5576);
        assert_eq!(result.correction_ms().round(), -116.);
    }

    #[test]
    fn unstable_missing_or_clipped_repeat_has_no_advice() {
        let reference = cues(8000);
        let mut captured = reference.to_vec();
        captured[12000..].rotate_right(9);
        assert!(
            compare(8000, &reference, &captured)
                .unwrap_err()
                .contains("Unstable")
        );
        captured[12000..].fill(0.);
        assert!(compare(8000, &reference, &captured).is_err());
        captured[0] = -1.;
        assert!(
            compare(8000, &reference, &captured)
                .unwrap_err()
                .contains("Clipped")
        );
    }
}
