//! Worker trial: immutable, independently renderable phrase slices. Anchors
//! name boundaries in original file frames and output frames, never samples
//! in a previously stretched print. Every search stays inside its own slice.
use super::*;
use std::{ops::Range, sync::Arc};
mod budget;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Prepare,
    Read,
    Convert,
    CheckConversion,
    CheckPrint(usize),
    Slice(usize),
    Align(usize),
    Finish,
}

const CANCELLED: &str = "Phrase cancelled";
const SCAN_BLOCK: usize = 1024;

// Long planes can outlive the request that triggered them. Poll even when
// there is no remaining DSP work, before a completed plane can be retained.
fn check_samples(
    samples: &[f32],
    stage: Stage,
    invalid: &'static str,
    proceed: &mut dyn FnMut(Stage) -> bool,
) -> Result<(), &'static str> {
    for block in samples.chunks(SCAN_BLOCK) {
        if !proceed(stage) {
            return Err(CANCELLED);
        }
        if block.iter().any(|x| !x.is_finite()) {
            return Err(invalid);
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    file: usize,
    out: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slice {
    // Always ascending. Reverse changes the read direction and slice order,
    // not ownership of the sample at a boundary. May include virtual silence.
    file: Range<usize>,
    out: Range<usize>,
    // Playback-order end in original thousandths, until explicitly moved.
    fraction: Option<u16>,
}

#[derive(Clone)]
struct Phrase<'a> {
    source: &'a DecodedBuffer,
    trim: Range<usize>,
    reverse: bool,
    hop: usize,
    slices: Vec<Slice>,
    pitched: Option<Arc<PitchClock>>,
}

// Worker-owned only. All slices share one filter history and its compensated
// output clock. The original file spans remain available for subsequent edits.
struct PitchClock {
    pcm: Arc<[Box<[f32]>]>,
    edges: Vec<usize>,
    rate: u32,
    cents: i16,
}

impl<'a> Phrase<'a> {
    fn prepare(
        source: &'a DecodedBuffer,
        trim: Range<usize>,
        target: usize,
        reverse: bool,
        mode: Mode,
        anchors: &[Anchor],
    ) -> Result<Self, &'static str> {
        Self::layout(source, trim, target, reverse, mode, anchors, false)?.checked_source()
    }

    fn layout(
        source: &'a DecodedBuffer,
        trim: Range<usize>,
        target: usize,
        reverse: bool,
        mode: Mode,
        anchors: &[Anchor],
        legacy_pitched: bool,
    ) -> Result<Self, &'static str> {
        let allowed = 16..=16_000_000;
        if !allowed.contains(&trim.len())
            || !allowed.contains(&target)
            || trim.start >= source.frames()
            || source.num_channels() > 2
            || anchors.len() > 8
        {
            return Err("Invalid phrase extent or marker count");
        }
        let (first, last) = if reverse {
            (trim.end, trim.start)
        } else {
            (trim.start, trim.end)
        };
        let mut prev = Anchor {
            file: first,
            out: 0,
        };
        let mut slices = Vec::with_capacity(anchors.len() + 1);
        for next in anchors.iter().copied().chain([Anchor {
            file: last,
            out: target,
        }]) {
            let file = if reverse {
                next.file..prev.file
            } else {
                prev.file..next.file
            };
            let out = prev.out..next.out;
            if file.start < trim.start
                || file.end > trim.end
                || out.end > target
                || file.len() < if legacy_pitched { 1 } else { 4 }
                || out.len() < 4
            {
                return Err("Invalid anchor or insufficient slice length");
            }
            slices.push(Slice {
                file,
                out,
                fraction: None,
            });
            prev = next;
        }
        let ms = match mode {
            Mode::Beats => 8,
            Mode::Balanced => 20,
            Mode::Tonal => 36,
        };
        let hop = source.sample_rate().min(384_000) as usize * ms / 1000;
        Ok(Self {
            source,
            trim,
            reverse,
            hop,
            slices,
            pitched: None,
        })
    }

    // Standalone phrases expose slices without necessarily printing them.
    // Mailbox preparation validates while reading every admitted slice.
    fn checked_source(self) -> Result<Self, &'static str> {
        let real = self.trim.start..self.trim.end.min(self.source.frames());
        if self
            .source
            .channels()
            .iter()
            .any(|c| c[real.clone()].iter().any(|x| !x.is_finite()))
        {
            return Err("Non-finite input inside phrase");
        }
        Ok(self)
    }

    // Legacy coordinates run in playback order. Round absolute boundaries
    // once, before reversing, so the sum of per-slice lengths cannot drift.
    fn from_transform(
        source: &'a DecodedBuffer,
        trim: Range<usize>,
        target: usize,
        settings: &Transform,
    ) -> Result<Self, &'static str> {
        Self::transform_layout(source, trim, target, settings)?
            .checked_source()?
            .with_pitch(settings.pitch_cents())
    }

    // Geometry only. A short pitched legacy interval may be valid only
    // after conversion, so this intermediate is never a published phrase.
    fn transform_layout(
        source: &'a DecodedBuffer,
        trim: Range<usize>,
        target: usize,
        settings: &Transform,
    ) -> Result<Self, &'static str> {
        settings.validate().map_err(|_| "Invalid transform")?;
        let position = |value: u16, length: usize| {
            ((u128::from(value) * length as u128 + 500) / 1000) as usize
        };
        let anchors: Vec<_> = settings
            .markers
            .iter()
            .map(|m| {
                let offset = position(m.source, trim.len());
                let file = if settings.reverse {
                    trim.end - offset
                } else {
                    trim.start + offset
                };
                Anchor {
                    file,
                    out: position(m.destination, target),
                }
            })
            .collect();
        let mut phrase = Self::layout(
            source,
            trim,
            target,
            settings.reverse,
            settings.mode,
            &anchors,
            settings.pitch_cents() != 0,
        )?;
        // A legacy marker is a fraction of the full resampled buffer, not
        // a rounded file-frame offset. Never round the same marker twice.
        for (slice, marker) in phrase.slices.iter_mut().zip(&settings.markers) {
            slice.fraction = Some(marker.source);
        }
        Ok(phrase)
    }

    // At most 16 million input frames and 34 million converted frames.
    // Compare both neighbors after conversion, before doing any PCM work.
    fn pitch_edges(&self, frames: usize, rate: u32) -> Result<Vec<usize>, &'static str> {
        let mut edges = Vec::with_capacity(self.slices.len() + 1);
        edges.push(0);
        let mut elapsed = 0;
        for slice in &self.slices[..self.slices.len() - 1] {
            elapsed += slice.file.len() as u64;
            // Only fractional legacy markers use the rounded buffer extent.
            // An exact file edge must not move when trailing silence changes.
            let (num, den) = match slice.fraction {
                Some(fraction) => (u64::from(fraction) * frames as u64, 1000),
                None => (elapsed * 1_000_000, u64::from(rate)),
            };
            edges.push(((num + den / 2) / den) as usize);
        }
        edges.push(frames);
        if edges.windows(2).any(|e| e[1].saturating_sub(e[0]) < 4) {
            return Err("Pitch shift collapses a warp slice");
        }
        Ok(edges)
    }

    fn pitch_size(&self, cents: i16) -> Result<(u32, usize), &'static str> {
        if cents.unsigned_abs() > 1299 {
            return Err("Invalid pitch");
        }
        let speed = 2_f64.powf(f64::from(cents) / 1200.);
        let rate = (speed * 1_000_000.).round() as u32;
        let length = self.trim.len() as u64;
        let frames = (length * 1_000_000).div_ceil(u64::from(rate)) as usize;
        Ok((rate, frames))
    }

    fn with_pitch(self, cents: i16) -> Result<Self, &'static str> {
        self.pitch_while(cents, usize::MAX, &mut |_| true)
    }

    fn pitch_while(
        mut self,
        cents: i16,
        available: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        if !proceed(Stage::Prepare) {
            return Err(CANCELLED);
        }
        self.pitched = None;
        if cents == 0 {
            if self.slices.iter().any(|s| s.file.len() < 4) {
                return Err("Removing pitch collapses a warp slice");
            }
            return Ok(self);
        }
        let (rate, frames) = self.pitch_size(cents)?;
        let edges = self.pitch_edges(frames, rate)?;
        let channels = self.source.num_channels();
        let plan = crate::resample::SincPlan::new(channels, self.trim.len(), rate, 1_000_000)
            .map_err(|_| "Could not prepare the phrase pitch")?;
        let (capacity, chunk) = plan.scratch();
        if !budget::conversion_fits(
            available,
            channels,
            self.trim.len(),
            frames,
            capacity,
            chunk,
        ) {
            return Err(budget::OVER);
        }
        let pcm = plan
            .run(&self.read_trim(self.trim.clone(), proceed)?, &mut |_| {
                proceed(Stage::Convert)
            })
            .map_err(|err| match err {
                crate::MediaError::Cancelled => CANCELLED,
                _ => "Could not convert the phrase pitch",
            })?;
        let mut planes = Vec::with_capacity(channels);
        for plane in pcm {
            if plane.len() != frames {
                return Err("Invalid converted phrase");
            }
            check_samples(
                &plane,
                Stage::CheckConversion,
                "Invalid converted phrase",
                proceed,
            )?;
            if !proceed(Stage::CheckConversion) {
                return Err(CANCELLED);
            }
            planes.push(plane.into_boxed_slice());
        }
        self.pitched = Some(Arc::new(PitchClock {
            rate,
            cents,
            pcm: planes.into(),
            edges,
        }));
        Ok(self)
    }

    fn read_trim(
        &self,
        file: Range<usize>,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Vec<Vec<f32>>, &'static str> {
        let mut input = Vec::with_capacity(self.source.num_channels());
        for channel in self.source.channels() {
            let mut data = Vec::new();
            // Copy in playback order. Reverse the complete virtual extent,
            // including any past-EOF zeros, without a second full-plane pass.
            for at in (0..file.len()).step_by(SCAN_BLOCK) {
                if !proceed(Stage::Read) {
                    return Err(CANCELLED);
                }
                if at == 0 {
                    data.reserve_exact(file.len());
                }
                let len = (file.len() - at).min(SCAN_BLOCK);
                let start = if self.reverse {
                    file.end - at - len
                } else {
                    file.start + at
                };
                let real = &channel[start.min(channel.len())..(start + len).min(channel.len())];
                if real.iter().any(|x| !x.is_finite()) {
                    return Err("Non-finite input inside phrase");
                }
                if self.reverse {
                    data.resize(at + len - real.len(), 0.);
                    data.extend(real.iter().rev().copied());
                } else {
                    data.extend_from_slice(real);
                    data.resize(at + len, 0.);
                }
            }
            input.push(data);
        }
        Ok(input)
    }

    fn render(&self, index: usize) -> Result<Vec<Vec<f32>>, &'static str> {
        self.render_while(index, &mut |_| true)
    }

    fn render_while(
        &self,
        index: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Vec<Vec<f32>>, &'static str> {
        if !proceed(Stage::Slice(index)) {
            return Err(CANCELLED);
        }
        let slice = self.slices.get(index).ok_or("Missing slice")?;
        let local;
        let planes: Vec<_> = if let Some(clock) = &self.pitched {
            let span = clock.edges[index]..clock.edges[index + 1];
            clock
                .pcm
                .iter()
                .map(|channel| &channel[span.clone()])
                .collect()
        } else {
            local = self.read_trim(slice.file.clone(), proceed)?;
            local.iter().map(Vec::as_slice).collect()
        };
        let mut output: Vec<_> = planes
            .iter()
            .map(|_| Vec::with_capacity(slice.out.len()))
            .collect();
        if !segment_while(&planes, &mut output, slice.out.len(), self.hop, || {
            proceed(Stage::Align(index))
        }) {
            return Err(CANCELLED);
        }
        for plane in &output {
            check_samples(
                plane,
                Stage::CheckPrint(index),
                "Invalid stretched output",
                proceed,
            )?;
        }
        if !proceed(Stage::CheckPrint(index)) {
            return Err(CANCELLED);
        }
        Ok(output)
    }
}

