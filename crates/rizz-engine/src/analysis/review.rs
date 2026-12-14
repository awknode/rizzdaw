//! Offline evidence for a linear range of a native project. Allocates; never call
//! from render or audio callbacks. All frame and tick intervals are half-open.

use crate::RenderPlan;
use rizz_core::{Document, Ticks, TimeMap, TrackId};
use serde::Serialize;
use std::ops::Range;

pub mod notes;
pub mod spectral;
#[cfg(test)]
mod tests;

pub const MAX_TRACKS: usize = 8;
pub const MAX_FRAMES: usize = 4_800_000;
pub const MAX_TOTAL_FRAMES: usize = 24_000_000;
const MAX_LEVELS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "source", content = "track_id", rename_all = "snake_case")]
pub enum Tap {
    Master,
    IndependentDry(TrackId),
    PreMaster(TrackId),
}

/// Planar, range-trimmed Float32 samples. None means genuine mono.
/// Each tap's sample `i` must represent output frame `range_start + i` at
/// the plan rate. The caller ensures latency alignment; lengths alone cannot
/// detect shifted audio, resampling or a mismatched source.
#[derive(Clone, Copy)]
pub struct Signal<'a> {
    pub tap: Tap,
    pub left: &'a [f32],
    pub right: Option<&'a [f32]>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub version: u32,
    pub algorithm: &'static str,
    pub snapshot_id: String,
    pub sample_rate_hz: u32,
    pub tempo_bpm: f64,
    pub ppq: i64,
    pub ticks: Range<Ticks>,
    pub frames: Range<i64>,
    pub duration_seconds: f64,
    pub audio: Vec<Levels>,
    pub spectral: spectral::Spectrum,
    pub symbolic: notes::Summary,
}

#[derive(Debug, Serialize)]
pub struct Levels {
    pub tap: Tap,
    pub channels: u16,
    pub valid_frames: u64,
    pub sample_peak: f64,
    pub sample_peak_dbfs: Option<f64>,
    pub rms_dbfs: Option<f64>,
    pub clipped_samples: u64,
    pub stereo_correlation: Option<f64>,
    pub integrated_lufs: Option<f64>,
    pub momentary_window_count: usize,
    /// At most 64 evenly sampled complete 400 ms windows, ungated.
    pub momentary: Vec<LevelWindow>,
    pub warnings: Vec<&'static str>,
    pub unavailable: Vec<&'static str>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct LevelWindow {
    pub start_frame: i64,
    pub end_frame: i64,
    pub lufs: Option<f64>,
}

/// Supply one verified snapshot (64 hex digest), its native, unlooped full
/// plan and aligned slices from that same snapshot. Identity, render pre-roll,
/// external-slot refusal and media verification belong to the caller. Pick
/// symbolic track IDs independently of the audio taps, even for master-only.
/// The difference of the rounded absolute endpoints may be at most
/// `min(MAX_FRAMES, MAX_TOTAL_FRAMES / signals.len())` frames, including the
/// master in the signal count. Budget render pre-roll separately.
pub fn review(
    snapshot_id: &str,
    doc: &Document,
    plan: &RenderPlan,
    ticks: Range<Ticks>,
    signals: &[Signal<'_>],
    note_tracks: &[TrackId],
    mut cancelled: impl FnMut() -> bool,
) -> Result<Report, String> {
    let map = plan.time_map();
    let rate = map.sample_rate();
    if snapshot_id.len() != 64 || !snapshot_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected a 64-hex snapshot digest".into());
    }
    if !(8000..=384000).contains(&rate) || doc.tempo() != map.tempo() || plan.loop_samples().1 {
        return Err("Review requires a matching linear plan at 8000..384000 Hz".into());
    }
    let frames = map.ticks_to_samples(ticks.start).get()..map.ticks_to_samples(ticks.end).get();
    if ticks.start < Ticks::ZERO || ticks.is_empty() || frames.is_empty() || frames.end == i64::MAX
    {
        return Err("Invalid review range".into());
    }
    let len = frames.end - frames.start;
    if signals.is_empty()
        || signals.len() > MAX_TRACKS + 1
        || note_tracks.len() > MAX_TRACKS
        || len > MAX_FRAMES as i64
        || len as usize * signals.len() > MAX_TOTAL_FRAMES
    {
        return Err("Review exceeds track or frame limits, or no audio supplied".into());
    }
    let valid = |id| doc.track(id).is_some() && plan.find_track(id).is_some();
    if note_tracks
        .iter()
        .enumerate()
        .any(|(i, &id)| !valid(id) || note_tracks[..i].contains(&id))
    {
        return Err("Unknown or repeated symbolic track".into());
    }
    let mut tracks = Vec::new();
    let mut dry = None;
    for (i, s) in signals.iter().enumerate() {
        if s.left.len() != len as usize || s.right.is_some_and(|r| r.len() != len as usize) {
            return Err("Supply exactly the selected frames for every channel".into());
        }
        if signals[..i].iter().any(|other| other.tap == s.tap) {
            return Err("Repeated review source".into());
        }
        if let Tap::IndependentDry(id) | Tap::PreMaster(id) = s.tap {
            let independent = matches!(s.tap, Tap::IndependentDry(_));
            if !valid(id) || tracks.len() == MAX_TRACKS || dry.is_some_and(|d| d != independent) {
                return Err("Choose up to eight existing tracks at the same tap".into());
            }
            dry = Some(independent);
            tracks.push((id, *s));
        }
    }
    let audio = signals
        .iter()
        .map(|s| levels(*s, rate, frames.start, &mut cancelled))
        .collect::<Result<_, _>>()?;
    let spectral = spectral::compare(&tracks, rate, &frames, &mut cancelled)?;
    let symbolic = notes::summarize(doc, plan, &frames, note_tracks, &mut cancelled)?;
    check(&mut cancelled)?;
    Ok(Report {
        version: 1,
        algorithm: "range-v1.1",
        snapshot_id: snapshot_id.to_owned(),
        sample_rate_hz: rate,
        tempo_bpm: map.tempo().get(),
        ppq: rizz_core::PPQ,
        ticks,
        frames,
        duration_seconds: len as f64 / f64::from(rate),
        audio,
        spectral,
        symbolic,
    })
}

