//! Control-thread recording of one existing rack macro lane. The host owns
//! transport, preview, project lifetime and the single undo transaction.
use super::Lane;
use crate::automation::{Point, Shape};
use rizz_core::TrackId;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Read,
    Touch,
    Latch,
    Write,
}

#[derive(Debug, Clone, Copy)]
pub enum Action {
    /// Supply the held base value (never the modulated result) every frame.
    Frame {
        mode: Mode,
        point: Point,
        playing: bool,
        touched: bool,
    },
    /// End at the last recorded point without sampling again.
    Finish,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Idle,
    Preview(f64),
    Commit(Lane),
}

#[derive(Clone)]
pub struct Pass {
    owner: TrackId,
    generation: u64,
    original: Lane,
    written: Lane,
}

impl Pass {
    pub fn target(&self) -> &str {
        &self.original.target
    }

    /// Keep one slot per owner and editor epoch. Pass the current lane and
    /// edit generation each time. Clear preview on error, discard or commit.
    /// On Commit, return to Read, apply once against this same revision and
    /// clear the slot on success. Drop the slot to discard without editing.
    ///
    /// # Errors
    /// Rejects invalid recording frames (even on rewind), stale passes, point
    /// overflow and guards that would split a changing Curved segment. Stop,
    /// Read and Touch release ignore their frame's point. A failed sample
    /// discards the pass; stale and unmergeable passes remain for discard.
    pub fn update(
        slot: &mut Option<Self>,
        owner: TrackId,
        generation: u64,
        lane: &Lane,
        action: Action,
    ) -> Result<Outcome, String> {
        if let Some(pass) = slot {
            if pass.owner != owner || pass.generation != generation || pass.original != *lane {
                return Err("Project edited during pass · discard the pass".into());
            }
        } else {
            let Action::Frame {
                mode,
                playing: true,
                touched,
                ..
            } = action
            else {
                return Ok(Outcome::Idle);
            };
            if mode == Mode::Read || (mode != Mode::Write && !touched) {
                return Ok(Outcome::Idle);
            }
            super::index(&lane.target)?;
            lane.validate_points()?;
            *slot = Some(Self {
                owner,
                generation,
                original: lane.clone(),
                written: Lane {
                    target: lane.target.clone(),
                    points: vec![],
                },
            });
        }
        let pass = slot.as_mut().ok_or("Missing macro pass")?;
        if let Action::Frame {
            mode,
            point,
            playing: true,
            touched,
        } = action
            && mode != Mode::Read
            && (mode != Mode::Touch || touched)
        {
            if !super::valid(&point) {
                *slot = None;
                return Err("Expected a nonnegative tick and normalized macro value".into());
            }
            if pass
                .written
                .points
                .last()
                .is_some_and(|q| point.tick < q.tick)
            {
                return pass.merged().map(Outcome::Commit);
            }
            if let Err(e) = pass.sample(point) {
                *slot = None;
                return Err(e);
            }
            return Ok(Outcome::Preview(point.value));
        }
        pass.merged().map(Outcome::Commit)
    }

    fn sample(&mut self, p: Point) -> Result<(), String> {
        let points = &mut self.written.points;
        if let [.., a, b] = points.as_slice()
            && a.value == p.value
            && b.value == p.value
            && p.tick > b.tick
        {
            points.pop();
        }
        self.written.put(p)
    }