// Worker-local scratch for a single revision. Immutable audio is shared with
// its immediate replacement. No history chain: dropping the old revision
// releases its two superseded buffers. Never put this in document history.
type Print = Arc<[Vec<f32>]>;

#[derive(Clone)]
struct Revision<'a> {
    phrase: Phrase<'a>,
    prints: Vec<Option<Print>>,
}

impl<'a> Revision<'a> {
    fn new(phrase: Phrase<'a>) -> Self {
        Self {
            prints: vec![None; phrase.slices.len()],
            phrase,
        }
    }

    // The caller supplies the original boundary as well as its ordinal. A
    // delayed drag must not move the wrong edge after a previous retime.
    fn retime(&self, index: usize, expected: usize, to: usize) -> Result<Self, &'static str> {
        let left = self
            .phrase
            .slices
            .get(index)
            .ok_or("Missing interior anchor")?;
        let file = if self.phrase.reverse {
            left.file.start
        } else {
            left.file.end
        };
        self.move_anchor(
            index,
            Anchor {
                file,
                out: expected,
            },
            Anchor { file, out: to },
        )
    }

    fn render(&mut self, index: usize) -> Result<&Print, &'static str> {
        let slot = self.prints.get_mut(index).ok_or("Missing slice")?;
        if slot.is_none() {
            *slot = Some(self.phrase.render(index)?.into());
        }
        slot.as_ref().ok_or("Missing print")
    }

    fn move_source(
        &self,
        index: usize,
        expected: Anchor,
        file: usize,
    ) -> Result<Self, &'static str> {
        self.move_anchor(index, expected, Anchor { file, ..expected })
    }

    // A two-axis drag has a single precondition and a single replacement.
    // No intermediate revision or slice render on either failure path.
    fn move_anchor(
        &self,
        index: usize,
        expected: Anchor,
        to: Anchor,
    ) -> Result<Self, &'static str> {
        self.move_anchors(index, &[(expected, to)])
    }

    // Contiguous playback-order edges, each relative to the same published
    // revision. A shifted edge may cross an old neighbor that is also moving.
    // Only the final native and converted intervals can own samples.
    fn move_anchors(
        &self,
        index: usize,
        changes: &[(Anchor, Anchor)],
    ) -> Result<Self, &'static str> {
        let Some(region) = self.phrase.slices.get(index..) else {
            return Err("Missing interior anchor");
        };
        if changes.is_empty() || changes.len() >= region.len() {
            return Err("Missing interior anchor");
        }
        for (left, (expected, _)) in region.iter().zip(changes) {
            let file = if self.phrase.reverse {
                left.file.start
            } else {
                left.file.end
            };
            if expected.file != file || expected.out != left.out.end {
                return Err("Anchor moved");
            }
        }
        let mut edited = self.clone();
        let mut moved_source = false;
        for (offset, &(from, to)) in changes.iter().enumerate() {
            if from == to {
                continue;
            }
            let i = index + offset;
            edited.prints[i..=i + 1].fill(None);
            let slices = &mut edited.phrase.slices;
            slices[i].out.end = to.out;
            slices[i + 1].out.start = to.out;
            // Destination-only edits retain the original fractional clock.
            if from.file == to.file {
                continue;
            }
            moved_source = true;
            if self.phrase.reverse {
                slices[i].file.start = to.file;
                slices[i + 1].file.end = to.file;
            } else {
                slices[i].file.end = to.file;
                slices[i + 1].file.start = to.file;
            }
            slices[i].fraction = None;
        }
        for (old, new) in region
            .iter()
            .zip(&edited.phrase.slices[index..=index + changes.len()])
        {
            if new.out.len() < 4 {
                return Err("Anchor would collapse a neighbor");
            }
            // Pitched legacy slices can be shorter than four native frames.
            if new.file != old.file && new.file.len() < 4 {
                return Err("Source move collapses a neighbor");
            }
        }
        if moved_source {
            edited.refresh_edges()?;
        }
        Ok(edited)
    }

    fn refresh_edges(&mut self) -> Result<(), &'static str> {
        if let Some(clock) = &self.phrase.pitched {
            let edges = self.phrase.pitch_edges(clock.pcm[0].len(), clock.rate)?;
            self.phrase.pitched = Some(Arc::new(PitchClock {
                rate: clock.rate,
                cents: clock.cents,
                pcm: clock.pcm.clone(),
                edges,
            }));
        }
        Ok(())
    }

    // Retain the old playback-order end (including its original fraction)
    // on the second half. Later slices change ordinal but own the same PCM.
    fn split(&self, index: usize, expected: &Slice, at: Anchor) -> Result<Self, &'static str> {
        if self.phrase.slices.len() >= 9 {
            return Err("Too many warp markers");
        }
        if self.phrase.slices.get(index) != Some(expected) {
            return Err("Warp slice changed");
        }
        if at.file.saturating_sub(expected.file.start) < 4
            || expected.file.end.saturating_sub(at.file) < 4
            || at.out.saturating_sub(expected.out.start) < 4
            || expected.out.end.saturating_sub(at.out) < 4
        {
            return Err("Split would collapse a neighbor");
        }
        let mut edited = self.clone();
        let mut first = expected.clone();
        let second = &mut edited.phrase.slices[index];
        if self.phrase.reverse {
            first.file.start = at.file;
            second.file.end = at.file;
        } else {
            first.file.end = at.file;
            second.file.start = at.file;
        }
        first.out.end = at.out;
        first.fraction = None;
        second.out.start = at.out;
        edited.phrase.slices.insert(index, first);
        edited.refresh_edges()?;
        edited.prints[index] = None;
        edited.prints.insert(index, None);
        Ok(edited)
    }

    // Removing a marker changes the search window, so concatenating the old
    // prints isn't equivalent to rendering the merged span. Check both outer
    // edges as well: an adjacent drag can leave the shared boundary intact.
    fn join(&self, index: usize, expected: [&Slice; 2]) -> Result<Self, &'static str> {
        let Some([first, second, ..]) = self.phrase.slices.get(index..) else {
            return Err("Missing interior anchor");
        };
        if [first, second] != expected {
            return Err("Warp neighbors changed");
        }
        let mut edited = self.clone();
        edited.phrase.slices.remove(index);
        let merged = &mut edited.phrase.slices[index];
        merged.out.start = first.out.start;
        if self.phrase.reverse {
            merged.file.end = first.file.end;
        } else {
            merged.file.start = first.file.start;
        }
        edited.refresh_edges()?;
        edited.prints.remove(index);
        edited.prints[index] = None;
        Ok(edited)
    }
}

