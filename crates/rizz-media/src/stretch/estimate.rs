//! Advisory estimates only. Treat weak or ambiguous evidence as unknown.
use crate::DecodedBuffer;
use std::f64::consts::TAU;

#[derive(Default, Debug, PartialEq)]
pub struct Estimate {
    pub bpm: Option<f64>,
    pub key: Option<String>,
}

/// Inspect at most the first 30 seconds of the selected source range.
pub fn estimate(source: &DecodedBuffer, offset: usize, frames: usize) -> Estimate {
    let rate = source.sample_rate() as usize;
    if !(8000..=384000).contains(&rate) || offset >= source.frames() || source.num_channels() > 2 {
        return Estimate::default();
    }
    let n = frames.min(30 * rate).min(source.frames() - offset);
    let channels: Vec<_> = source
        .channels()
        .iter()
        .map(|c| &c[offset..offset + n])
        .collect();
    Estimate {
        bpm: tempo(&channels, rate),
        key: key(&channels, rate),
    }
}

fn tempo(channels: &[&[f32]], rate: usize) -> Option<f64> {
    // About 5 ms per observation. Sum channel energy, never L+R samples.
    let step = rate / 200;
    let hz = rate as f64 / step as f64;
    let mut last = 0.;
    let mut rises = Vec::new();
    for i in 0..channels[0].len() / step {
        let energy = channels
            .iter()
            .flat_map(|c| &c[i * step..(i + 1) * step])
            .map(|&x| f64::from(x).powi(2))
            .sum::<f64>();
        let level = (energy / step as f64).sqrt();
        rises.push((level - last).max(0.));
        last = level;
    }
    let power = rises.iter().map(|x| x * x).sum::<f64>();
    if power < 1e-6 || rises.len() < 300 {
        return None;
    }
    // Constant denominator penalizes long lags supported by fewer pairs.
    let mut best = 0.35;
    let mut bpm = None;
    for lag in (hz * 60. / 200.).ceil() as usize..=(hz * 60. / 60.) as usize {
        if lag * 3 > rises.len() {
            break;
        }
        let score = rises
            .iter()
            .zip(&rises[lag..])
            .map(|(a, b)| a * b)
            .sum::<f64>()
            / power;
        if score > best {
            bpm = Some(60. * hz / lag as f64);
            best = score;
        }
    }
    bpm
}

fn key(channels: &[&[f32]], rate: usize) -> Option<String> {
    let n = rate / 4;
    let count = (channels[0].len() / n).min(24);
    if count == 0 {
        return None;
    }
    let window: Vec<_> = (0..n)
        .map(|i| 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos())
        .collect();
    let mut chroma = [0.; 12];
    let mut samples = vec![0.; n];
    for i in 0..count {
        let offset = i * (channels[0].len() - n) / (count - 1).max(1);
        for channel in channels {
            for ((dst, &x), &w) in samples.iter_mut().zip(&channel[offset..]).zip(&window) {
                *dst = f64::from(x) * w;
            }
            // Goertzel power for four octaves starting at C2, A4 = 440 Hz.
            for midi in 36..84 {
                let f = 440. * 2_f64.powf((midi as f64 - 69.) / 12.);
                let k = 2. * (TAU * f / rate as f64).cos();
                let (mut a, mut b) = (0., 0.);
                for x in &samples {
                    (a, b) = (x + k * a - b, a);
                }
                chroma[midi % 12] += (a * a + b * b - k * a * b).max(0.) / (n * n) as f64;
            }
        }
    }
    let total = chroma.iter().sum::<f64>();
    if total < 1e-9 || chroma.iter().filter(|&&x| x > total * 0.05).count() < 3 {
        return None;
    }
    let names = [
        "C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B",
    ];
    let mut best = 0.;
    let mut second = 0.;
    let mut label = None;
    for (root, name) in names.iter().enumerate() {
        let note = |i: usize| chroma[(root + i) % 12] / total;
        for (third, quality) in [(3, "minor"), (4, "major")] {
            let score = note(0) + 0.8 * note(third) + 0.9 * note(7);
            if score > best {
                second = best;
                best = score;
                label = Some(format!("{name} {quality}"));
            } else if score > second {
                second = score;
            }
        }
    }
    label.filter(|_| best > 0.45 && best - second > 0.04)
}
