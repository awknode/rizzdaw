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

pub(super) struct Audio {
    pub frames: Vec<[f32; 2]>,
    pub peaks: Vec<(f32, f32)>,
    pub warning: String,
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
            frames,
            peaks,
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
