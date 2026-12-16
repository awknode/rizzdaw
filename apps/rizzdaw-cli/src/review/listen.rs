//! Read-only saved-project and WAV adapter for the A1 measurement contract.
mod report;

use super::common::{Cancel, Error, INVALID, Result};
use super::{PROJECT_BYTES, STALE, check, limit, linear_document, media, render};
use crate::{EXIT_IO_ERROR, EXIT_OK, EXIT_USAGE};
use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap, time::TICKS_PER_BAR};
use rizz_engine::{OfflineRenderer, PagedRenderer, analysis::review::MAX_FRAMES};
use rizzdaw_cli::listen::{Request, Source, parse};
use std::ffi::OsString;
use std::io::{self, Write};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Samples start at absolute frame zero, even when the report covers a slice.
/// The optional mono master supplies kick times for a processed stem.
struct Capture {
    rate: u32,
    grid: Option<ConstantTempoMap>,
    range: Range<usize>,
    bits: Option<u16>,
    left: Vec<f64>,
    right: Option<Vec<f64>>,
    master: Option<Vec<f64>>,
}

const RANGE: Error = Error("range", "--range: expected complete bars inside the source");

fn deadline(cancel: &mut Cancel<'_>) -> std::result::Result<(), String> {
    check(cancel).map_err(|e| e.to_string())
}

// The renderer and source snapshot drop before analysis. The master tap is
// consumed before forming the mono stem. Mono analysis and the selected
// stereo true-peak buffer also have disjoint lifetimes.
fn analysis_budget(end: usize, selected: usize, channels: u16) -> Result<()> {
    let prefix = end as u64;
    let mono = if channels == 2 { prefix } else { 0 };
    let samples = prefix * u64::from(channels) + mono.max(2 * selected as u64);
    if samples > media::MEMORY / 8 {
        return Err(limit("listen: analysis buffers exceed 256 MiB"));
    }
    Ok(())
}

fn ticks(request: &Request) -> Option<Range<Ticks>> {
    request.bars.as_ref().map(|bars| {
        // Both bounds are positive u32 and the product fits in i64.
        Ticks((i64::from(*bars.start()) - 1) * TICKS_PER_BAR)
            ..Ticks(i64::from(*bars.end()) * TICKS_PER_BAR)
    })
}

fn frame(grid: ConstantTempoMap, at: Ticks) -> Result<usize> {
    usize::try_from(grid.ticks_to_samples(at).get()).map_err(|_| RANGE)
}

fn extent(range: &Range<usize>, rate: u32, length: usize) -> Result<usize> {
    if range.is_empty() || range.end > length {
        return Err(RANGE);
    }
    // Previous spectrum + median + peak suppression + snare merge, plus a
    // full half-window. Keep real samples on both sides of the selection.
    let shoulder = (35 * rate as usize).div_ceil(200) + 1024;
    let end = range.end.saturating_add(shoulder).min(length);
    if range.len() > MAX_FRAMES || end > rate as usize * 300 || end > 32_000_000 {
        return Err(limit(
            "listen: maximum 4.8M selected frames, 300 seconds including pre-roll",
        ));
    }
    Ok(end)
}

