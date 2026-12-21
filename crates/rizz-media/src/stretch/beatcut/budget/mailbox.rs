//! Single-owner worker trial. A drag is an absolute edit against the last
//! published revision. The pending slot owns no source, conversion or print.
//! No part of this protocol runs in the audio callback.
use super::*;
mod crop;
use std::sync::{
    Weak,
    atomic::{AtomicBool, Ordering},
};

enum Edit {
    Pitch(i16),
    Direction(bool),
    Restore(Arc<Layout>),
    Split {
        index: usize,
        expected: Slice,
        at: Anchor,
    },
    Join {
        index: usize,
        expected: [Slice; 2],
    },
    Drag {
        index: usize,
        changes: Box<[(Anchor, Anchor)]>,
        pitch: Option<i16>,
    },
}

// A single reversible gesture. Capture only previously published geometry
// (at most nine slices), never a Revision, source handle or pitch buffer.
// The exact fractions matter even when an edge rounds to the same file frame.
struct Layout {
    slices: Vec<Slice>,
    cents: i16,
    reverse: bool,
}

impl Layout {
    fn pitch(p: &Phrase<'_>) -> i16 {
        p.pitched.as_ref().map_or(0, |clock| clock.cents)
    }

    fn restore<'a>(
        &self,
        base: &Revision<'a>,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Revision<'a>, &'static str> {
        let mut phrase = base.phrase.clone();
        phrase.slices.clone_from(&self.slices);
        phrase.reverse = self.reverse;
        if self.cents != Self::pitch(&base.phrase) || self.reverse != base.phrase.reverse {
            // A legal legacy slice can be shorter than four native frames.
            // Restore provenance before testing the *original* pitch clock.
            return base.convert_layout(phrase, self.cents, limit, proceed);
        }
        let mut next = Revision::new(phrase);
        next.refresh_edges()?;
        // A split or join shifts every subsequent ordinal. Ordered output
        // starts identify candidates, but the incoming fractional boundary
        // lives on the preceding slice and must independently match.
        let prior = &base.phrase.slices;
        let mut old = 0;
        for (i, restored) in self.slices.iter().enumerate() {
            while old < prior.len() && prior[old].out.start < restored.out.start {
                old += 1;
            }
            let incoming =
                |slices: &[Slice], at: usize| at.checked_sub(1).and_then(|j| slices[j].fraction);
            if prior.get(old) == Some(restored) && incoming(prior, old) == incoming(&self.slices, i)
            {
                next.prints[i].clone_from(&base.prints[old]);
            }
        }
        next.finish_while(base, limit, proceed)
    }
}

impl<'a> Revision<'a> {
    // Absolute requests coalesce against the last publication. An explicit
    // edge keeps its original file coordinate. A fractional one must round
    // from the new playback origin, independently on each clock: for an odd
    // trim, 50% is not the complement of its rounded old file position.
    fn direction_while(
        &self,
        reverse: bool,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        if reverse == self.phrase.reverse {
            return self.clone().finish_while(self, limit, proceed);
        }
        let mut next = self.phrase.clone();
        next.reverse = reverse;
        let target = next.slices.last().ok_or("No phrase")?.out.end;
        next.slices.reverse();
        for slice in &mut next.slices {
            slice.out = target - slice.out.end..target - slice.out.start;
            slice.fraction = None;
        }
        let n = next.slices.len();
        for i in 0..n - 1 {
            let Some(old) = self.phrase.slices[n - 2 - i].fraction else {
                continue;
            };
            let f = 1000 - old;
            let offset = ((u64::from(f) * next.trim.len() as u64 + 500) / 1000) as usize;
            next.slices[i].fraction = Some(f);
            if reverse {
                let at = next.trim.end - offset;
                next.slices[i].file.start = at;
                next.slices[i + 1].file.end = at;
            } else {
                let at = next.trim.start + offset;
                next.slices[i].file.end = at;
                next.slices[i + 1].file.start = at;
            }
        }
        if next.slices.iter().any(|slice| slice.file.is_empty()) {
            return Err("Reversal collapses a file interval");
        }
        // The reverse read includes virtual silence. A reversed sinc print
        // has a different phase and filter history from a fresh conversion.
        self.convert_layout(next, Layout::pitch(&self.phrase), limit, proceed)
    }
}

impl Edit {
    fn drag(
        index: usize,
        changes: &[(Anchor, Anchor)],
        pitch: Option<i16>,
    ) -> Result<Self, &'static str> {
        // Reject an unrepresentable gesture before copying any coordinates.
        if changes.is_empty() || changes.len() > 8usize.saturating_sub(index) {
            return Err("Invalid marker range");
        }
        Ok(Self::Drag {
            index,
            changes: changes.into(),
            pitch,
        })
    }
}

// Identity rather than a hash of the markers: Undo and a device round trip
// can restore identical values without restoring authority to publish.
#[derive(Clone)]
struct Cursor(Arc<()>);

struct Mailbox<'a> {
    current: Revision<'a>,
    cursor: Cursor,
    inverse: Option<Arc<Layout>>,
    pending: Option<Edit>,
    active: Weak<AtomicBool>,
    limit: usize,
}

