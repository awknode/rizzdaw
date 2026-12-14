//! Desktop-only offline audition. Share the private renderer with the CLI binary
//! without exposing a way to pair one document's preflight with another's render.
#[path = "review/common.rs"]
mod common;
#[path = "review/render.rs"]
mod native;

use common::{Cancel, Error, INVALID, Result, check, limit};
use rizz_core::{Document, Ticks};
use rizz_engine::MediaCacheProvider;
use std::ops::Range;

/// Render an untrimmed master interval on the export clock. Call on a control
/// worker with a pinned resident media snapshot for both sides of an A/B pair.
/// Returns a stable refusal code on failure; never publishes a partial range.
pub fn render(
    doc: &Document,
    media: &MediaCacheProvider,
    ticks: Range<Ticks>,
    cancel: &mut dyn FnMut() -> bool,
) -> std::result::Result<Vec<[f32; 2]>, &'static str> {
    render_inner(doc, media, ticks, cancel).map_err(|Error(code, _)| code)
}

fn render_inner(
    doc: &Document,
    media: &MediaCacheProvider,
    ticks: Range<Ticks>,
    cancel: &mut Cancel<'_>,
) -> Result<Vec<[f32; 2]>> {
    check(cancel)?;
    if ticks.start < Ticks::ZERO || ticks.is_empty() {
        return Err(INVALID);
    }
    let linear = doc.clone().with_loop(None, false).map_err(|_| INVALID)?;
    let selection = native::Selection::new(&linear, &ticks, &[])?;
    // Reserve both interleaved versions in addition to the current planar pass.
    if selection.reserved_bytes + 16 * selection.frames.len() as u64 > 256 << 20 {
        return Err(limit("Exceeded audition buffer budget"));
    }
    let audio = selection.render(&linear, media, cancel)?;
    if audio.latency >= selection.frames.end || audio.plan.config().sample_rate != selection.rate {
        return Err(Error("unavailable", "No aligned master signal in range"));
    }
    let signals = audio.signals();
    let master = signals.first().ok_or(INVALID)?;
    let right = master.right.ok_or(INVALID)?;
    let mut stereo = Vec::with_capacity(selection.frames.len());
    for (l, r) in master.left.chunks(8192).zip(right.chunks(8192)) {
        check(cancel)?;
        stereo.extend(l.iter().zip(r).map(|(&l, &r)| [l, r]));
    }
    check(cancel)?;
    if stereo.len() != selection.frames.len() {
        return Err(INVALID);
    }
    Ok(stereo)
}