fn project(request: &Request, name: Option<&str>, cancel: &mut Cancel<'_>) -> Result<Capture> {
    let bytes = media::read(&request.path, PROJECT_BYTES, cancel)?;
    let hash = blake3::hash(&bytes);
    let doc = linear_document(&bytes)?;
    let track = name
        .map(|name| {
            let mut matches = doc.tracks().iter().filter(|t| t.name() == name);
            let first = matches
                .next()
                .ok_or(Error("unknown_track", "--track: no track with that name"))?;
            if matches.next().is_some() {
                return Err(Error(
                    "ambiguous_track",
                    "--track: track name is not unique",
                ));
            }
            Ok(first.id())
        })
        .transpose()?;
    let last = doc
        .tracks()
        .iter()
        .flat_map(|t| t.clips())
        .map(|c| c.end())
        .max()
        .ok_or(RANGE)?;
    let span = ticks(request).unwrap_or(Ticks::ZERO..last);
    if span.end > last {
        return Err(RANGE);
    }
    // One complete mix pass; no independent dry passes. Use the same plugin,
    // clip, media and revision checks as review, including the expanded size.
    let mut selection = render::Selection::new(&doc, &span, &[])?;
    let grid = ConstantTempoMap::new(doc.tempo(), selection.rate).map_err(|_| INVALID)?;
    let range = selection.frames.clone();
    let end = extent(&range, selection.rate, frame(grid, last)?)?;
    analysis_budget(end, range.len(), 2)?;
    let planes = if track.is_some() { 3 } else { 2 };
    selection.reserved_bytes += end as u64 * 8 * planes;
    let snapshot = media::Snapshot::listen(&request.path, hash, &doc, &selection, cancel)?;
    let plan = selection.prepare(&doc, &snapshot, cancel)?;
    let mut left = Vec::with_capacity(end);
    let mut right = Vec::with_capacity(end);
    // The post-fader tap precedes parent and master compensation. Match the
    // master kick clock even when the stem reaches a bus via a shorter path.
    if let Some(id) = track {
        let delay = plan.post_fader_delay(id).ok_or(INVALID)?.min(end);
        left.resize(delay, 0.);
        right.resize(delay, 0.);
    }
    let mut master = track.map(|_| Vec::with_capacity(end));
    enum Driver {
        Resident(Box<OfflineRenderer>),
        Paged(Box<PagedRenderer>),
    }
    let mut driver = if plan.has_paged_media() {
        let plan = std::sync::Arc::try_unwrap(plan).map_err(|_| INVALID)?;
        Driver::Paged(Box::new(
            PagedRenderer::new(plan, render::BLOCK, media::LISTEN_PAGES).map_err(|_| INVALID)?,
        ))
    } else {
        Driver::Resident(Box::new(
            OfflineRenderer::new(plan, render::BLOCK).map_err(|_| INVALID)?,
        ))
    };
    let mut a = [0.; render::BLOCK];
    let mut b = [0.; render::BLOCK];
    let mut post = [[0.; 2]; render::BLOCK];
    for pos in (0..end).step_by(render::BLOCK) {
        check(cancel)?;
        let n = render::BLOCK.min(end - pos);
        let (l, r) = (&mut a[..n], &mut b[..n]);
        let fault = Error("render_fault", "listen: incomplete offline render");
        match &mut driver {
            Driver::Resident(renderer) => {
                if let Some(id) = track {
                    renderer
                        .render_with_track_into(id, l, r, &mut post[..n])
                        .map_err(|_| Error("tap", "--track: post-fader capture failed"))?;
                } else {
                    renderer.render_into(l, r);
                }
                let engine = renderer.engine_mut();
                if engine.is_faulted() || engine.position_samples() != (pos + n) as i64 {
                    return Err(fault);
                }
            }
            Driver::Paged(renderer) => {
                if let Some(id) = track {
                    renderer.render_with_track_into(id, l, r, &mut post[..n])
                } else {
                    renderer.render_into(l, r)
                }
                .map_err(|_| fault)?;
            }
        }
        if let Some(mix) = &mut master {
            mix.extend(
                l.iter()
                    .zip(r.iter())
                    .map(|(&x, &y)| (f64::from(x) + f64::from(y)) * 0.5),
            );
            let aligned = &post[..n.min(end - left.len())];
            left.extend(aligned.iter().map(|p| f64::from(p[0])));
            right.extend(aligned.iter().map(|p| f64::from(p[1])));
        } else {
            left.extend(l.iter().copied().map(f64::from));
            right.extend(r.iter().copied().map(f64::from));
        }
    }
    let plan = match &mut driver {
        Driver::Resident(renderer) => renderer
            .engine_mut()
            .active_plan()
            .map(std::sync::Arc::as_ref),
        Driver::Paged(renderer) => renderer.active_plan(),
    };
    render::check_devices(&doc, plan.ok_or(INVALID)?)?;
    snapshot.verify(cancel)?;
    if blake3::hash(&media::read(&request.path, PROJECT_BYTES, cancel)?) != hash {
        return Err(STALE);
    }
    Ok(Capture {
        rate: selection.rate,
        grid: Some(grid),
        range,
        bits: None,
        left,
        right: Some(right),
        master,
    })
}

