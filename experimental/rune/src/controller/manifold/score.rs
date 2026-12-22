//! Editable absolute project ticks. Build once on a worker, preserve the
//! occurrence identity on both edges and slice without allocating per block.
use anyhow::{Result, ensure};
use rizz_core::{Ticks, TimeMap};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub occurrence: i32,
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
    pub start: i64,
    pub duration: i64,
}

pub(super) fn validate(notes: &[Note]) -> Result<()> {
    ensure!(notes.len() <= 4096, "Too many notes in a native part");
    let mut seen = BTreeSet::new();
    for note in notes {
        ensure!(
            note.start >= 0 && note.duration > 0 && note.start.checked_add(note.duration).is_some(),
            "Invalid note position"
        );
        ensure!(
            note.channel < 16 && note.key < 128 && (1..=127).contains(&note.velocity),
            "Invalid MIDI note"
        );
        ensure!(seen.insert(note.occurrence), "Duplicate note occurrence");
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub frame: i64,
    pub occurrence: i32,
    pub channel: u8,
    pub key: u8,
    /// None is the matching release. Zero-velocity attacks cannot enter a score.
    pub velocity: Option<u8>,
}

pub struct Schedule(Vec<Edge>);

impl Schedule {
    pub fn prepare(notes: &[Note], map: &impl TimeMap) -> Result<Self> {
        validate(notes)?;
        let mut edges = Vec::with_capacity(notes.len() * 2);
        for n in notes {
            let start = map.ticks_to_samples(Ticks(n.start)).get();
            let end = map.ticks_to_samples(Ticks(n.start + n.duration)).get();
            ensure!(
                start >= 0 && end > start && end < i64::MAX,
                "Unrepresentable note span"
            );
            let attack = Edge {
                frame: start,
                occurrence: n.occurrence,
                channel: n.channel,
                key: n.key,
                velocity: Some(n.velocity),
            };
            edges.push(attack);
            edges.push(Edge {
                frame: end,
                velocity: None,
                ..attack
            });
        }
        // Stable sort: release before re-attack; simultaneous attacks keep score order.
        edges.sort_by_key(|e| (e.frame, e.velocity.is_some()));
        Ok(Self(edges))
    }

    /// Half-open interval [start, start + frames). A contiguous render starts
    /// from project zero; a seek needs a fresh state plus preroll.
    pub fn window(&self, start: i64, frames: u32) -> &[Edge] {
        let end = start.saturating_add(i64::from(frames));
        let from = self.0.partition_point(|e| e.frame < start);
        let to = self.0.partition_point(|e| e.frame < end);
        &self.0[from..to]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{ConstantTempoMap, TempoBpm};

    fn note(occurrence: i32, start: i64) -> Note {
        Note {
            occurrence,
            channel: 1,
            key: 60,
            velocity: 101,
            start,
            duration: 960,
        }
    }

    #[test]
    fn overlap_retrigger_and_partition_boundaries() -> Result<()> {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48_000)?;
        let schedule = Schedule::prepare(
            &[note(9, 960), note(-23, 0), note(42, 480), note(-7, 960)],
            &map,
        )?;
        let edges = schedule.window(0, 48001);
        assert_eq!(
            edges
                .iter()
                .map(|e| (e.frame, e.occurrence, e.velocity))
                .collect::<Vec<_>>(),
            [
                (0, -23, Some(101)),
                (12000, 42, Some(101)),
                (24000, -23, None),
                (24000, 9, Some(101)),
                (24000, -7, Some(101)),
                (36000, 42, None),
                (48000, 9, None),
                (48000, -7, None)
            ]
        );
        let mut split = Vec::new();
        let mut start = 0;
        for size in [1, 11999, 12000, 0, 1, 23999, 1] {
            split.extend_from_slice(schedule.window(start, size));
            start += i64::from(size);
        }
        assert_eq!(split, edges);
        Ok(())
    }

    #[test]
    fn refuse_invalid_or_colliding_note_before_scheduling() -> Result<()> {
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48_000)?;
        for rejected in [
            note(3, 1),
            note(4, -1),
            note(4, i64::MAX),
            Note {
                channel: 16,
                ..note(4, 0)
            },
            Note {
                duration: 0,
                ..note(4, 0)
            },
            Note {
                velocity: 0,
                ..note(4, 0)
            },
            Note {
                key: 128,
                ..note(4, 0)
            },
        ] {
            assert!(Schedule::prepare(&[note(3, 0), rejected], &map).is_err());
        }
        Ok(())
    }
}