fn check(cancelled: &mut impl FnMut() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Review cancelled".into())
    } else {
        Ok(())
    }
}

fn levels(
    s: Signal<'_>,
    rate: u32,
    origin: i64,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<Levels, String> {
    let channels = if s.right.is_some() { 2 } else { 1 };
    let samples = s
        .left
        .iter()
        .enumerate()
        .flat_map(|(i, &x)| std::iter::once(x).chain(s.right.map(|r| r[i])))
        .enumerate()
        .map(|(i, x)| {
            if i % 8192 == 0 {
                check(cancelled)?;
            }
            Ok::<_, String>(x)
        });
    // Reuse the file meter's exact K weighting, gating and rounded hop boundaries.
    let mut hops = [(0, 0.); 4];
    let mut count = 0;
    let mut momentary = Vec::new();
    let a = super::analyze_with_hops(rate, channels, None, samples, |end, energy| {
        let slot = count % 4;
        let start = hops[slot].0;
        hops[slot] = (end, energy);
        count += 1;
        if count >= 4 {
            let power = hops.iter().map(|h| h.1).sum::<f64>() / (end - start) as f64;
            momentary.push(LevelWindow {
                start_frame: origin + start as i64,
                end_frame: origin + end as i64,
                lufs: (power > 0.).then(|| -0.691 + 10. * power.log10()),
            });
        }
    })?;
    let momentary_window_count = momentary.len();
    if momentary_window_count > MAX_LEVELS {
        momentary = (0..MAX_LEVELS)
            .map(|i| momentary[i * (momentary_window_count - 1) / (MAX_LEVELS - 1)])
            .collect();
    }
    let mut warnings = Vec::new();
    let mut unavailable = Vec::new();
    if a.clipped_samples > 0 {
        warnings.push("samples_at_or_beyond_full_scale");
    }
    if a.stereo_correlation.is_some_and(|c| c < 0.) {
        warnings.push("negative_correlation");
    }
    if matches!(s.tap, Tap::IndependentDry(_)) {
        warnings.push("independent_dry_pass");
    }
    if a.sample_peak == 0. {
        unavailable.push("silent_dbfs");
    }
    if a.stereo_correlation.is_none() {
        unavailable.push(if channels == 1 {
            "correlation_mono"
        } else {
            "correlation_silent_channel"
        });
    }
    if a.integrated_lufs.is_none() {
        unavailable.push(if momentary.is_empty() {
            "lufs_under_400ms"
        } else {
            "integrated_fully_gated"
        });
    }
    Ok(Levels {
        tap: s.tap,
        channels,
        valid_frames: a.frames,
        sample_peak: a.sample_peak,
        sample_peak_dbfs: a.sample_peak_dbfs,
        rms_dbfs: a.rms_dbfs,
        clipped_samples: a.clipped_samples,
        stereo_correlation: a.stereo_correlation,
        integrated_lufs: a.integrated_lufs,
        momentary_window_count,
        momentary,
        warnings,
        unavailable,
    })
}
