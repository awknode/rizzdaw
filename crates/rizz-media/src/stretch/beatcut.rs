//! Worker trial: immutable, independently renderable phrase slices. Anchors
//! name boundaries in original file frames and output frames, never samples
//! in a previously stretched print. Every search stays inside its own slice.
use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Anchor {
    file: usize,
    out: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Slice {
    // Always ascending. Reverse changes the read direction and slice order,
    // not ownership of the sample at a boundary. May include virtual silence.
    file: Range<usize>,
    out: Range<usize>,
}

struct Phrase<'a> {
    source: &'a DecodedBuffer,
    trim: Range<usize>,
    reverse: bool,
    hop: usize,
    slices: Vec<Slice>,
    pitched: Option<PitchClock>,
}

// Worker-owned only. All slices share one filter history and its compensated
// output clock. The original file spans remain available for subsequent edits.
struct PitchClock {
    pcm: Vec<Box<[f32]>>,
    edges: Vec<usize>,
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
                || file.len() < 4
                || out.len() < 4
            {
                return Err("Each anchor must leave at least four frames on both axes");
            }
            slices.push(Slice { file, out });
            prev = next;
        }
        let real = trim.start..trim.end.min(source.frames());
        if source
            .channels()
            .iter()
            .any(|c| c[real.clone()].iter().any(|x| !x.is_finite()))
        {
            return Err("Non-finite input inside phrase");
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

    // Legacy coordinates run in playback order. Round absolute boundaries
    // once, before reversing, so the sum of per-slice lengths cannot drift.
    fn from_transform(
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
        let phrase = Self::prepare(
            source,
            trim,
            target,
            settings.reverse,
            settings.mode,
            &anchors,
        )?;
        // A legacy marker is a fraction of the full resampled buffer, not
        // a rounded file-frame offset. Never round the same marker twice.
        phrase.with_pitch(settings.pitch_cents(), Some(&settings.markers))
    }

    fn with_pitch(mut self, cents: i16, legacy: Option<&[Marker]>) -> Result<Self, &'static str> {
        if cents.unsigned_abs() > 1299 || legacy.is_some_and(|m| m.len() + 1 != self.slices.len()) {
            return Err("Invalid pitch or marker count");
        }
        self.pitched = None;
        if cents == 0 {
            return Ok(self);
        }
        let speed = 2_f64.powf(f64::from(cents) / 1200.);
        let rate = (speed * 1_000_000.).round() as u32;
        let length = self.trim.len() as u64;
        let frames = (length * 1_000_000).div_ceil(u64::from(rate)) as usize;
        let mut edges = Vec::with_capacity(self.slices.len() + 1);
        edges.push(0);
        let mut elapsed = 0;
        for (i, slice) in self.slices[..self.slices.len() - 1].iter().enumerate() {
            elapsed += slice.file.len() as u64;
            let (num, den) = match legacy {
                Some(markers) => (u64::from(markers[i].source), 1000),
                None => (elapsed, length),
            };
            edges.push(((num * frames as u64 + den / 2) / den) as usize);
        }
        edges.push(frames);
        if edges.windows(2).any(|e| e[1].saturating_sub(e[0]) < 4) {
            return Err("Pitch shift collapses a warp slice");
        }
        let pcm = resample_planar(&self.read_trim(self.trim.clone()), rate, 1_000_000)
            .map_err(|_| "Could not convert the phrase pitch")?;
        if pcm
            .iter()
            .any(|ch| ch.len() != frames || ch.iter().any(|x| !x.is_finite()))
        {
            return Err("Invalid converted phrase");
        }
        self.pitched = Some(PitchClock {
            pcm: pcm.into_iter().map(Vec::into_boxed_slice).collect(),
            edges,
        });
        Ok(self)
    }

    fn read_trim(&self, file: Range<usize>) -> Vec<Vec<f32>> {
        let mut input = Vec::with_capacity(self.source.num_channels());
        for channel in self.source.channels() {
            let start = file.start.min(channel.len());
            let end = file.end.min(channel.len());
            let mut data = Vec::with_capacity(file.len());
            data.extend_from_slice(&channel[start..end]);
            data.resize(file.len(), 0.);
            if self.reverse {
                data.reverse();
            }
            input.push(data);
        }
        input
    }

    fn render(&self, index: usize) -> Result<Vec<Vec<f32>>, &'static str> {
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
            local = self.read_trim(slice.file.clone());
            local.iter().map(Vec::as_slice).collect()
        };
        let mut output: Vec<_> = planes
            .iter()
            .map(|_| Vec::with_capacity(slice.out.len()))
            .collect();
        segment(&planes, &mut output, slice.out.len(), self.hop);
        if output.iter().flatten().any(|x| !x.is_finite()) {
            return Err("Invalid stretched output");
        }
        Ok(output)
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
        let pitched = phrase.with_pitch(-1200, None).unwrap();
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
        assert!(pitched.with_pitch(0, None).unwrap().pitched.is_none());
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
