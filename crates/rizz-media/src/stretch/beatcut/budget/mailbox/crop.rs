//! Borrow a run of published prints for worker-side audition. Holding this
//! view prevents publication or rebind, without adding a second PCM owner.
use super::*;
mod meter;

struct Crop<'a> {
    slices: &'a [Slice],
    prints: &'a [Option<Print>],
    // Fractions and converted edges still refer to the full playback clock.
    incoming: Option<u16>,
    edges: Option<&'a [usize]>,
    reverse: bool,
    trim: Range<usize>,
    eof: usize,
    start: usize,
    frames: usize,
    taper: usize,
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
        let frames = slices[slices.len() - 1].out.end - start;
        // Five milliseconds on the native output clock, even when the
        // conversion clock was detuned. Leave at least one unity sample.
        let intervals = (p.source.sample_rate().min(192_000) + 100) / 200;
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
            trim: p.trim.clone(),
            eof: p.source.frames(),
            start,
            frames,
            taper: (intervals.max(1) as usize).min(frames.saturating_sub(1) / 2),
        })
    }
}

// Stretch alignment is not an affine sample map. Report the exact print
// subrange and its whole owning source interval, never a guessed file seek.
#[derive(Debug, PartialEq, Eq)]
struct Portion {
    index: usize,
    local: Range<usize>,
    print: Range<usize>,
    file: Range<usize>,
    converted: Range<usize>,
    fractions: [Option<u16>; 2],
    // Native virtual frames in playback order, before pitch conversion.
    padding: [usize; 2],
}

impl Crop<'_> {
    fn span(&self, index: usize) -> Option<Range<usize>> {
        let out = &self.slices.get(index)?.out;
        Some(out.start - self.start..out.end - self.start)
    }

    fn portions(
        &self,
        selection: Range<usize>,
    ) -> Result<impl Iterator<Item = Portion> + '_, &'static str> {
        if selection.is_empty() || selection.end > self.frames {
            return Err("Select frames inside the crop");
        }
        Ok(self
            .slices
            .iter()
            .enumerate()
            .filter_map(move |(i, slice)| {
                let span = self.span(i)?;
                let local = selection.start.max(span.start)..selection.end.min(span.end);
                if local.is_empty() {
                    return None;
                }
                let file = slice.file.clone();
                let converted = match self.edges {
                    Some(edges) => edges[i]..edges[i + 1],
                    None if self.reverse => self.trim.end - file.end..self.trim.end - file.start,
                    None => file.start - self.trim.start..file.end - self.trim.start,
                };
                let incoming = if i == 0 {
                    self.incoming
                } else {
                    self.slices[i - 1].fraction
                };
                let virtual_frames = file.end.saturating_sub(self.eof.max(file.start));
                Some(Portion {
                    index: i,
                    print: local.start - span.start..local.end - span.start,
                    local,
                    file,
                    converted,
                    fractions: [incoming, slice.fraction],
                    padding: if self.reverse {
                        [virtual_frames, 0]
                    } else {
                        [0, virtual_frames]
                    },
                })
            }))
    }

    // Apply a linked envelope to the returned block only. Distances are
    // measured from the two exposed edges of the whole audition; neither
    // a seek nor an interior warp marker restarts the gain curve.
    fn audition(
        &self,
        at: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<usize, &'static str> {
        self.audition_range(0..self.frames, at, left, right)
    }

    // `at` is relative to the selection. Cap the actual print read before
    // copying, so even the partial last block cannot fetch adjacent audio.
    fn audition_range(
        &self,
        selection: Range<usize>,
        at: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<usize, &'static str> {
        if selection.is_empty() || selection.end > self.frames {
            return Err("Select frames inside the crop");
        }
        let frames = selection.len();
        if at > frames || left.len() != right.len() || left.len() > 4096 {
            return Err("Invalid audition block");
        }
        let n = left.len().min(frames - at);
        self.read(selection.start + at, &mut left[..n], &mut right[..n])?;
        left[n..].fill(0.);
        right[n..].fill(0.);
        let taper = self.taper.min((frames - 1) / 2);
        if taper == 0 {
            left[..n].fill(0.);
            right[..n].fill(0.);
            return Ok(n);
        }
        for i in 0..n {
            let pos = at + i;
            let d = pos.min(frames - 1 - pos);
            if d < taper {
                let t = d as f32 / taper as f32;
                let gain = t * t * (3. - 2. * t);
                left[i] *= gain;
                right[i] *= gain;
            }
        }
        Ok(n)
    }

    // The cursor is a selection-relative phase, never an accumulating
    // transport frame. Render at most one rotated pass (two print reads),
    // then repeat the already tapered stereo result in the caller's block.
    fn loop_block(
        &self,
        selection: Range<usize>,
        phase: usize,
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<usize, &'static str> {
        let period = selection.len();
        if phase >= period
            || selection.end > self.frames
            || left.len() != right.len()
            || left.len() > 4096
        {
            return Err("Invalid loop audition block");
        }
        let n = left.len();
        let mut filled = n.min(period);
        let head = filled.min(period - phase);
        self.audition_range(
            selection.clone(),
            phase,
            &mut left[..head],
            &mut right[..head],
        )?;
        if head < filled {
            self.audition_range(
                selection,
                0,
                &mut left[head..filled],
                &mut right[head..filled],
            )?;
        }
        // For any nonempty request `filled` starts positive. At most 12
        // doublings for a 4096-frame block, even for a one-frame period.
        while filled < n {
            let copy = filled.min(n - filled);
            left.copy_within(..copy, filled);
            right.copy_within(..copy, filled);
            filled += copy;
        }
        Ok((phase + n) % period)
    }

    // Output may straddle several boundaries or the exclusive end. Never
    // read the adjacent unselected print, even when its samples are ready.
    fn read(&self, at: usize, left: &mut [f32], right: &mut [f32]) -> Result<usize, &'static str> {
        if left.len() != right.len() || left.len() > 4096 || at > self.frames {
            return Err("Invalid audition block");
        }
        let n = left.len().min(self.frames - at);
        if n > 0 {
            for part in self.portions(at..at + n)? {
                let pcm = self.prints[part.index].as_ref().ok_or("Missing print")?;
                let dst = part.local.start - at..part.local.end - at;
                left[dst.clone()].copy_from_slice(&pcm[0][part.print.clone()]);
                right[dst].copy_from_slice(&pcm[pcm.len() - 1][part.print]);
            }
        }
        left[n..].fill(0.);
        right[n..].fill(0.);
        Ok(n)
    }
}

