//! Serialize in schema order. Measurements have independent event and level windows.
use super::{Cancel, Capture, deadline};
use rizz_core::{PPQ, Samples, Ticks, TimeMap};
use rizz_engine::analysis::{self, key, lowend, rhythm, spectral, wobble};
use rizzdaw_cli::listen::Source;
use serde::Serialize;

#[derive(Serialize)]
struct Report<'a> {
    version: u8,
    tap: &'static str,
    track: Option<&'a str>,
    sample_rate_hz: u32,
    start_sample: usize,
    end_sample: usize,
    grid_bpm: Option<f64>,
    summary: Summary,
    frames: Vec<spectral::Frame>,
    onsets: Vec<rhythm::Onset>,
    kicks: Option<Vec<lowend::Kick>>,
    per_bar: Vec<Interval>,
    per_beat: Vec<Interval>,
}

#[derive(Serialize)]
struct Summary {
    centroid_hz: Option<f64>,
    flux_ratio: f64,
    rolloff85_hz: Option<f64>,
    tilt_db_per_octave: Option<f64>,
    tempo_bpm: Option<f64>,
    grid_alignment_ratio: Option<f64>,
    half_time_ratio: Option<f64>,
    sub_correlation_ratio: Option<f64>,
    sub_side_mid_ratio: Option<f64>,
    sidechain_dip_db: Option<f64>,
    crest_db: Option<f64>,
    sample_peak_dbfs: Option<f64>,
    clipped_samples: u64,
    integrated_lufs: Option<f64>,
    true_peak_estimate_dbtp: Option<f64>,
    key: Option<String>,
}

#[derive(Serialize)]
struct Interval {
    bar: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    beat: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snare_on_three: Option<bool>,
    wobble: wobble::Modulation,
    journey: wobble::Modulation,
}

/// JSON Schema cannot compare absolute event positions to the enclosing
/// interval, or require continuous beat numbers across bar boundaries.
impl Report<'_> {
    fn validate_timeline(&self) -> Result<(), String> {
        let range = self.start_sample as u64..self.end_sample as u64;
        let mut last = None;
        let mut ordered = |at: u64| {
            let valid = range.contains(&at) && last.is_none_or(|prev| prev < at);
            last = Some(at);
            valid
        };
        if range.is_empty() || !self.onsets.iter().all(|hit| ordered(hit.at_sample)) {
            return Err("Invalid listening range or onset sequence".into());
        }
        if let Some(kicks) = &self.kicks
            && (!kicks.iter().all(|hit| range.contains(&hit.at_sample))
                || kicks.windows(2).any(|p| p[0].at_sample >= p[1].at_sample))
        {
            return Err("Invalid kick sequence".into());
        }
        // First i for which round(i * F / 200) >= s, with positive ties up.
        let rate = u64::from(self.sample_rate_hz);
        let first = |s: u64| (s * 200).saturating_sub(100).div_ceil(rate);
        let expected = first(range.start)..first(range.end);
        if !self
            .frames
            .iter()
            .map(|f| f.at_sample)
            .eq(expected.map(|i| (i * rate + 100) / 200))
        {
            return Err("Missing or displaced spectral frame".into());
        }
        if self.per_bar.windows(2).any(|p| p[1].bar != p[0].bar + 1)
            || !self.per_beat.iter().enumerate().all(|(i, beat)| {
                beat.beat == Some(i as i64 % 4 + 1)
                    && beat.bar == self.per_beat[0].bar + i as i64 / 4
            })
            || self.per_beat.len() / 4 != self.per_bar.len()
            || self
                .per_bar
                .iter()
                .zip(self.per_beat.iter().step_by(4))
                .any(|(b, beat)| b.bar != beat.bar)
        {
            return Err("Incomplete musical grid".into());
        }
        Ok(())
    }
}

fn intervals(
    audio: &Capture,
    spec: &spectral::Report,
    bars: bool,
    cancel: &mut Cancel<'_>,
) -> Result<Vec<Interval>, String> {
    let Some(grid) = audio.grid else {
        return Ok(vec![]);
    };
    let ticks = if bars { 4 * PPQ } else { PPQ };
    let index = |s| grid.samples_to_ticks(Samples(s as i64)).get() / ticks;
    let mut output = Vec::new();
    for i in index(audio.range.start)..=index(audio.range.end) {
        deadline(cancel)?;
        let start = grid.ticks_to_samples(Ticks(i * ticks)).get() as usize;
        let end = grid.ticks_to_samples(Ticks((i + 1) * ticks)).get() as usize;
        if start < audio.range.start || end > audio.range.end {
            continue;
        }
        let at = |s| spec.frames.partition_point(|f| f.at_sample < s as u64);
        let frames = &spec.frames[at(start)..at(end)];
        let detect = |read: fn(&spectral::Frame) -> f64| {
            let db: Vec<_> = frames.iter().map(read).collect();
            wobble::detect(&db, grid.tempo().get())
        };
        let snare_on_three = if bars {
            Some(
                *spec
                    .snare_on_three
                    .get(output.len())
                    .ok_or("Incomplete snare grid")?,
            )
        } else {
            None
        };
        output.push(Interval {
            bar: i * ticks / (4 * PPQ) + 1,
            beat: (!bars).then_some(i % 4 + 1),
            snare_on_three,
            wobble: detect(|f| f.wobble_dbfs),
            journey: detect(|f| f.journey_dbfs),
        });
    }
    Ok(output)
}

