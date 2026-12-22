//! Data for sample-backed editors. Build once on the source worker; keep the
//! index with that immutable region, not with a view, zoom level or voice.
//! Project media already has `rizz_media::PeakPyramid`. Here the input is
//! `GrainSource::read_stereo`'s cropped, interleaved LR, with exact f32 edges
//! even inside a 64-frame bin. No second PCM copy or file cache is needed.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Matches the granular worker's admitted region, in stereo frames.
pub const MAX_REGION_FRAMES: usize = 1_440_000;
pub const MAX_COLUMNS: usize = 4096;
const BIN: usize = 64;

/// Per-channel (minimum, maximum), without clipping or mono cancellation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoPeak {
    pub left: (f32, f32),
    pub right: (f32, f32),
}

impl StereoPeak {
    const EMPTY: Self = Self {
        left: (f32::INFINITY, f32::NEG_INFINITY),
        right: (f32::INFINITY, f32::NEG_INFINITY),
    };

    fn merge(self, other: Self) -> Self {
        Self {
            left: union(self.left, other.left),
            right: union(self.right, other.right),
        }
    }

    /// For consumers with only one waveform lane.
    pub fn combined(self) -> (f32, f32) {
        union(self.left, self.right)
    }

    fn scan(samples: &[f32]) -> Self {
        let mut peak = Self::EMPTY;
        for lr in samples.chunks_exact(2) {
            peak.left = union(peak.left, (lr[0], lr[0]));
            peak.right = union(peak.right, (lr[1], lr[1]));
        }
        peak
    }
}

fn union(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (a.0.min(b.0), a.1.max(b.1))
}

/// Flat binary pyramid. The root is at 1, leaves start halfway through.
/// At most 65,536 stereo peaks (1 MiB) in addition to the original PCM.
/// Use `Arc<[f32]>` to share the source, or move in a `Vec<f32>` directly.
pub struct StereoPeaks<P = Arc<[f32]>> {
    pcm: P,
    tree: Vec<StereoPeak>,
}

impl<P: AsRef<[f32]>> StereoPeaks<P> {
    /// Worker only. `pcm` must always expose the same immutable LR slice.
    /// Reject malformed, non-finite or oversized sources before indexing.
    pub fn build(pcm: P) -> Option<Self> {
        let samples = pcm.as_ref();
        if samples.is_empty()
            || samples.len() > 2 * MAX_REGION_FRAMES
            || !samples.len().is_multiple_of(2)
            || !samples.iter().all(|x| x.is_finite())
        {
            return None;
        }
        let leaves = samples.len().div_ceil(2 * BIN).next_power_of_two();
        let mut tree = vec![StereoPeak::EMPTY; 2 * leaves];
        for (leaf, chunk) in tree[leaves..].iter_mut().zip(samples.chunks(2 * BIN)) {
            *leaf = StereoPeak::scan(chunk);
        }
        for i in (1..leaves).rev() {
            tree[i] = tree[2 * i].merge(tree[2 * i + 1]);
        }
        Some(Self { pcm, tree })
    }

    pub fn frames(&self) -> usize {
        self.pcm.as_ref().len() / 2
    }

    /// Partition a half-open source-frame view into non-overlapping columns.
    /// Clipped to the source, MAX_COLUMNS and one column per frame. Empty or
    /// reversed views and zero width yield nothing. No output allocation.
    pub fn columns(
        &self,
        view: Range<usize>,
        width: usize,
    ) -> impl ExactSizeIterator<Item = StereoPeak> + '_ {
        let span = view.end.min(self.frames()).saturating_sub(view.start);
        let count = width.min(MAX_COLUMNS).min(span);
        (0..count).map(move |i| {
            // Widen before multiplying, including on 32-bit targets.
            let edge = |x: usize| view.start + (x as u64 * span as u64 / count as u64) as usize;
            self.peak(edge(i)..edge(i + 1))
        })
    }

    fn peak(&self, view: Range<usize>) -> StereoPeak {
        let pcm = self.pcm.as_ref();
        let scan = |a, b| StereoPeak::scan(&pcm[2 * a..2 * b]);
        let first = view.start.div_ceil(BIN);
        let end = view.end / BIN;
        if first >= end {
            return scan(view.start, view.end);
        }

        // Only the two partial bins need PCM. Peel off unmatched children
        // at each level and advance the remaining full pairs to their parent.
        let mut peak = scan(view.start, first * BIN).merge(scan(end * BIN, view.end));
        let leaves = self.tree.len() / 2;
        let (mut a, mut b) = (leaves + first, leaves + end);
        while a < b {
            if a % 2 == 1 {
                peak = peak.merge(self.tree[a]);
                a += 1;
            }
            if b % 2 == 1 {
                b -= 1;
                peak = peak.merge(self.tree[b]);
            }
            a /= 2;
            b /= 2;
        }
        peak
    }
}

