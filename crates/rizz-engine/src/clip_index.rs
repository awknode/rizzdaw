//! Conservative bounds over the final, immutable schedule. The renderer
//! still clips every candidate to the segment before reading its source.

use std::ops::Range;

use crate::plan::ClipSched;

const LEAF: usize = 16;

/// Per-track decision made at plan preparation time. Only `Indexed` walks
/// the tree; all other variants use the direct scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipLookup {
    /// Default: no index requested.
    #[default]
    Scan,
    /// Too few clips to justify tree traversal.
    Small,
    /// All clips overlap at a common sample.
    Dense,
    /// The schedule violated the index's ordering or interval invariants.
    InvalidSchedule,
    /// The control thread could not reserve the node array.
    Capacity,
    /// An immutable index was prepared.
    Indexed,
}

struct Node {
    min_start: i64,
    max_end: i64,
    // Index after this complete subtree in pre-order. For a leaf this is
    // just the next node and `first` begins a chunk of up to LEAF clips.
    skip: usize,
    first: usize,
}

#[derive(Default)]
pub(crate) struct ClipIndex {
    pub(crate) lookup: ClipLookup,
    nodes: Vec<Node>,
}

impl ClipIndex {
    pub(crate) fn build(clips: &[ClipSched]) -> Self {
        let scan = |lookup| Self {
            lookup,
            nodes: Vec::new(),
        };
        if clips.len() <= 64 {
            return scan(ClipLookup::Small);
        }
        let mut last_start = i64::MIN;
        let mut min_end = i64::MAX;
        for c in clips {
            let Some(end) = c.start.checked_add(c.len) else {
                return scan(ClipLookup::InvalidSchedule);
            };
            if c.start < last_start || c.len <= 0 {
                return scan(ClipLookup::InvalidSchedule);
            }
            last_start = c.start;
            min_end = min_end.min(end);
        }
        if min_end > last_start {
            return scan(ClipLookup::Dense);
        }
        Self::tree(clips)
    }

    fn tree(clips: &[ClipSched]) -> Self {
        let mut nodes = Vec::new();
        let leaves = clips.len().div_ceil(LEAF);
        if nodes.try_reserve_exact(2 * leaves - 1).is_err() {
            return Self {
                lookup: ClipLookup::Capacity,
                nodes,
            };
        }
        Self::append(&mut nodes, clips, 0);
        Self {
            lookup: ClipLookup::Indexed,
            nodes,
        }
    }

    // Only the builder recurses. Halving the leaf count bounds depth by
    // ceil(log2(leaves)) + 1, even when every start time is the same.
    fn append(nodes: &mut Vec<Node>, clips: &[ClipSched], first: usize) -> i64 {
        let i = nodes.len();
        nodes.push(Node {
            min_start: clips[0].start,
            max_end: 0,
            skip: 0,
            first,
        });
        let end = if clips.len() <= LEAF {
            clips.iter().map(|c| c.start + c.len).max().unwrap()
        } else {
            let split = (clips.len().div_ceil(LEAF) / 2) * LEAF;
            let left = Self::append(nodes, &clips[..split], first);
            let right = Self::append(nodes, &clips[split..], first + split);
            left.max(right)
        };
        nodes[i].max_end = end;
        nodes[i].skip = nodes.len();
        end
    }

    /// Forward-only walk: no stack or cursor carried across segments. Returns
    /// node visits for tests (dead when the renderer discards the result).
    #[inline]
    pub(crate) fn visit(
        &self,
        clips: &[ClipSched],
        segment: &Range<i64>,
        mut check: impl FnMut(&ClipSched),
    ) -> usize {
        if self.nodes.is_empty() {
            clips.iter().for_each(check);
            return 0;
        }
        let mut i = 0;
        let mut visited = 0;
        while let Some(node) = self.nodes.get(i) {
            visited += 1;
            if node.min_start >= segment.end || node.max_end <= segment.start {
                i = node.skip;
                continue;
            }
            i += 1;
            if i == node.skip {
                clips
                    .iter()
                    .skip(node.first)
                    .take(LEAF)
                    .for_each(&mut check);
            }
        }
        visited
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipIndex, ClipLookup};
    use std::ops::Range;
    use std::sync::Arc;

    use crate::plan::{ClipSched, ClipSource};
    use crate::{MediaBuffer, VecMediaBuffer};
    use rizz_core::{ClipId, FadeShape};

    fn schedule(spans: impl Iterator<Item = Range<i64>>) -> Vec<ClipSched> {
        let source: Arc<dyn MediaBuffer> = Arc::new(VecMediaBuffer::new(vec![vec![0.0]]));
        spans
            .map(|s| ClipSched {
                id: ClipId::new(),
                start: s.start,
                len: s.end - s.start,
                src: 0,
                gain: 1.0,
                crossfade: 0,
                fade_in: 0,
                fade_out: 0,
                shape: FadeShape::Linear,
                source: ClipSource::Media(source.clone()),
            })
            .collect()
    }

