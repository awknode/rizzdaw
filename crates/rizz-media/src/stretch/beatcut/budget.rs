//! Trial budget for PCM payloads owned by one phrase worker. A job holds
//! one immutable previous revision and one candidate. Borrowed file data,
//! allocator overhead and private sinc filter workspace are separate costs.
use super::*;
use std::mem::{size_of, size_of_val};

mod mailbox;

pub(super) const OVER: &str = "Phrase PCM budget exceeded";

// The filter delay and final partial chunk are removed logically, but the
// converter's vectors keep their capacity. While shrinking to boxed slices
// the trim and chunk are gone; allow one additional live exact plane if the
// allocator must relocate it. Other converted planes still own their slack.
pub(super) fn conversion_fits(
    available: usize,
    channels: usize,
    trim: usize,
    exact: usize,
    capacity: usize,
    chunk: usize,
) -> bool {
    let samples = available / size_of::<f32>();
    let Some(reserved) = capacity.checked_mul(channels) else {
        return false;
    };
    let Some(scratch) = trim
        .checked_add(chunk)
        .and_then(|n| n.checked_mul(channels))
    else {
        return false;
    };
    samples
        .checked_sub(reserved)
        .is_some_and(|free| free >= scratch.max(exact))
}

fn payload(frames: usize, channels: usize) -> Result<usize, &'static str> {
    frames
        .checked_mul(channels)
        .and_then(|n| n.checked_mul(size_of::<f32>()))
        .ok_or(OVER)
}

impl<'a> Revision<'a> {
    fn retained_bytes(&self) -> usize {
        let conversion = self.phrase.pitched.as_ref().map_or(0, |clock| {
            clock.pcm.iter().map(|p| size_of_val(&**p)).sum::<usize>()
        });
        self.prints
            .iter()
            .flatten()
            .flat_map(|p| p.iter())
            .fold(conversion, |total, plane| {
                total.saturating_add(plane.capacity().saturating_mul(size_of::<f32>()))
            })
    }

    // Re-pitching replaces all prints. Reserve the new converted buffer
    // before collecting the trim. The collected trim is gone by the time
    // we allocate output, so charge the larger of those two lifetimes.
    fn repitch_within(&self, cents: i16, limit: usize) -> Result<Self, &'static str> {
        self.repitch_while(cents, limit, &mut |_| true)
    }

    fn repitch_while(
        &self,
        cents: i16,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        self.convert_layout(self.phrase.clone(), cents, limit, proceed)
    }

    // Geometry may already include an unpublished drag. Account against
    // the *published* conversion and prints until the entire proposal wins.
    fn convert_layout(
        &self,
        p: Phrase<'a>,
        cents: i16,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        let (_, converted) = p.pitch_size(cents)?;
        let channels = p.source.num_channels();
        let available = limit.checked_sub(self.retained_bytes()).ok_or(OVER)?;
        let output = p.slices.last().ok_or("No phrase")?.out.end;
        if cents != 0 {
            let peak = converted
                .checked_add(output.max(p.trim.len()))
                .ok_or(OVER)?;
            if payload(peak, channels)? > available {
                return Err(OVER);
            }
        }
        let candidate = Self::new(p.pitch_while(cents, available, proceed)?);
        candidate.finish_while(self, limit, proceed)
    }

    // Count pointers, not ordinals: a split or join can move every later
    // print. Check all future allocations before rendering the first miss.
    fn finish_within(self, old: &Self, limit: usize) -> Result<Self, &'static str> {
        self.finish_while(old, limit, &mut |_| true)
    }

    fn finish_while(
        mut self,
        old: &Self,
        limit: usize,
        proceed: &mut dyn FnMut(Stage) -> bool,
    ) -> Result<Self, &'static str> {
        let mut free = limit.checked_sub(old.retained_bytes()).ok_or(OVER)?;
        let channels = self.phrase.source.num_channels();
        if let Some(clock) = &self.phrase.pitched
            && !old
                .phrase
                .pitched
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(&p.pcm, &clock.pcm))
        {
            free = free
                .checked_sub(payload(clock.pcm[0].len(), channels)?)
                .ok_or(OVER)?;
        }
        for print in self.prints.iter().flatten() {
            if !old.prints.iter().flatten().any(|p| Arc::ptr_eq(p, print)) {
                for plane in print.iter() {
                    free = free
                        .checked_sub(payload(plane.capacity(), 1)?)
                        .ok_or(OVER)?;
                }
            }
        }
        for (slice, slot) in self.phrase.slices.iter().zip(&self.prints) {
            if slot.is_none() {
                free = free
                    .checked_sub(payload(slice.out.len(), channels)?)
                    .ok_or(OVER)?;
                // At zero pitch segment() borrows from a temporary read of
                // just this slice. The next slice reuses that headroom.
                if self.phrase.pitched.is_none() && payload(slice.file.len(), channels)? > free {
                    return Err(OVER);
                }
            }
        }
        for (i, slot) in self.prints.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(self.phrase.render_while(i, proceed)?.into());
            }
        }
        if !proceed(Stage::Finish) {
            return Err(CANCELLED);
        }
        Ok(self)
    }
}

#[test]
fn beatcut_cancel_late_invalid_sample_only_after_reaching_the_partial_block() {
    let mut values = vec![0.5; 4097];
    for invalid in [f32::NEG_INFINITY, f32::INFINITY, f32::NAN] {
        values[4096] = invalid;
        for stop in [4, 5, 6] {
            let mut polls = 0;
            let checked = check_samples(&values, Stage::CheckConversion, "bad plane", &mut |_| {
                polls += 1;
                polls != stop
            });
            assert_eq!(polls, stop.min(5));
            assert_eq!(
                checked,
                Err(if stop <= 5 { CANCELLED } else { "bad plane" })
            );
        }
    }
}

