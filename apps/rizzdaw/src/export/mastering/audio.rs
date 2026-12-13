//! Worker-only measurements and final delivery. Keep one bounded stereo copy
//! of each take; the master is always the original, unquantized child render.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use rizz_engine::analysis::{Analysis, analyze_with_hops};
use rizzdaw_cli::{Staging, wav::Wav};

pub(super) struct Take {
    pub samples: Vec<[f32; 2]>,
    pub levels: Analysis,
    pub peak: Option<f64>,
    pub history: Vec<Window>,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Window {
    pub momentary: Option<f64>,
    pub short: Option<f64>,
}

impl Take {
    pub fn read(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        let mut reader = hound::WavReader::open(path).map_err(|e| e.to_string())?;
        let spec = reader.spec();
        let frames = reader.duration() as usize;
        if !(1..=32_000_000).contains(&frames) || !(1..=2).contains(&spec.channels) {
            return Err("Mastering needs a mono or stereo WAV of 1–32,000,000 frames. Use direct export for longer projects.".into());
        }
        let mut samples = Vec::with_capacity(frames);
        let mut read = |next: &mut dyn FnMut() -> Result<f32, String>| -> Result<(), String> {
            for _ in 0..frames {
                cancelled(stop)?;
                let l = next()?;
                // Dual mono: measure the stereo signal actually heard on B.
                let r = if spec.channels == 2 { next()? } else { l };
                samples.push([l, r]);
            }
            Ok(())
        };
        match spec.sample_format {
            hound::SampleFormat::Float => {
                let mut data = reader.samples::<f32>();
                read(&mut || {
                    data.next()
                        .ok_or("Incomplete WAV")?
                        .map_err(|e| e.to_string())
                })?;
            }
            hound::SampleFormat::Int => {
                let scale = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
                let mut data = reader.samples::<i32>();
                read(&mut || {
                    data.next()
                        .ok_or("Incomplete WAV")?
                        .map(|v| v as f32 / scale)
                        .map_err(|e| e.to_string())
                })?;
            }
        }
        Self::measure(samples, spec.sample_rate, stop)
    }

    pub fn measure(samples: Vec<[f32; 2]>, rate: u32, stop: &AtomicBool) -> Result<Self, String> {
        let mut hops = Vec::new();
        let mut history = Vec::new();
        let levels = analyze_with_hops(
            rate,
            2,
            None,
            samples
                .iter()
                .flatten()
                .map(|&s| cancelled(stop).map(|_| s)),
            |end, energy| {
                hops.push((end, energy));
                let lufs = |n| {
                    let first = hops.len().checked_sub(n)?;
                    let start = if first == 0 { 0 } else { hops[first - 1].0 };
                    let power =
                        hops[first..].iter().map(|h| h.1).sum::<f64>() / (end - start) as f64;
                    (power > 0.).then(|| -0.691 + 10. * power.log10())
                };
                history.push(Window {
                    momentary: lufs(4),
                    short: lufs(30),
                });
            },
        )?;
        let peak = true_peak(&samples, levels.sample_peak, stop)?;
        Ok(Self {
            samples,
            levels,
            peak,
            history,
        })
    }

    pub fn at(&self, seconds: f64) -> Window {
        let frame = (seconds * f64::from(self.levels.sample_rate)).round() as u64;
        let count = ((frame * 10 + 4) / u64::from(self.levels.sample_rate)) as usize;
        count
            .checked_sub(1)
            .and_then(|i| self.history.get(i))
            .copied()
            .unwrap_or_default()
    }
}

fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}