#[test]
fn beatcut_mailbox_crop_loop_rotates_once_then_repeats_to_the_partial_last_pass() {
    let left: Vec<_> = (0..1600).map(|i| (i % 157) as f32 / 256.).collect();
    let right = left.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
    let settings = Transform {
        reverse: true,
        markers: vec![Marker {
            source: 500,
            destination: 500,
        }],
        ..Default::default()
    };
    let owner =
        Mailbox::prepare_while(&source, 0..1600, 1600, &settings, 80_000, &mut |_| true).unwrap();
    let crop = owner.crop(&owner.cursor, 0..2).unwrap();
    let mut l = [0.; 4096];
    let mut r = l;
    for period in [1, 2, 3, 31, 509, 1103] {
        let range = 800 - period / 2..800 - period / 2 + period;
        let mut a = vec![0.; period];
        let mut b = a.clone();
        assert_eq!(
            crop.audition_range(range.clone(), 0, &mut a, &mut b),
            Ok(period)
        );
        if period > 3 {
            assert_ne!(a, b);
        }
        let mut phase = period - 1;
        let mut elapsed = phase;
        for n in [0, 4096, 1, 127, 521, 17] {
            phase = crop
                .loop_block(range.clone(), phase, &mut l[..n], &mut r[..n])
                .unwrap();
            for i in 0..n {
                let j = (elapsed + i) % period;
                assert_eq!((l[i], r[i]), (a[j], b[j]));
            }
            elapsed += n;
            assert_eq!(phase, elapsed % period);
        }
    }
    let mut a = [1.; 3];
    let mut b = [2.; 3];
    for (range, phase) in [(4..4, 0), (7..11, 4), (1599..1601, 0)] {
        assert!(crop.loop_block(range, phase, &mut a, &mut b).is_err());
        assert_eq!((a, b), ([1.; 3], [2.; 3]));
    }
}