fn levels(
    audio: &Capture,
    cancel: &mut Cancel<'_>,
) -> Result<(analysis::Analysis, Option<f64>), String> {
    deadline(cancel)?;
    let channels = if audio.right.is_some() { 2 } else { 1 };
    let scale = audio.bits.map_or(1., |n| f64::from(1_u32 << (n - 1)));
    let stereo: Vec<_> = audio
        .range
        .clone()
        .map(|i| {
            let l = audio.left[i];
            [l, audio.right.as_ref().map_or(l, |r| r[i])]
        })
        .collect();
    // Restore exact integer values for the positive PCM rail test. Mono
    // duplication is for the peak interpolator, never the loudness meter.
    let raw = stereo
        .iter()
        .flat_map(|pair| pair.iter().take(channels))
        .enumerate()
        .map(|(i, v)| {
            if i % 8192 == 0 {
                deadline(cancel)?;
            }
            Ok::<_, String>(*v * scale)
        });
    let measured = analysis::analyze(audio.rate, channels as u16, audio.bits, raw)?;
    let peak = analysis::true_peak_estimate(&stereo, measured.sample_peak, || deadline(cancel))?;
    Ok((measured, peak))
}

pub(super) fn encode(
    mut audio: Capture,
    source: &Source,
    cancel: &mut Cancel<'_>,
) -> Result<Vec<u8>, String> {
    deadline(cancel)?;
    let (tap, track) = match source {
        Source::Project { track: Some(name) } => ("track_post_fader", Some(name.as_str())),
        Source::Project { track: None } => ("master", None),
        Source::Wav { .. } => ("wav", None),
    };
    let grid_bpm = audio.grid.map(|grid| grid.tempo().get());
    let spectrum =
        |samples: &[f64]| spectral::analyze(samples, audio.rate, audio.range.clone(), grid_bpm);
    let master = audio
        .master
        .take()
        .map(|m| spectrum(&m).map(|s| s.kicks))
        .transpose()?;
    deadline(cancel)?;
    let (spec, key) = {
        let mix = audio.right.as_ref().map(|r| {
            audio
                .left
                .iter()
                .zip(r)
                .map(|(a, b)| (a + b) * 0.5)
                .collect::<Vec<_>>()
        });
        let mono = mix.as_deref().unwrap_or(&audio.left);
        let spec = spectrum(mono)?;
        deadline(cancel)?;
        (
            spec,
            key::analyze(mono, audio.rate, audio.range.clone())?.key,
        )
    };
    deadline(cancel)?;
    let kicks = master.as_ref().unwrap_or(&spec.kicks);
    let low = lowend::analyze(
        &audio.left,
        audio.right.as_deref(),
        audio.rate,
        audio.range.clone(),
        kicks.as_deref(),
    )?;
    let (level, true_peak_estimate_dbtp) = levels(&audio, cancel)?;
    let per_bar = intervals(&audio, &spec, true, cancel)?;
    let per_beat = intervals(&audio, &spec, false, cancel)?;
    let summary = Summary {
        centroid_hz: spec.centroid_hz,
        flux_ratio: spec.flux_ratio,
        rolloff85_hz: spec.rolloff85_hz,
        tilt_db_per_octave: spec.tilt_db_per_octave,
        tempo_bpm: spec.tempo_bpm,
        grid_alignment_ratio: spec.grid_alignment_ratio,
        half_time_ratio: spec.half_time_ratio,
        sub_correlation_ratio: low.sub_correlation_ratio,
        sub_side_mid_ratio: low.sub_side_mid_ratio,
        sidechain_dip_db: low.sidechain_dip_db,
        crest_db: lowend::crest_db(level.sample_peak_dbfs, level.rms_dbfs).map(|x| x.max(0.)),
        sample_peak_dbfs: level.sample_peak_dbfs,
        clipped_samples: level.clipped_samples,
        integrated_lufs: level.integrated_lufs,
        true_peak_estimate_dbtp,
        key,
    };
    let report = Report {
        version: 1,
        tap,
        track,
        sample_rate_hz: audio.rate,
        start_sample: audio.range.start,
        end_sample: audio.range.end,
        grid_bpm,
        summary,
        frames: spec.frames,
        onsets: spec.onsets,
        kicks: low.kicks,
        per_bar,
        per_beat,
    };
    report.validate_timeline()?;
    deadline(cancel)?;
    let mut bytes = serde_json::to_vec(&report).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    deadline(cancel)?;
    Ok(bytes)
}

#[test]
fn expiry_during_analysis_or_at_serialization_discards_output() {
    let audio = || Capture {
        rate: 48000,
        grid: None,
        range: 0..48000,
        bits: None,
        left: vec![0.; 48000],
        right: None,
        master: None,
    };
    let source = Source::Wav { bpm: None };
    let mut checks = 0;
    encode(audio(), &source, &mut || {
        checks += 1;
        false
    })
    .unwrap();
    assert!(checks > 4);
    for expire_at in [checks / 2, checks] {
        let mut n = 0;
        let error = encode(audio(), &source, &mut || {
            n += 1;
            n >= expire_at
        })
        .unwrap_err();
        assert!(error.contains("timed out"));
    }
}