struct Work<'a> {
    base: Revision<'a>,
    edit: Edit,
    limit: usize,
    // Last to drop, including on abandonment. No second PCM candidate
    // while a completed but undelivered print is still alive.
    cancelled: Arc<AtomicBool>,
}

struct Ready<'a> {
    result: Result<Revision<'a>, &'static str>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Mailbox<'_> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<'a> Mailbox<'a> {
    // Import already-prepared geometry without taking ownership of an
    // unaffordable conversion. New conversions use prepare_while below.
    fn new(phrase: Phrase<'a>, limit: usize) -> Result<Self, &'static str> {
        Self::admit(Revision::new(phrase), limit)
    }

    fn prepare_while(
        source: &'a DecodedBuffer,
        trim: Range<usize>,
        target: usize,
        settings: &Transform,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        let layout = Phrase::transform_layout(source, trim, target, settings)?;
        // The empty base has no conversion or prints. Reuse the edit path
        // so even the very first trim, sinc slack and temporary planes are
        // covered before any work starts. Publish only after the final poll.
        let base = Revision::new(layout.clone());
        let initial = base.convert_layout(layout, settings.pitch_cents(), limit, proceed)?;
        Self::admit(initial, limit)
    }

    fn admit(current: Revision<'a>, limit: usize) -> Result<Self, &'static str> {
        if current.retained_bytes() > limit {
            return Err(OVER);
        }
        Ok(Self {
            current,
            cursor: Cursor(Arc::new(())),
            inverse: None,
            pending: None,
            active: Weak::new(),
            limit,
        })
    }

    fn cancel(&mut self) {
        self.pending = None;
        if let Some(active) = self.active.upgrade() {
            active.store(true, Ordering::Release);
        }
    }

    // Rebind only to a fresh layout. An old conversion would have a
    // different device clock and would escape the outstanding job's budget.
    fn rebind(&mut self, phrase: Phrase<'a>, rate: u32) -> Result<(), &'static str> {
        if phrase.source.sample_rate() != rate || phrase.pitched.is_some() {
            return Err("Prepare a fresh phrase at the device rate");
        }
        self.cancel();
        self.current = Revision::new(phrase);
        self.inverse = None;
        self.cursor = Cursor(Arc::new(()));
        Ok(())
    }

    fn request(&mut self, cursor: &Cursor, edit: Edit) -> bool {
        if !Arc::ptr_eq(&cursor.0, &self.cursor.0) {
            return false;
        }
        if let Edit::Restore(layout) = &edit
            && !self
                .inverse
                .as_ref()
                .is_some_and(|live| Arc::ptr_eq(live, layout))
        {
            return false;
        }
        self.cancel();
        self.pending = Some(edit);
        true
    }

    fn take(&mut self) -> Option<Work<'a>> {
        if self.active.upgrade().is_some() {
            return None;
        }
        let edit = self.pending.take()?;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Arc::downgrade(&cancelled);
        Some(Work {
            base: self.current.clone(),
            edit,
            limit: self.limit,
            cancelled,
        })
    }

    fn publish(&mut self, ready: Ready<'a>) -> Result<(), &'static str> {
        if !self.active.ptr_eq(&Arc::downgrade(&ready.cancelled))
            || ready.cancelled.load(Ordering::Acquire)
        {
            return Err(CANCELLED);
        }
        let next = ready.result?;
        // Only a successful, audible-layout change replaces the return slot.
        // Undo itself installs the opposite direction for a subsequent Redo.
        let cents = Layout::pitch(&self.current.phrase);
        if cents != Layout::pitch(&next.phrase)
            || self.current.phrase.slices != next.phrase.slices
            || self.current.phrase.reverse != next.phrase.reverse
        {
            self.inverse = Some(Arc::new(Layout {
                slices: std::mem::take(&mut self.current.phrase.slices),
                cents,
                reverse: self.current.phrase.reverse,
            }));
        }
        self.current = next;
        self.cursor = Cursor(Arc::new(()));
        Ok(())
    }
}

impl<'a> Work<'a> {
    fn run(self, mut observe: impl FnMut(Stage)) -> Ready<'a> {
        let Self {
            base,
            edit,
            limit,
            cancelled,
        } = self;
        let mut proceed = |stage| {
            observe(stage);
            !cancelled.load(Ordering::Acquire)
        };
        let result = if cancelled.load(Ordering::Acquire) {
            Err(CANCELLED)
        } else {
            match edit {
                Edit::Pitch(cents) => base.repitch_while(cents, limit, &mut proceed),
                Edit::Direction(reverse) => base.direction_while(reverse, limit, &mut proceed),
                Edit::Restore(layout) => layout.restore(&base, limit, &mut proceed),
                Edit::Split {
                    index,
                    expected,
                    at,
                } => base
                    .split(index, &expected, at)
                    .and_then(|next| next.finish_while(&base, limit, &mut proceed)),
                Edit::Join {
                    index,
                    expected: [left, right],
                } => base
                    .join(index, [&left, &right])
                    .and_then(|next| next.finish_while(&base, limit, &mut proceed)),
                Edit::Drag {
                    index,
                    changes,
                    pitch: None,
                } => base
                    .move_anchors(index, &changes)
                    .and_then(|candidate| candidate.finish_while(&base, limit, &mut proceed)),
                Edit::Drag {
                    index,
                    changes,
                    pitch: Some(cents),
                } => {
                    // The new source edge may collapse at the *old* pitch.
                    // Validate native geometry first, then only the final
                    // conversion. No intermediate print or skipped charge.
                    let mut layout = base.phrase.clone();
                    layout.pitched = None;
                    Revision::new(layout)
                        .move_anchors(index, &changes)
                        .and_then(|next| {
                            base.convert_layout(next.phrase, cents, limit, &mut proceed)
                        })
                }
            }
        };
        Ready { result, cancelled }
    }
}

const FROM: Anchor = Anchor {
    file: 4096,
    out: 3072,
};

fn layout(input: &DecodedBuffer) -> Phrase<'_> {
    Phrase::prepare(input, 0..8192, 6144, false, Mode::Beats, &[FROM]).unwrap()
}

