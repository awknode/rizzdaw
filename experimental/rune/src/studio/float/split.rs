//! Window-local workspace. Rune supplies this root's content bounds, not
//! its desktop placement. The splitter hit rect straddles the two panes.
use rizz_workspace_model::{
    Axis, GroupId, GroupMoveTarget, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, SplitSide, TabGroup, Workspace, WorkspaceTransaction,
};

const ROOT: GroupId = GroupId(1);
const MIX_BANK: GroupId = GroupId(2);
const RACK: GroupId = GroupId(3);
const MIXER: PanelId = PanelId(1);
const DEVICES: PanelId = PanelId(2);
const MIN_WIDTH: f64 = 340.;
const MIN_HEIGHT: f64 = 96.;

pub(super) struct Split {
    catalog: PanelCatalog,
    model: Workspace,
    preview: Option<WorkspaceTransaction>,
}

impl Default for Split {
    fn default() -> Self {
        Self::new(5000, false, false)
    }
}

impl Split {
    pub fn new(ratio_bp: u16, vertical: bool, swapped: bool) -> Self {
        let leaf = |id, panel| {
            Box::new(LayoutNode::Tabs(TabGroup {
                id,
                members: vec![panel],
                active: panel,
            }))
        };
        let catalog =
            PanelCatalog::new([(MIXER, "mixer"), (DEVICES, "devices")].map(|(id, kind)| {
                PanelSpec {
                    id,
                    kind: kind.into(),
                    min_size: Size::new(MIN_WIDTH, MIN_HEIGHT).expect("static viewport"),
                }
            }))
            .expect("distinct Mixer and Devices");
        let mixer = leaf(MIX_BANK, MIXER);
        let devices = leaf(RACK, DEVICES);
        let (first, second) = if swapped {
            (devices, mixer)
        } else {
            (mixer, devices)
        };
        let root = LayoutNode::Split(SplitGroup {
            id: ROOT,
            axis: if vertical {
                Axis::Vertical
            } else {
                Axis::Horizontal
            },
            ratio_bp,
            first,
            second,
        });
        Self {
            catalog,
            model: Workspace::new(root, vec![]),
            preview: None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub width: f32,
    pub height: f32,
    pub vertical: bool,
    pub swapped: bool,
    pub first: f32,
    pub gap: f32,
    pub second: f32,
}

impl Geometry {
    pub fn extent(self) -> f32 {
        if self.vertical {
            self.height
        } else {
            self.width
        }
    }
    pub fn ratio(self) -> f32 {
        (self.first + self.gap * 0.5) / self.extent()
    }
    pub fn min_ratio(self) -> f32 {
        let minimum = if self.vertical { MIN_HEIGHT } else { MIN_WIDTH };
        minimum as f32 / self.extent()
    }
    pub fn bounded(self, ratio: f32) -> f32 {
        ratio.clamp(self.min_ratio(), 1. - self.min_ratio())
    }

    /// Return the two content rectangles in stable panel order, excluding
    /// the splitter hit strip so it never covers either sibling's controls.
    pub fn panes(self) -> [[f32; 4]; 2] {
        let offset = self.first + self.gap;
        let mut rects = if self.vertical {
            [
                [0., 0., self.width, self.first],
                [0., offset, self.width, self.second],
            ]
        } else {
            [
                [0., 0., self.first, self.height],
                [offset, 0., self.second, self.height],
            ]
        };
        if self.swapped {
            rects.swap(0, 1);
        }
        rects
    }
}

impl Split {
    /// Ignore in-flight drag previews and clamping to the current monitor.
    pub fn committed_ratio(&self) -> Option<u16> {
        match self.model.main() {
            LayoutNode::Split(root) => Some(root.ratio_bp),
            LayoutNode::Tabs(_) => None,
        }
    }

    pub fn arrangement(&self) -> Option<(bool, bool)> {
        let LayoutNode::Split(root) = self.model.main() else {
            return None;
        };
        Some((root.axis == Axis::Vertical, root.first.group_id() == RACK))
    }

    /// The preferred ratio belongs to the first slot. Moving the Mixer
    /// across the divider keeps the divider in place, even at a minimum.
    pub fn arrange(&mut self, vertical: bool, swapped: bool) -> bool {
        self.cancel();
        let Some(ratio_bp) = self.committed_ratio() else {
            return false;
        };
        let mut tx = self.model.begin_transaction();
        let target = GroupMoveTarget::BesideGroup {
            target_group: RACK,
            new_split_group: ROOT,
            axis: if vertical {
                Axis::Vertical
            } else {
                Axis::Horizontal
            },
            ratio_bp,
            side: if swapped {
                SplitSide::Second
            } else {
                SplitSide::First
            },
        };
        tx.move_group(&self.catalog, MIX_BANK, target).is_ok()
            && tx.commit(&mut self.model, &self.catalog).is_ok()
    }

    pub fn solve(&self, width: f32, height: f32) -> Option<Geometry> {
        let model = self
            .preview
            .as_ref()
            .map_or(&self.model, WorkspaceTransaction::staged_workspace);
        let bounds = Rect::new(0., 0., width.into(), height.into()).ok()?;
        let SolveOutcome::Solved(solution) = model.solve(&self.catalog, bounds).ok()? else {
            return None;
        };
        let (vertical, swapped) = self.arrangement()?;
        let first = solution
            .panel_rect(if swapped { DEVICES } else { MIXER })?
            .rect;
        let second = solution
            .panel_rect(if swapped { MIXER } else { DEVICES })?
            .rect;
        let hit = solution.splitter_rect(ROOT)?.rect;
        let (first, gap, second) = if vertical {
            (
                hit.y() - first.y(),
                hit.height(),
                second.bottom() - hit.bottom(),
            )
        } else {
            (
                hit.x() - first.x(),
                hit.width(),
                second.right() - hit.right(),
            )
        };
        Some(Geometry {
            width,
            height,
            vertical,
            swapped,
            first: first as f32,
            gap: gap as f32,
            second: second as f32,
        })
    }

    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    pub fn cancel(&mut self) {
        if let Some(tx) = self.preview.take() {
            tx.cancel();
        }
    }

    pub fn resize(&mut self, ratio: f32, commit: bool) {
        self.cancel();
        if !ratio.is_finite() {
            return;
        }
        let mut tx = self.model.begin_transaction();
        let ratio_bp = (ratio * 10_000.).round().clamp(1., 9999.) as u16;
        if tx.set_split_ratio(&self.catalog, ROOT, ratio_bp).is_err() {
            return;
        }
        if commit {
            let _ = tx.commit(&mut self.model, &self.catalog);
        } else {
            self.preview = Some(tx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_round_trips_basis_points_without_preview_or_viewport_clamping() {
        let mut split = Split::new(8371, false, false);
        assert_eq!(split.solve(720., 420.).unwrap().second, 337.);
        split.resize(0.47, false);
        assert_eq!(split.committed_ratio(), Some(8371));
        split.resize(0.47, true);
        assert_eq!(split.committed_ratio(), Some(4700));
    }

    #[test]
    fn children_reserve_the_hit_strip_and_preview_can_be_abandoned() {
        let mut split = Split::default();
        split.resize(0.63, false);
        assert!(split.previewing());
        let preview = split.solve(1000., 420.).unwrap();
        assert_eq!((preview.width, preview.height), (1000., 420.));
        assert_eq!(preview.ratio(), 0.63);
        assert_eq!(preview.bounded(0.), 0.34);
        assert_eq!(
            (preview.first, preview.gap, preview.second),
            (627., 6., 367.)
        );
        split.cancel();
        assert!(!split.previewing());
        assert_eq!(split.solve(1000., 420.).unwrap().first, 497.);
        split.resize(0.63, true);
        assert_eq!(split.solve(720., 420.).unwrap().second, 337.);
        assert_eq!(split.solve(1000., 420.).unwrap().first, 627.);
        assert!(split.solve(679., 420.).is_none());
    }

    #[test]
    fn rotating_then_swapping_cancels_the_drag_and_keeps_slot_sizes() {
        let mut split = Split::new(6000, false, false);
        split.resize(0.45, false);
        assert!(split.arrange(true, false));
        assert!(!split.previewing());
        assert_eq!(
            split.solve(900., 500.).unwrap().panes(),
            [[0., 0., 900., 297.], [0., 303., 900., 197.]]
        );
        assert!(split.arrange(true, true));
        let stacked = split.solve(900., 500.).unwrap();
        assert_eq!(
            stacked.panes(),
            [[0., 303., 900., 197.], [0., 0., 900., 297.]]
        );
        assert_eq!(stacked.bounded(-0.5), 0.192);
        assert_eq!(split.arrangement(), Some((true, true)));
        assert_eq!(split.committed_ratio(), Some(6000));
        assert_eq!(
            Split::new(6000, true, true)
                .solve(900., 500.)
                .unwrap()
                .panes(),
            stacked.panes()
        );
        assert!(split.arrange(false, true));
        split.resize(0.5, true);
        assert_eq!(
            split.solve(900., 500.).unwrap().panes(),
            [[453., 0., 447., 500.], [0., 0., 447., 500.]]
        );
    }
}
