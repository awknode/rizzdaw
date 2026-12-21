//! Arrange geometry for the experimental Rune view. UI thread only. Build the
//! index on document changes; panning, hit testing and drawing borrow it.
//! Coordinates are local to the lane area, in logical points unless noted.

use std::ops::Range;

pub const BEAT: i64 = 960;
pub const BAR: i64 = 4 * BEAT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid {
    Off,
    Sixteenth,
    Beat,
    Bar,
}

impl Grid {
    /// Snap absolute positions or signed deltas, ties away from zero. Use
    /// `Off` for the Alt override; even free movement lands on whole ticks.
    pub fn snap(self, tick: f64) -> i64 {
        let step = match self {
            Self::Off => 1,
            Self::Sixteenth => BEAT / 4,
            Self::Beat => BEAT,
            Self::Bar => BAR,
        };
        ((tick / step as f64).round() as i64).saturating_mul(step)
    }
}

/// Constant tempo. Use the engine rate for zoom, native media rate for peaks.
pub fn frames_per_tick(bpm: f64, rate: u32) -> f64 {
    60.0 * f64::from(rate) / (bpm * BEAT as f64)
}

/// A frame's visible lane area, excluding ruler and track headers.
#[derive(Clone, Copy, Debug)]
pub struct Viewport {
    pub left_tick: f64,
    pub px_per_tick: f64,
    pub width: f64,
    pub height: f64,
    pub scroll_y: f64,
    pub track_height: f64,
}

impl Viewport {
    pub fn tick_at(&self, x: f64) -> f64 {
        self.left_tick + x / self.px_per_tick
    }

    pub fn x_at(&self, tick: i64) -> f64 {
        (tick as f64 - self.left_tick) * self.px_per_tick
    }

    pub fn y_at(&self, track: usize) -> f64 {
        track as f64 * self.track_height - self.scroll_y
    }

    /// Apply a multiplicative zoom about a local x. Only the project's left
    /// boundary can displace the anchor. Limits: 1 point/bar to 4 frames/point.
    pub fn zoom_at(&mut self, x: f64, factor: f64, bpm: f64, rate: u32) {
        let min = 1.0 / BAR as f64;
        let max = frames_per_tick(bpm, rate) / 4.0;
        if !(factor > 0.0 && max >= min && max.is_finite()) {
            return;
        }
        let anchor = self.tick_at(x);
        self.px_per_tick = (self.px_per_tick * factor).clamp(min, max);
        self.left_tick = (anchor - x / self.px_per_tick).max(0.0);
    }

    /// Cover partial ticks at both edges. Clip endpoints are integral.
    pub fn visible_ticks(&self) -> Range<i64> {
        if self.width <= 0.0 || self.px_per_tick <= 0.0 {
            return 0..0;
        }
        self.left_tick.floor() as i64..self.tick_at(self.width).ceil() as i64
    }

    /// May extend beyond the last document track; intersect with the track
    /// count when drawing headers. The index handles this automatically.
    pub fn visible_tracks(&self) -> Range<usize> {
        if self.height <= 0.0 || self.track_height <= 0.0 {
            return 0..0;
        }
        let first = (self.scroll_y / self.track_height).floor();
        let end = ((self.scroll_y + self.height) / self.track_height).ceil();
        first as usize..end as usize
    }

    /// Ruler ticks anchored at project zero. Thin the display grid independently
    /// of editing snap, doubling the stride from sixteenths as needed.
    pub fn grid_ticks(&self, min_spacing: f64) -> impl Iterator<Item = i64> {
        let mut step = BEAT / 4;
        while step as f64 * self.px_per_tick < min_spacing {
            let Some(next) = step.checked_mul(2) else {
                break;
            };
            step = next;
        }
        let first = (self.left_tick.max(0.0) / step as f64).ceil() as i64;
        let end = self.visible_ticks().end;
        std::iter::successors(first.checked_mul(step), move |t| t.checked_add(step))
            .take_while(move |&t| t < end)
    }
}