    fn merged(&self) -> Result<Lane, String> {
        let mut lane = self.original.clone();
        let points = &self.written.points;
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Ok(lane);
        };
        lane.points
            .retain(|p| p.tick < first.tick || p.tick > last.tick);
        for tick in [first.tick - 1, last.tick.saturating_add(1)] {
            if tick >= 0 && tick != last.tick && !lane.points.iter().any(|p| p.tick == tick) {
                // A new endpoint would restart smoothstep on the untouched
                // side, even though the value at the guard itself is exact.
                let original = &self.original.points;
                let i = original.partition_point(|p| p.tick < tick);
                let left = original[..i].last();
                if let (Some(a), Some(b)) = (left, original.get(i))
                    && a.shape == Shape::Curved
                    && a.value != b.value
                {
                    return Err("Cannot split a Curved macro segment · discard the pass".into());
                }
                lane.put(Point {
                    tick,
                    value: self.original.at(tick).ok_or("Missing macro lane")?,
                    shape: left.map_or(Shape::Step, |p| p.shape),
                })?;
            }
        }
        for &p in points {
            lane.put(p)?;
        }
        Ok(lane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(tick: i64, value: f64) -> Point {
        Point {
            tick,
            value,
            shape: Shape::Linear,
        }
    }

    fn lane() -> Lane {
        Lane {
            target: "rack.macro.1".into(),
            points: vec![point(0, 0.), point(100, 1.)],
        }
    }

    fn frame(mode: Mode, tick: i64, value: f64, touched: bool) -> Action {
        Action::Frame {
            mode,
            point: point(tick, value),
            playing: true,
            touched,
        }
    }

    #[test]
    fn touch_waits_then_punches_out_before_release() {
        let mut slot = None;
        let owner = TrackId::new();
        let mut send = |a| Pass::update(&mut slot, owner, 1, &lane(), a).unwrap();
        assert_eq!(send(frame(Mode::Touch, 20, 0.5, false)), Outcome::Idle);
        assert_eq!(
            send(frame(Mode::Touch, 24, 0.8, true)),
            Outcome::Preview(0.8)
        );
        let Outcome::Commit(result) = send(frame(Mode::Touch, 30, 0.1, false)) else {
            panic!("release should commit");
        };
        assert_eq!(result.at(23), Some(0.23));
        assert_eq!(result.at(24), Some(0.8));
        assert_eq!(result.at(25), Some(0.25));
        assert_eq!(result.points.len(), 5);
    }

    #[test]
    fn write_replaces_same_tick_and_ends_before_stop_read_or_rewind() {
        for end in [
            Action::Frame {
                mode: Mode::Write,
                point: point(70, 0.),
                playing: false,
                touched: false,
            },
            frame(Mode::Read, 70, 0., true),
            frame(Mode::Write, 2, 0., true),
        ] {
            let mut slot = None;
            let owner = TrackId::new();
            let mut send = |a| Pass::update(&mut slot, owner, 1, &lane(), a).unwrap();
            for value in [0.1, 0.8] {
                assert_eq!(
                    send(frame(Mode::Write, 50, value, false)),
                    Outcome::Preview(value)
                );
            }
            let Outcome::Commit(result) = send(end) else {
                panic!("expected completed write");
            };
            assert_eq!(result.points.len(), 5);
            assert_eq!(result.points[2], point(50, 0.8));
        }
    }

    #[test]
    fn active_invalid_rewinds_discard_but_valid_rewind_and_unsampled_ends_commit() {
        let owner = TrackId::new();
        let original = lane();
        let start = frame(Mode::Write, 10, 0.75, false);
        for bad in [
            frame(Mode::Write, -1, 0.1, false),
            frame(Mode::Latch, 2, f64::NAN, false),
            frame(Mode::Touch, 2, 1.1, true),
        ] {
            let mut slot = None;
            Pass::update(&mut slot, owner, 1, &original, start).unwrap();
            assert!(Pass::update(&mut slot, owner, 1, &original, bad).is_err());
            assert!(slot.is_none());
        }
        for end in [
            frame(Mode::Write, 2, 0.1, false),
            frame(Mode::Read, -1, f64::NAN, true),
            frame(Mode::Touch, -1, f64::NAN, false),
            Action::Frame {
                mode: Mode::Write,
                point: point(-1, f64::NAN),
                playing: false,
                touched: true,
            },
            Action::Finish,
        ] {
            let mut slot = None;
            Pass::update(&mut slot, owner, 1, &original, start).unwrap();
            let Outcome::Commit(result) =
                Pass::update(&mut slot, owner, 1, &original, end).unwrap()
            else {
                panic!("expected punch-out");
            };
            assert_eq!(result.points.len(), 5);
            assert_eq!(
                result.points[1..4],
                [point(9, 0.09), point(10, 0.75), point(11, 0.11)]
            );
        }
    }

    #[test]
    fn refuse_curved_splits_on_either_side_but_allow_adjacent_punches() {
        let owner = TrackId::new();
        let mut original = lane();
        original.points[0].shape = Shape::Curved;
        assert_eq!(original.at(25), Some(0.15625));
        assert_eq!(original.at(50), Some(0.5));
        assert_eq!(original.at(75), Some(0.84375));
        // Both guards interior, left only, right only (including endpoint edits).
        for tick in [51, 100, 0] {
            let mut slot = None;
            let start = frame(Mode::Write, tick, 0.25, false);
            Pass::update(&mut slot, owner, 1, &original, start).unwrap();
            let error = Pass::update(&mut slot, owner, 1, &original, Action::Finish).unwrap_err();
            assert!(error.contains("Curved"));
            assert!(slot.is_some());
        }
        original.points.push(point(200, 0.));
        let mut slot = None;
        let start = frame(Mode::Write, 101, 0.25, false);
        Pass::update(&mut slot, owner, 1, &original, start).unwrap();
        let Outcome::Commit(result) =
            Pass::update(&mut slot, owner, 1, &original, Action::Finish).unwrap()
        else {
            panic!("existing left guard must preserve the whole curve");
        };
        assert_eq!(result.at(100), Some(1.));
        assert_eq!(result.at(101), Some(0.25));
        assert_eq!(result.at(102), Some(0.98));
        for tick in (0..=100).chain(102..=200) {
            assert!((result.at(tick).unwrap() - original.at(tick).unwrap()).abs() < 1e-12);
        }
    }

    #[test]
    fn latch_holds_and_coalesces_until_finish() {
        let mut slot = None;
        let owner = TrackId::new();
        let mut send = |a| Pass::update(&mut slot, owner, 1, &lane(), a).unwrap();
        assert_eq!(send(frame(Mode::Latch, 5, 0.2, false)), Outcome::Idle);
        for tick in [10, 20, 30, 40] {
            assert_eq!(
                send(frame(Mode::Latch, tick, 0.75, tick == 10)),
                Outcome::Preview(0.75)
            );
        }
        let Outcome::Commit(result) = send(Action::Finish) else {
            panic!("finish should commit");
        };
        assert_eq!(result.points.len(), 6);
        assert_eq!(&result.points[2..4], &[point(10, 0.75), point(40, 0.75)]);
    }

    #[test]
    fn stale_owner_revision_or_lane_cannot_finish() {
        let mut slot = None;
        let id = TrackId::new();
        let start = frame(Mode::Write, 10, 0.5, false);
        Pass::update(&mut slot, id, 1, &lane(), start).unwrap();
        let mut changed = lane();
        changed.points[0].value = 0.5;
        for (owner, revision, current) in [
            (TrackId::new(), 1, lane()),
            (id, 2, lane()),
            (id, 1, changed),
        ] {
            assert!(Pass::update(&mut slot, owner, revision, &current, Action::Finish).is_err());
            assert!(slot.is_some());
        }
    }

    #[test]
    fn reject_invalid_samples_and_bound_both_recording_and_merge() {
        let mut slot = None;
        let id = TrackId::new();
        let original = lane();
        let write = |tick, value| frame(Mode::Write, tick, value, false);
        for bad in [write(-1, 0.), write(0, f64::NAN), write(0, 1.1)] {
            assert!(Pass::update(&mut slot, id, 1, &original, bad).is_err());
            assert!(slot.is_none());
        }
        for tick in 0..4096 {
            let action = write(tick, if tick % 2 == 0 { 0. } else { 1. });
            Pass::update(&mut slot, id, 1, &original, action).unwrap();
        }
        // The right guard would be point 4097; never publish a partial lane.
        assert!(Pass::update(&mut slot, id, 1, &original, Action::Finish).is_err());
        assert!(slot.is_some());
        assert!(Pass::update(&mut slot, id, 1, &original, write(4096, 0.)).is_err());
        assert!(slot.is_none());
    }
}