#[test]
fn beatcut_cancel_preserves_old_prints_through_conversion_alignment_and_finish() {
    let left: Vec<_> = (0..12_000)
        .map(|i| (i * 43 % 257) as f32 / 256. - 0.5)
        .collect();
    let right = left.iter().rev().copied().collect();
    let input = DecodedBuffer::new(vec![left, right], 48_000).unwrap();
    let settings = Transform {
        reverse: true,
        mode: Mode::Beats,
        semitones: -12,
        markers: vec![Marker {
            source: 500,
            destination: 500,
        }],
        ..Default::default()
    };
    let mut old = Revision::new(
        Phrase::prepare(
            &input,
            0..12000,
            9600,
            true,
            Mode::Beats,
            &[Anchor {
                file: 6000,
                out: 4800,
            }],
        )
        .unwrap(),
    );
    let handles = [0, 1].map(|i| Arc::downgrade(old.render(i).unwrap()));
    for (at, occurrence) in [
        (Stage::Prepare, 1),
        (Stage::Convert, 3),
        // 24,000 converted samples per plane: 24 chunks plus a boxing
        // boundary. Cancel with one plane boxed and the other mid-scan.
        (Stage::CheckConversion, 37),
        (Stage::Slice(1), 1),
        (Stage::Align(1), 3),
        // 4,800 output samples per plane. Exercise both a second-plane
        // cancellation and the last check before retaining the new print.
        (Stage::CheckPrint(1), 8),
        (Stage::CheckPrint(1), 11),
        (Stage::Finish, 1),
    ] {
        let mut visits = 0;
        let result = old.repitch_while(-1200, 500_000, &mut |stage| {
            assert!(
                visits < occurrence,
                "worker continued after cancellation at {at:?}"
            );
            visits += usize::from(stage == at);
            visits < occurrence
        });
        assert!(matches!(result, Err(CANCELLED)), "missed {at:?}");
        assert_eq!(visits, occurrence);
        for (i, handle) in handles.iter().enumerate() {
            assert_eq!(handle.strong_count(), 1);
            assert!(Arc::ptr_eq(
                &handle.upgrade().unwrap(),
                old.render(i).unwrap()
            ));
        }
    }
    let cold = process(&input, 0, 12000, 9600, &settings).unwrap();
    let mut retry = old.repitch_within(-1200, 500_000).unwrap();
    for i in [1, 0] {
        for (plane, reference) in retry.render(i).unwrap().iter().zip(&cold) {
            assert!(
                plane
                    .iter()
                    .map(|x| x.to_bits())
                    .eq(reference[i * 4800..(i + 1) * 4800]
                        .iter()
                        .map(|x| x.to_bits()))
            );
        }
    }
}

#[test]
fn beatcut_budget_charges_only_live_stereo_planes_and_refuses_one_byte_short() {
    let input = DecodedBuffer::new(vec![vec![0.125; 4096], vec![-0.25; 4096]], 48_000).unwrap();
    let anchors = [
        Anchor {
            file: 3072,
            out: 1024,
        },
        Anchor {
            file: 1024,
            out: 3072,
        },
    ];
    let phrase = Phrase::prepare(&input, 0..4096, 4096, true, Mode::Beats, &anchors).unwrap();
    let mut base = Revision::new(phrase.with_pitch(-1200).unwrap());
    for i in 0..3 {
        base.render(i).unwrap();
    }
    // 8192 converted frames + 4096 output, stereo f32.
    assert_eq!(base.retained_bytes(), 98_304);
    let split = base
        .split(
            1,
            &base.phrase.slices[1],
            Anchor {
                file: 2048,
                out: 2101,
            },
        )
        .unwrap();
    // Only the middle print is replaced. Both newly rendered pieces
    // together are 2048 frames; the final print changes index, not owner.
    assert!(matches!(
        split.clone().finish_within(&base, 114_687),
        Err(OVER)
    ));
    let next = split.finish_within(&base, 114_688).unwrap();
    assert!(Arc::ptr_eq(
        next.prints[3].as_ref().unwrap(),
        base.prints[2].as_ref().unwrap()
    ));
    assert_eq!(next.retained_bytes(), 98_304);
    drop(next);
    // Up one octave: 4096 input + 2048 converted + 63 delay + 522
    // output slack + 522 chunk frames, stereo. Payload alone undercounts.
    for limit in [147_456, 152_136, 156_311] {
        let result = base.repitch_while(1200, limit, &mut |stage| {
            assert_eq!(stage, Stage::Prepare, "processed an unaffordable chunk");
            true
        });
        assert!(matches!(result, Err(OVER)));
    }
    let higher = base.repitch_within(1200, 156_312).unwrap();
    assert_eq!(higher.retained_bytes(), 49_152);
    drop(higher);
    // Unpitched: the final 1024-frame trim and all prints coexist.
    assert!(matches!(base.repitch_within(0, 139_263), Err(OVER)));
    let dry = base.repitch_within(0, 139_264).unwrap();
    assert_eq!(dry.retained_bytes(), 32_768);
    assert_eq!(base.retained_bytes(), 98_304);
    assert_eq!(payload(usize::MAX, 2), Err(OVER));
}