#[test]
fn beatcut_mailbox_crop_audition_links_outer_edges_across_random_block_reads() {
    let source = DecodedBuffer::new(vec![vec![0.75; 1600], vec![-0.375; 1600]], 48_000).unwrap();
    let settings = Transform {
        markers: [100, 500, 900]
            .map(|source| Marker {
                source,
                destination: source,
            })
            .into(),
        ..Default::default()
    };
    let owner =
        Mailbox::prepare_while(&source, 0..1600, 1600, &settings, 80_000, &mut |_| true).unwrap();
    let crop = owner.crop(&owner.cursor, 1..3).unwrap();
    assert_eq!(crop.frames, 1280);
    let mut left = [0.; 1280];
    let mut right = [0.; 1280];
    assert_eq!(crop.audition(0, &mut left, &mut right), Ok(1280));
    for (i, gain) in [
        (0, 0.),
        (60, 0.15625),
        (120, 0.5),
        (180, 0.84375),
        (240, 1.),
    ] {
        assert_eq!(left[i], 0.75 * gain);
        assert_eq!(left[1279 - i], left[i]);
    }
    assert!(left[240..1040].iter().all(|&x| x == 0.75));
    assert!(left.iter().zip(right).all(|(&a, b)| b == -0.5 * a));
    for at in [1200, 0, 639, 1279, 1, 1072, 1280, 600] {
        let mut a = [f32::NAN; 193];
        let mut b = a;
        let n = crop.audition(at, &mut a, &mut b).unwrap();
        assert_eq!(n, 193.min(1280 - at));
        assert_eq!(a[..n], left[at..at + n]);
        assert_eq!(b[..n], right[at..at + n]);
        assert!(a[n..].iter().chain(&b[n..]).all(|&x| x == 0.));
    }
    crop.read(0, &mut left, &mut right).unwrap();
    assert_eq!(left, [0.75; 1280]);
    assert_eq!(right, [-0.375; 1280]);
    // A 160-frame selection has two central unity frames, never two
    // overlapping tapers. The neighboring 1,440 frames stay excluded.
    let short = owner.crop(&owner.cursor, 0..1).unwrap();
    assert_eq!(short.audition(0, &mut left, &mut right), Ok(160));
    assert_eq!(
        (left[0], left[79], left[80], left[159]),
        (0., 0.75, 0.75, 0.)
    );
    assert!(left[78] < 0.75 && left[81] < 0.75);
    assert!(left[160..].iter().all(|&x| x == 0.));

    // A three-frame window straddles the interior marker. Only its center
    // can sound, and invalid requests must leave both destinations alone.
    let mut a = [1.; 5];
    let mut b = [2.; 5];
    for (range, offset) in [
        (640..640, 0),
        (0..1281, 0),
        (639..642, 4),
        (1..2, usize::MAX),
    ] {
        assert!(crop.audition_range(range, offset, &mut a, &mut b).is_err());
        assert_eq!((a, b), ([1.; 5], [2.; 5]));
    }
    assert_eq!(crop.audition_range(639..642, 0, &mut a, &mut b), Ok(3));
    assert_eq!(a, [0., 0.75, 0., 0., 0.]);
    assert_eq!(b, [0., -0.375, 0., 0., 0.]);
    for frames in 1..=2 {
        assert_eq!(
            crop.audition_range(639..639 + frames, 0, &mut a, &mut b),
            Ok(frames)
        );
        assert_eq!((a, b), ([0.; 5], [0.; 5]));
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
        assert!(crop.portions(1800..1800).is_err());
        assert!(crop.portions(3599..usize::MAX).is_err());
        assert_eq!(crop.portions(0..1800).unwrap().count(), 1);
        assert_eq!(crop.portions(1800..3600).unwrap().next().unwrap().index, 1);
        let outer = owner.crop(&cursor, 0..4).unwrap();
        let edge = if reverse { 0..1 } else { 5999..6000 };
        let padded = outer.portions(edge).unwrap().next().unwrap();
        assert_eq!(padded.file, 4038..5038);
        assert_eq!(padded.padding, if reverse { [367, 0] } else { [0, 367] });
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
        let parts: Vec<_> = split.portions(972..1801).unwrap().collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].print, 972..973);
        assert_eq!(parts[0].fractions, [Some(200), None]);
        assert_eq!(
            parts[1],
            Portion {
                index: 1,
                local: 973..1800,
                print: 0..827,
                file: if reverse { 2537..3163 } else { 1912..2538 },
                converted: 3750..5001,
                fractions: [None, Some(500)],
                padding: [0, 0],
            }
        );
        assert_eq!(parts[2].print, 0..1);
        assert_eq!(parts[2].fractions, [Some(500), Some(800)]);
        assert_eq!(parts[2].converted, 5001..8002);

        // The two exposed edges cut through pitched prints. Marker 973 is
        // inside the attack, marker 1800 is at full gain. Random access and
        // block subdivision must use the very same printed samples.
        let mut original = [[0.; 3600]; 2];
        let [l, r] = &mut original;
        split.read(0, l, r).unwrap();
        let range = 901..2177;
        for at in [0, 71, 72, 73, 220, 631, 899, 1181, 1275, 1276] {
            let mut l = [f32::NAN; 281];
            let mut r = l;
            let n = split
                .audition_range(range.clone(), at, &mut l, &mut r)
                .unwrap();
            assert_eq!(n, 281.min(1276 - at));
            for (actual, raw) in [l, r].iter().zip(&original) {
                for (j, &sample) in actual[..n].iter().enumerate() {
                    let k = at + j;
                    let t = k.min(1275 - k).min(221) as f64 / 221.;
                    let gain = 3. * t * t - 2. * t * t * t;
                    let expected = f64::from(raw[901 + k]) * gain;
                    assert!((f64::from(sample) - expected).abs() < 2e-7);
                }
                assert!(actual[n..].iter().all(|&x| x == 0.));
            }
        }
    }
}