/// Track and clip are indices in the snapshot, not persistent IDs. Half-open
/// `[start, end)` in project ticks. Empty or reversed spans are discarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipSpan {
    pub track: usize,
    pub clip: usize,
    pub start: i64,
    pub end: i64,
}

/// Clipped lane rectangle. Use `view.x_at(span.start)` for the original
/// origin of clip-relative content, never the cropped `x0`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibleClip {
    pub span: ClipSpan,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// Implicit balanced tree over painter order: the midpoint of each slice
/// stores its time bounds. Its first and last elements bound its track range.
/// A long clip can't hide earlier overlaps or force scanning the entire prefix.
#[derive(Debug)]
struct Node {
    span: ClipSpan,
    min_start: i64,
    max_end: i64,
}

#[derive(Debug, Default)]
pub struct ClipIndex {
    nodes: Vec<Node>,
    edges: Vec<i64>,
}

impl ClipIndex {
    pub fn new(spans: impl IntoIterator<Item = ClipSpan>) -> Self {
        let mut nodes: Vec<_> = spans
            .into_iter()
            .map(|span| Node {
                span,
                min_start: span.start,
                max_end: span.end,
            })
            .collect();
        nodes.retain(|n| n.span.start < n.span.end);
        // Stable for equal starts: the last clip in document order wins.
        nodes.sort_by_key(|n| (n.span.track, n.span.start));
        Self::build(&mut nodes);
        // Painter order is track-major. Keep the exact musical stops in
        // timeline order so a held key never scans the entire session.
        let mut edges: Vec<_> = nodes
            .iter()
            .flat_map(|n| [n.span.start, n.span.end])
            .collect();
        edges.sort_unstable();
        edges.dedup();
        Self { nodes, edges }
    }

    /// Strict predecessor or successor across all lanes. Several clip
    /// boundaries at the same tick form a single transport stop.
    pub fn adjacent_edge(&self, from: i64, forward: bool) -> Option<i64> {
        let index = if forward {
            self.edges.partition_point(|&tick| tick <= from)
        } else {
            self.edges
                .partition_point(|&tick| tick < from)
                .checked_sub(1)?
        };
        self.edges.get(index).copied()
    }

    fn build(nodes: &mut [Node]) {
        if nodes.len() < 2 {
            return;
        }
        let (left, rest) = nodes.split_at_mut(nodes.len() / 2);
        let (root, right) = rest.split_first_mut().unwrap();
        for child in [left, right] {
            Self::build(child);
            if let Some(n) = child.get(child.len() / 2) {
                root.min_start = root.min_start.min(n.min_start);
                root.max_end = root.max_end.max(n.max_end);
            }
        }
    }

    /// Visit intersections in painter order without allocating. Returns the
    /// number of nonempty subtrees examined (including pruned roots).
    pub fn query(
        &self,
        tracks: Range<usize>,
        ticks: Range<i64>,
        mut visit: impl FnMut(ClipSpan),
    ) -> usize {
        fn walk(
            nodes: &[Node],
            tracks: &Range<usize>,
            ticks: &Range<i64>,
            visit: &mut impl FnMut(ClipSpan),
        ) -> usize {
            if nodes.is_empty() {
                return 0;
            }
            let mid = nodes.len() / 2;
            let root = &nodes[mid];
            if nodes[0].span.track >= tracks.end
                || nodes[nodes.len() - 1].span.track < tracks.start
                || root.min_start >= ticks.end
                || root.max_end <= ticks.start
            {
                return 1;
            }
            let left = walk(&nodes[..mid], tracks, ticks, visit);
            let s = root.span;
            if tracks.contains(&s.track) && s.start < ticks.end && s.end > ticks.start {
                visit(s);
            }
            1 + left + walk(&nodes[mid + 1..], tracks, ticks, visit)
        }
        if tracks.is_empty() || ticks.is_empty() {
            return 0;
        }
        walk(&self.nodes, &tracks, &ticks, &mut visit)
    }