fn wav(
    request: &Request,
    bpm: Option<f64>,
    cancel: &mut Cancel<'_>,
) -> std::result::Result<Capture, String> {
    let mut input = hound::WavReader::open(&request.path).map_err(|e| e.to_string())?;
    let spec = input.spec();
    let rate = spec.sample_rate;
    if !(8000..=384000).contains(&rate) || !matches!(spec.channels, 1 | 2) {
        return Err("Expected a mono or stereo WAV at 8000..384000 Hz".into());
    }
    let grid = bpm
        .map(|n| ConstantTempoMap::new(TempoBpm::new(n)?, rate))
        .transpose()
        .map_err(|e| e.to_string())?;
    let length = input.duration() as usize;
    let range = match (grid, ticks(request)) {
        (Some(map), Some(span)) => {
            frame(map, span.start).map_err(|e| e.to_string())?
                ..frame(map, span.end).map_err(|e| e.to_string())?
        }
        _ => 0..length,
    };
    let end = extent(&range, rate, length).map_err(|e| e.to_string())?;
    analysis_budget(end, range.len(), spec.channels).map_err(|e| e.to_string())?;
    if end * 8 * (usize::from(spec.channels) + 1) > 256 << 20 {
        return Err("WAV capture exceeds 256 MiB".into());
    }
    let bits = (spec.sample_format == hound::SampleFormat::Int).then_some(spec.bits_per_sample);
    let scale = match bits {
        None => 1.,
        Some(n @ (8 | 16 | 24 | 32)) => f64::from(1_u32 << (n - 1)),
        _ => return Err("Unsupported PCM bit depth".into()),
    };
    let mut left = Vec::with_capacity(end);
    let mut right = (spec.channels == 2).then(|| Vec::with_capacity(end));
    let mut samples: Box<dyn Iterator<Item = hound::Result<f64>> + '_> = match bits {
        None => Box::new(input.samples::<f32>().map(|s| s.map(f64::from))),
        Some(_) => Box::new(
            input
                .samples::<i32>()
                .map(|s| s.map(|v| f64::from(v) / scale)),
        ),
    };
    let mut next = || {
        samples
            .next()
            .ok_or("Incomplete WAV frame")?
            .map_err(|e| e.to_string())
    };
    for i in 0..end {
        if i % 8192 == 0 {
            deadline(cancel)?;
        }
        left.push(next()?);
        if let Some(r) = &mut right {
            r.push(next()?);
        }
    }
    Ok(Capture {
        rate,
        grid,
        range,
        bits,
        left,
        right,
        master: None,
    })
}

pub(crate) fn run(args: &[OsString]) -> u8 {
    let words = args
        .iter()
        .map(|s| {
            s.to_str()
                .map(str::to_owned)
                .ok_or("listen: expected UTF-8 arguments".to_owned())
        })
        .collect::<std::result::Result<Vec<_>, _>>();
    let request = match words.and_then(|w| parse(&w)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return EXIT_USAGE;
        }
    };
    match measure(&request) {
        Ok(bytes) if io::stdout().lock().write_all(&bytes).is_ok() => EXIT_OK,
        Ok(_) => EXIT_IO_ERROR,
        Err(e) => {
            eprintln!("Cannot listen to {}: {e}", request.path.display());
            EXIT_IO_ERROR
        }
    }
}

/// Reuse the validated offline capture without stdout or a nested CLI process.
pub(crate) fn measure(request: &Request) -> std::result::Result<Vec<u8>, String> {
    let start = Instant::now();
    let mut cancel = || start.elapsed() >= Duration::from_secs(120);
    let audio = match &request.source {
        Source::Wav { bpm } => wav(request, *bpm, &mut cancel),
        Source::Project { track } => {
            project(request, track.as_deref(), &mut cancel).map_err(|e| e.to_string())
        }
    }?;
    let bytes = report::encode(audio, &request.source, &mut cancel)?;
    deadline(&mut cancel)?;
    Ok(bytes)
}

#[test]
fn analysis_budgets_the_prefix_and_largest_simultaneous_scratch() {
    assert!(analysis_budget(5_300_000, 2_640_000, 2).is_ok());
    assert!(analysis_budget(12_000_000, 48_000, 2).is_err());
    assert!(analysis_budget(12_000_000, 48_000, 1).is_ok());
    assert!(analysis_budget(32_000_000, 4_800_000, 1).is_err());
}
