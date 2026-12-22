//! Peak pairs are indexed in whole-file coordinates. Consume only complete
//! bins inside each column; partial bins descend to smaller bins or PCM.
use super::{DecodedBuffer, PeakPyramid, Source, Span};
use rizzdaw_rune::design::Tokens;
use rune::Shape;
use std::sync::Arc;

/// Only rebuilt on binding or changing the window. Keep up to 4096 pairs
/// per channel, independent of file length and the current dock width.
pub(super) struct Envelope {
    lanes: Vec<Vec<(f32, f32)>>,
}

impl Envelope {
    pub(super) fn project(pcm: &DecodedBuffer, peaks: &PeakPyramid, span: Span) -> Arc<Self> {
        let count = span.len().min(4096);
        let edge =
            |i: usize| span.start + (i as u128 * span.len() as u128 / count as u128) as usize;
        let lanes = (0..pcm.num_channels())
            .map(|ch| {
                let samples = pcm.channel(ch);
                (0..count)
                    .map(|i| {
                        let part = Span {
                            start: edge(i),
                            end: edge(i + 1),
                        };
                        extrema(samples, peaks, ch, part).unwrap_or((f32::NAN, f32::NAN))
                    })
                    .collect()
            })
            .collect();
        Arc::new(Self { lanes })
    }

    pub(super) fn channels(&self) -> usize {
        self.lanes.len()
    }

    // Merge adjacent cached bins, never subsample away a transient.
    fn column(&self, channel: usize, i: usize, columns: usize) -> Option<(f32, f32)> {
        let lane = &self.lanes[channel];
        let range = i * lane.len() / columns..(i + 1) * lane.len() / columns;
        let (lo, hi) = lane[range]
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &(a, b)| {
                (lo.min(a), hi.max(b))
            });
        (lo <= hi).then_some((lo, hi))
    }
}