#[test]
fn beatcut_join_restores_the_original_print_and_rejects_stale_neighbors() {
    let l: Vec<_> = (0..4671)
        .map(|i| (i * 83 % 257) as f32 / 256. - 0.5)
        .collect();
    let r = l.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![l, r], 44_100).unwrap();
    for reverse in [true, false] {
        for semitones in [-12, 0, 7] {
            let settings = Transform {
                reverse,
                semitones,
                markers: [200, 500, 800]
                    .map(|source| Marker {
                        source,
                        destination: source,
                    })
                    .into(),
                ..Default::default()
            };
            let reference = process(&source, 37, 5001, 6000, &settings).unwrap();
            let mut original =
                Revision::new(Phrase::from_transform(&source, 37..5038, 6000, &settings).unwrap());
            for i in 0..4 {
                original.render(i).unwrap();
            }
            let point = Anchor {
                file: if reverse { 3163 } else { 1912 },
                out: 2173,
            };
            let mut split = original
                .split(1, &original.phrase.slices[1], point)
                .unwrap();
            let old = [1, 2].map(|i| Arc::downgrade(split.render(i).unwrap()));
            let pair = [&split.phrase.slices[1], &split.phrase.slices[2]];
            for index in [0, 4, usize::MAX] {
                assert!(split.join(index, pair).is_err());
            }
            for changed in [
                split.retime(0, 1200, 1100).unwrap(),
                split.retime(2, 3000, 3010).unwrap(),
            ] {
                assert!(matches!(
                    changed.join(1, pair),
                    Err("Warp neighbors changed")
                ));
            }
            let mut restored = split.join(1, pair).unwrap();
            drop(split);
            assert!(old.iter().all(|p| p.upgrade().is_none()));
            assert_eq!(restored.phrase.slices, original.phrase.slices);
            if let Some(clock) = &original.phrase.pitched {
                let new_clock = restored.phrase.pitched.as_ref().unwrap();
                assert!(Arc::ptr_eq(&clock.pcm, &new_clock.pcm));
                assert_eq!(clock.edges, new_clock.edges);
            }
            for i in [3, 1, 2, 0] {
                let range = original.phrase.slices[i].out.clone();
                let print = restored.render(i).unwrap();
                assert_eq!(Arc::ptr_eq(print, original.render(i).unwrap()), i != 1);
                for (got, want) in print.iter().zip(&reference) {
                    assert!(
                        got.iter()
                            .map(|x| x.to_bits())
                            .eq(want[range.clone()].iter().map(|x| x.to_bits()))
                    );
                }
            }
        }
    }
}

