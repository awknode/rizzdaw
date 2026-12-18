//! Symbolic facts about scheduled native synth attacks. Committed groove and
//! swing are already in the pattern. Never quantize or reapply them here.

use super::check;
use crate::{RenderPlan, plan::ClipSource, synth::SynthBudget};
use rizz_core::{ClipId, Document, Samples, TimeMap, TrackId};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BinaryHeap},
    ops::Range,
};

#[derive(Debug, Serialize)]
pub struct Summary {
    pub tracks: Vec<Notes>,
    pub timing: Vec<Timing>,
}

#[derive(Debug, Serialize)]
pub struct Notes {
    pub track_id: TrackId,
    pub unavailable: Option<&'static str>,
    pub onsets: usize,
    pub onsets_per_second: f64,
    pub velocity_min: Option<u8>,
    pub velocity_max: Option<u8>,
    pub repeated_phrases: Vec<Phrase>,
}

/// Four consecutive attacks with identical keys and relative rounded ticks,
/// ignoring velocity. Occurrences of a given motif must not share attacks.
#[derive(Debug, Serialize)]
pub struct Phrase {
    pub keys: [u8; 4],
    pub relative_ticks: [i64; 4],
    pub first_frame: i64,
    pub occurrences: usize,
}

/// Among B onsets within 480 rounded ticks, take the nearest in frames to
/// each distinct A onset. Ties prefer the earlier B. Positive means B is later.
#[derive(Debug, Serialize)]
pub struct Timing {
    pub track_a: TrackId,
    pub track_b: TrackId,
    pub compared: usize,
    pub aligned_frames: usize,
    pub mean_delta_ticks: Option<f64>,
    pub mean_delta_ms: Option<f64>,
    pub mean_abs_delta_ms: Option<f64>,
    pub unavailable: Option<&'static str>,
}

#[derive(Clone, Copy)]
struct Attack {
    frame: i64,
    tick: i64,
    key: u8,
    velocity: u8,
    clip: usize,
}

fn phrases(events: &[Attack]) -> Vec<Phrase> {
    let mut motifs = BTreeMap::new();
    for (i, group) in events.windows(4).enumerate() {
        if group[0].frame == group[3].frame {
            continue;
        }
        let keys = std::array::from_fn(|j| group[j].key);
        let relative_ticks = std::array::from_fn(|j| group[j].tick - group[0].tick);
        let (next, phrase) = motifs.entry((keys, relative_ticks)).or_insert((
            0,
            Phrase {
                keys,
                relative_ticks,
                first_frame: group[0].frame,
                occurrences: 0,
            },
        ));
        if i >= *next {
            phrase.occurrences += 1;
            *next = i + 4;
        }
    }
    let mut repeated: Vec<_> = motifs
        .into_values()
        .map(|(_, p)| p)
        .filter(|p| p.occurrences > 1)
        .collect();
    repeated.sort_by_key(|p| (std::cmp::Reverse(p.occurrences), p.first_frame));
    repeated.truncate(4);
    repeated
}

fn timing(a: &Notes, b: &Notes, left: &[Attack], right: &[Attack], rate: u32) -> Timing {
    let mut compared = 0;
    let mut aligned_frames = 0;
    let mut ticks = 0;
    let mut frames = 0;
    let mut absolute = 0;
    for event in left {
        let i = right.partition_point(|e| e.frame < event.frame);
        let closest = right[i.saturating_sub(1)..right.len().min(i + 1)]
            .iter()
            .filter(|e| e.tick.abs_diff(event.tick) <= 480)
            .min_by_key(|e| e.frame.abs_diff(event.frame));
        if let Some(other) = closest {
            let delta = other.frame - event.frame;
            compared += 1;
            aligned_frames += usize::from(delta == 0);
            ticks += other.tick - event.tick;
            frames += delta;
            absolute += delta.abs();
        }
    }
    let mean = |total: i64| (compared > 0).then(|| total as f64 / compared as f64);
    let ms = |n| mean(n).map(|v| v * 1000. / f64::from(rate));
    Timing {
        track_a: a.track_id,
        track_b: b.track_id,
        compared,
        aligned_frames,
        mean_delta_ticks: mean(ticks),
        mean_delta_ms: ms(frames),
        mean_abs_delta_ms: ms(absolute),
        unavailable: (compared == 0).then_some("no_nearby_onsets"),
    }
}

