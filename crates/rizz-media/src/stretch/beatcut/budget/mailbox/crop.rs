//! Borrow a run of published prints for worker-side audition. Holding this
//! view prevents publication or rebind, without adding a second PCM owner.
use super::*;

struct Crop<'a> {
    slices: &'a [Slice],
    prints: &'a [Option<Print>],
    // Fractions and converted edges still refer to the full playback clock.
    incoming: Option<u16>,
    edges: Option<&'a [usize]>,
    reverse: bool,
    start: usize,
    frames: usize,
}

impl Mailbox<'_> {
    fn crop(&self, cursor: &Cursor, range: Range<usize>) -> Result<Crop<'_>, &'static str> {
        if !Arc::ptr_eq(&cursor.0, &self.cursor.0) {
            return Err("Warp selection changed");
        }
        let p = &self.current.phrase;
        let slices = p
            .slices
            .get(range.clone())
            .filter(|v| !v.is_empty())
            .ok_or("Select whole slices")?;
        let prints = &self.current.prints[range.clone()];
        if prints.iter().any(Option::is_none) {
            return Err("Selection is not printed");
        }
        let start = slices[0].out.start;
        Ok(Crop {
            slices,
            prints,
            incoming: range
                .start
                .checked_sub(1)
                .and_then(|i| p.slices[i].fraction),
            edges: p
                .pitched
                .as_ref()
                .map(|clock| &clock.edges[range.start..=range.end]),
            reverse: p.reverse,
            start,
            frames: slices[slices.len() - 1].out.end - start,
        })
    }
}

impl Crop<'_> {
    fn span(&self, index: usize) -> Option<Range<usize>> {
        let out = &self.slices.get(index)?.out;
        Some(out.start - self.start..out.end - self.start)
    }

    // Output may straddle several boundaries or the exclusive end. Never
    // read the adjacent unselected print, even when its samples are ready.
    fn read(&self, at: usize, left: &mut [f32], right: &mut [f32]) -> Result<usize, &'static str> {
        if left.len() != right.len() || left.len() > 4096 || at > self.frames {
            return Err("Invalid audition block");
        }
        let n = left.len().min(self.frames - at);
        for (i, print) in self.prints.iter().enumerate() {
            let span = self.span(i).ok_or("Missing span")?;
            let a = at.max(span.start);
            let b = (at + n).min(span.end);
            if a >= b {
                continue;
            }
            let pcm = print.as_ref().ok_or("Missing print")?;
            let file = a - span.start..b - span.start;
            let dst = a - at..b - at;
            left[dst.clone()].copy_from_slice(&pcm[0][file.clone()]);
            right[dst].copy_from_slice(&pcm[pcm.len() - 1][file]);
        }
        left[n..].fill(0.);
        right[n..].fill(0.);
        Ok(n)
    }
}

#[test]
fn beatcut_mailbox_crop_uses_original_fractional_clock_and_zero_fills_only_the_suffix() {
    let left: Vec<_> = (0..4671)
        .map(|i| (i * 43 % 257) as f32 / 256. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    for reverse in [false, true] {
        let settings = Transform {
            reverse,
            semitones: -12,
            markers: [200, 500, 800]
                .map(|source| Marker {
                    source,
                    destination: source,
                })
                .into(),
            ..Default::default()
        };
        let master = process(&source, 37, 5001, 6000, &settings).unwrap();
        let mut owner =
            Mailbox::prepare_while(&source, 37..5038, 6000, &settings, 300_000, &mut |_| true)
                .unwrap();
        let cursor = owner.cursor.clone();
        for bad in [0..0, 2..2, 0..5, 1..usize::MAX] {
            assert!(owner.crop(&cursor, bad).is_err());
        }
        let crop = owner.crop(&cursor, 1..3).unwrap();
        assert_eq!(crop.reverse, reverse);
        assert_eq!(crop.incoming, Some(200));
        assert_eq!(crop.edges.unwrap(), [2000, 5001, 8002]);
        assert_eq!(
            crop.slices[0].file,
            if reverse { 2537..4038 } else { 1037..2538 }
        );
        assert_eq!(crop.span(0), Some(0..1800));
        assert_eq!(crop.span(1), Some(1800..3600));
        assert_eq!(crop.span(2), None);
        for at in [0, 1635, 1799, 1800, 3599, 3600] {
            let mut l = [f32::NAN; 521];
            let mut r = l;
            let n = crop.read(at, &mut l, &mut r).unwrap();
            assert_eq!(n, 521.min(3600 - at));
            for (channel, actual) in [l, r].iter().enumerate() {
                assert_eq!(actual[..n], master[channel][1200 + at..1200 + at + n]);
                assert!(actual[n..].iter().all(|&x| x == 0.));
            }
        }
        let insert = Edit::Split {
            index: 1,
            expected: crop.slices[0].clone(),
            at: Anchor {
                file: if reverse { 3163 } else { 1912 },
                out: 2173,
            },
        };
        assert!(owner.request(&cursor, insert));
        let ready = owner.take().unwrap().run(|_| {});
        owner.publish(ready).unwrap();
        assert!(owner.crop(&cursor, 1..3).is_err());
        let split = owner.crop(&owner.cursor, 1..4).unwrap();
        assert_eq!(split.edges.unwrap(), [2000, 3750, 5001, 8002]);
        assert_eq!(split.span(1), Some(973..1800));
        assert_eq!(split.slices[0].fraction, None);
        assert_eq!(split.slices[1].fraction, Some(500));
    }
}