#[test]
fn beatcut_split_preserves_fractional_release_and_later_prints() {
    let l: Vec<_> = (0..4980)
        .map(|i| (i * 43 % 251) as f32 / 256. - 0.5)
        .collect();
    let r = l.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![l, r], 48_000).unwrap();
    for reverse in [false, true] {
        let file = |n: usize| if reverse { 5038 - n } else { 37 + n };
        let mut settings = Transform {
            semitones: -12,
            reverse,
            markers: [200, 500, 800]
                .map(|source| Marker {
                    source,
                    destination: source,
                })
                .into(),
            ..Default::default()
        };
        let mut base =
            Revision::new(Phrase::from_transform(&source, 37..5038, 6000, &settings).unwrap());
        for i in 0..4 {
            base.render(i).unwrap();
        }
        let old = &base.phrase.slices[1];
        let at = Anchor {
            file: file(1875),
            out: 2250,
        };
        assert!(base.split(2, old, at).is_err());
        assert!(base.split(1, old, Anchor { out: 1203, ..at }).is_err());
        let mut split = base.split(1, old, at).unwrap();
        assert!(split.split(1, old, at).is_err());
        let before = base.phrase.pitched.as_ref().unwrap();
        let after = split.phrase.pitched.as_ref().unwrap();
        assert!(Arc::ptr_eq(&before.pcm, &after.pcm));
        assert_eq!(after.edges, [0, 2000, 3750, 5001, 8002, 10002]);
        assert_eq!(split.phrase.slices[2].fraction, Some(500));
        // 37.5% of 10002 rounds to 3751, whereas the exact new file
        // boundary is 3750. Use an exact cold boundary with the same
        // original, fractional neighbors rather than rounding them too.
        settings.markers.insert(
            1,
            Marker {
                source: 375,
                destination: 375,
            },
        );
        let mut cold = Phrase::from_transform(&source, 37..5038, 6000, &settings).unwrap();
        cold.slices[1].fraction = None;
        let cold = cold.with_pitch(-1200).unwrap();
        assert_eq!(split.phrase.slices, cold.slices);
        for i in [4, 2, 1, 0, 3] {
            let print = split.render(i).unwrap();
            assert_eq!(print.as_ref(), cold.render(i).unwrap().as_slice());
            if !matches!(i, 1 | 2) {
                assert!(Arc::ptr_eq(
                    print,
                    base.render(if i == 0 { 0 } else { i - 1 }).unwrap()
                ));
            }
        }
        // In a higher-pitched version a four-frame native split leaves
        // only two converted frames. Reject before replacing either print.
        let up = Revision::new(split.phrase.clone().with_pitch(1200).unwrap());
        assert!(matches!(
            up.split(
                0,
                &up.phrase.slices[0],
                Anchor {
                    file: file(4),
                    out: 200
                }
            ),
            Err("Pitch shift collapses a warp slice")
        ));
        for i in 1..=4 {
            split = split
                .split(
                    i - 1,
                    &split.phrase.slices[i - 1],
                    Anchor {
                        file: file(i * 100),
                        out: i * 100,
                    },
                )
                .unwrap();
        }
        assert!(matches!(
            split.split(
                4,
                &split.phrase.slices[4],
                Anchor {
                    file: file(500),
                    out: 500
                }
            ),
            Err("Too many warp markers")
        ));
    }
}

