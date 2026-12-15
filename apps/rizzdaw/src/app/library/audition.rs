//! Render the same short Prism phrase through the requested native path.
//! This runs on the existing cancellable library decoder, never the audio thread.
use super::{Audio, SoundKind};
use crate::midi::{Tone, synth};
use rizz_core::{ConstantTempoMap, TempoBpm, processor::ParamBlock};
use rizz_dsp::{chains, clocked::Effect};
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn effect(
    kind: SoundKind,
    key: u8,
    bpm: f64,
    title: String,
    cancel: &AtomicBool,
) -> Result<Audio, String> {
    const RATE: u32 = 48000;
    const BLOCK: usize = 512;
    let map = ConstantTempoMap::new(TempoBpm::new(bpm).map_err(|e| e.to_string())?, RATE)
        .map_err(|e| e.to_string())?;
    let single;
    let stages: &[chains::Setting] = match kind {
        SoundKind::Device(k) => {
            single = [(k, &[][..])];
            &single
        }
        SoundKind::Chain(name) => {
            chains::FACTORY
                .iter()
                .find(|c| c.1 == name)
                .ok_or("Missing chain")?
                .2
        }
        _ => return Err("Expected a native effect or chain".into()),
    };
    let beat = (60. * f64::from(RATE) / bpm).round() as usize;
    let mut left = vec![0.; 4 * beat + RATE as usize];
    let note = synth::audition(Tone::PRISM, key, 100, RATE, bpm);
    for (i, velocity) in [1., 0.5, 0.8, 0.6].into_iter().enumerate() {
        for (dst, frame) in left[i * beat..].iter_mut().zip(&note) {
            *dst += velocity * frame[0];
        }
    }
    let mut right = left.clone();
    for &(k, settings) in stages {
        let desc = rizz_dsp::builtin_params(k);
        let block = ParamBlock::from_descs(desc);
        for &(key, v) in settings {
            let i = desc
                .iter()
                .position(|p| p.key == key)
                .ok_or("Missing chain control")?;
            block.set(i, v);
        }
        let mut timed = Effect::new(k);
        let mut regular = if timed.is_none() {
            Some(rizz_dsp::create_builtin(k)?)
        } else {
            None
        };
        let latency = if let Some(p) = &mut timed {
            p.processor().set_sample_rate(RATE, BLOCK);
            p.processor().latency_samples() as usize
        } else {
            let p = regular.as_mut().ok_or("Missing device")?;
            p.set_sample_rate(RATE, BLOCK);
            p.latency_samples() as usize
        };
        for (i, (l, r)) in left
            .chunks_mut(BLOCK)
            .zip(right.chunks_mut(BLOCK))
            .enumerate()
        {
            if cancel.load(Ordering::Relaxed) {
                return Err("Preview cancelled".into());
            }
            if let Some(p) = &mut timed {
                p.process_at(l, r, &block, (i * BLOCK) as i64, &map);
            } else if let Some(p) = &mut regular {
                p.process(l, r, l.len(), &block);
            }
        }
        for channel in [&mut left, &mut right] {
            if latency > channel.len() || !channel.iter().all(|x| x.is_finite()) {
                return Err("Invalid preview signal".into());
            }
            channel.rotate_left(latency);
            let end = channel.len() - latency;
            channel[end..].fill(0.);
        }
    }
    let peak = left
        .iter()
        .chain(&right)
        .fold(1f32, |peak, x| peak.max(x.abs()));
    let len = left.len();
    let frames = left
        .into_iter()
        .zip(right)
        .enumerate()
        .map(|(i, (l, r))| {
            let gain = 0.7 / peak * ((len - i - 1) as f32 / 480.).min(1.);
            [l * gain, r * gain]
        })
        .collect();
    Ok(Audio::new(frames, RATE, false, title))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timed_native_audition_uses_tempo_and_processes_real_chain() {
        let render = |kind, bpm| {
            effect(kind, 60, bpm, String::new(), &AtomicBool::new(false))
                .unwrap()
                .frames
        };
        let pump = render(SoundKind::Device(rizz_core::BuiltinKind::Pump), 120.);
        let chain = render(SoundKind::Chain("Slate Punch"), 120.);
        assert_eq!(pump.len(), 144000);
        assert_eq!(chain.len(), pump.len());
        assert!(
            pump.iter()
                .zip(&chain)
                .any(|(x, y)| (x[0] - y[0]).abs() > 0.001)
        );
        assert!(chain.iter().flatten().all(|x| x.abs() < 0.701));
        assert_eq!(
            render(SoundKind::Device(rizz_core::BuiltinKind::Pump), 60.).len(),
            240000
        );
    }
}