fn drag(out: usize) -> Edit {
    Edit::drag(0, &[(FROM, Anchor { file: 4100, out })], None).unwrap()
}

#[test]
fn beatcut_mailbox_structure_reuses_shifted_prints_at_the_exact_budget() {
    let l: Vec<_> = (0..4671)
        .map(|i| (i * 83 % 257) as f32 / 256. - 0.5)
        .collect();
    let r = l.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![l, r], 44_100).unwrap();
    for reverse in [false, true] {
        let settings = Transform {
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
        let mut owner =
            Mailbox::prepare_while(&source, 37..5038, 6000, &settings, 300_000, &mut |_| true)
                .unwrap();
        let original = owner.current.phrase.slices.clone();
        let first = owner.cursor.clone();
        let unchanged =
            [0, 2, 3].map(|i| Arc::downgrade(owner.current.prints[i].as_ref().unwrap()));
        let replaced = Arc::downgrade(owner.current.prints[1].as_ref().unwrap());
        let split = || Edit::Split {
            index: 1,
            expected: original[1].clone(),
            at: Anchor {
                file: if reverse { 3163 } else { 1912 },
                out: 2173,
            },
        };
        // Stereo: (10002 converted + 6000 published + 1800 replaced) * 8.
        assert_eq!(owner.current.retained_bytes(), 128_016);
        owner.limit = 142_415;
        assert!(owner.request(&first, split()));
        let refused = owner
            .take()
            .unwrap()
            .run(|_| panic!("unaffordable split rendered"));
        assert_eq!(owner.publish(refused), Err(OVER));
        assert!(owner.inverse.is_none());
        owner.limit += 1;
        assert!(owner.request(&first, split()));
        for step in 0..6 {
            let divided = step % 2 == 0;
            let mut prints = Vec::new();
            let ready = owner.take().unwrap().run(|stage| match stage {
                Stage::Slice(i) => prints.push(i),
                Stage::Align(_) | Stage::CheckPrint(_) | Stage::Finish => {}
                _ => panic!("structural edit re-read or converted the source"),
            });
            owner.publish(ready).unwrap();
            assert_eq!(prints, if divided { vec![1, 2] } else { vec![1] });
            assert_eq!(owner.current.retained_bytes(), 128_016);
            assert_eq!(replaced.strong_count(), 0);
            let indices = if divided { [0, 3, 4] } else { [0, 2, 3] };
            for (id, i) in unchanged.iter().zip(indices) {
                assert!(id.ptr_eq(&Arc::downgrade(owner.current.prints[i].as_ref().unwrap())));
            }
            let slices = &owner.current.phrase.slices;
            if divided {
                assert_eq!(slices[1].fraction, None);
                assert_eq!(slices[2].fraction, Some(500));
                assert_eq!(
                    owner.current.phrase.pitched.as_ref().unwrap().edges[3],
                    5001
                );
            } else {
                assert_eq!(*slices, original);
            }
            for (i, print) in owner.current.prints.iter().enumerate() {
                assert_eq!(
                    &**print.as_ref().unwrap(),
                    owner.current.phrase.render(i).unwrap().as_slice()
                );
            }
            if step == 5 {
                break;
            }
            let cursor = owner.cursor.clone();
            let inverse = owner.inverse.clone().unwrap();
            if step == 2 {
                let expected = [slices[1].clone(), slices[2].clone()];
                let mut stale = expected.clone();
                stale[1].fraction = None;
                assert!(owner.request(
                    &cursor,
                    Edit::Join {
                        index: 1,
                        expected: stale
                    }
                ));
                let refused = owner
                    .take()
                    .unwrap()
                    .run(|_| panic!("stale neighbors rendered"));
                assert_eq!(owner.publish(refused), Err("Warp neighbors changed"));
                assert!(Arc::ptr_eq(&inverse, owner.inverse.as_ref().unwrap()));
                assert!(owner.request(&cursor, Edit::Join { index: 1, expected }));
            } else {
                assert!(!owner.request(&first, split()));
                assert!(owner.request(&cursor, Edit::Restore(inverse)));
            }
        }
    }
}