/// Check before requesting a snapshot from the coordinator's existing poll.
/// Hidden calls cost no permits. Late ticks never accumulate a backlog.
#[derive(Debug)]
pub struct SnapshotGate {
    interval: Duration,
    last: Option<Instant>,
}

impl Default for SnapshotGate {
    fn default() -> Self {
        Self::new(30)
    }
}

impl SnapshotGate {
    /// The UI snapshot budget is 1–60 Hz (default 30 Hz).
    pub fn new(hz: u32) -> Self {
        Self {
            interval: Duration::from_nanos(1_000_000_000u64.div_ceil(hz.clamp(1, 60).into())),
            last: None,
        }
    }

    pub fn admit(&mut self, visible: bool, now: Instant) -> bool {
        if !visible
            || self
                .last
                .is_some_and(|t| now.saturating_duration_since(t) < self.interval)
        {
            return false;
        }
        self.last = Some(now);
        true
    }
}

pub const MAX_GRAINS_PER_VOICE: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grain {
    /// Relative to the entire immutable region, independent of view zoom.
    pub normalized_position: f32,
    pub normalized_age: f32,
    pub envelope: f32,
}

/// Latest F15 snapshot for **one** voice. No history, allocation or polling.
#[derive(Debug)]
pub struct GrainSnapshot {
    grains: [Grain; MAX_GRAINS_PER_VOICE],
    len: usize,
}

impl Default for GrainSnapshot {
    fn default() -> Self {
        Self {
            grains: [Grain::default(); MAX_GRAINS_PER_VOICE],
            len: 0,
        }
    }
}

impl GrainSnapshot {
    /// Replace, preserving source order. Inspect only the first 64 triples,
    /// dropping invalid entries rather than moving them onto a source edge.
    /// Pass `&[]` on voice retirement or source replacement.
    pub fn ingest(&mut self, triples: &[[f32; 3]]) -> &[Grain] {
        self.len = 0;
        for &[normalized_position, normalized_age, envelope] in
            triples.iter().take(MAX_GRAINS_PER_VOICE)
        {
            if (0.0..1.0).contains(&normalized_position)
                && (0.0..=1.0).contains(&normalized_age)
                && (0.0..=1.0).contains(&envelope)
            {
                self.grains[self.len] = Grain {
                    normalized_position,
                    normalized_age,
                    envelope,
                };
                self.len += 1;
            }
        }
        self.as_slice()
    }