#[test]
fn beatcut_file_time_is_independent_of_padding_and_short_legacy_slices_follow_pitch() {
    let source =
        DecodedBuffer::new(vec![(0..64).map(|i| i as f32 / 64.).collect()], 48_000).unwrap();
    for reverse in [false, true] {
        for end in [18, 19] {
            let anchor = Anchor {
                file: if reverse { end - 12 } else { 12 },
                out: 10,
            };
            let p = Phrase::prepare(&source, 0..end, 20, reverse, Mode::Beats, &[anchor])
                .unwrap()
                .with_pitch(700)
                .unwrap();
            assert_eq!(p.pitched.unwrap().edges, [0, 8, 13]);
        }
        let settings = Transform {
            reverse,
            semitones: -12,
            markers: vec![Marker {
                source: 32,
                destination: 500,
            }],
            ..Default::default()
        };
        let p = Phrase::from_transform(&source, 0..64, 64, &settings).unwrap();
        assert_eq!(p.slices[0].file.len(), 2);
        assert_eq!(p.pitched.as_ref().unwrap().edges, [0, 4, 128]);
        let whole = process(&source, 0, 64, 64, &settings).unwrap();
        for (i, s) in p.slices.iter().enumerate() {
            assert_eq!(p.render(i).unwrap()[0], whole[0][s.out.clone()]);
        }
        assert!(p.with_pitch(0).is_err());
    }
}