    #[test]
    fn sparse_one_hit_budget() {
        let clips = schedule((0..10_000).map(|i| i * 512..i * 512 + 256));
        let index = ClipIndex::build(&clips);
        assert_eq!(index.lookup, ClipLookup::Indexed);
        for i in [0, 379, 4999, 5000, 9999] {
            let start = clips[i].start;
            let mut checks = 0;
            let mut hits = Vec::new();
            index.visit(&clips, &(start..start + 256), |c| {
                checks += 1;
                if c.start < start + 256 && c.start + c.len > start {
                    hits.push(c.id);
                }
            });
            assert_eq!(hits, [clips[i].id]);
            assert!(checks <= 64, "{checks} exact checks for a single hit");
        }
    }

    fn compare(clips: &[ClipSched], index: &ClipIndex, segment: Range<i64>) {
        let expected: Vec<_> = clips
            .iter()
            .filter(|c| c.start < segment.end && c.start + c.len > segment.start)
            .map(|c| c.id)
            .collect();
        let mut actual = Vec::new();
        index.visit(clips, &segment, |c| {
            if c.start.max(segment.start) < (c.start + c.len).min(segment.end) {
                actual.push(c.id);
            }
        });
        assert_eq!(actual, expected, "{segment:?}");
    }

    #[test]
    fn nesting_boundaries_and_equal_starts_keep_schedule_order() {
        let hour = 3600 * 48_000;
        let clips = schedule(
            std::iter::once(0..hour).chain((0..10_000).map(|i| i * 16000..i * 16000 + 256)),
        );
        let index = ClipIndex::build(&clips);
        assert_eq!(index.lookup, ClipLookup::Indexed);
        for start in [-256, 0, 256, 80_000_000, 159_984_001, hour - 1, hour] {
            compare(&clips, &index, start..start + 256);
        }
        let mut seed = 180_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            i64::from(seed)
        };
        let clips = schedule((0..2049).map(|i| {
            let start = (i / 5) * 128;
            start..start + 1 + next() % 2000
        }));
        let index = ClipIndex::build(&clips);
        assert_eq!(index.lookup, ClipLookup::Indexed);
        for _ in 0..2000 {
            let a = next() % 56_000;
            compare(&clips, &index, a..a + 1 + next() % 4096);
        }
    }

    #[test]
    fn invalid_index_inputs_do_not_prune_candidates() {
        let mut clips = schedule((0..128).map(|i| i..i + 1));
        clips.swap(1, 112);
        let index = ClipIndex::build(&clips);
        assert_eq!(index.lookup, ClipLookup::InvalidSchedule);
        compare(&clips, &index, 1..2);
        clips.swap(1, 112);
        clips[127].start = i64::MAX;
        assert_eq!(ClipIndex::build(&clips).lookup, ClipLookup::InvalidSchedule);
        clips[127].len = 0;
        assert_eq!(ClipIndex::build(&clips).lookup, ClipLookup::InvalidSchedule);
    }

    // Diagnostic only: production traversal + exact check, excluding sample DSP.
    #[test]
    #[ignore = "run in release with --ignored --nocapture"]
    fn lookup_benchmark() {
        use std::hint::black_box;
        use std::time::Instant;

        for (case, count) in [
            ("small", 32),
            ("sparse", 10_000),
            ("dense", 10_000),
            ("nested", 10_000),
        ] {
            let clips = schedule((0..count).map(|i| match case {
                "dense" => 0..512 * count,
                "nested" if i == 0 => 0..3600 * 48_000,
                _ => i * 512..i * 512 + 256,
            }));
            let scan = ClipIndex::default();
            let selected = ClipIndex::build(&clips);
            let forced = ClipIndex::tree(&clips);
            let mut paths = vec![("scan", &scan), ("selected", &selected)];
            if selected.lookup != ClipLookup::Indexed {
                paths.push(("forced", &forced));
            }
            println!(
                "{case} {:?} index_header={} selected_bytes={} forced_bytes={}",
                selected.lookup,
                size_of::<ClipIndex>(),
                selected.nodes.capacity() * size_of::<super::Node>(),
                forced.nodes.capacity() * size_of::<super::Node>()
            );
            for run in 0..5 {
                if run > 0 {
                    paths.reverse();
                }
                let now = Instant::now();
                let fresh = ClipIndex::build(black_box(&clips));
                let build_ns = now.elapsed().as_nanos();
                black_box(fresh);
                println!("run={run} build_ns={build_ns}");
                for &(name, index) in &paths {
                    let mut times = Vec::with_capacity(2048);
                    let mut totals = [0; 3];
                    for i in 0..2304 {
                        let a = ((i * 7919 + 180) % count) * 512;
                        let q = black_box(a..a + 256);
                        let mut checks = 0;
                        let mut hits = 0;
                        let now = Instant::now();
                        let nodes = index.visit(&clips, &q, |c| {
                            checks += 1;
                            hits +=
                                usize::from(c.start.max(q.start) < (c.start + c.len).min(q.end));
                        });
                        black_box((checks, hits, nodes));
                        let ns = now.elapsed().as_nanos();
                        if i >= 256 {
                            times.push(ns);
                            totals[0] += nodes;
                            totals[1] += checks;
                            totals[2] += hits;
                        }
                    }
                    times.sort_unstable();
                    println!(
                        "{name} nodes/checks/hits={totals:?} p50/p99_ns={}/{}",
                        times[1023], times[2027]
                    );
                }
            }
        }
    }
}