#[test]
fn beatcut_mailbox_initial_read_waits_for_admission_and_polls_inside_each_plane() {
    // The first invalid sample is the first real read of block three.
    // Reverse starts with 1023 virtual zeros and one real sample.
    for reverse in [false, true] {
        let mut right = vec![0.25; 17 + 3073];
        right[17 + if reverse { 2047 } else { 2048 }] = f32::NAN;
        let source = DecodedBuffer::new(vec![vec![-0.125; right.len()], right], 48_000).unwrap();
        for (semitones, limit) in [(0, 65_536), (12, 58_008)] {
            let settings = Transform {
                reverse,
                semitones,
                ..Default::default()
            };
            let prepare = |bytes, poll: &mut dyn FnMut(Stage) -> bool| {
                Mailbox::prepare_while(&source, 17..4113, 4096, &settings, bytes, poll)
            };
            // Neither rejection nor cancellation can observe the NaN. The
            // pitched rejection only becomes knowable at sinc setup.
            assert!(matches!(
                prepare(limit - 1, &mut |s| {
                    assert_eq!(s, Stage::Prepare);
                    true
                }),
                Err(OVER)
            ));
            for stop in [1, 4, 5, 7, 8] {
                let mut reads = 0;
                let result = prepare(limit, &mut |s| {
                    if s == Stage::Read {
                        reads += 1;
                    }
                    reads != stop
                });
                assert_eq!(reads, stop.min(7));
                assert_eq!(
                    result.err(),
                    Some(if stop <= 7 {
                        CANCELLED
                    } else {
                        "Non-finite input inside phrase"
                    })
                );
            }
        }
    }
}

