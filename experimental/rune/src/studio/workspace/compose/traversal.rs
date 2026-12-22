//! Navigate the current Compose geometry without persisting pixel positions.
use super::{Compose, Panel};
use rizz_workspace_model::{
    DockingRestrictions, DropEdge, RestrictedPanelDockingRequest, WindowId, WorkspaceCommand,
    plan_directional_focus, plan_next_restricted_keyboard_panel_move,
};

impl Compose {
    /// Select an already mounted editor. Forge has its own controls and no
    /// editor tab, so exclude it before ranking, not after picking a neighbor.
    pub fn focus_direction(&mut self, [w, h]: [f32; 2], direction: DropEdge) -> Option<Panel> {
        if self.previewing() || w <= 0. || h <= 0. {
            return None;
        }
        let (mut solution, _, _) = self.solution(w, h)?;
        solution.panels.retain(|p| p.panel != Panel::Forge.id());
        let plan =
            plan_directional_focus(&solution, self.selected.id(), direction, &[WindowId::MAIN])
                .ok()??;
        let [WorkspaceCommand::ActivateTab { panel }] = plan.commands() else {
            return None;
        };
        let editor = Self::panel(*panel)?;
        let mut tx = self.model.begin_transaction();
        plan.execute(&mut tx, &self.catalog).ok()?;
        tx.commit(&mut self.model, &self.catalog).ok()?;
        self.selected = editor;
        Some(editor)
    }

