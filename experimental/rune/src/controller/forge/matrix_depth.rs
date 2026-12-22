//! Direct instruments only. A compatibility print needs a new WAV and key.
use super::*;
use rizz_core::time::TICKS_PER_BAR as BAR;
use rizz_engine::{
    automation::{MAX_POINTS, Point},
    forge_node::lanes::Lanes,
};
use std::ops::Range;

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

    /// Preflight a sorted lane from Lanes::read. Source and destination are
    /// half-open: the downbeat after the destination belongs to the next bar.
    pub fn matrix_depth_bar_range(
        points: &[Point],
        start: i64,
        copy: bool,
    ) -> Result<Range<usize>, &'static str> {
        // Require the whole destination to fit, even for a sparse pattern.
        // The last legal Forge point is inclusive. Check before adding ticks.
        if !(0..=1_000_000_000 - (2 * BAR - 1)).contains(&start) {
            return Err("Not enough timeline left for a full destination bar");
        }
        let lower = |tick| points.partition_point(|p| p.tick < tick);
        let source = lower(start)..lower(start + BAR);
        if source.is_empty() {
            return Err("No depth points in the bar starting at the playhead");
        }
        if source.end != lower(start + 2 * BAR) {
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
fn depth_bar_preflight_checks_the_whole_destination_and_lane_capacity() {
    use rizz_engine::automation::Shape;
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
    use rizz_engine::automation::Shape;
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
    use rizz_engine::automation::Shape;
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
