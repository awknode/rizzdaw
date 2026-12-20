//! Trial budget for PCM payloads owned by one phrase worker. A job holds
//! one immutable previous revision and one candidate. Borrowed file data,
//! allocator overhead and private sinc filter workspace are separate costs.
use super::*;
use std::mem::{size_of, size_of_val};

const OVER: &str = "Phrase PCM budget exceeded";

fn payload(frames: usize, channels: usize) -> Result<usize, &'static str> {
    frames
        .checked_mul(channels)
        .and_then(|n| n.checked_mul(size_of::<f32>()))
        .ok_or(OVER)
}

impl Revision<'_> {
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
        let p = &self.phrase;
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
        let candidate = Self::new(p.clone().with_pitch(cents)?);
        candidate.finish_within(self, limit)
    }

    // Count pointers, not ordinals: a split or join can move every later
    // print. Check all future allocations before rendering the first miss.
    fn finish_within(mut self, old: &Self, limit: usize) -> Result<Self, &'static str> {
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
        for i in 0..self.prints.len() {
            self.render(i)?;
        }
        Ok(self)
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
    // Up one octave: an independent 2048-frame conversion, then 4096 frames
    // of new output. The previous revision remains playable throughout.
    assert!(matches!(base.repitch_within(1200, 147_455), Err(OVER)));
    let higher = base.repitch_within(1200, 147_456).unwrap();
    assert_eq!(higher.retained_bytes(), 49_152);
    drop(higher);
    // Unpitched: the final 1024-frame trim and all prints coexist.
    assert!(matches!(base.repitch_within(0, 139_263), Err(OVER)));
    let dry = base.repitch_within(0, 139_264).unwrap();
    assert_eq!(dry.retained_bytes(), 32_768);
    assert_eq!(base.retained_bytes(), 98_304);
    assert_eq!(payload(usize::MAX, 2), Err(OVER));
}
