//! Window-local workspace. Rune supplies this root's content bounds, not
//! its desktop placement. The splitter hit rect straddles the two panes.
use rizz_workspace_model::{
    Axis, GroupId, GroupMoveTarget, LayoutNode, PanelCatalog, PanelId, PanelSpec, Rect, Size,
    SolveOutcome, SplitGroup, SplitSide, TabGroup, Workspace, WorkspaceTransaction,
};

const ROOT: GroupId = GroupId(1);
const LEFT: GroupId = GroupId(2);
const RIGHT: GroupId = GroupId(3);
const MIXER: PanelId = PanelId(1);
const DEVICES: PanelId = PanelId(2);
const MIN_VIEWPORT: f64 = 340.;

pub(super) struct Split {
    catalog: PanelCatalog,
    model: Workspace,
    preview: Option<WorkspaceTransaction>,
}

impl Default for Split {
    fn default() -> Self {
        Self::with_ratio(5000)
    }
}

impl Split {
    pub fn with_ratio(ratio_bp: u16) -> Self {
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
                    min_size: Size::new(MIN_VIEWPORT, 96.).expect("static viewport"),
                }
            }))
            .expect("distinct Mixer and Devices");
        let root = LayoutNode::Split(SplitGroup {
            id: ROOT,
            axis: Axis::Horizontal,
            ratio_bp,
            first: leaf(LEFT, MIXER),
            second: leaf(RIGHT, DEVICES),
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
    pub left: f32,
    pub gap: f32,
    pub right: f32,
}

impl Geometry {
    pub fn ratio(self) -> f32 {
        (self.left + self.gap * 0.5) / self.width
    }
    pub fn min_percent(self) -> f64 {
        100. * MIN_VIEWPORT / f64::from(self.width)
    }
    pub fn max_percent(self) -> f64 {
        100. - self.min_percent()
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

    pub fn solve(&self, width: f32, height: f32) -> Option<Geometry> {
        let model = self
            .preview
            .as_ref()
            .map_or(&self.model, WorkspaceTransaction::staged_workspace);
        let bounds = Rect::new(0., 0., width.into(), height.into()).ok()?;
        let SolveOutcome::Solved(solution) = model.solve(&self.catalog, bounds).ok()? else {
            return None;
        };
        let mixer = solution.panel_rect(MIXER)?.rect;
        let devices = solution.panel_rect(DEVICES)?.rect;
        let hit = solution.splitter_rect(ROOT)?.rect;
        Some(Geometry {
            width,
            height,
            left: (hit.x() - mixer.x()) as f32,
            gap: hit.width() as f32,
            right: (devices.right() - hit.right()) as f32,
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
        let target = GroupMoveTarget::BesideGroup {
            target_group: RIGHT,
            new_split_group: ROOT,
            axis: Axis::Horizontal,
            ratio_bp: (ratio * 10_000.).round().clamp(1., 9999.) as u16,
            side: SplitSide::First,
        };
        if tx.move_group(&self.catalog, LEFT, target).is_err() {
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
        let mut split = Split::with_ratio(8371);
        assert_eq!(split.solve(720., 420.).unwrap().right, 337.);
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
        assert_eq!((preview.min_percent(), preview.max_percent()), (34., 66.));
        assert_eq!((preview.left, preview.gap, preview.right), (627., 6., 367.));
        split.cancel();
        assert!(!split.previewing());
        assert_eq!(split.solve(1000., 420.).unwrap().left, 497.);
        split.resize(0.63, true);
        assert_eq!(split.solve(720., 420.).unwrap().right, 337.);
        assert_eq!(split.solve(1000., 420.).unwrap().left, 627.);
        assert!(split.solve(679., 420.).is_none());
    }
}