    pub fn as_slice(&self) -> &[Grain] {
        &self.grains[..self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_transients_survive_decimation_without_leaking_over_zoom_edges() {
        let mut lr = vec![0.0; 2 * 1027];
        lr[2 * 62] = 9.0;
        lr[2 * 63 + 1] = -0.75;
        lr[2 * 511] = 1.25;
        lr[2 * 511 + 1] = -1.25;
        lr[2 * 1025] = -0.5;
        lr[2 * 1026 + 1] = 2.0;
        let source: Arc<[f32]> = lr.into();
        let index = StereoPeaks::build(source.clone()).unwrap();
        assert_eq!(Arc::strong_count(&source), 2);
        assert_eq!(index.frames(), 1027);
        let peak = index.columns(63..1026, 1).next().unwrap();
        assert_eq!(peak.left, (-0.5, 1.25));
        assert_eq!(peak.right, (-1.25, 0.0));
        assert_eq!(peak.combined(), (-1.25, 1.25));
        assert_eq!(
            index.columns(63..64, 100).next().unwrap().right,
            (-0.75, -0.75)
        );
        let tail: Vec<_> = index
            .columns(1025..usize::MAX, 100)
            .map(StereoPeak::combined)
            .collect();
        assert_eq!(tail, [(-0.5, 0.0), (0.0, 2.0)]);
    }

    #[test]
    fn ramp_columns_cover_every_frame_once_at_different_zoom_levels() {
        let lr: Vec<_> = (1..=8301).flat_map(|i| [i as f32, -(i as f32)]).collect();
        let index = StereoPeaks::build(lr).unwrap();
        for view in [0..8192, 1..8301, 63..4097, 128..192, 127..129] {
            for width in [1, 3, 17, 63, 128, 130, 257, 4096] {
                let mut next = view.start;
                let columns = index.columns(view.clone(), width);
                let count = width.min(view.len());
                assert_eq!(columns.len(), count);
                for peak in columns {
                    let (lo, hi) = peak.left;
                    assert_eq!(lo, (next + 1) as f32);
                    assert_eq!(peak.right, (-hi, -lo));
                    let len = hi as usize - next;
                    assert!((view.len() / count..=view.len().div_ceil(count)).contains(&len));
                    next = hi as usize;
                }
                assert_eq!(next, view.end);
            }
        }
    }

    #[test]
    fn worker_and_column_budgets_are_hard_limits() {
        let mut lr = vec![0.0; 2 * 1_440_001];
        assert!(StereoPeaks::build(&lr).is_none());
        lr.truncate(2 * 1_440_000);
        lr[2 * 1_439_999] = 0.9;
        let index = StereoPeaks::build(lr).unwrap();
        assert!(index.tree.capacity() * size_of::<StereoPeak>() <= 1_048_576);
        let columns = index.columns(0..usize::MAX, usize::MAX);
        assert_eq!(columns.len(), 4096);
        assert_eq!(columns.last().unwrap().left, (0.0, 0.9));
        assert_eq!(index.columns(0..1, 0).len(), 0);
        assert_eq!(index.columns(usize::MAX..usize::MAX, 1).len(), 0);
        assert_eq!(index.columns(index.frames()..0, 1).len(), 0);
    }

    #[test]
    fn rejects_incomplete_and_nonfinite_lr() {
        assert!(StereoPeaks::build([]).is_none());
        assert!(StereoPeaks::build([0.0, 0.0, 1.0]).is_none());
        assert!(StereoPeaks::build([f32::NAN, 0.0]).is_none());
        assert!(StereoPeaks::build([0.0, f32::INFINITY]).is_none());
    }

    #[test]
    fn hidden_or_early_snapshots_do_not_consume_permits_or_allow_bursts() {
        let mut gate = SnapshotGate::default();
        let now = Instant::now();
        assert!(!gate.admit(false, now));
        assert!(gate.admit(true, now));
        assert!(!gate.admit(false, now));
        assert!(!gate.admit(true, now + Duration::from_nanos(33_333_333)));
        assert!(gate.admit(true, now + Duration::from_nanos(33_333_334)));
        let later = now + Duration::from_secs(10);
        assert!(!gate.admit(false, later));
        assert!(gate.admit(true, later));
        assert!(!gate.admit(true, later));
        assert!(!gate.admit(true, now));
        assert_eq!(SnapshotGate::new(0).interval, Duration::from_secs(1));
        assert_eq!(
            SnapshotGate::new(999).interval,
            Duration::from_nanos(16_666_667)
        );
    }

    #[test]
    fn voice_ingestion_bounds_work_and_replaces_without_stale_or_invalid_grains() {
        let mut voice = GrainSnapshot::default();
        let mut full = [[0.75, 1.0, 0.0]; 65];
        assert_eq!(voice.ingest(&full).len(), 64);
        full[0][0] = 1.0;
        assert_eq!(voice.ingest(&full).len(), 63);
        voice.ingest(&[
            [0.0, 0.0, 1.0],
            [-0.1, 0.0, 1.0],
            [0.1, f32::NAN, 0.2],
            [0.1, 1.1, 0.2],
            [0.1, 0.5, -0.1],
            [0.1, 0.5, f32::INFINITY],
            [0.999, 1.0, 0.0],
        ]);
        assert_eq!(
            voice.as_slice(),
            &[
                Grain {
                    normalized_position: 0.0,
                    normalized_age: 0.0,
                    envelope: 1.0
                },
                Grain {
                    normalized_position: 0.999,
                    normalized_age: 1.0,
                    envelope: 0.0
                },
            ]
        );
        assert!(voice.ingest(&[]).is_empty());
    }
}