#[test]
fn beatcut_mailbox_initial_pitch_charges_scratch_and_rejects_partial_publication() {
    let left: Vec<_> = (0..4096)
        .map(|i| (i * 17 % 127) as f32 / 128. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let source = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
    let settings = Transform {
        semitones: 12,
        markers: vec![Marker {
            source: 500,
            destination: 500,
        }],
        ..Default::default()
    };
    let prepare = |limit, poll: &mut dyn FnMut(Stage) -> bool| {
        Mailbox::prepare_while(&source, 0..4096, 4096, &settings, limit, poll)
    };
    // Stereo: 4096 input + 2048 converted + 63 filter delay + 522 slack
    // + 522 chunk frames. Only 49152 bytes survive in the finished layout.
    assert!(matches!(
        prepare(49_151, &mut |_| panic!("read unaffordable trim")),
        Err(OVER)
    ));
    assert!(matches!(
        prepare(58_007, &mut |s| {
            assert_eq!(s, Stage::Prepare);
            true
        }),
        Err(OVER)
    ));
    for stop in [
        Stage::Prepare,
        Stage::Convert,
        Stage::Slice(1),
        Stage::Finish,
    ] {
        let mut stopped = false;
        let result = prepare(58_008, &mut |s| {
            assert!(!stopped, "continued after cancellation");
            stopped = s == stop;
            !stopped
        });
        assert!(stopped && matches!(result, Err(CANCELLED)));
    }
    let owner = prepare(58_008, &mut |_| true).unwrap();
    assert_eq!(owner.current.retained_bytes(), 49_152);
    assert!(owner.inverse.is_none() && owner.pending.is_none());
    let full = process(&source, 0, 4096, 4096, &settings).unwrap();
    for (i, slot) in owner.current.prints.iter().enumerate() {
        for (channel, samples) in full.iter().enumerate() {
            assert_eq!(
                slot.as_ref().unwrap()[channel],
                samples[i * 2048..(i + 1) * 2048]
            );
        }
    }
    // Existing shared PCM still counts at the new mailbox boundary.
    let phrase = owner.current.phrase.clone();
    let pcm = Arc::downgrade(&phrase.pitched.as_ref().unwrap().pcm);
    assert!(matches!(Mailbox::new(phrase.clone(), 16_383), Err(OVER)));
    drop(owner);
    let imported = Mailbox::new(phrase, 16_384).unwrap();
    assert_eq!(imported.current.retained_bytes(), 16_384);
    drop(imported);
    assert_eq!(pcm.strong_count(), 0);
}

#[test]
fn beatcut_mailbox_direction_rebuilds_mixed_clocks_from_original_stereo() {
    let left = (0..4900)
        .map(|i| (i * 31 % 257) as f32 / 256. - 0.5)
        .collect::<Vec<_>>();
    let right = left.iter().rev().copied().collect();
    let input = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    let cold = |reverse| {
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
        let p = Phrase::from_transform(&input, 37..5038, 6000, &settings).unwrap();
        // One edge explicitly placed in the original WAV. The others still
        // use legacy fractions of the complete converted trim.
        let (index, out, dest) = if reverse {
            (2, 4800, 4777)
        } else {
            (0, 1200, 1223)
        };
        Revision::new(p)
            .move_anchor(
                index,
                Anchor { file: 1037, out },
                Anchor {
                    file: 1038,
                    out: dest,
                },
            )
            .unwrap()
    };
    let mut owner = Mailbox::new(cold(false).phrase, 384_000).unwrap();
    let old = Arc::downgrade(&owner.current.phrase.pitched.as_ref().unwrap().pcm);
    let initial = owner.cursor.clone();
    for i in 0..4 {
        owner.current.render(i).unwrap();
    }
    owner.limit = owner.current.retained_bytes() + (10002 + 6000) * 8 - 1;
    assert!(owner.request(&initial, Edit::Direction(true)));
    let refused = owner
        .take()
        .unwrap()
        .run(|_| panic!("over-budget reversal"));
    assert_eq!(owner.publish(refused), Err(OVER));
    assert_eq!(old.strong_count(), 1);
    assert!(owner.inverse.is_none());
    owner.limit = 384_000;
    for (reverse, restore) in [(true, false), (false, false), (true, true), (false, true)] {
        let edit = if restore {
            Edit::Restore(owner.inverse.clone().unwrap())
        } else {
            Edit::Direction(reverse)
        };
        assert!(owner.request(&owner.cursor.clone(), edit));
        let result = owner.take().unwrap().run(|_| {});
        owner.publish(result).unwrap();
        assert_eq!(old.strong_count(), 0);
        assert!(!owner.request(&initial, Edit::Direction(false)));
        let expected = cold(reverse);
        let actual = &owner.current.phrase;
        assert_eq!(actual.reverse, reverse);
        assert_eq!(actual.slices, expected.phrase.slices);
        let edges = if reverse {
            [0, 2000, 5001, 8000, 10002]
        } else {
            [0, 2002, 5001, 8002, 10002]
        };
        assert_eq!(actual.pitched.as_ref().unwrap().edges, edges);
        for i in 0..4 {
            assert_eq!(
                &**owner.current.prints[i].as_ref().unwrap(),
                expected.phrase.render(i).unwrap().as_slice()
            );
        }
    }
}

#[test]
fn beatcut_mailbox_direction_handles_single_slice_and_virtual_silence() {
    let input =
        DecodedBuffer::new(vec![(0..32).map(|i| i as f32 / 32.).collect()], 48_000).unwrap();
    let phrase = Phrase::prepare(&input, 4..36, 32, false, Mode::Beats, &[]).unwrap();
    let mut owner = Mailbox::new(phrase, 1024).unwrap();
    assert!(owner.request(&owner.cursor.clone(), Edit::Direction(true)));
    let result = owner.take().unwrap().run(|_| {});
    owner.publish(result).unwrap();
    let reversed = &owner.current.prints[0].as_ref().unwrap()[0];
    assert_eq!(&reversed[..4], &[0.; 4]);
    assert!(reversed[4..].iter().eq(input.channel(0)[4..].iter().rev()));
    // No markers: identical native ranges cannot identify the direction.
    let inverse = owner.inverse.clone().unwrap();
    assert!(owner.request(&owner.cursor.clone(), Edit::Restore(inverse)));
    let result = owner.take().unwrap().run(|_| {});
    owner.publish(result).unwrap();
    let restored = &owner.current.prints[0].as_ref().unwrap()[0];
    assert_eq!(&restored[..28], &input.channel(0)[4..]);
    assert_eq!(&restored[28..], &[0.; 4]);
}

#[test]
fn beatcut_mailbox_inverse_recovers_fractional_edges_and_rejects_stale_redo() {
    let left = (0..5001)
        .map(|i| (i * 29 % 127) as f32 / 128. - 0.5)
        .collect::<Vec<_>>();
    let right = left.iter().rev().copied().collect();
    let input = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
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
        let original = || Phrase::from_transform(&input, 0..5001, 6000, &settings).unwrap();
        let mut owner = Mailbox::new(original(), 384_000).unwrap();
        let prior = [0, 1, 2, 3].map(|i| Arc::downgrade(owner.current.render(i).unwrap()));
        let edge = |pos, out| Anchor {
            file: if reverse { 5001 - pos } else { pos },
            out,
        };
        let group = [
            (edge(1000, 1200), edge(2600, 3100)),
            (edge(2501, 3000), edge(3500, 4300)),
        ];
        let initial = owner.cursor.clone();
        assert!(owner.request(&initial, Edit::drag(0, &group, None).unwrap()));
        let changed = owner.take().unwrap().run(|_| {});
        owner.publish(changed).unwrap();
        assert_eq!(prior.each_ref().map(|p| p.strong_count()), [0, 0, 0, 1]);
        let undo = owner.inverse.clone().unwrap();
        let current = owner.cursor.clone();
        let attempt =
            |owner: &mut Mailbox<'_>| owner.request(&current, Edit::Restore(undo.clone()));
        // 4800 replacement frames in two f32 planes. A failed or cancelled
        // inverse preserves the gesture, cursor and every active print.
        owner.limit = owner.current.retained_bytes() + 4800 * 8 - 1;
        assert!(attempt(&mut owner));
        let refused = owner.take().unwrap().run(|_| panic!("over-budget undo"));
        assert_eq!(owner.publish(refused), Err(OVER));
        owner.limit += 1;
        assert!(attempt(&mut owner));
        let stale = owner.take().unwrap().run(|_| {});
        assert!(attempt(&mut owner));
        assert_eq!(owner.publish(stale), Err(CANCELLED));
        let ready = owner
            .take()
            .unwrap()
            .run(|stage| assert!(!matches!(stage, Stage::Convert | Stage::Slice(3))));
        owner.publish(ready).unwrap();
        assert_eq!(prior[3].strong_count(), 1);
        // Reversing the numeric move alone gives 5002, not 5001.
        assert_eq!(
            owner.current.phrase.pitched.as_ref().unwrap().edges,
            [0, 2000, 5001, 8002, 10002]
        );
        let cold = original();
        assert_eq!(owner.current.phrase.slices, cold.slices);
        for i in 0..4 {
            assert_eq!(
                &**owner.current.prints[i].as_ref().unwrap(),
                cold.render(i).unwrap().as_slice()
            );
        }
        let redo = owner.inverse.clone().unwrap();
        let restored = owner.cursor.clone();
        assert!(owner.request(&restored, Edit::Restore(redo.clone())));
        assert!(!owner.request(&initial, Edit::Pitch(700)));
        assert!(!owner.request(&restored, Edit::Restore(undo.clone())));
        let ready = owner.take().unwrap().run(|_| {});
        owner.publish(ready).unwrap();
        assert_eq!(
            owner.current.phrase.pitched.as_ref().unwrap().edges,
            [0, 5200, 7000, 8002, 10002]
        );
        owner.limit = 384_000;
        let pitched = owner.cursor.clone();
        assert!(owner.request(&pitched, Edit::Pitch(700)));
        let ready = owner.take().unwrap().run(|_| {});
        owner.publish(ready).unwrap();
        assert!(!owner.request(&owner.cursor.clone(), Edit::Restore(redo)));
        assert!(!owner.request(&owner.cursor.clone(), Edit::Restore(undo)));
        assert_eq!(prior[3].strong_count(), 0);
    }
}

