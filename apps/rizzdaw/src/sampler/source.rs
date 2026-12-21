use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use super::{Decoded, PADS};

const DEMO_RATE: u32 = 48_000;
const DEMO_LEN: usize = 96_000;
const MAX_FRAMES: usize = 6_000_000;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Source {
    Demo,
    File {
        path: PathBuf,
        hash: String,
        frames: usize,
        rate: u32,
    },
}

impl Source {
    pub fn frames(&self) -> usize {
        match self {
            Self::Demo => DEMO_LEN,
            Self::File { frames, .. } => *frames,
        }
    }
    pub fn rate(&self) -> u32 {
        match self {
            Self::Demo => DEMO_RATE,
            Self::File { rate, .. } => *rate,
        }
    }
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Demo => None,
            Self::File { path, .. } => Some(path),
        }
    }
    pub fn valid(&self) -> bool {
        match self {
            Self::Demo => true,
            Self::File {
                path,
                hash,
                frames,
                rate,
            } => {
                path.to_str()
                    .is_some_and(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
                    && hash.len() == 64
                    && hash.bytes().all(|b| b.is_ascii_hexdigit())
                    && (1..=MAX_FRAMES).contains(frames)
                    && (8_000..=192_000).contains(rate)
            }
        }
    }
}

pub(super) fn decode(path: &Path, expected: Option<&Source>) -> Decoded {
    let meta = path
        .metadata()
        .map_err(|e| format!("Cannot open sample: {e}"))?;
    if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
        return Err("Choose an audio file up to 32 MiB".into());
    }
    let fingerprint = || {
        rizz_media::hash_file(path)
            .map(|h| h.to_string())
            .map_err(|e| e.to_string())
    };
    let hash = fingerprint()?;
    if let Some(Source::File { hash: saved, .. }) = expected
        && saved != &hash
    {
        return Err("Sample content has changed".into());
    }
    // The decoder reports packets rather than frames. Limit both packet work
    // during decode and retained PCM after it, including compressed files.
    let mut packets = 0;
    let file = rizz_media::decode_file_with_progress(path, &mut |_| {
        packets += 1;
        packets <= 7000
    })
    .map_err(|e| {
        if packets > 7000 {
            "Too many audio packets; choose a shorter sample".into()
        } else {
            e.to_string()
        }
    })?;
    if fingerprint()? != hash {
        return Err("Sample changed during decoding".into());
    }
    let source = Source::File {
        path: path.to_owned(),
        hash,
        rate: file.native_rate(),
        frames: file.buffer.frames(),
    };
    if !source.valid() {
        return Err("Use 8–192 kHz audio up to 6 million frames and a valid UTF-8 path".into());
    }
    if expected.is_some_and(|s| *s != source) {
        return Err("Sample changed; check source".into());
    }
    let left = file.buffer.channel(0);
    let right = file.buffer.channel(file.buffer.num_channels() - 1);
    let mut frames = Vec::with_capacity(left.len());
    for (&l, &r) in left.iter().zip(right) {
        if !(l.abs() <= 32.0 && r.abs() <= 32.0) {
            return Err("Invalid or excessive sample level".into());
        }
        frames.push([l, r]);
    }
    let mut audio = Audio::new(frames, source.rate());
    audio.warning = file
        .warnings
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" · ");
    Ok((source, audio))
}

#[derive(Clone)]
pub(super) struct Audio {
    pub frames: std::sync::Arc<Vec<[f32; 2]>>,
    pub peaks: Vec<(f32, f32)>,
    pub warning: String,
    pub pulse: Option<Pulse>,
    // (native frame, salience), strongest first
    onsets: Vec<(usize, f32)>,
}

impl Audio {
    pub fn new(frames: Vec<[f32; 2]>, rate: u32) -> Self {
        let peaks = frames
            .chunks(frames.len().div_ceil(1600))
            .map(|chunk| {
                chunk
                    .iter()
                    .flatten()
                    .fold((0f32, 0f32), |(lo, hi), &x| (lo.min(x), hi.max(x)))
            })
            .collect();
        let onsets = onsets(&frames, rate);
        Self {
            frames: std::sync::Arc::new(frames),
            peaks,
            pulse: estimate(&onsets, rate),
            onsets,
            warning: String::new(),
        }
    }