    /// Same counter as `query`, with local, cropped geometry for each hit.
    pub fn visible(&self, view: &Viewport, mut visit: impl FnMut(VisibleClip)) -> usize {
        self.query(view.visible_tracks(), view.visible_ticks(), |span| {
            let top = view.y_at(span.track);
            visit(VisibleClip {
                span,
                x0: view.x_at(span.start).max(0.0),
                x1: view.x_at(span.end).min(view.width),
                y0: top.max(0.0),
                y1: (top + view.track_height).min(view.height),
            });
        })
    }

    /// Topmost clip under an unsnapped local point, excluding right/bottom edges.
    pub fn hit(&self, view: &Viewport, x: f64, y: f64) -> Option<ClipSpan> {
        if !(0.0..view.width).contains(&x)
            || !(0.0..view.height).contains(&y)
            || view.track_height <= 0.0
            || view.px_per_tick <= 0.0
            || y + view.scroll_y < 0.0
        {
            return None;
        }
        let track = ((y + view.scroll_y) / view.track_height).floor() as usize;
        let tick = view.tick_at(x).floor() as i64;
        let mut hit = None;
        self.query(
            track..track.checked_add(1)?,
            tick..tick.checked_add(1)?,
            |s| hit = Some(s),
        );
        hit
    }
}

/// One clip's mapping into a native-rate media file. `frames` is the total
/// file length, not the clip duration. All reads are absolute bin indices.
#[derive(Clone, Copy, Debug)]
pub struct Waveform {
    pub source_offset: u64,
    pub frames: u64,
    pub frames_per_tick: f64,
}

impl Waveform {
    /// Pass to PeakPyramid::level_for_samples_per_pixel before `columns`.
    pub fn frames_per_pixel(&self, view: &Viewport, scale: f64) -> f64 {
        self.frames_per_tick / (view.px_per_tick * scale)
    }

