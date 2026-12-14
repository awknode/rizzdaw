#[cfg(test)]
mod tests {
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

    // Baseline: render_clips visits the entire schedule before the exact check.
    fn visit(clips: &[ClipSched], _segment: Range<i64>, mut check: impl FnMut(&ClipSched)) {
        for clip in clips {
            check(clip);
        }
    }

    #[test]
    fn sparse_one_hit_budget() {
        let clips = schedule((0..10_000).map(|i| i * 512..i * 512 + 256));
        for i in [0, 379, 4999, 5000, 9999] {
            let start = clips[i].start;
            let mut checks = 0;
            let mut hits = Vec::new();
            visit(&clips, start..start + 256, |c| {
                checks += 1;
                if c.start < start + 256 && c.start + c.len > start {
                    hits.push(c.id);
                }
            });
            assert_eq!(hits, [clips[i].id]);
            assert!(checks <= 64, "{checks} exact checks for a single hit");
        }
    }
}
