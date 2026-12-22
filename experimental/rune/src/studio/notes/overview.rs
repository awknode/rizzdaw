//! Passive full-source roll. Never pass approximate or future-schema data
//! through the editable cell, playback-window or export paths.
use super::{BAR, MidiNote, Palette, ruler::Ruler};
use rune::{El, Shape, canvas, el};

pub(crate) fn view(
    p: &Palette,
    w: f32,
    h: f32,
    (bars, notes): (i64, Vec<MidiNote>),
    reason: &str,
) -> El {
    let u = p.scale;
    let left = 12. * u;
    let top = 54. * u;
    let width = (w - 2. * left).max(1.);
    let height = (h - top - 8. * u).max(1.);
    let reason = reason.trim_end_matches(" · read only");
    let caption = format!("Read only · {} notes · {bars} bars · {reason}", notes.len());
    let mut root = el()
        .key("notes-editor")
        .size(w, h)
        .fill(p.bg)
        .clip_soft(0.)
        .child(
            p.label(&caption, 13., 650., p.accent)
                .key("notes-read-only")
                .label(&caption)
                .size(width, 20. * u)
                .truncate()
                .absolute(left, 8. * u),
        );
    let beats = bars as u64 * 4;
    let beat_w = width / beats as f32;
    let ruler = Ruler::new(bars as u64, beat_w, u, false);
    let mut shape = Shape::new().rect([0., 0., width, height], p.panel);
    // Iterate visible labels, never the declared number of bars.
    for i in 0..beats.div_ceil(ruler.stride) {
        let beat = i * ruler.stride;
        let x = beat as f32 * beat_w;
        shape = shape.rect([x, 0., 1., height], p.grid);
        if ruler.fits(beat, width - x) {
            root = root.child(
                p.label(format!("{}.1", beat / 4 + 1), 12., 600., p.dim)
                    .key(format!("notes-ruler-{beat}"))
                    .size(ruler.width, 18. * u)
                    .truncate()
                    .absolute(left + x + ruler.inset, top - 21. * u),
            );
        }
    }
    let low = notes.iter().map(|n| n.key).min().unwrap_or_default();
    let high = notes.iter().map(|n| n.key).max().unwrap_or_default();
    let row = height / (f32::from(high - low) + 3.);
    let mark_h = (row * 0.8).clamp(1., 9. * u);
    let tick_w = width / (bars * BAR) as f32;
    for n in notes {
        let x = (n.start as f32 * tick_w).min(width - 1.);
        let y = (f32::from(high - n.key) + 1.5) * row - mark_h / 2.;
        let len = (n.duration as f32 * tick_w).max(1.).min(width - x);
        shape = shape.rect(
            [x, y, len, mark_h],
            p.accent.alpha(0.4 + f32::from(n.velocity) / 212.),
        );
    }
    root.child(
        canvas(shape.view_box(width, height))
            .key("notes-overview")
            .label("Stored MIDI notes · full source, read only")
            .size(width, height)
            .absolute(left, top),
    )
}