    /// Eight dry percussion hits: swept bass, ticking metal, snare and pluck.
    pub fn demo() -> Self {
        let mut seed = 0x41e5_96b3u32;
        let mut prev = 0.;
        let frames = (0..DEMO_LEN)
            .map(|i| {
                let t = (i % 12000) as f32 / DEMO_RATE as f32;
                let hit = i / 12000;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = seed as f32 / (u32::MAX as f32) * 2. - 1.;
                let tick = (noise - prev) * (-68. * t).exp();
                prev = noise;
                let tone = |hz: f32| (TAU * t * hz).sin();
                let y = match hit {
                    0 | 4 => {
                        0.78 * (TAU * (49. * t + 2.4 * (1. - (-62. * t).exp()))).sin()
                            * (-17. * t).exp()
                    }
                    2 | 6 => 0.31 * tone(185.) * (-25. * t).exp() + 0.46 * noise * (-22. * t).exp(),
                    3 | 7 => {
                        0.47 * tone(if hit == 3 { 392. } else { 294. }) * (-21. * t).exp()
                            + 0.08 * tick
                    }
                    _ => 0.21 * tick,
                };
                [y, y]
            })
            .collect();
        Self::new(frames, DEMO_RATE)
    }

    pub fn detect(&self, start: usize, end: usize, rate: u32, sensitivity: f32) -> Vec<usize> {
        let gap = rate as usize * 55 / 1000;
        let mut cuts = Vec::new();
        let mut threshold = None;
        for &(frame, strength) in &self.onsets {
            if frame < start + gap || frame + gap > end {
                continue;
            }
            let floor = threshold.get_or_insert(strength * (0.55 - 0.0053 * sensitivity));
            if strength < *floor {
                break;
            }
            if cuts.iter().all(|&cut| frame.abs_diff(cut) >= gap) {
                cuts.push(frame);
            }
            if cuts.len() == PADS - 1 {
                break;
            }
        }
        cuts.sort_unstable();
        cuts
    }

    /// Bounded monophonic estimate on demand. Average down to ~8 kHz and
    /// correlate both channels independently so anti-phase notes survive.
    pub fn pitch(&self, start: usize, end: usize, rate: u32) -> Option<(u8, f32)> {
        Self::pitch_frames(self.frames.get(start..end)?, rate)
    }

