//! Direct instruments only. A compatibility print needs a new WAV and key.
use super::*;
use rizz_engine::{automation::Point, forge_node::lanes::Lanes};

impl DocumentController {
    /// Replace a complete signed lane as one history entry. The revision is
    /// the one that supplied the points, including for deletions and undo.
    pub fn edit_matrix_depth(
        &mut self,
        target: rizz_vm::forge::Target,
        number: u8,
        points: Vec<Point>,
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
        let old = lanes.lanes.iter().find(|lane| lane.target == key);
        let unchanged = old.map_or(points.is_empty(), |lane| lane.points == points);
        lanes
            .set_depth(&slot, &key, points)
            .map_err(anyhow::Error::msg)?;
        if unchanged {
            return Ok(());
        }
        let payload = lanes.apply(track).map_err(anyhow::Error::msg)?;
        let replacement = (**track).clone().with_passthrough(payload);
        let next = replace_track(doc, target.track, replacement)?;
        self.commit_live_edit(
            next,
            target.track,
            slot,
            format!("Matrix {number} depth automation"),
        )
    }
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