#[test]
fn beatcut_mailbox_inverse_restores_short_legacy_slice_before_pitch_validation() {
    let source =
        DecodedBuffer::new(vec![(0..64).map(|i| i as f32 / 64.).collect()], 48_000).unwrap();
    let settings = Transform {
        semitones: -12,
        markers: vec![Marker {
            source: 32,
            destination: 500,
        }],
        ..Default::default()
    };
    let phrase = Phrase::from_transform(&source, 0..64, 64, &settings).unwrap();
    let old = Arc::downgrade(&phrase.pitched.as_ref().unwrap().pcm);
    let mut owner = Mailbox::new(phrase, 128_000).unwrap();
    let edit = Edit::drag(
        0,
        &[(Anchor { file: 2, out: 32 }, Anchor { file: 16, out: 20 })],
        Some(0),
    )
    .unwrap();
    assert!(owner.request(&owner.cursor.clone(), edit));
    let result = owner.take().unwrap().run(|_| {});
    owner.publish(result).unwrap();
    assert_eq!(old.strong_count(), 0);
    assert!(owner.current.phrase.pitched.is_none());
    let inverse = owner.inverse.clone().unwrap();
    assert!(owner.request(&owner.cursor.clone(), Edit::Restore(inverse.clone())));
    let result = owner.take().unwrap().run(|_| {});
    owner.publish(result).unwrap();
    assert_eq!(
        owner.current.phrase.pitched.as_ref().unwrap().edges,
        [0, 4, 128]
    );
    let full = process(&source, 0, 64, 64, &settings).unwrap();
    for (i, slice) in owner.current.phrase.slices.iter().enumerate() {
        assert_eq!(
            owner.current.prints[i].as_ref().unwrap()[0],
            full[0][slice.out.clone()]
        );
    }
    let fresh = Phrase::prepare(&source, 0..64, 64, false, Mode::Beats, &[]).unwrap();
    owner.rebind(fresh, 48_000).unwrap();
    assert!(owner.inverse.is_none());
    assert!(!owner.request(&owner.cursor.clone(), Edit::Restore(inverse)));
}