fn extrema(pcm: &[f32], peaks: &PeakPyramid, channel: usize, span: Span) -> Option<(f32, f32)> {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    let mut sample = |v: f32| {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    let mut start = span.start;
    let mut end = span.end;
    // Peel the unaligned edges off at each level. At most two partial
    // base bins (126 frames total) require reading individual samples.
    for (i, level) in peaks.levels().iter().enumerate() {
        let stride = level.samples_per_pair() as usize;
        let first = start.div_ceil(stride);
        let last = end / stride;
        if first >= last {
            break;
        }
        let inner_start = first * stride;
        let inner_end = last * stride;
        if i == 0 {
            for &v in pcm
                .get(start..inner_start)?
                .iter()
                .chain(pcm.get(inner_end..end)?)
            {
                sample(v);
            }
        } else {
            let prev = peaks.level(i - 1)?;
            for edge in [start..inner_start, inner_end..end] {
                if !edge.is_empty() {
                    let (a, b) = prev.min_max(channel, edge.start / (stride / 2))?;
                    sample(a);
                    sample(b);
                }
            }
        }
        start = inner_start;
        end = inner_end;
        if last - first < 4 || i + 1 == peaks.num_levels() {
            for bin in first..last {
                let (a, b) = level.min_max(channel, bin)?;
                sample(a);
                sample(b);
            }
            return (lo <= hi).then_some((lo, hi));
        }
    }
    for &v in pcm.get(start..end)? {
        sample(v);
    }
    (lo <= hi).then_some((lo, hi))
}

pub(super) fn divisions(span: Span, width: f32) -> usize {
    ((width / 185.).floor().clamp(2., 8.) as usize).min(span.len())
}

pub(super) fn paint(source: &Source, width: f32, height: f32, t: Tokens) -> Shape {
    let span = source.visible;
    let x = |frame| span.fraction(frame) as f32 * width;
    let selected = source.selection.span();
    let columns = (width.ceil() as usize).clamp(1, 4096);
    let step = width / columns as f32;
    let mut shape =
        Shape::with_capacity(2 * columns + 40).rect([0., 0., width, height], t.background);
    let steps = divisions(span, width) * 4;
    for i in 1..steps {
        let major = i % 4 == 0;
        if !major && span.len() < steps {
            continue;
        }
        let frame = span.at(i as f64 / steps as f64);
        shape = shape.rect(
            [x(frame), 0., 1., height],
            t.stroke.alpha(if major { 0.75 } else { 0.35 }),
        );
    }
    let left = x(selected.start);
    let right = x(selected.end);
    if right > left {
        shape = shape.rect([left, 0., right - left, height], t.accent.alpha(0.16));
    }
    let envelope = &source.detail;
    let channels = envelope.channels();
    let lane = height / channels as f32;
    for channel in 0..channels {
        let mid = (channel as f32 + 0.5) * lane;
        let y = |v: f32| mid - v.clamp(-1., 1.) * lane * 0.46;
        shape = shape.rect([0., mid, width, 1.], t.secondary.alpha(0.48));
        let ink = if channel == 0 { t.accent } else { t.tracks[1] };
        if span.len() < columns {
            // Resolve individual sample centers, not a stretched peak bin.
            let pitch = width / span.len() as f32;
            let mut line = Vec::with_capacity(span.len());
            for (i, &(v, _)) in envelope.lanes[channel].iter().enumerate() {
                if !v.is_finite() {
                    continue;
                }
                let px = (i as f32 + 0.5) * pitch;
                line.push([px, y(v)]);
                if pitch >= 5. || span.len() == 1 {
                    shape = shape.rect([px - 1.5, y(v) - 1.5, 3., 3.], ink);
                }
            }
            if line.len() >= 2 {
                shape = shape.stroke(line, 1.5, ink);
            }
        } else {
            for i in 0..columns {
                let edge = |k: usize| {
                    span.start + (k as u128 * span.len() as u128 / columns as u128) as usize
                };
                let part = Span {
                    start: edge(i),
                    end: edge(i + 1),
                };
                if let Some((lo, hi)) = envelope.column(channel, i, columns) {
                    let color = if selected.len() > 0
                        && part.start < selected.end
                        && part.end > selected.start
                    {
                        t.text
                    } else {
                        ink
                    };
                    shape = shape.rect(
                        [i as f32 * step, y(hi), step, (y(lo) - y(hi)).max(1.)],
                        color,
                    );
                }
            }
        }
    }
    for (frame, color) in [
        (source.selection.anchor, t.accent),
        (source.selection.head, t.text),
    ] {
        if (span.start..=span.end).contains(&frame) {
            let px = x(frame).min(width - 1.);
            shape = shape.rect([px, 0., 1., height], color);
            shape = shape.rect(
                [(px - 3.).clamp(0., (width - 6.).max(0.)), 0., 6., 4.],
                color,
            );
        }
    }
    shape
}

pub(super) fn overview(source: &Source, width: f32, height: f32, t: Tokens) -> Shape {
    let full = source.mapping.source;
    let x = |frame| full.fraction(frame) as f32 * width;
    let envelope = &source.overview;
    let columns = (width.ceil() as usize).clamp(1, envelope.lanes[0].len());
    let step = width / columns as f32;
    let mut shape =
        Shape::with_capacity(columns * 2 + 8).rect([0., 0., width, height], t.background);
    let lane = height / envelope.channels() as f32;
    for ch in 0..envelope.channels() {
        let y = |v: f32| (ch as f32 + 0.5 - v.clamp(-1., 1.) * 0.43) * lane;
        for i in 0..columns {
            if let Some((lo, hi)) = envelope.column(ch, i, columns) {
                shape = shape.rect(
                    [i as f32 * step, y(hi), step, (y(lo) - y(hi)).max(1.)],
                    t.secondary,
                );
            }
        }
    }
    let left = x(source.visible.start);
    let right = x(source.visible.end);
    let selected = source.selection.span();
    shape = shape.rect(
        [
            x(selected.start).min(width - 1.),
            0.,
            (x(selected.end) - x(selected.start)).max(1.),
            height,
        ],
        t.accent.alpha(0.48),
    );
    shape = shape.rect(
        [left.min(width - 1.), 0., (right - left).max(1.), height],
        t.accent.alpha(0.18),
    );
    for edge in [left, right] {
        shape = shape.rect([edge.min(width - 2.), 0., 2., height], t.text);
    }
    shape.rect(
        [left.min(width - 1.), 0., (right - left).max(1.), 2.],
        t.text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_overview_preserves_each_channel_and_the_last_trimmed_frame_at_any_width() {
        let span = Span {
            start: 67,
            end: 530_001,
        };
        let mut left = vec![0.; span.end + 1];
        let mut right = left.clone();
        left[span.start - 1] = -1.;
        left[span.start] = 0.9;
        right[span.end - 1] = -0.025;
        right[span.end] = 1.;
        let pcm = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
        let peaks = PeakPyramid::from_buffer(&pcm);
        let overview = Envelope::project(&pcm, &peaks, span);
        drop((pcm, peaks));
        assert_eq!(overview.lanes[0].len(), 4096);
        for width in [1, 624, 1281, 4096] {
            assert_eq!(overview.column(0, 0, width), Some((0., 0.9)));
            assert_eq!(overview.column(1, width - 1, width), Some((-0.025, 0.)));
        }
    }

    #[test]
    fn unaligned_trims_exclude_adjacent_transients_across_peak_levels() {
        let mut left = vec![0.; 160_000];
        let right = vec![0.25; left.len()];
        let span = Span {
            start: 127,
            end: 151_009,
        };
        left[span.start - 1] = -1.;
        left[span.end] = 1.;
        left[span.start] = -0.51;
        left[100_003] = 0.73;
        let peaks = PeakPyramid::build(&[&left, &right]).unwrap();
        // A full PCM scan must fail this test: only the cached interior
        // contains the positive transient, while PCM owns the trim edges.
        left[100_003] = 0.;
        let (lo, hi) = extrema(&left, &peaks, 0, span).unwrap();
        assert_eq!(lo, -0.51);
        assert!((hi - 0.73).abs() < 0.00004);
        let (lo, hi) = extrema(&right, &peaks, 1, span).unwrap();
        assert!((lo - 0.25).abs() < 0.00004 && (hi - 0.25).abs() < 0.00004);
        assert_eq!(
            extrema(
                &left,
                &peaks,
                0,
                Span {
                    start: 128,
                    end: 129
                }
            ),
            Some((0., 0.))
        );
    }
}
