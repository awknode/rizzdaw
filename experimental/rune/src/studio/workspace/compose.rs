//! Host registration and transactions for the Compose lower region. The main
//! arrangement remains in its existing host above this root.
use rizz_workspace_model::{
    Axis, GroupId, GroupMoveTarget, LayoutNode, PanelCatalog, PanelId, PanelMoveTarget, PanelSpec,
    Rect, Size, SolveOutcome, SplitGroup, SplitSide, TabGroup, Workspace, WorkspaceTransaction,
};

const LOWER: GroupId = GroupId(1);
const EDITORS: GroupId = GroupId(2);
const SOUND: GroupId = GroupId(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Notes,
    Automation,
    Equalizer,
    Precision,
    Grains,
    Forge,
}

impl Panel {
    pub const EDITORS: [Self; 5] = [
        Self::Notes,
        Self::Automation,
        Self::Equalizer,
        Self::Precision,
        Self::Grains,
    ];

    pub fn from_key(key: &str) -> Option<Self> {
        Self::EDITORS.into_iter().find(|panel| panel.key() == key)
    }

    pub fn index(self) -> usize {
        Self::EDITORS
            .iter()
            .position(|p| *p == self)
            .unwrap_or_default()
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Notes => "notes",
            Self::Automation => "automation",
            Self::Equalizer => "eq",
            Self::Precision => "precision",
            Self::Grains => "grains",
            Self::Forge => "forge",
        }
    }

    fn id(self) -> PanelId {
        PanelId(match self {
            Self::Notes => 1,
            Self::Automation => 2,
            Self::Forge => 3,
            Self::Equalizer => 4,
            Self::Precision => 5,
            Self::Grains => 6,
        })
    }
}

pub struct Compose {
    model: Workspace,
    preview: Option<WorkspaceTransaction>,
    catalog: PanelCatalog,
}

impl Default for Compose {
    fn default() -> Self {
        let catalog = PanelCatalog::new(
            [
                (Panel::Notes, 560.),
                (Panel::Automation, 560.),
                (Panel::Equalizer, 560.),
                (Panel::Precision, 560.),
                (Panel::Grains, 560.),
                (Panel::Forge, 440.),
            ]
            .map(|(panel, width)| PanelSpec {
                id: panel.id(),
                kind: panel.key().into(),
                // Minimum viewport. Content tiers and scrolling belong to Rune.
                min_size: Size::new(width, 96.).expect("static viewport size"),
            }),
        )
        .expect("unique static Compose panel IDs");
        Self {
            model: Workspace::new(
                LayoutNode::Split(SplitGroup {
                    id: LOWER,
                    axis: Axis::Horizontal,
                    ratio_bp: 5000,
                    first: Box::new(LayoutNode::Tabs(TabGroup {
                        id: EDITORS,
                        members: Panel::EDITORS.map(Panel::id).to_vec(),
                        active: Panel::Notes.id(),
                    })),
                    second: Box::new(LayoutNode::Tabs(TabGroup {
                        id: SOUND,
                        members: vec![Panel::Forge.id()],
                        active: Panel::Forge.id(),
                    })),
                }),
                vec![],
            ),
            preview: None,
            catalog,
        }
    }
}

impl Compose {
    pub fn ratio_bp(&self) -> u16 {
        match self.model.main() {
            LayoutNode::Split(root) => root.ratio_bp,
            LayoutNode::Tabs(_) => 5000,
        }
    }

    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    pub fn left(&self) -> Panel {
        if let LayoutNode::Split(root) = self.model.main()
            && let LayoutNode::Tabs(tabs) = root.first.as_ref()
            && let Some(panel) = Panel::EDITORS
                .into_iter()
                .find(|panel| panel.id() == tabs.active)
        {
            panel
        } else {
            Panel::Notes
        }
    }

    pub fn activate(&mut self, panel: Panel) -> bool {
        self.cancel();
        if self.left() == panel {
            return true;
        }
        if panel == Panel::Forge {
            return false;
        }
        let index = panel.index();
        let mut tx = self.model.begin_transaction();
        tx.move_panel(
            &self.catalog,
            panel.id(),
            PanelMoveTarget::Tabs {
                group: EDITORS,
                index,
                activate: true,
            },
        )
        .is_ok()
            && tx.commit(&mut self.model, &self.catalog).is_ok()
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
        // WS02 preserves each child subtree when changing their split.
        if tx
            .move_group(
                &self.catalog,
                EDITORS,
                GroupMoveTarget::BesideGroup {
                    target_group: SOUND,
                    new_split_group: LOWER,
                    axis: Axis::Horizontal,
                    ratio_bp: (ratio * 10_000.).round().clamp(1., 9999.) as u16,
                    side: SplitSide::First,
                },
            )
            .is_err()
        {
            return;
        }
        if commit {
            let _ = tx.commit(&mut self.model, &self.catalog);
        } else {
            self.preview = Some(tx);
        }
    }

    pub fn split(&self, w: f32, h: f32) -> Option<(f32, f32)> {
        let model = self
            .preview
            .as_ref()
            .map_or(&self.model, WorkspaceTransaction::staged_workspace);
        let bounds = Rect::new(0., 0., w.into(), h.into()).ok()?;
        let SolveOutcome::Solved(solution) = model.solve(&self.catalog, bounds).ok()? else {
            return None;
        };
        let hit = solution.splitter_rect(LOWER)?.rect;
        Some((hit.x() as f32, hit.width() as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_editor_tabs_keep_identity_through_reflow() {
        let mut host = Compose::default();
        for panel in Panel::EDITORS.into_iter().rev() {
            assert_eq!(Panel::from_key(panel.key()), Some(panel));
            assert!(host.activate(panel));
            host.resize(0.42, true);
            assert_eq!(host.left(), panel);
            assert!(host.split(1440., 400.).is_some());
        }
        assert!(!host.activate(Panel::Forge));
        assert!(Panel::from_key("forge").is_none());
    }

    #[test]
    fn resize_preview_preserves_tabs_and_cancel_restores_geometry() {
        let mut host = Compose::default();
        assert!(host.activate(Panel::Automation));
        let original = host.model.clone();
        host.resize(0.65, false);
        let (x, hit) = host.split(1920., 400.).unwrap();
        assert_eq!(x + hit / 2., 1248.);
        assert_eq!(host.model, original);
        host.cancel();
        assert_eq!(host.split(1920., 400.).unwrap().0 + hit / 2., 960.);
        host.resize(0.65, true);
        assert_eq!(host.model.revision(), original.revision() + 1);
        assert_eq!(host.left(), Panel::Automation);
        assert_eq!(host.split(1920., 400.).unwrap().0, x);
        assert!(host.split(999., 400.).is_none());
        assert!(host.activate(Panel::Notes));
        assert_eq!(host.left(), Panel::Notes);
        assert_eq!(host.split(1920., 400.).unwrap().0, x);
    }
}
