//! Direct instruments only. A compatibility print needs a new WAV and key.
use super::*;
use rizz_core::time::TICKS_PER_BAR as BAR;
use rizz_engine::{
    automation::{MAX_POINTS, Point, Shape},
    forge_node::lanes::Lanes,
};
use std::ops::Range;

const LAST_TICK: i64 = 1_000_000_000;

// The offset is nonnegative and less than BAR. Round each original offset
// independently, with half ticks going later, never accumulating deltas.
fn scaled_tick(tick: i64, start: i64, double: bool) -> i64 {
    let offset = tick - start;
    start + if double { offset * 2 } else { (offset + 1) / 2 }
}

impl DocumentController {
    /// Replace a complete signed lane as one history entry. The revision is
    /// the one that supplied the points, including for deletions and undo.
    pub fn edit_matrix_depth(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        points: Vec<Point>,
    ) -> Result<()> {
        self.update_matrix_depth(target, number, "depth automation", |_| Ok(points))
    }

    /// Stored points in the half-open bar starting at the playhead. Input is
    /// a sorted, validated lane from Lanes::read, not a sampled envelope.
    pub fn matrix_depth_region(points: &[Point], start: i64) -> Result<Range<usize>, &'static str> {
        if !(0..=LAST_TICK).contains(&start) {
            return Err("Playhead outside the depth lane timeline");
        }
        let lower = |tick| points.partition_point(|p| p.tick < tick);
        let source = lower(start)..lower(start + BAR);
        if source.is_empty() {
            return Err("No depth points in the bar starting at the playhead");
        }
        Ok(source)
    }

    /// Shape belongs to the point leaving for the next one, including the
    /// last selected point even if its segment runs beyond the bar.
    pub fn shape_matrix_depth_bar(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        start: i64,
        shape: Shape,
    ) -> Result<()> {
        let label = match shape {
            Shape::Step => "step depth bar",
            Shape::Linear => "linear depth bar",
            Shape::Curved => "curve depth bar",
        };
        self.update_matrix_depth(target, number, label, |points| {
            let source = Self::matrix_depth_region(points, start).map_err(anyhow::Error::msg)?;
            let mut next = points.to_vec();
            for p in &mut next[source] {
                p.shape = shape;
            }
            Ok(next)
        })
    }

    /// Check actual destinations without allocating a lane for the UI.
    /// Expansion may use a gap, but never jump over an unselected point.
    pub fn matrix_depth_scale_range(
        points: &[Point],
        start: i64,
        double: bool,
    ) -> Result<Range<usize>, &'static str> {
        let source = Self::matrix_depth_region(points, start)?;
        let mut last = start - 1;
        let mut moved = false;
        for p in &points[source.clone()] {
            let tick = scaled_tick(p.tick, start, double);
            if tick <= last {
                return Err("Halving time would merge depth points on the same tick");
            }
            if tick > LAST_TICK {
                return Err("Doubling time would exceed the depth lane timeline");
            }
            moved |= tick != p.tick;
            last = tick;
        }
        if points.get(source.end).is_some_and(|p| p.tick <= last) {
            return Err("Doubling time would reach or cross another depth point");
        }
        if !moved {
            return Err("Scaling would leave every depth point on its current tick");
        }
        Ok(source)
    }

    pub fn scale_matrix_depth_bar(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        start: i64,
        double: bool,
    ) -> Result<()> {
        let label = if double {
            "double depth time"
        } else {
            "halve depth time"
        };
        self.update_matrix_depth(target, number, label, |points| {
            let source = Self::matrix_depth_scale_range(points, start, double)
                .map_err(anyhow::Error::msg)?;
            let mut next = points.to_vec();
            for p in &mut next[source] {
                p.tick = scaled_tick(p.tick, start, double);
            }
            Ok(next)
        })
    }

    /// The downbeat after the destination belongs to the next bar.
    pub fn matrix_depth_bar_range(
        points: &[Point],
        start: i64,
        copy: bool,
    ) -> Result<Range<usize>, &'static str> {
        // Require the whole destination to fit, even for a sparse pattern.
        // The last legal Forge point is inclusive. Check before adding ticks.
        if !(0..=LAST_TICK - (2 * BAR - 1)).contains(&start) {
            return Err("Not enough timeline left for a full destination bar");
        }
        let source = Self::matrix_depth_region(points, start)?;
        if points
            .get(source.end)
            .is_some_and(|p| p.tick < start + 2 * BAR)
        {
            return Err("The next bar already contains depth points");
        }
        if copy && points.len() + source.len() > MAX_POINTS {
            return Err("Copy would exceed the depth lane point limit");
        }
        Ok(source)
    }

    /// Copy or move the stored points one bar forward without re-sampling
    /// signed values, changing outgoing curves or overwriting other points.
    pub fn shift_matrix_depth_bar(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        start: i64,
        copy: bool,
    ) -> Result<()> {
        let label = if copy {
            "copy depth bar"
        } else {
            "move depth bar"
        };
        self.update_matrix_depth(target, number, label, |points| {
            let source =
                Self::matrix_depth_bar_range(points, start, copy).map_err(anyhow::Error::msg)?;
            let mut next = points.to_vec();
            if copy {
                next.splice(
                    source.end..source.end,
                    points[source].iter().map(|p| Point {
                        tick: p.tick + BAR,
                        ..*p
                    }),
                );
            } else {
                for p in &mut next[source] {
                    p.tick += BAR;
                }
            }
            Ok(next)
        })
    }

    fn update_matrix_depth(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        label: &str,
        edit: impl FnOnce(&[Point]) -> Result<Vec<Point>>,
    ) -> Result<()> {
        self.ensure_forge_editable(target.track)?;
        ensure!(
            !self.audio.handle.status().snapshot().playing,
            "Stop playback to edit depth points"
        );
        ensure!(
            self.document_revision() == target.revision,
            "Matrix changed · reopen Forge"
        );
        let doc = self.project();
        let track = doc.track(target.track).context("Missing Forge track")?;
        ensure!(
            live::checked_marker(track)?,
            "Depth automation needs editable Forge MIDI"
        );
        let slot = track
            .native_instrument()
            .context("Missing Forge instrument")?
            .clone();
        ensure!(
            slot.enabled && slot.id == target.slot,
            "Forge instrument changed or disabled"
        );
        let key = format!("forge.matrix.{number}.depth");
        let mut lanes = Lanes::read(track).map_err(anyhow::Error::msg)?;
        let old = lanes
            .lanes
            .iter()
            .find(|lane| lane.target == key)
            .map_or(&[][..], |lane| lane.points.as_slice());
        let points = edit(old)?;
        let unchanged = old == points.as_slice();
        lanes
            .set_depth(&slot, &key, points)
            .map_err(anyhow::Error::msg)?;
        if unchanged {
            return Ok(());
        }
        let payload = lanes.apply(track).map_err(anyhow::Error::msg)?;
        let replacement = (**track).clone().with_passthrough(payload);
        let next = replace_track(doc, target.track, replacement)?;
        self.commit_live_edit(next, target.track, slot, format!("Matrix {number} {label}"))
    }
}