    /// Emit `(local_device_pixel_x, min, max)` for each covered column with
    /// data. `scale` is device pixels per point. Supply a peak level's actual
    /// bin width and min/max accessor, or width 1 and `(sample, sample)` for
    /// raw detail. Includes all intersecting bins, even at the coarsest level.
    pub fn columns(
        &self,
        view: &Viewport,
        clip: VisibleClip,
        scale: f64,
        frames_per_bin: u64,
        mut read: impl FnMut(usize) -> Option<(f32, f32)>,
        mut emit: impl FnMut(u32, f32, f32),
    ) {
        let spp = self.frames_per_pixel(view, scale);
        if !(spp > 0.0 && spp.is_finite() && scale > 0.0 && frames_per_bin > 0)
            || self.source_offset >= self.frames
        {
            return;
        }
        let left = clip.x0 * scale;
        let right = clip.x1 * scale;
        let origin = view.x_at(clip.span.start) * scale;
        let frame = |x: f64| {
            let f = self.source_offset as f64 + (x - origin) * spp;
            // Undo roundoff at whole-frame edges (e.g. 3 * 0.1 * 250).
            // Otherwise a transient just outside a trim can leak in.
            let nearest = f.round();
            if (nearest - f).abs() <= f.abs() * (4.0 * f64::EPSILON) {
                nearest
            } else {
                f
            }
        };
        for x in left.floor() as u32..right.ceil() as u32 {
            // Evaluate both ends absolutely, not by adding spp repeatedly.
            let start = frame(f64::from(x).max(left)).floor() as u64;
            if start >= self.frames {
                break;
            }
            let end = (frame((f64::from(x) + 1.0).min(right)).ceil() as u64).min(self.frames);
            let mut lo = f32::INFINITY;
            let mut hi = f32::NEG_INFINITY;
            for bin in start / frames_per_bin..end.div_ceil(frames_per_bin) {
                if let Ok(index) = usize::try_from(bin)
                    && let Some((a, b)) = read(index)
                    && a.is_finite()
                    && b.is_finite()
                    && a <= b
                {
                    lo = lo.min(a);
                    hi = hi.max(b);
                }
            }
            if lo <= hi {
                emit(x, lo, hi);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Viewport {
        Viewport {
            left_tick: 0.0,
            px_per_tick: 1.0,
            width: 100.0,
            height: 64.0,
            track_height: 32.0,
            scroll_y: 0.0,
        }
    }

    fn span(track: usize, clip: usize, start: i64, end: i64) -> ClipSpan {
        ClipSpan {
            track,
            clip,
            start,
            end,
        }
    }

    #[test]
    fn adjacent_edge_handles_nested_clips_ties_and_unrepresentable_screen_ticks() {
        let start = 1_i64 << 27;
        let index = ClipIndex::new([
            span(1, 0, start, start + 100),
            span(0, 1, start + 1, start + 2),
            span(0, 2, start + 2, start + 4),
            span(2, 1, start + 3, start + 3),
            span(3, 0, start + 4, i64::MAX),
        ]);
        assert_eq!(index.adjacent_edge(start, false), None);
        assert_eq!(index.adjacent_edge(start, true), Some(start + 1));
        assert_eq!(index.adjacent_edge(start + 2, true), Some(start + 4));
        assert_eq!(index.adjacent_edge(start + 3, false), Some(start + 2));
        assert_eq!(index.adjacent_edge(i64::MAX, false), Some(start + 100));
        assert_eq!(index.adjacent_edge(i64::MAX, true), None);
        assert_eq!(ClipIndex::default().adjacent_edge(0, true), None);
    }

    #[test]
    fn snap_and_zoom_use_project_units() {
        assert_eq!(Grid::Bar.snap(1920.0), 3840);
        assert_eq!(Grid::Beat.snap(1000.0), 960);
        assert_eq!(Grid::Sixteenth.snap(-120.0), -240);
        assert_eq!(Grid::Off.snap(1000.5), 1001);
        assert_eq!(frames_per_tick(120.0, 48_000), 25.0);
        let mut v = view();
        v.left_tick = 1000.5;
        v.zoom_at(20.0, 100.0, 120.0, 48_000);
        assert_eq!(v.px_per_tick, 6.25);
        assert_eq!(v.tick_at(20.0), 1020.5);
        v.zoom_at(20.0, 0.00001, 120.0, 48_000);
        assert_eq!(v.x_at(3840), 1.0);
        assert_eq!(v.left_tick, 0.0);
        assert_eq!(v.grid_ticks(16.0).count(), 7);
        v.left_tick = 240.5;
        v.px_per_tick = 0.125;
        assert_eq!(v.grid_ticks(30.0).collect::<Vec<_>>(), [480, 720, 960]);
    }

    #[test]
    fn cropped_geometry_and_topmost_hit_follow_the_same_half_open_edges() {
        let v = Viewport {
            left_tick: 15.25,
            scroll_y: 16.0,
            ..view()
        };
        let outer = span(0, 0, 0, 300);
        let a = span(0, 7, 20, 50);
        let b = span(0, 3, 20, 40);
        let bottom = span(2, 1, 115, 130);
        let index = ClipIndex::new([bottom, a, outer, b, span(3, 0, 0, 100), span(0, 1, 10, 15)]);
        let mut clips = Vec::new();
        index.visible(&v, |c| clips.push(c));
        assert_eq!(
            clips.iter().map(|c| c.span).collect::<Vec<_>>(),
            [outer, a, b, bottom]
        );
        assert_eq!(
            clips[0],
            VisibleClip {
                span: outer,
                x0: 0.0,
                x1: 100.0,
                y0: 0.0,
                y1: 16.0
            }
        );
        assert_eq!(
            clips[3],
            VisibleClip {
                span: bottom,
                x0: 99.75,
                x1: 100.0,
                y0: 48.0,
                y1: 64.0
            }
        );
        assert_eq!(index.hit(&v, 4.75, 0.0), Some(b));
        assert_eq!(index.hit(&v, 24.75, 0.0), Some(a));
        assert_eq!(index.hit(&v, 34.75, 0.0), Some(outer));
        assert_eq!(index.hit(&v, 4.75, 16.0), None);
        assert_eq!(index.hit(&v, 100.0, 0.0), None);
        assert_eq!(index.hit(&v, 99.75, 64.0), None);
        assert_eq!(
            index.visible(&Viewport { width: 0.0, ..v }, |_| panic!()),
            0
        );
    }

    #[test]
    fn sparse_10k_with_one_long_overlap_prunes_both_axes() {
        for vertical in [false, true] {
            let index = ClipIndex::new((0..10_000).map(|i| {
                let (track, t) = if vertical {
                    (i, 0)
                } else {
                    (0, i as i64 * 100)
                };
                span(track, i, t, if i == 0 { 1_000_000 } else { t + 64 })
            }));
            for i in [1, 3509, 5000, 9999] {
                let (row, t) = if vertical {
                    (i, 0)
                } else {
                    (0, i as i64 * 100)
                };
                let mut hits = Vec::new();
                let visited = index.query(row..row + 1, t..t + 64, |c| hits.push(c.clip));
                assert!(visited <= 56, "visited {visited} nodes");
                assert_eq!(hits, if vertical { vec![i] } else { vec![0, i] });
            }
        }
    }

    #[test]
    fn mixed_overlaps_match_exhaustive_scan() {
        let mut seed = 589_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as usize
        };
        let mut spans: Vec<_> = (0..10_000)
            .map(|i| {
                let t = (next() % 600) as i64;
                span(next() % 97, i, t, t + (next() % 250) as i64 - 2)
            })
            .collect();
        let index = ClipIndex::new(spans.iter().copied());
        spans.sort_by_key(|s| (s.track, s.start));
        for _ in 0..256 {
            let row = next() % 100;
            let end = row + next() % 20;
            let t = (next() % 850) as i64;
            let u = t + (next() % 50) as i64;
            let expected: Vec<_> = spans
                .iter()
                .copied()
                .filter(|s| (row..end).contains(&s.track) && t.max(s.start) < u.min(s.end))
                .collect();
            let mut actual = Vec::new();
            index.query(row..end, t..u, |c| actual.push(c));
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn raw_columns_crop_both_edges_and_respect_offset_and_scale() {
        let v = Viewport {
            left_tick: 0.75,
            width: 2.0,
            ..view()
        };
        let wave = Waveform {
            source_offset: 10,
            frames: 100,
            frames_per_tick: 8.0,
        };
        let mut columns = Vec::new();
        ClipIndex::new([span(0, 0, 1, 2)]).visible(&v, |c| {
            wave.columns(
                &v,
                c,
                2.0,
                1,
                |i| Some((i as f32, i as f32)),
                |x, a, b| columns.push((x, a, b)),
            );
        });
        assert_eq!(columns, [(0, 10., 11.), (1, 12., 15.), (2, 16., 17.)]);
    }

    #[test]
    fn peak_columns_skip_offscreen_bins_and_preserve_impulses_to_eof() {
        let v = Viewport {
            left_tick: 100.0,
            ..view()
        };
        let wave = Waveform {
            source_offset: 64,
            frames: 64 * 608 + 1,
            frames_per_tick: 384.0,
        };
        let mut columns = Vec::new();
        let mut reads = Vec::new();
        ClipIndex::new([span(0, 0, 0, 1000)]).visible(&v, |c| {
            wave.columns(
                &v,
                c,
                1.0,
                64,
                |i| {
                    reads.push(i);
                    match i {
                        601 => Some((f32::NAN, 1.0)),
                        602 => Some((-0.8, 0.1)),
                        606 => Some((0.0, 1.0)),
                        608 => Some((-1.0, 0.0)),
                        _ => None,
                    }
                },
                |x, a, b| columns.push((x, a, b)),
            );
        });
        assert_eq!(reads, [601, 602, 603, 604, 605, 606, 607, 608]);
        assert_eq!(columns, [(0, -0.8, 1.0), (1, -1.0, 0.0)]);
    }

    #[test]
    fn subpixel_clip_does_not_read_past_trim() {
        let v = Viewport {
            px_per_tick: 0.1,
            ..view()
        };
        let wave = Waveform {
            source_offset: 0,
            frames: 96,
            frames_per_tick: 25.0,
        };
        let mut reads = Vec::new();
        ClipIndex::new([span(0, 0, 0, 3)]).visible(&v, |c| {
            wave.columns(
                &v,
                c,
                1.0,
                1,
                |i| {
                    reads.push(i);
                    None
                },
                |_, _, _| panic!(),
            );
        });
        assert_eq!(reads, (0..75).collect::<Vec<_>>());
    }

    #[test]
    #[ignore = "optimized CPU diagnostic; --ignored --nocapture"]
    fn benchmark() {
        use std::hint::black_box;
        use std::time::Instant;

        fn measure<T>(name: &str, mut f: impl FnMut(usize) -> T) {
            let mut ns = Vec::with_capacity(1000);
            for i in 0..1100 {
                let now = Instant::now();
                let value = black_box(f(black_box(i)));
                let elapsed = now.elapsed().as_nanos();
                drop(value);
                if i >= 100 {
                    ns.push(elapsed);
                }
            }
            ns.sort_unstable();
            println!("{name}: p50={} p95={} ns", ns[499], ns[949]);
        }

        let spans: Vec<_> = (0..10_000)
            .map(|i| {
                let t = (i % 100) as i64 * BAR;
                span(i / 100, i % 100, t, t + BAR)
            })
            .collect();
        let build = || ClipIndex::new(black_box(&spans).iter().copied());
        measure("build 100x100", |_| build());
        let index = build();
        let pan = |i: usize| Viewport {
            left_tick: ((i * 7919) % (92 * 3840)) as f64,
            width: 1920.0,
            height: 720.0,
            px_per_tick: 0.0625,
            track_height: 60.0,
            scroll_y: ((i % 89) * 60) as f64,
        };
        measure("scan count", |i| {
            let v = pan(i);
            let (rows, ticks) = (v.visible_tracks(), v.visible_ticks());
            spans
                .iter()
                .filter(|s| rows.contains(&s.track) && s.end > ticks.start && s.start < ticks.end)
                .count()
        });
        measure("index + rectangles", |i| {
            index.visible(&pan(i), |c| {
                black_box(c);
            })
        });
        let dense = ClipIndex::new((0..10_000).map(|i| span(0, i, 0, 384_000)));
        measure("all 10k overlapping", |i| {
            dense.visible(
                &Viewport {
                    scroll_y: 0.0,
                    ..pan(i)
                },
                |c| {
                    black_box(c);
                },
            )
        });

        // Ten minutes at 48 kHz, 120 bpm, 2,560 device pixels, one channel.
        let v = Viewport {
            width: 2560.0,
            px_per_tick: 1.0 / 450.0,
            ..view()
        };
        let wave = Waveform {
            source_offset: 0,
            frames: 28_800_000,
            frames_per_tick: 25.0,
        };
        let bins = vec![(-0.7, 0.6); 28_800_000_usize.div_ceil(8192)];
        let audio = ClipIndex::new([span(0, 0, 0, 1_152_000)]);
        measure("10min peak columns", |_| {
            let peaks = black_box(&bins);
            audio.visible(&v, |c| {
                wave.columns(
                    &v,
                    c,
                    1.0,
                    8192,
                    |i| peaks.get(i).copied(),
                    |x, a, b| {
                        black_box((x, a, b));
                    },
                )
            })
        });
    }
}