fn scheduled(
    doc: &Document,
    plan: &RenderPlan,
    id: TrackId,
    range: &Range<i64>,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<(Vec<Attack>, Option<&'static str>), String> {
    let map = plan.time_map();
    let source = doc.track(id).ok_or("Missing review track")?;
    let track = &plan.tracks[plan.find_track(id).ok_or("Missing scheduled track")?];
    if !track.audible {
        return Ok((vec![], Some("inactive_track")));
    }
    if track.clips.is_empty() && !source.clips().is_empty() {
        return Ok((vec![], Some("no_direct_clip_schedule")));
    }
    if source.clips().len() > 65536 {
        return Err("Too many clips for symbolic review".into());
    }
    let clips: BTreeMap<ClipId, _> = source.clips().iter().map(|c| (c.id(), c)).collect();
    let fx = crate::midi_fx::Resolved::read(doc, source)?;
    let mut events = Vec::new();
    let mut native = false;
    for (index, scheduled) in track.clips.iter().enumerate() {
        check(cancelled)?;
        if !matches!(scheduled.source, ClipSource::Synth(_))
            || scheduled.start >= range.end
            || scheduled.start + scheduled.len <= range.start
        {
            continue;
        }
        native = true;
        // Synth owns compiled lanes privately. Recover metadata with the same
        // parser, only for accepted synth sources, with actual rescaled trims.
        let clip = clips.get(&scheduled.id).ok_or("Stale clip schedule")?;
        let src = scheduled.src as i64;
        let pattern = SynthBudget::parse(clip, map, src, &fx)?.ok_or("Stale pattern schedule")?;
        for note in pattern.notes {
            let offset = note.start - src;
            if !(0..scheduled.len).contains(&offset) {
                continue;
            }
            let frame = scheduled.start + offset;
            // Same Nyquist exclusion as SynthBudget::compile.
            let hz = 440. * 2_f64.powf((f64::from(note.key) - 69.) / 12.);
            if !range.contains(&frame) || hz >= f64::from(map.sample_rate()) / 2. {
                continue;
            }
            if events.len() == 65536 {
                return Err("Too many scheduled notes".into());
            }
            events.push(Attack {
                frame,
                tick: map.samples_to_ticks(Samples(frame)).get(),
                key: note.key,
                velocity: note.velocity,
                clip: index,
            });
        }
    }
    if !native {
        return Ok((events, Some("no_scheduled_native_synth")));
    }
    // Latest clip wins; explicit audio crossfades cannot involve synths.
    events.sort_by_key(|e| (e.frame, e.key));
    let mut active = BinaryHeap::new();
    let mut next = track.clips.iter().enumerate().peekable();
    events.retain(|e| {
        while let Some((index, c)) = next.next_if(|(_, c)| c.start <= e.frame) {
            active.push((index, c.start + c.len));
        }
        while active.peek().is_some_and(|&(_, end)| end <= e.frame) {
            active.pop();
        }
        active.peek().is_some_and(|&(index, _)| index == e.clip)
    });
    Ok((events, None))
}

pub(super) fn summarize(
    doc: &Document,
    plan: &RenderPlan,
    range: &Range<i64>,
    ids: &[TrackId],
    cancelled: &mut impl FnMut() -> bool,
) -> Result<Summary, String> {
    let mut tracks = Vec::new();
    let mut distinct = Vec::new();
    let rate = plan.time_map().sample_rate();
    let seconds = (range.end - range.start) as f64 / f64::from(rate);
    for &track_id in ids {
        check(cancelled)?;
        let (mut events, unavailable) = scheduled(doc, plan, track_id, range, cancelled)?;
        tracks.push(Notes {
            track_id,
            unavailable,
            onsets: events.len(),
            onsets_per_second: events.len() as f64 / seconds,
            velocity_min: events.iter().map(|e| e.velocity).min(),
            velocity_max: events.iter().map(|e| e.velocity).max(),
            repeated_phrases: phrases(&events),
        });
        events.dedup_by_key(|e| e.frame);
        distinct.push(events);
    }
    let mut comparisons = Vec::new();
    for (i, a) in tracks.iter().enumerate() {
        for (j, b) in tracks.iter().enumerate().skip(i + 1) {
            check(cancelled)?;
            comparisons.push(timing(a, b, &distinct[i], &distinct[j], rate));
        }
    }
    Ok(Summary {
        tracks,
        timing: comparisons,
    })
}