#[cfg(test)]
#[test]
fn depth_time_preflight_rejects_collapsed_ticks_crossings_and_overflow() {
    let point = |tick| Point {
        tick,
        value: -1.,
        shape: Shape::Linear,
    };
    let scale = DocumentController::matrix_depth_scale_range;
    assert!(scale(&[], 0, true).is_err());
    assert!(scale(&[point(0)], i64::MAX, true).is_err());
    assert!(scale(&[point(0)], -1, false).is_err());
    assert!(scale(&[point(20), point(21)], 20, false).is_err()); // no change
    assert!(scale(&[point(21), point(22)], 20, false).is_err()); // both round to 21
    // The downbeat is outside the source; even crossing without an exact
    // collision would change the order of the automation.
    for next in [3840, 3999, 4000] {
        assert!(scale(&[point(2000), point(next)], 0, true).is_err());
    }
    assert_eq!(scale(&[point(2000), point(4001)], 0, true), Ok(0..1));
    assert_eq!(scale(&[point(999_999_990)], 999_999_980, true), Ok(0..1));
    assert!(scale(&[point(999_999_991)], 999_999_980, true).is_err());
}

#[cfg(test)]
#[test]
fn depth_time_scales_from_playhead_without_rebinding_or_resampling() -> Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = DocumentController::create(&dir.path().join("Time.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let track = ctl.add_forge_track("Gold Finch")?;
    let mut target = rizz_vm::forge::Target {
        track,
        slot: ctl
            .project()
            .track(track)
            .unwrap()
            .native_instrument()
            .unwrap()
            .id,
        revision: ctl.document_revision(),
    };
    let point = |tick, value, shape| Point { tick, value, shape };
    let before = point(119, 0., Shape::Linear);
    let first = point(123, -0.8125, Shape::Step);
    let last = point(3959, 0.625, Shape::Curved);
    let after = point(7799, -1., Shape::Step);
    ctl.edit_matrix_depth(target, 1, vec![before, first, last, after])?;
    let original = ctl.project().clone();
    for (double, a, b) in [(false, 122, 2040), (true, 126, 7798)] {
        // Even after undo to the same snapshot a stale address cannot act.
        assert!(ctl.scale_matrix_depth_bar(target, 1, 120, double).is_err());
        target.revision = ctl.document_revision();
        let replaced = rizz_vm::forge::Target {
            slot: DeviceId::new(),
            ..target
        };
        assert!(
            ctl.shape_matrix_depth_bar(replaced, 1, 120, Shape::Linear)
                .is_err()
        );
        assert!(ctl.scale_matrix_depth_bar(target, 16, 120, double).is_err());
        assert!(Arc::ptr_eq(&original, ctl.project()));
        ctl.scale_matrix_depth_bar(target, 1, 120, double)?;
        assert_eq!(ctl.document_revision(), target.revision + 1);
        let owner = ctl.project().track(track).unwrap();
        let bank = Lanes::read(owner).unwrap();
        assert_eq!(
            bank.lanes[0].points,
            [
                before,
                Point { tick: a, ..first },
                Point { tick: b, ..last },
                after
            ]
        );
        bank.check_instrument(owner.native_instrument().unwrap())
            .map_err(anyhow::Error::msg)?;
        assert!(ctl.undo()? && Arc::ptr_eq(&original, ctl.project()));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn depth_bar_preflight_checks_the_whole_destination_and_lane_capacity() {
    let point = |tick| Point {
        tick,
        value: -0.5,
        shape: Shape::Step,
    };
    let range = DocumentController::matrix_depth_bar_range;
    for copy in [true, false] {
        assert!(range(&[], 0, copy).is_err());
        for start in [-1, 999_992_322, i64::MAX] {
            assert!(range(&[point(start)], start, copy).is_err());
        }
        // The last source tick maps to exactly 1,000,000,000.
        assert_eq!(range(&[point(999_996_160)], 999_992_321, copy), Ok(0..1));
        for collision in [3840, 5321, 7679] {
            assert!(range(&[point(12), point(collision)], 0, copy).is_err());
        }
    }
    let mut full = vec![point(0)];
    full.extend((7680..11775).map(point));
    assert!(range(&full, 0, true).is_err());
    assert_eq!(range(&full, 0, false), Ok(0..1));
    full.pop();
    assert_eq!(range(&full, 0, true), Ok(0..1));
}

#[cfg(test)]
#[test]
fn depth_bar_edits_keep_boundaries_shapes_and_one_undo_per_action() -> Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = DocumentController::create(&dir.path().join("Bars.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let track = ctl.add_forge_track("Gold Finch")?;
    let mut target = rizz_vm::forge::Target {
        track,
        slot: ctl
            .project()
            .track(track)
            .unwrap()
            .native_instrument()
            .unwrap()
            .id,
        revision: ctl.document_revision(),
    };
    let before = Point {
        tick: 119,
        value: 0.,
        shape: Shape::Linear,
    };
    let first = Point {
        tick: 120,
        value: -0.875,
        shape: Shape::Curved,
    };
    let last = Point {
        tick: 3959,
        value: 1.,
        shape: Shape::Step,
    };
    let after = Point {
        tick: 7800,
        ..before
    };
    ctl.edit_matrix_depth(target, 1, vec![before, first, last, after])?;
    let original = ctl.project().clone();
    let shifted_first = Point {
        tick: 3960,
        ..first
    };
    let shifted_last = Point { tick: 7799, ..last };
    for copy in [true, false] {
        // Also stale after undo to the identical Arc.
        assert!(ctl.shift_matrix_depth_bar(target, 1, 120, copy).is_err());
        target.revision = ctl.document_revision();
        let replaced = rizz_vm::forge::Target {
            slot: DeviceId::new(),
            ..target
        };
        assert!(ctl.shift_matrix_depth_bar(replaced, 1, 120, copy).is_err());
        assert!(ctl.shift_matrix_depth_bar(target, 16, 120, copy).is_err());
        // A one-tick offset puts the untouched point at 7800 inside the destination.
        assert!(ctl.shift_matrix_depth_bar(target, 1, 121, copy).is_err());
        assert!(Arc::ptr_eq(&original, ctl.project()));
        ctl.shift_matrix_depth_bar(target, 1, 120, copy)?;
        assert_eq!(ctl.document_revision(), target.revision + 1);
        let lanes = Lanes::read(ctl.project().track(track).unwrap()).unwrap();
        let expected = if copy {
            vec![before, first, last, shifted_first, shifted_last, after]
        } else {
            vec![before, shifted_first, shifted_last, after]
        };
        assert_eq!(lanes.lanes[0].points, expected);
        assert!(ctl.undo()? && Arc::ptr_eq(&original, ctl.project()));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn matrix_depth_is_revision_checked_undoable_and_portable() -> Result<()> {
    let dir = rizzdaw_cli::Staging::new(&std::env::temp_dir())?;
    let path = DocumentController::create(&dir.path().join("Matrix.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    let original = ctl.project().clone();
    let target = rizz_vm::forge::Target {
        track: id,
        slot: original.track(id).unwrap().native_instrument().unwrap().id,
        revision: ctl.document_revision(),
    };
    let points = vec![
        Point {
            tick: 0,
            value: -0.5,
            shape: Shape::Linear,
        },
        Point {
            tick: 960,
            value: 0.75,
            shape: Shape::Step,
        },
    ];
    assert!(ctl.edit_matrix_depth(target, 16, points.clone()).is_err());
    ctl.edit_matrix_depth(target, 1, points.clone())?;
    let edited = ctl.project().clone();
    assert!(ctl.edit_matrix_depth(target, 1, vec![]).is_err());
    assert!(ctl.undo()? && Arc::ptr_eq(&original, ctl.project()));
    assert!(ctl.redo()? && Arc::ptr_eq(&edited, ctl.project()));
    let saved = dir.path().join("Portable.rizz");
    ctl.save_as(&saved)?;
    let mut reopened = DocumentController::open(saved, true)?;
    let owner = reopened.project().track(id).unwrap();
    assert_eq!(
        owner.native_instrument(),
        original.track(id).unwrap().native_instrument()
    );
    assert_eq!(Lanes::read(owner).unwrap().lanes[0].points, points);
    reopened.edit_matrix_depth(
        rizz_vm::forge::Target {
            revision: reopened.document_revision(),
            ..target
        },
        1,
        vec![],
    )?;
    assert!(
        Lanes::read(reopened.project().track(id).unwrap())
            .unwrap()
            .lanes
            .is_empty()
    );
    Ok(())
}