#[test]
fn beatcut_mailbox_adjacent_moves_cross_old_edges_without_intermediate_prints() {
    let left: Vec<_> = (0..4879)
        .map(|i| (i * 17 % 251) as f32 / 256. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let input = DecodedBuffer::new(vec![left, right], 44_100).unwrap();
    for reverse in [false, true] {
        let anchor = |at: usize, out| Anchor {
            file: if reverse { 5038 - at } else { 37 + at },
            out,
        };
        let a = anchor(1000, 1000);
        let b = anchor(1800, 2300);
        let c = anchor(2750, 3300);
        let d = anchor(4001, 4500);
        let x = anchor(3000, 1800);
        let y = anchor(3500, 2200);
        let layout = |middle, next| {
            let mut p = Phrase::prepare(
                &input,
                37..5038,
                6000,
                reverse,
                Mode::Beats,
                &[a, middle, next, d],
            )
            .unwrap();
            p.slices[0].fraction = Some(200);
            p.slices[3].fraction = Some(800);
            p.with_pitch(1200).unwrap()
        };
        let mut owner = Mailbox::new(layout(b, c), 192_000).unwrap();
        let old = [0, 1, 2, 3, 4].map(|i| Arc::downgrade(owner.current.render(i).unwrap()));
        let clock = Arc::downgrade(&owner.current.phrase.pitched.as_ref().unwrap().pcm);
        let cursor = owner.cursor.clone();
        // Neither order of two single moves works: one crosses the old
        // source edge, the other crosses the old destination edge.
        assert!(owner.current.move_anchor(1, b, x).is_err());
        assert!(owner.current.move_anchor(2, c, y).is_err());
        assert!(Edit::drag(0, &[], None).is_err());
        assert!(Edit::drag(usize::MAX, &[(b, x)], None).is_err());
        assert!(Edit::drag(1, &[(b, x); 8], None).is_err());
        for (from, to, reason) in [
            (y, c, "Anchor moved"),
            (c, anchor(2999, 2200), "Source move collapses a neighbor"),
            (c, anchor(3500, 1803), "Anchor would collapse a neighbor"),
            (c, anchor(3006, 2200), "Pitch shift collapses a warp slice"),
        ] {
            let bad = Edit::drag(1, &[(b, x), (from, to)], None).unwrap();
            assert!(owner.request(&cursor, bad));
            let ready = owner
                .take()
                .unwrap()
                .run(|_| panic!("rejected group rendered"));
            assert_eq!(owner.publish(ready), Err(reason));
            assert!(old.iter().all(|p| p.strong_count() == 1));
        }
        let group = Edit::drag(0, &[(a, a), (b, x), (c, y), (d, d)], None).unwrap();
        assert!(owner.request(&cursor, group));
        let mut printed = Vec::new();
        let ready = owner.take().unwrap().run(|stage| match stage {
            Stage::Slice(i) => printed.push(i),
            Stage::Prepare | Stage::Convert => panic!("drag reconverted the source"),
            _ => {}
        });
        owner.publish(ready).unwrap();
        assert_eq!(printed, [1, 2, 3]);
        assert_eq!(old.each_ref().map(|p| p.strong_count()), [1, 0, 0, 0, 1]);
        assert_eq!(clock.strong_count(), 1);
        let cold = layout(x, y);
        assert_eq!(owner.current.phrase.slices, cold.slices);
        for i in 0..5 {
            assert_eq!(
                &**owner.current.prints[i].as_ref().unwrap(),
                cold.render(i).unwrap().as_slice()
            );
        }
    }
}

#[test]
fn beatcut_mailbox_joint_pitch_and_anchor_only_validate_the_final_clock() {
    let left: Vec<_> = (0..8192)
        .map(|i| (i * 13 % 257) as f32 / 256. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let input = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
    let mut owner = Mailbox::new(layout(&input), 384_000).unwrap();
    assert!(owner.request(&owner.cursor.clone(), Edit::Pitch(1200)));
    let initial = owner.take().unwrap().run(|_| {});
    owner.publish(initial).unwrap();
    let cursor = owner.cursor.clone();
    let previous = Arc::downgrade(owner.current.prints[0].as_ref().unwrap());
    let to = Anchor { file: 6, out: 12 };
    let paired = |pitch| Edit::drag(0, &[(FROM, to)], pitch).unwrap();
    // At +12 semitones the first six source frames collapse to three.
    // At -12 they cover twelve. A drag followed by a pitch request would
    // reject this valid final geometry; the reverse order prints twice.
    for pitch in [None, Some(1200)] {
        assert!(owner.request(&cursor, paired(pitch)));
        let bad = owner
            .take()
            .unwrap()
            .run(|stage| assert_eq!(stage, Stage::Prepare));
        assert_eq!(
            owner.publish(bad),
            Err("Pitch shift collapses a warp slice")
        );
        assert_eq!(previous.strong_count(), 1);
    }
    // The old stereo revision costs (4096 + 6144) * 8 bytes. Even a
    // budget covering the new conversion in isolation must charge it.
    owner.limit = 240_000;
    assert!(owner.request(&cursor, paired(Some(-1200))));
    let over = owner
        .take()
        .unwrap()
        .run(|_| panic!("over-budget conversion"));
    assert_eq!(owner.publish(over), Err(OVER));
    assert_eq!(previous.strong_count(), 1);
    owner.limit = 384_000;
    assert!(owner.request(&cursor, paired(Some(-1200))));
    let mut starts = 0;
    let mut slices = Vec::new();
    let ready = owner.take().unwrap().run(|stage| match stage {
        Stage::Prepare => starts += 1,
        Stage::Slice(i) => slices.push(i),
        _ => {}
    });
    owner.publish(ready).unwrap();
    assert_eq!(starts, 1);
    assert_eq!(slices, [0, 1]);
    assert_eq!(previous.strong_count(), 0);
    let cold = Phrase::prepare(&input, 0..8192, 6144, false, Mode::Beats, &[to])
        .unwrap()
        .with_pitch(-1200)
        .unwrap();
    assert_eq!(
        owner.current.phrase.pitched.as_ref().unwrap().edges,
        [0, 12, 16384]
    );
    for i in 0..2 {
        assert_eq!(
            &**owner.current.prints[i].as_ref().unwrap(),
            cold.render(i).unwrap().as_slice()
        );
    }
}

#[test]
fn beatcut_mailbox_coalesces_during_sinc_and_keeps_credit_through_delivery() {
    let samples = (0..8192)
        .map(|i| (i * 31 % 127) as f32 / 128. - 0.5)
        .collect();
    let input = DecodedBuffer::new(vec![samples], 48_000).unwrap();
    let mut owner = Mailbox::new(layout(&input), 256_000).unwrap();
    let before = owner.cursor.clone();
    assert!(owner.request(&before, Edit::Pitch(-1200)));
    let job = owner.take().unwrap();
    let cancelled = std::thread::scope(|scope| {
        let (started, wait) = std::sync::mpsc::sync_channel(0);
        let (resume, paused) = std::sync::mpsc::sync_channel(0);
        let worker = scope.spawn(move || {
            let mut seen = false;
            job.run(|stage| {
                assert!(!seen, "obsolete worker advanced after its next checkpoint");
                if stage == Stage::Convert {
                    seen = true;
                    started.send(()).unwrap();
                    paused.recv().unwrap();
                }
            })
        });
        wait.recv().unwrap();
        for end in 1000..=3600 {
            assert!(owner.request(&before, drag(end)));
            assert!(owner.take().is_none());
        }
        resume.send(()).unwrap();
        worker.join().unwrap()
    });
    assert!(matches!(&cancelled.result, Err(CANCELLED)));
    assert!(owner.take().is_none());
    assert_eq!(owner.publish(cancelled), Err(CANCELLED));
    let done = owner
        .take()
        .unwrap()
        .run(|stage| assert_ne!(stage, Stage::Convert));
    assert!(owner.request(&before, drag(3700)));
    assert!(owner.take().is_none());
    assert_eq!(owner.publish(done), Err(CANCELLED));
    let latest = owner.take().unwrap().run(|_| {});
    owner.publish(latest).unwrap();
    assert!(!owner.request(&before, Edit::Pitch(0)));
    assert!(owner.take().is_none());
    let cold = Phrase::prepare(
        &input,
        0..8192,
        6144,
        false,
        Mode::Beats,
        &[Anchor {
            file: 4100,
            out: 3700,
        }],
    )
    .unwrap();
    for i in 0..2 {
        assert_eq!(
            &**owner.current.prints[i].as_ref().unwrap(),
            cold.render(i).unwrap().as_slice()
        );
    }
}

#[test]
fn beatcut_mailbox_rejects_device_round_trip_foreign_and_abandoned_jobs() {
    let a = DecodedBuffer::new(vec![vec![0.25; 8192]], 48_000).unwrap();
    let b = DecodedBuffer::new(vec![vec![-0.5; 8192]], 44_100).unwrap();
    let mut owner = Mailbox::new(layout(&a), 256_000).unwrap();
    let first = owner.cursor.clone();
    assert!(owner.request(&first, drag(2999)));
    let old = owner.take().unwrap().run(|_| {});
    assert!(owner.rebind(layout(&a), 44_100).is_err());
    owner.rebind(layout(&b), 44_100).unwrap();
    let second = owner.cursor.clone();
    assert!(owner.request(&second, drag(3050)));
    owner.rebind(layout(&a), 48_000).unwrap();
    assert!(!owner.request(&first, drag(2900)));
    assert!(!owner.request(&second, drag(2900)));
    assert_eq!(owner.publish(old), Err(CANCELLED));
    assert!(owner.take().is_none());
    let now = owner.cursor.clone();
    assert!(owner.request(&now, drag(3300)));
    let abandoned = owner.take().unwrap();
    assert!(owner.request(&now, drag(3100)));
    drop(abandoned);
    let latest = owner.take().unwrap().run(|_| {});
    let mut other = Mailbox::new(layout(&a), 256_000).unwrap();
    assert!(other.request(&other.cursor.clone(), drag(3500)));
    let foreign = other.take().unwrap().run(|_| {});
    assert_eq!(owner.publish(foreign), Err(CANCELLED));
    owner.publish(latest).unwrap();
    let print = Arc::downgrade(owner.current.prints[0].as_ref().unwrap());
    let cursor = owner.cursor.clone();
    assert!(owner.request(&cursor, drag(3200)));
    let stale = owner
        .take()
        .unwrap()
        .run(|_| panic!("stale marker rendered"));
    assert_eq!(owner.publish(stale), Err("Anchor moved"));
    assert_eq!(print.strong_count(), 1);
    assert!(owner.request(&cursor, Edit::Pitch(700)));
    let orphan = owner.take().unwrap();
    drop(owner);
    assert!(matches!(
        orphan.run(|_| panic!("orphan rendered")).result,
        Err(CANCELLED)
    ));
    assert_eq!(print.strong_count(), 0);
}