#[test]
fn beatcut_source_move_keeps_mixed_clock_and_rejects_converted_collisions() {
    let samples = (0..4588)
        .map(|i| (i * 137 % 431) as f32 / 256. - 0.8)
        .collect();
    let source = DecodedBuffer::new(vec![samples], 48_000).unwrap();
    for reverse in [false, true] {
        let file = |i: usize| if reverse { 5038 - i } else { 37 + i };
        let mut settings = Transform {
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
        let mut base =
            Revision::new(Phrase::from_transform(&source, 37..5038, 6000, &settings).unwrap());
        for i in 0..4 {
            base.render(i).unwrap();
        }
        let first = Anchor {
            file: file(1000),
            out: 1200,
        };
        let middle = Anchor {
            file: file(2501),
            out: 3000,
        };
        let noop = base.move_source(1, middle, middle.file).unwrap();
        let clock = base.phrase.pitched.as_ref().unwrap();
        assert!(Arc::ptr_eq(clock, noop.phrase.pitched.as_ref().unwrap()));
        assert!(
            base.retime(0, 1200, 1300)
                .unwrap()
                .move_source(0, first, file(625))
                .is_err()
        );
        for to in [file(3), file(2498), file(2501), usize::MAX] {
            assert!(base.move_source(0, first, to).is_err());
        }
        let mut moved = base.move_source(0, first, file(625)).unwrap();
        let changed = moved.phrase.pitched.as_ref().unwrap();
        assert_eq!(clock.edges, [0, 2000, 5001, 8002, 10002]);
        assert_eq!(changed.edges, [0, 1250, 5001, 8002, 10002]);
        assert!(Arc::ptr_eq(&clock.pcm, &changed.pcm));
        // A cold 12.5% read also resolves to 1250 frames. The untouched
        // 50% edge must still land at 5001, not the file-rounded 5002.
        settings.markers[0].source = 125;
        let reference = process(&source, 37, 5001, 6000, &settings).unwrap();
        for i in [2, 1, 3, 0] {
            let range = base.phrase.slices[i].out.clone();
            let rendered = moved.render(i).unwrap();
            assert_eq!(rendered[0], reference[0][range]);
            assert_eq!(Arc::ptr_eq(rendered, base.render(i).unwrap()), i >= 2);
        }
        let up = Revision::new(moved.phrase.with_pitch(1200).unwrap());
        assert_eq!(
            up.phrase.pitched.as_ref().unwrap().edges,
            [0, 313, 1251, 2001, 2501]
        );
        let start = Anchor {
            file: file(625),
            out: 1200,
        };
        assert!(matches!(
            up.move_source(0, start, file(4)),
            Err("Pitch shift collapses a warp slice")
        ));
        assert!(up.move_source(0, start, file(8)).is_ok());
    }
}

#[test]
fn beatcut_joint_drag_matches_cold_stereo_and_releases_both_superseded_prints() {
    let left: Vec<_> = (0..4591)
        .map(|i| (i * 29 % 127) as f32 / 128. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    for reverse in [true, false] {
        let edge = |at: usize, out| Anchor {
            file: if reverse { 5038 - at } else { 37 + at },
            out,
        };
        let a = edge(1000, 1200);
        let b = edge(2501, 3000);
        let c = edge(4001, 4800);
        let to = edge(3150, 2371);
        let prepare = |middle| {
            Phrase::prepare(
                &source,
                37..5038,
                6000,
                reverse,
                Mode::Beats,
                &[a, middle, c],
            )
            .unwrap()
            .with_pitch(1200)
            .unwrap()
        };
        let mut base = Revision::new(prepare(b));
        let old = [0, 1, 2, 3].map(|i| Arc::downgrade(base.render(i).unwrap()));
        for bad in [edge(1004, 2371), edge(3150, 4797), edge(4002, 2371)] {
            assert!(base.move_anchor(1, b, bad).is_err());
        }
        for stale in [edge(2500, 3000), edge(2501, 3001)] {
            assert!(base.move_anchor(1, stale, to).is_err());
        }
        assert!(old.iter().all(|p| p.strong_count() == 1));
        let mut moved = base.move_anchor(1, b, to).unwrap();
        let clock = moved.phrase.pitched.as_ref().unwrap();
        assert_eq!(clock.edges, [0, 500, 1575, 2001, 2501]);
        assert!(Arc::ptr_eq(
            &clock.pcm,
            &base.phrase.pitched.as_ref().unwrap().pcm
        ));
        assert_eq!(
            moved.prints.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, false, true]
        );
        drop(base);
        assert_eq!(old.each_ref().map(|p| p.strong_count()), [1, 0, 0, 1]);
        let cold = prepare(to);
        assert_eq!(moved.phrase.slices, cold.slices);
        for i in [2, 0, 3, 1] {
            let actual = moved.render(i).unwrap();
            let expected = cold.render(i).unwrap();
            assert_eq!(actual.len(), 2);
            for (got, want) in actual.iter().zip(&expected) {
                assert!(
                    got.iter()
                        .map(|x| x.to_bits())
                        .eq(want.iter().map(|x| x.to_bits()))
                );
            }
        }
    }
}

#[test]
fn beatcut_retime_reuses_unchanged_prints_and_original_pitch_clock() {
    let left: Vec<_> = (0..4591)
        .map(|i| (i * 113 % 521) as f32 / 512. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    for reverse in [true, false] {
        for semitones in [-12, 0, 7] {
            let mut settings = Transform {
                reverse,
                semitones,
                markers: [200, 500, 800]
                    .map(|source| Marker {
                        source,
                        destination: source,
                    })
                    .into(),
                ..Default::default()
            };
            // Deliberately extends into virtual silence and has an odd trim
            // length. The legacy 50% pitch edge must never be re-quantized.
            let mut base =
                Revision::new(Phrase::from_transform(&source, 37..5038, 6000, &settings).unwrap());
            let original = process(&source, 37, 5001, 6000, &settings).unwrap();
            for i in [3, 0, 2, 1] {
                base.render(i).unwrap();
            }
            for (index, expected, to) in [
                (3, 6000, 5996),
                (usize::MAX, 0, 0),
                (1, 3001, 3600),
                (1, 3000, 1203),
                (1, 3000, 4797),
                (1, 3000, usize::MAX),
            ] {
                assert!(base.retime(index, expected, to).is_err());
            }
            for to in [1204, 4796] {
                let moved = base.retime(1, 3000, to).unwrap();
                assert_eq!(moved.phrase.slices[1].out, 1200..to);
                assert_eq!(moved.phrase.slices[2].out, to..4800);
            }
            let mut moved = base.retime(1, 3000, 3600).unwrap();
            assert!(moved.retime(1, 3000, 3900).is_err());
            if let Some(clock) = &base.phrase.pitched {
                assert!(Arc::ptr_eq(clock, moved.phrase.pitched.as_ref().unwrap()));
            }
            assert_eq!(
                moved.prints.iter().map(Option::is_some).collect::<Vec<_>>(),
                [true, false, false, true]
            );
            settings.markers[1].destination = 600;
            let reference = process(&source, 37, 5001, 6000, &settings).unwrap();
            for i in [2, 3, 1, 0, 2] {
                let old = base.phrase.slices[i].out.clone();
                let new = moved.phrase.slices[i].out.clone();
                let before = base.render(i).unwrap();
                let after = moved.render(i).unwrap();
                assert_eq!(Arc::ptr_eq(before, after), matches!(i, 0 | 3));
                for ch in 0..2 {
                    assert_eq!(before[ch], original[ch][old.clone()]);
                    assert_eq!(after[ch], reference[ch][new.clone()]);
                }
            }
            let unchanged = moved.retime(1, 3600, 3600).unwrap();
            assert!(
                unchanged
                    .prints
                    .iter()
                    .zip(&moved.prints)
                    .all(|(a, b)| Arc::ptr_eq(a.as_ref().unwrap(), b.as_ref().unwrap()))
            );
            let mut restored = moved.retime(1, 3600, 3000).unwrap();
            drop(moved);
            for i in [1, 2] {
                assert_eq!(restored.render(i).unwrap(), base.render(i).unwrap());
            }
        }
    }
}

#[test]
fn beatcut_exact_frames_survive_reverse_retiming_and_neighbor_edits() {
    let left: Vec<_> = (0..5000).map(|i| (i as f32 - 2500.) / 4096.).collect();
    let right: Vec<_> = left.iter().map(|&x| -0.5 * x).collect();
    let source = DecodedBuffer::new(vec![left.clone(), right], 44_100).unwrap();
    for reverse in [false, true] {
        // File [17,4018) has 4001 frames. These anchors cannot all be
        // represented by the legacy thousandth-of-trim editor.
        let [a, b] = if reverse { [3013, 509] } else { [509, 3013] };
        let anchors = [Anchor { file: a, out: 877 }, Anchor { file: b, out: 3911 }];
        let prepare = |cuts: &[Anchor]| {
            Phrase::prepare(&source, 17..4018, 5003, reverse, Mode::Beats, cuts).unwrap()
        };
        let phrase = prepare(&anchors);
        let mut touched = vec![0; 5000];
        let mut start = 0;
        for (i, slice) in phrase.slices.iter().enumerate() {
            assert_eq!(slice.out.start, start);
            start = slice.out.end;
            for count in &mut touched[slice.file.clone()] {
                *count += 1;
            }
            let pcm = phrase.render(i).unwrap();
            assert_eq!(pcm[0].len(), [877, 3034, 1092][i]);
            let boundaries = if reverse {
                [(4017, 3013), (3012, 509), (508, 17)]
            } else {
                [(17, 508), (509, 3012), (3013, 4017)]
            };
            let (first, last) = boundaries[i];
            assert_eq!(pcm[0][0], left[first]);
            assert_eq!(pcm[0].last(), Some(&left[last]));
            assert!(pcm[0].iter().zip(&pcm[1]).all(|(l, r)| *r == -0.5 * l));
        }
        assert_eq!(start, 5003);
        assert!(
            touched
                .iter()
                .enumerate()
                .all(|(i, &n)| n == i32::from((17..4018).contains(&i)))
        );
        let mut changed = anchors;
        changed[0].out += 177;
        let edit = prepare(&changed);
        assert_eq!(phrase.slices[2], edit.slices[2]);
        assert_eq!(phrase.render(2).unwrap(), edit.render(2).unwrap());
        assert_eq!(phrase.render(0).unwrap()[0].len(), 877);
        assert_eq!(edit.render(0).unwrap()[0].len(), 1054);
        assert!(edit.render(3).is_err());
    }
    assert_eq!(source.channel(0), left.as_slice());
}

#[test]
fn beatcut_legacy_markers_match_whole_print_including_virtual_silence() {
    let mut audio = vec![f32::NAN; 37];
    audio.extend((0..4501).map(|i| ((i * 107 % 307) as f32 - 153.) / 256.));
    let source = DecodedBuffer::new(vec![audio], 48_000).unwrap();
    for reverse in [true, false] {
        for mode in [Mode::Beats, Mode::Balanced, Mode::Tonal] {
            let settings = Transform {
                reverse,
                mode,
                markers: vec![
                    Marker {
                        source: 50,
                        destination: 100,
                    },
                    Marker {
                        source: 500,
                        destination: 733,
                    },
                    Marker {
                        source: 950,
                        destination: 958,
                    },
                ],
                ..Default::default()
            };
            let phrase = Phrase::from_transform(&source, 37..5038, 5723, &settings).unwrap();
            let expected = process(&source, 37, 5001, 5723, &settings).unwrap();
            for (i, slice) in phrase.slices.iter().enumerate().rev() {
                let pcm = phrase.render(i).unwrap();
                assert_eq!(pcm[0].len(), slice.out.len());
                assert!(
                    pcm[0]
                        .iter()
                        .zip(&expected[0][slice.out.clone()])
                        .all(|(a, b)| a.to_bits() == b.to_bits())
                );
            }
        }
    }
}

#[test]
fn beatcut_refuses_ambiguous_or_collapsed_maps_before_render() {
    let source = DecodedBuffer::new(vec![vec![0.; 80]], 48_000).unwrap();
    let prep =
        |reverse, cuts: &[Anchor]| Phrase::prepare(&source, 5..69, 64, reverse, Mode::Beats, cuts);
    let first = Anchor { file: 21, out: 16 };
    for (file, out) in [
        (21, 20),
        (25, 16),
        (17, 32),
        (25, 8),
        (65, 61),
        (66, 60),
        (22, 20),
        (25, 19),
        (usize::MAX, 60),
        (65, usize::MAX),
    ] {
        assert!(prep(false, &[first, Anchor { file, out }]).is_err());
    }
    let last = Anchor { file: 65, out: 60 };
    assert!(prep(false, &[first, last]).is_ok());
    assert!(prep(true, &[first, last]).is_err());
    let mut settings = Transform {
        markers: vec![Marker {
            source: 1,
            destination: 500,
        }],
        ..Default::default()
    };
    assert!(Phrase::from_transform(&source, 5..69, 64, &settings).is_err());
    settings.markers[0].source = 63; // Four file frames, two after +12.
    settings.semitones = 12;
    assert!(matches!(
        Phrase::from_transform(&source, 5..69, 64, &settings),
        Err("Pitch shift collapses a warp slice")
    ));
}

#[test]
fn beatcut_exact_pitch_distinguishes_file_edges_from_fractional_markers() {
    let mut channel = vec![0.; 5038];
    channel[37 + 2501] = 1.;
    let source = DecodedBuffer::new(vec![channel], 48_000).unwrap();
    for reverse in [false, true] {
        let anchor = Anchor {
            file: if reverse { 2537 } else { 2538 },
            out: 5002,
        };
        let phrase =
            Phrase::prepare(&source, 37..5038, 10002, reverse, Mode::Balanced, &[anchor]).unwrap();
        // The explicit edge is 2501 frames from the playback origin, not
        // the 50% fractional marker. Its exact pitched destination is 5002.
        let pitched = phrase.with_pitch(-1200).unwrap();
        assert_eq!(pitched.pitched.as_ref().unwrap().edges, [0, 5002, 10002]);
        let settings = Transform {
            reverse,
            semitones: -12,
            ..Default::default()
        };
        let whole = process(&source, 37, 5001, 10002, &settings).unwrap();
        let a = pitched.render(0).unwrap();
        let b = pitched.render(1).unwrap();
        assert_eq!(a[0], whole[0][..5002]);
        assert_eq!(b[0], whole[0][5002..]);
        assert!(pitched.with_pitch(0).unwrap().pitched.is_none());
    }
}

#[test]
fn beatcut_pitched_stereo_uses_one_trim_clock_in_any_render_order() {
    // A nonperiodic stereo trim with poisoned margins, marker-adjacent
    // transients and a half-frame tie at the central file boundary.
    let mut left = vec![f32::NAN; 5039];
    let mut right = left.clone();
    for i in 0..5001 {
        left[37 + i] = ((i * 71 % 193) as f32 - 96.) / 256.;
        right[37 + i] = ((i * 53 % 227) as f32 - 113.) / 256.;
    }
    left[37 + 2500] = 0.95;
    right[37 + 2501] = -0.91;
    let source = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    for (semitones, cents, edges, bytes) in [
        (-12, 0, [0, 3331, 5001, 6661, 10002], 80016),
        (7, 37, [0, 1088, 1634, 2176, 3268], 26144),
        (-5, -55, [0, 2295, 3446, 4590, 6892], 55136),
        (12, 99, [0, 787, 1181, 1573, 2362], 18896),
    ] {
        for reverse in [false, true] {
            let settings = Transform {
                semitones,
                cents,
                reverse,
                mode: Mode::Beats,
                markers: vec![
                    Marker {
                        source: 333,
                        destination: 275,
                    },
                    Marker {
                        source: 500,
                        destination: 478,
                    },
                    Marker {
                        source: 666,
                        destination: 814,
                    },
                ],
            };
            let p = Phrase::from_transform(&source, 37..5038, 5723, &settings).unwrap();
            let clock = p.pitched.as_ref().unwrap();
            assert_eq!(clock.edges, edges);
            let payload: usize = clock
                .pcm
                .iter()
                .map(|ch| std::mem::size_of_val(&**ch))
                .sum();
            assert_eq!(payload, bytes);
            let expected = process(&source, 37, 5001, 5723, &settings).unwrap();
            let mut assembled = [vec![f32::NAN; 5723], vec![f32::NAN; 5723]];
            for i in [2, 0, 3, 1, 2] {
                let pcm = p.render(i).unwrap();
                for (ch, data) in pcm.iter().enumerate() {
                    assert_eq!(data[0], clock.pcm[ch][edges[i]]);
                    assert_eq!(data.last(), Some(&clock.pcm[ch][edges[i + 1] - 1]));
                    assert!(
                        data.iter()
                            .zip(&expected[ch][p.slices[i].out.clone()])
                            .all(|(a, b)| a.to_bits() == b.to_bits())
                    );
                    assembled[ch][p.slices[i].out.clone()].copy_from_slice(data);
                }
            }
            for (actual, reference) in assembled.iter().flatten().zip(expected.iter().flatten()) {
                assert_eq!(actual.to_bits(), reference.to_bits(), "{settings:?}");
            }
            println!(
                "beatcut pitch={} reverse={reverse} edges={edges:?} retained_pcm_bytes={payload}",
                settings.pitch_cents()
            );
        }
    }
}