// Estimate inter-sample peaks at 4×. Three fractional-delay phases plus
// the measured samples; Hann-windowed sinc with unity DC gain per phase.
// Zero extension includes start/end transients without allocating 4× PCM.
fn true_peak(samples: &[[f32; 2]], mut max: f64, stop: &AtomicBool) -> Result<Option<f64>, String> {
    const N: usize = 24;
    let phases = [0.25, 0.5, 0.75].map(|offset| {
        let w: [f64; N] = std::array::from_fn(|i| {
            let x = std::f64::consts::PI * (i as f64 - (N / 2 - 1) as f64 - offset);
            x.sin() / x * (0.5 + 0.5 * (x / (N / 2) as f64).cos())
        });
        let sum = w.iter().sum::<f64>();
        w.map(|v| v / sum)
    });
    let mut block = Vec::with_capacity(8192 + 2 * N);
    block.resize(N - 1, [0.; 2]);
    for (i, chunk) in samples.chunks(8192).enumerate() {
        cancelled(stop)?;
        block.extend_from_slice(chunk);
        if (i + 1) * 8192 >= samples.len() {
            block.resize(block.len() + N - 1, [0.; 2]);
        }
        for window in block.windows(N) {
            for phase in &phases {
                let (mut l, mut r) = (0_f64, 0_f64);
                for (&[a, b], &k) in window.iter().zip(phase) {
                    l += f64::from(a) * k;
                    r += f64::from(b) * k;
                }
                max = max.max(l.abs()).max(r.abs());
            }
        }
        let tail = block.len() - (N - 1);
        block.copy_within(tail.., 0);
        block.truncate(N - 1);
    }
    Ok((max > 0.).then(|| 20. * max.log10()))
}

#[derive(Default, PartialEq, Clone, Copy)]
pub(super) enum Mode {
    #[default]
    Off,
    Loudness,
    Peak,
}

pub(super) struct Target {
    pub mode: Mode,
    pub lufs: f64,
    pub ceiling: f64,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            lufs: -14.,
            ceiling: -1.,
        }
    }
}

impl Target {
    pub fn gain(&self, take: &Take) -> Result<f64, &'static str> {
        if self.mode == Mode::Off {
            return Ok(0.);
        }
        let limit = self.ceiling - take.peak.ok_or("Silent render · cannot normalize")?;
        let gain = if self.mode == Mode::Loudness {
            let current = take
                .levels
                .integrated_lufs
                .ok_or("No gated loudness · try true peak or Off")?;
            (self.lufs - current).min(limit)
        } else {
            limit
        };
        if gain > 36. {
            return Err("More than 36 dB boost · check the mix first");
        }
        Ok(gain)
    }
}

/// Atomic no-replace publication, just like direct export. This step never
/// invokes plug-ins again and never has access to the reference.
pub(super) fn publish(
    path: &Path,
    a: &Take,
    db: f64,
    pcm24: bool,
    stop: &AtomicBool,
) -> Result<Analysis, String> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        return Err("Choose a new filename ending in .wav".into());
    }
    let err = |e: std::io::Error| e.to_string();
    let wav_err = |e: hound::Error| e.to_string();
    let path = std::path::absolute(path).map_err(err)?;
    let dir = Staging::new(path.parent().ok_or("Invalid destination")?).map_err(err)?;
    let wav = dir.path().join("master.wav");
    let mut file = std::fs::File::create_new(&wav).map_err(err)?;
    let mut out = Wav::new(&mut file, a.levels.sample_rate, pcm24).map_err(wav_err)?;
    let gain = 10_f64.powf(db / 20.);
    let mut left = [0.; 4096];
    let mut right = left;
    for chunk in a.samples.chunks(left.len()) {
        cancelled(stop)?;
        for (i, &[l, r]) in chunk.iter().enumerate() {
            left[i] = (f64::from(l) * gain) as f32;
            right[i] = (f64::from(r) * gain) as f32;
        }
        out.write(&left[..chunk.len()], &right[..chunk.len()])
            .map_err(wav_err)?;
    }
    out.finish().map_err(wav_err)?;
    file.sync_all().map_err(err)?;
    drop(file);
    let report = super::super::check_levels(&wav, stop)?;
    cancelled(stop)?;
    std::fs::hard_link(&wav, path)
        .map_err(|e| format!("Choose a new WAV name on a volume with hard links: {e}"))?;
    Ok(report)
}