    pub(super) fn pitch_frames(sample: &[[f32; 2]], rate: u32) -> Option<(u8, f32)> {
        let stride = rate as usize / 8000;
        let hz = rate as f32 / stride as f32;
        let input = sample
            .chunks_exact(stride)
            .take(1500)
            .map(|chunk| {
                let mut frame = [0.; 2];
                for x in chunk {
                    for ch in 0..2 {
                        frame[ch] += x[ch] / stride as f32;
                    }
                }
                frame
            })
            .collect::<Vec<_>>();
        if input.len() < 240 {
            return None;
        }
        let max = (hz / 34.) as usize;
        let min = (hz / 1550.) as usize;
        let mut signal = input;
        for ch in 0..2 {
            let mean = signal.iter().map(|x| x[ch]).sum::<f32>() / signal.len() as f32;
            for x in &mut signal {
                x[ch] -= mean;
            }
        }
        let score = |lag: usize| {
            let mut dot = 0.;
            let mut energy = 0.;
            for (a, b) in signal.iter().zip(&signal[lag..]) {
                for ch in 0..2 {
                    dot += a[ch] * b[ch];
                    energy += a[ch] * a[ch] + b[ch] * b[ch];
                }
            }
            2. * dot / (energy + 1e-6)
        };
        let mut a = score(min - 1);
        let mut b = score(min);
        for lag in min..max.min(signal.len() / 3) {
            let c = score(lag + 1);
            if b > 0.80 && a < b && b >= c {
                let fraction = 0.5 * (a - c) / (a - 2. * b + c);
                let frequency = hz / (lag as f32 + fraction);
                let key = (69. + 12. * (frequency / 440.).log2()).round() as u8;
                return (key <= 112).then_some((key, frequency));
            }
            (a, b) = (b, c);
        }
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pulse {
    pub bpm: f64,
    pub confidence: f64,
}

/// Cluster successive inter-onset intervals from the strongest attacks. Fold
/// subdivisions into the 60–200 BPM range; an octave choice is only a hint.
/// Confidence measures agreeing intervals, not certainty of the beat unit.
fn estimate(onsets: &[(usize, f32)], rate: u32) -> Option<Pulse> {
    let floor = onsets.first()?.1 * 0.12;
    let mut attacks: Vec<_> = onsets
        .iter()
        .take(1024)
        .take_while(|(_, s)| *s >= floor)
        .map(|(i, _)| *i)
        .collect();
    attacks.sort_unstable();
    attacks.dedup_by(|a, b| a.abs_diff(*b) < rate as usize / 15);
    let intervals: Vec<_> = attacks
        .windows(2)
        .map(|w| {
            let mut dt = (w[1] - w[0]) as f64 / f64::from(rate);
            if dt > 2.0 {
                return 0.;
            }
            while dt < 0.30 {
                dt *= 2.;
            }
            if dt > 1.0 {
                dt *= 0.5;
            }
            dt
        })
        .collect();
    let mut best = (0, 0.);
    for &candidate in intervals.iter().take(128).filter(|&&dt| dt > 0.) {
        let mut count = 0;
        let mut sum = 0.;
        for &dt in &intervals {
            if (candidate - dt).abs() <= candidate * 0.055 {
                count += 1;
                sum += dt;
            }
        }
        if count > best.0 {
            best = (count, sum);
        }
    }
    if best.0 < 3 || best.0 * 5 < intervals.len() * 3 {
        return None;
    }
    Some(Pulse {
        bpm: 60. * best.0 as f64 / best.1,
        confidence: (best.0 as f64 / intervals.len() as f64) * (best.0 as f64 / 6.).min(1.),
    })
}

/// Positive flux of short-time RMS and first-difference RMS (bright attacks).
/// Stereo energies are summed, never cancelled. Backtrack each local peak to
/// the nearest preceding energy trough within 20 ms to retain the attack.
fn onsets(frames: &[[f32; 2]], rate: u32) -> Vec<(usize, f32)> {
    let hop = rate as usize / 200; // 5 ms
    let mut previous = [0.; 2];
    let mut energy = vec![0.];
    let mut flux = vec![0.];
    let mut last_high = 0.;
    for chunk in frames.chunks(hop) {
        let (mut power, mut high) = (0f32, 0f32);
        for frame in chunk {
            for ch in 0..2 {
                power += frame[ch] * frame[ch];
                high += (frame[ch] - previous[ch]).powi(2);
            }
            previous = *frame;
        }
        let level = (power / hop as f32).sqrt();
        let bright = (high / hop as f32).sqrt();
        flux.push((level - energy[energy.len() - 1]).max(0.) + 0.65 * (bright - last_high).max(0.));
        energy.push(level);
        last_high = bright;
    }
    flux.push(0.);
    let mut peaks = Vec::new();
    for i in 1..flux.len() - 1 {
        let strength = flux[i];
        if strength < 0.0001 || strength <= flux[i - 1] || strength < flux[i + 1] {
            continue;
        }
        let window = &flux[i.saturating_sub(8)..i];
        if strength < 2.0 * window.iter().sum::<f32>() / window.len() as f32 {
            continue;
        }
        let mut j = i - 1;
        while j > 0 && i - j < 5 && energy[j - 1] < energy[j] {
            j -= 1;
        }
        peaks.push((j * hop, strength));
    }
    peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    peaks
}