    /// Commit the first directional edge drop that can also be previewed at
    /// this size. As with the grip, a split beside Forge is a legal target.
    pub fn move_direction(&mut self, size: [f32; 2], direction: DropEdge) -> bool {
        if self.previewing() {
            return false;
        }
        let Some((bounds, solution)) = self.drop_surface(size) else {
            return false;
        };
        let request = RestrictedPanelDockingRequest {
            panel: self.selected.id(),
            direction,
            ids: self.drop_ids(),
            activate: true,
        };
        let mut restrictions = DockingRestrictions {
            pinned_moving_panels: vec![Panel::Forge.id()],
            allow_center: false,
            ..Default::default()
        };
        // One edge per group in this direction. Each failed fit excludes
        // one more group for this move only, keeping the solved geometry intact.
        for _ in 0..solution.panels.len() {
            let Some(step) = plan_next_restricted_keyboard_panel_move(
                &self.model,
                &self.catalog,
                &solution,
                request,
                &restrictions,
            )
            .ok()
            .and_then(|result| result.legal) else {
                return false;
            };
            let mut tx = self.model.begin_transaction();
            if self.can_dock(step.target)
                && step.plan.execute(&mut tx, &self.catalog).is_ok()
                && self.staged_drop_rect(&tx, bounds).is_some()
            {
                return tx.commit(&mut self.model, &self.catalog).is_ok();
            }
            restrictions.pinned_target_groups.push(step.target.group);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EDITORS, SOUND};
    use super::*;
    use rizz_workspace_model::{DropEdge::*, DropTarget, DropZoneKind};

    const SIZE: [f32; 2] = [1800., 600.];

    fn split_editor(host: &mut Compose, editor: Panel, edge: DropEdge) {
        assert!(host.activate(editor));
        assert!(host.dock(DropTarget {
            window: WindowId::MAIN,
            group: EDITORS,
            kind: DropZoneKind::Edge(edge),
        }));
    }

    #[test]
    fn focus_selects_only_active_editors_even_across_pinned_forge() {
        let mut host = Compose::default();
        let original = host.model.clone();
        assert_eq!(host.focus_direction(SIZE, Right), None);
        assert_eq!(host.model, original);
        assert!(host.activate(Panel::Automation));
        assert!(host.move_direction(SIZE, Right));
        let before = host.model.clone();
        assert_eq!(host.focus_direction(SIZE, Left), Some(Panel::Notes));
        assert_eq!(host.left(), Panel::Notes);
        assert_eq!(host.focus_direction(SIZE, Right), Some(Panel::Automation));
        assert_eq!(host.left(), Panel::Automation);
        assert_eq!(host.model.main(), before.main());
        assert!(host.mounted(Panel::Forge));
    }

    #[test]
    fn keyboard_and_pointer_commit_the_same_split_beside_forge() {
        let mut keyboard = Compose::default();
        let mut pointer = Compose::default();
        let (target, preview) = pointer.preview_drop(SIZE, [1750., 300.]).unwrap();
        assert_eq!(target.group, SOUND);
        assert!(pointer.dock(target));
        assert!(keyboard.move_direction(SIZE, Right));
        assert_eq!(keyboard.model, pointer.model);
        let layout = keyboard.solution(1800., 600.).unwrap().0;
        assert_eq!(layout.panel_rect(Panel::Notes.id()).unwrap().rect, preview);
        assert_eq!(keyboard.group_of(Panel::Forge), Some(SOUND));
        assert!(keyboard.mounted(Panel::Forge));
    }

    #[test]
    fn keyboard_skips_overflowing_neighbors_for_a_fitting_diagonal_drop() {
        let mut host = Compose::default();
        split_editor(&mut host, Panel::Equalizer, Bottom);
        split_editor(&mut host, Panel::Automation, Right);
        assert!(host.activate(Panel::Notes));
        // The upper row already has two editors. Neither it nor the
        // full-height Forge can take another column, but the lower row can.
        assert!(host.preview_drop(SIZE, [1100., 100.]).is_none());
        let (target, preview) = host.preview_drop(SIZE, [1100., 450.]).unwrap();
        assert_eq!(Some(target.group), host.group_of(Panel::Equalizer));
        let revision = host.model.revision();
        assert!(host.move_direction(SIZE, Right));
        assert_eq!(host.model.revision(), revision + 1);
        let layout = host.solution(1800., 600.).unwrap().0;
        assert_eq!(layout.panel_rect(Panel::Notes.id()).unwrap().rect, preview);
        assert_eq!(host.focus_direction(SIZE, Top), Some(Panel::Automation));
    }

    #[test]
    fn all_right_splits_fail_minima_without_consuming_the_next_move() {
        let mut host = Compose::default();
        split_editor(&mut host, Panel::Automation, Right);
        assert!(host.activate(Panel::Notes));
        let before = host.model.clone();
        let (bounds, _) = host.drop_surface(SIZE).unwrap();
        // Both rightward targets admit a transaction, but the fourth column
        // needs three 560 pt editors plus the 440 pt Forge.
        for group in [host.group_of(Panel::Automation).unwrap(), SOUND] {
            let tx = host
                .stage_drop(
                    Panel::Notes,
                    DropTarget {
                        window: WindowId::MAIN,
                        group,
                        kind: DropZoneKind::Edge(Right),
                    },
                )
                .unwrap();
            assert!(matches!(
                tx.staged_workspace().solve(&host.catalog, bounds),
                Ok(rizz_workspace_model::SolveOutcome::InsufficientSpace(_))
            ));
        }
        assert!(!host.move_direction(SIZE, Right));
        assert_eq!(host.model, before);
        assert_eq!(host.left(), Panel::Notes);
        assert!(!host.previewing());

        assert!(host.move_direction([2400., 600.], Right));
        assert_eq!(host.model.revision(), before.revision() + 1);
        assert_eq!(host.group_of(Panel::Forge), Some(SOUND));
        assert!(host.mounted(Panel::Forge));
    }

    #[test]
    fn unavailable_moves_and_split_previews_are_inert() {
        let mut host = Compose::default();
        let before = host.model.clone();
        assert!(!host.move_direction(SIZE, Left));
        assert!(!host.move_direction([720., 400.], Right));
        assert!(!host.move_direction([1400., 400.], Right));
        assert_eq!(host.model, before);
        split_editor(&mut host, Panel::Automation, Bottom);
        host.resize(0.6, false);
        let preview = host.current().clone();
        assert_eq!(host.focus_direction(SIZE, Top), None);
        assert!(!host.move_direction(SIZE, Top));
        assert_eq!(host.current(), &preview);
        assert!(host.previewing());
    }
}
