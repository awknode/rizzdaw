//! Host registration and transactions for the Compose lower region. The main
//! arrangement remains in its existing host above this root.
use rizz_workspace_model::{
    Axis, DropCommandIds, DropTarget, DropZoneKind, GroupId, LayoutNode, LayoutSolution,
    PanelCatalog, PanelId, PanelSpec, Rect, Size, SolveOutcome, SplitGroup, SplitGroupGeometry,
    SplitStepDirection, TabGroup, WindowId, Workspace, WorkspaceTransaction, decode_workspace,
    encode_workspace, plan_panel_move_to_drop, strict_panel_policy,
};

const LOWER: GroupId = GroupId(1);
const EDITORS: GroupId = GroupId(2);
const SOUND: GroupId = GroupId(3);

#[path = "compose/presets.rs"]
pub mod presets;
#[path = "compose/traversal.rs"]
mod traversal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Notes,
    Automation,
    Equalizer,
    Precision,
    Grains,
    #[cfg(feature = "manifold-experimental")]
    Pattern,
    #[cfg(feature = "manifold-experimental")]
    Strings,
    Routing,
    Oscillator,
    Audio,
    Sounds,
    Drums,
    Forge,
}

impl Panel {
    pub const EDITORS: &'static [Self] = &[
        Self::Notes,
        Self::Automation,
        Self::Equalizer,
        Self::Precision,
        Self::Grains,
        #[cfg(feature = "manifold-experimental")]
        Self::Pattern,
        #[cfg(feature = "manifold-experimental")]
        Self::Strings,
        Self::Routing,
        Self::Oscillator,
        Self::Audio,
        Self::Sounds,
        Self::Drums,
    ];

    pub fn from_key(key: &str) -> Option<Self> {
        Self::EDITORS
            .iter()
            .copied()
            .find(|panel| panel.key() == key)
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
            #[cfg(feature = "manifold-experimental")]
            Self::Pattern => "pattern",
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => "strings",
            Self::Routing => "routing",
            Self::Oscillator => "oscillator",
            Self::Audio => "audio",
            Self::Sounds => "sounds",
            Self::Drums => "drums",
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
            #[cfg(feature = "manifold-experimental")]
            Self::Pattern => 7,
            #[cfg(feature = "manifold-experimental")]
            Self::Strings => 8,
            Self::Routing => 9,
            Self::Oscillator => 10,
            Self::Audio => 11,
            Self::Sounds => 12,
            Self::Drums => 13,
        })
    }
}

pub struct Compose {
    model: Workspace,
    preview: Option<WorkspaceTransaction>,
    drag_start: Option<SplitGroupGeometry>,
    catalog: PanelCatalog,
    selected: Panel,
}

impl Default for Compose {
    fn default() -> Self {
        let catalog = PanelCatalog::new(Panel::EDITORS.iter().copied().chain([Panel::Forge]).map(
            |panel| {
                PanelSpec {
                    id: panel.id(),
                    kind: panel.key().into(),
                    // Minimum viewport. Content tiers and scrolling belong to Rune.
                    min_size: Size::new(if panel == Panel::Forge { 440. } else { 560. }, 96.)
                        .expect("static viewport size"),
                }
            },
        ))
        .expect("unique static Compose panel IDs");
        Self {
            model: Workspace::new(
                LayoutNode::Split(SplitGroup {
                    id: LOWER,
                    axis: Axis::Horizontal,
                    ratio_bp: 5000,
                    first: Box::new(LayoutNode::Tabs(TabGroup {
                        id: EDITORS,
                        members: Panel::EDITORS.iter().copied().map(Panel::id).collect(),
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
            drag_start: None,
            selected: Panel::Notes,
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
        self.preview.is_some() || self.drag_start.is_some()
    }

    pub fn left(&self) -> Panel {
        self.selected
    }

    pub fn mounted(&self, panel: Panel) -> bool {
        fn active(n: &LayoutNode, id: PanelId) -> bool {
            match n {
                LayoutNode::Tabs(g) => g.active == id,
                LayoutNode::Split(g) => active(&g.first, id) || active(&g.second, id),
            }
        }
        active(self.model.main(), panel.id())
    }

    pub fn activate(&mut self, panel: Panel) -> bool {
        self.cancel();
        if self.left() == panel {
            return true;
        }
        if panel == Panel::Forge {
            return false;
        }
        let mut tx = self.model.begin_transaction();
        if tx.activate_tab(&self.catalog, panel.id()).is_err()
            || tx.commit(&mut self.model, &self.catalog).is_err()
        {
            return false;
        }
        self.selected = panel;
        true
    }

    pub fn cancel(&mut self) {
        self.drag_start = None;
        if let Some(tx) = self.preview.take() {
            tx.cancel();
        }
    }

    pub fn resize(&mut self, ratio: f32, commit: bool) {
        self.resize_group(self.model.main().group_id(), ratio, commit);
    }

    pub fn balance(&mut self) {
        self.cancel();
        let mut tx = self.model.begin_transaction();
        if tx.equalize_window(&self.catalog, WindowId::MAIN).is_ok()
            && tx.staged_workspace().main() != self.model.main()
        {
            let _ = tx.commit(&mut self.model, &self.catalog);
        }
    }

    pub fn resize_group(&mut self, group: GroupId, ratio: f32, commit: bool) {
        self.cancel();
        if !ratio.is_finite() {
            return;
        }
        self.set_ratio(
            group,
            (ratio * 10_000.).round().clamp(1., 9999.) as u16,
            commit,
        );
    }

    fn set_ratio(&mut self, group: GroupId, bp: u16, commit: bool) {
        let mut tx = self.model.begin_transaction();
        if tx.set_split_ratio(&self.catalog, group, bp).is_err() {
            return;
        }
        if commit {
            let _ = tx.commit(&mut self.model, &self.catalog);
        } else {
            self.preview = Some(tx);
        }
    }

    pub fn step_split(&mut self, split: SplitGroupGeometry, delta: i32) {
        if split.pinned() || self.previewing() || delta == 0 {
            return;
        }
        let direction = if delta < 0 {
            SplitStepDirection::Decrease
        } else {
            SplitStepDirection::Increase
        };
        let bp = split.stepped_ratio_bp(direction, (delta.unsigned_abs().min(50) * 200) as u16);
        if bp != split.ratio_bp {
            self.set_ratio(split.group, bp, true);
        }
    }

    pub fn begin_split(&mut self, split: SplitGroupGeometry) {
        if !split.pinned() && !self.previewing() {
            self.drag_start = Some(split);
        }
    }

    // Rune reports cumulative displacement even when a preview caused a
    // redraw. Bind that displacement to the original solved center, not the
    // newly rendered one or a preferred ratio hidden behind a child minimum.
    pub fn drag_split(&mut self, split: SplitGroupGeometry, shift: f32, commit: bool) {
        let Some(start) = self.drag_start else { return };
        if start.group != split.group {
            return;
        }
        self.cancel();
        if !shift.is_finite() || start.extent != split.extent || start.axis != split.axis {
            return;
        }
        let center = start.clamped_pointer_center(start.actual_center + f64::from(shift));
        if center != start.actual_center {
            let bp = start.clamped_pointer_ratio(center);
            if bp != start.ratio_bp {
                self.set_ratio(start.group, bp, commit);
            }
        }
        if !commit {
            self.drag_start = Some(start);
        }
    }

    pub fn current(&self) -> &Workspace {
        self.preview
            .as_ref()
            .map_or(&self.model, WorkspaceTransaction::staged_workspace)
    }

    pub fn solution(&self, w: f32, h: f32) -> Option<(LayoutSolution, f32, f32)> {
        self.solve_for(self.current(), w, h)
    }

    fn solve_for(&self, model: &Workspace, w: f32, h: f32) -> Option<(LayoutSolution, f32, f32)> {
        let bounds = Rect::new(0., 0., w.into(), h.into()).ok()?;
        match model.solve(&self.catalog, bounds).ok()? {
            SolveOutcome::Solved(solution) => Some((solution, w, h)),
            SolveOutcome::InsufficientSpace(space) => {
                let width = space.required.width().max(w.into());
                let height = space.required.height().max(h.into());
                let SolveOutcome::Solved(solution) = model
                    .solve(&self.catalog, Rect::new(0., 0., width, height).ok()?)
                    .ok()?
                else {
                    return None;
                };
                Some((solution, width as f32, height as f32))
            }
        }
    }

    pub fn panel(id: PanelId) -> Option<Panel> {
        Panel::EDITORS
            .iter()
            .copied()
            .chain([Panel::Forge])
            .find(|p| p.id() == id)
    }

    fn tabs_containing(node: &LayoutNode, panel: PanelId) -> Option<&TabGroup> {
        match node {
            LayoutNode::Tabs(t) => t.members.contains(&panel).then_some(t),
            LayoutNode::Split(g) => Self::tabs_containing(&g.first, panel)
                .or_else(|| Self::tabs_containing(&g.second, panel)),
        }
    }

    pub fn group_of(&self, panel: Panel) -> Option<GroupId> {
        Self::tabs_containing(self.model.main(), panel.id()).map(|tabs| tabs.id)
    }

    pub fn can_dock(&self, target: DropTarget) -> bool {
        self.can_place(self.selected, target)
    }

    pub fn can_place(&self, source: Panel, target: DropTarget) -> bool {
        if source == Panel::Forge
            || target.window != WindowId::MAIN
            || (target.group == SOUND && target.kind == DropZoneKind::Center)
        {
            return false;
        }
        if self.group_of(source) != Some(target.group) {
            return true;
        }
        target.kind != DropZoneKind::Center
            && Panel::EDITORS
                .iter()
                .any(|&p| p != source && self.group_of(p) == Some(target.group))
    }

    fn drop_ids(&self) -> DropCommandIds {
        fn collect(node: &LayoutNode, ids: &mut Vec<GroupId>) {
            ids.push(node.group_id());
            if let LayoutNode::Split(g) = node {
                collect(&g.first, ids);
                collect(&g.second, ids);
            }
        }
        let mut used = Vec::new();
        collect(self.model.main(), &mut used);
        let mut free = (4..).map(GroupId).filter(|id| !used.contains(id));
        DropCommandIds {
            new_split_group: free.next().unwrap(),
            new_tab_group: free.next().unwrap(),
        }
    }

    fn stage_drop(&self, source: Panel, target: DropTarget) -> Option<WorkspaceTransaction> {
        if !self.can_place(source, target) {
            return None;
        }
        let plan = plan_panel_move_to_drop(&self.model, source.id(), target, self.drop_ids(), true)
            .ok()?;
        let mut tx = self.model.begin_transaction();
        plan.execute(&mut tx, &self.catalog).ok()?;
        Some(tx)
    }

    // Overflow uses the explicit Move chooser, which can scroll. Pointer and
    // directional drops must fit the actual surface both before and after.
    fn drop_surface(&self, [w, h]: [f32; 2]) -> Option<(Rect, LayoutSolution)> {
        let bounds = Rect::new(0., 0., w.into(), h.into()).ok()?;
        let SolveOutcome::Solved(solution) = self.model.solve(&self.catalog, bounds).ok()? else {
            return None;
        };
        Some((bounds, solution))
    }

    fn staged_drop_rect(&self, tx: &WorkspaceTransaction, bounds: Rect) -> Option<Rect> {
        let SolveOutcome::Solved(next) = tx.staged_workspace().solve(&self.catalog, bounds).ok()?
        else {
            return None;
        };
        let pane = next.panel_rect(self.selected.id())?;
        pane.active.then_some(pane.rect)
    }

    /// A drag preview uses the actual staged topology. A collapsed source
    /// group can change the destination bounds before the split is solved.
    pub fn preview_drop(&self, size: [f32; 2], point: [f32; 2]) -> Option<(DropTarget, Rect)> {
        use rizz_workspace_model::hit_test_drop_zone;
        let (bounds, solution) = self.drop_surface(size)?;
        let target = hit_test_drop_zone(
            &solution,
            point[0].into(),
            point[1].into(),
            Default::default(),
        )?
        .target;
        let tx = self.stage_drop(self.selected, target)?;
        Some((target, self.staged_drop_rect(&tx, bounds)?))
    }

    /// Unlike a pointer hit, an explicit choice can grow the scrollable surface.
    /// Solve the staged tree without ever mounting or activating its editors.
    pub fn placement_preview(
        &self,
        source: Panel,
        target: DropTarget,
        [w, h]: [f32; 2],
    ) -> Option<(LayoutSolution, f32, f32)> {
        let tx = self.stage_drop(source, target)?;
        self.solve_for(tx.staged_workspace(), w, h)
    }

    pub fn dock(&mut self, target: DropTarget) -> bool {
        self.cancel();
        self.place(self.selected, target)
    }

    pub fn place(&mut self, source: Panel, target: DropTarget) -> bool {
        if self.previewing() {
            return false;
        }
        let Some(tx) = self.stage_drop(source, target) else {
            return false;
        };
        if tx.commit(&mut self.model, &self.catalog).is_err() {
            return false;
        }
        self.selected = source;
        true
    }

    pub fn encode(&self) -> Option<String> {
        String::from_utf8(encode_workspace(&self.model, &self.catalog).ok()?).ok()
    }

    // RW7 v2 predates Mix Map and later registrations. These keys have no
    // serialized binding at all: supply their canonical registry defaults as
    // addition facts only after strict decoding of every binding on disk.
    fn restore_additions(&self, tx: &mut WorkspaceTransaction) -> bool {
        use rizz_workspace_model::{
            PanelAvailability, PanelDecodeFact, PanelMoveTarget, ProviderRestorationDestination,
            ProviderRestorationRequest,
        };
        let root = tx.staged_workspace().main();
        let Some(notes) = Self::tabs_containing(root, Panel::Notes.id()) else {
            return false;
        };
        let mut request = ProviderRestorationRequest {
            diagnostics: Vec::new(),
            destinations: Vec::new(),
        };
        // Catalog order is panel ID order, the model's insertion order.
        for (&panel, spec) in self.catalog.iter() {
            if panel.0 <= 8 || Self::tabs_containing(root, panel).is_some() {
                continue;
            }
            request.diagnostics.push(PanelDecodeFact {
                panel,
                serialized_kind: spec.kind.clone(),
                catalog_kind: None,
                availability: PanelAvailability::MissingSpec,
            });
            request.destinations.push(ProviderRestorationDestination {
                panel,
                target: PanelMoveTarget::Tabs {
                    group: notes.id,
                    index: notes.members.len() + request.destinations.len(),
                    activate: false,
                },
            });
        }
        request.diagnostics.is_empty()
            || tx
                .restore_provider_additions(&self.catalog, &request)
                .is_ok_and(|report| report.deferred_panels.is_empty())
    }

    pub fn restore(&mut self, encoded: &str, selected: Panel) -> bool {
        let Ok(decoded) = decode_workspace(encoded.as_bytes(), &self.catalog, &strict_panel_policy)
        else {
            return false;
        };
        let model = decoded.workspace;
        if selected == Panel::Forge
            || !model.floats().is_empty()
            || !model.closed_items().is_empty()
            || !model.collapsed_groups().is_empty()
            || !model.maximized_groups().is_empty()
        {
            return false;
        }
        let mut tx = self.model.begin_transaction();
        if tx.replace_workspace(&self.catalog, model).is_err() || !self.restore_additions(&mut tx) {
            return false;
        }
        let Ok(SolveOutcome::Solved(solution)) = tx
            .staged_workspace()
            .solve(&self.catalog, Rect::new(0., 0., 8192., 4096.).unwrap())
        else {
            return false;
        };
        if solution.panels.len() != Panel::EDITORS.len() + 1
            || !solution.panel_rect(selected.id()).is_some_and(|p| p.active)
            || solution
                .panels
                .iter()
                .any(|p| (p.group == SOUND) != (p.panel == Panel::Forge.id()))
        {
            return false;
        }
        if tx.commit(&mut self.model, &self.catalog).is_err() {
            return false;
        }
        self.cancel();
        self.selected = selected;
        true
    }

    #[cfg(test)]
    pub fn split(&self, w: f32, h: f32) -> Option<(f32, f32)> {
        let (solution, width, height) = self.solution(w, h)?;
        if width > w || height > h {
            return None;
        }
        let hit = solution
            .splitter_rect(self.current().main().group_id())?
            .rect;
        Some((hit.x() as f32, hit.width() as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_preview_is_non_mutating_and_matches_post_collapse_placement() {
        let mut host = Compose::default();
        assert!(host.activate(Panel::Automation));
        let size = [2120., 600.];
        for point in [[501., 560.], [2040., 260.], [521., 331.]] {
            let before = host.model.clone();
            let (target, preview) = host.preview_drop(size, point).unwrap();
            assert_eq!(host.model, before);
            assert!(host.dock(target));
            let actual = host
                .solution(size[0], size[1])
                .unwrap()
                .0
                .panel_rect(Panel::Automation.id())
                .unwrap();
            assert_eq!(actual.rect, preview);
        }
        assert!(host.preview_drop(size, [f32::NAN, 0.]).is_none());
        assert!(host.preview_drop(size, [1500., -1.]).is_none());
        assert!(host.preview_drop([720., 360.], [600., 192.]).is_none());
    }

    #[test]
    fn upgrading_the_registry_does_not_steal_focus_or_reset_a_split() {
        let mut old = Compose::default();
        let mut root = old.model.main().clone();
        let LayoutNode::Split(g) = &mut root else {
            unreachable!()
        };
        let LayoutNode::Tabs(t) = g.first.as_mut() else {
            unreachable!()
        };
        t.members.retain(|id| id.0 <= 8);
        old.model = Workspace::new(root, vec![]);
        assert!(old.activate(Panel::Precision));
        old.resize(0.625, true);
        let mut fresh = Compose::default();
        assert!(fresh.restore(&old.encode().unwrap(), Panel::Precision));
        assert_eq!(fresh.model.revision(), 1);
        let tabs = Compose::tabs_containing(fresh.model.main(), Panel::Notes.id()).unwrap();
        assert!(tabs.members.ends_with(&[
            Panel::Routing.id(),
            Panel::Oscillator.id(),
            Panel::Audio.id(),
            Panel::Sounds.id(),
            Panel::Drums.id(),
        ]));
        assert!(fresh.mounted(Panel::Precision));
        assert!(!fresh.mounted(Panel::Routing));
        assert_eq!(fresh.ratio_bp(), 6250);
        assert!(fresh.activate(Panel::Routing));
        assert!(fresh.mounted(Panel::Routing));
    }

    #[test]
    fn registry_upgrade_never_accepts_forge_selection_or_reopens_closed_panels() {
        let mut host = Compose::default();
        let before = host.model.clone();
        let mut saved = Compose::default();
        assert!(!host.restore(&saved.encode().unwrap(), Panel::Forge));
        let mut tx = saved.model.begin_transaction();
        tx.close_panel(&saved.catalog, Panel::Routing.id()).unwrap();
        tx.commit(&mut saved.model, &saved.catalog).unwrap();
        assert!(!host.restore(&saved.encode().unwrap(), Panel::Notes));
        assert_eq!(host.model, before);
        assert_eq!(host.left(), Panel::Notes);
    }

    #[test]
    fn split_stack_restore_and_rejoin_preserve_every_owner() {
        use rizz_workspace_model::DropEdge::*;
        let mut host = Compose::default();
        let target = |group, kind| DropTarget {
            window: WindowId::MAIN,
            group,
            kind,
        };
        assert!(host.activate(Panel::Automation));
        assert!(host.dock(target(EDITORS, DropZoneKind::Edge(Bottom))));
        assert!(host.mounted(Panel::Notes) && host.mounted(Panel::Automation));
        let automation = host.group_of(Panel::Automation).unwrap();
        assert!(host.activate(Panel::Equalizer));
        assert!(host.dock(target(automation, DropZoneKind::Edge(Right))));
        let (layout, w, h) = host.solution(900., 130.).unwrap();
        assert!(w > 900. && h > 130.);
        assert_eq!(layout.splitters.len(), 3);
        assert_eq!(layout.panels.iter().filter(|p| p.active).count(), 4);
        let inner = layout
            .splitters
            .iter()
            .find(|s| s.axis == Axis::Vertical)
            .unwrap()
            .group;
        host.resize_group(inner, 0.62, true);
        let saved = host.encode().unwrap();
        let mut restored = Compose::default();
        assert!(!restored.restore(&saved, Panel::Grains));
        assert!(restored.restore(&saved, Panel::Equalizer));
        assert_eq!(
            restored.solution(2200., 700.).unwrap(),
            host.solution(2200., 700.).unwrap()
        );
        assert!(!restored.dock(target(SOUND, DropZoneKind::Center)));
        assert!(restored.dock(target(EDITORS, DropZoneKind::Center)));
        assert!(restored.activate(Panel::Automation));
        assert!(restored.dock(target(EDITORS, DropZoneKind::Center)));
        assert_eq!(restored.solution(1920., 420.).unwrap().0.splitters.len(), 1);
        assert!(restored.mounted(Panel::Automation));
    }

    #[test]
    fn all_editor_tabs_keep_identity_through_reflow() {
        let mut host = Compose::default();
        for panel in Panel::EDITORS.iter().copied().rev() {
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
    fn split_drag_uses_original_center_and_retires_after_cancel_or_reflow() {
        let mut host = Compose::default();
        let solve = |host: &Compose, w| host.solution(w, 430.).unwrap().0.split_groups[0];
        let start = solve(&host, 1600.);
        let before = host.model.clone();
        host.begin_split(start);
        host.drag_split(start, 80., false);
        let redraw = solve(&host, 1600.);
        assert!((redraw.actual_center - 880.).abs() < 1e-9);
        assert_eq!(host.current().revision(), before.revision());
        host.drag_split(redraw, 160., false);
        assert!((solve(&host, 1600.).actual_center - 960.).abs() < 1e-9);
        host.drag_split(solve(&host, 1440.), 180., true);
        assert!(!host.previewing());
        assert_eq!(host.model, before);
        host.begin_split(start);
        host.drag_split(start, -96., false);
        host.cancel();
        host.drag_split(start, -120., true);
        assert_eq!(host.model, before);
        host.begin_split(start);
        host.drag_split(start, 160., true);
        assert_eq!(host.ratio_bp(), 6000);
        assert_eq!(host.model.revision(), before.revision() + 1);
    }

    #[test]
    fn pinned_and_outward_drags_keep_saved_preference_and_keyboard_uses_solved_minima() {
        let mut host = Compose::default();
        host.resize(0.2, true);
        let before = host.model.clone();
        let split = host.solution(1440., 380.).unwrap().0.split_groups[0];
        assert_eq!(split.legal_start, split.actual_center);
        host.begin_split(split);
        host.drag_split(split, -200., true);
        assert_eq!(host.model, before);
        let pinned = host.solution(600., 380.).unwrap().0.split_groups[0];
        assert!(pinned.pinned());
        host.begin_split(pinned);
        assert!(!host.previewing());
        host.step_split(pinned, 1);
        assert_eq!(host.model, before);
        host.step_split(split, 1);
        let moved = host.solution(1440., 380.).unwrap().0.split_groups[0];
        assert!((moved.actual_center - split.actual_center - 28.8).abs() < 0.1);
        host.step_split(moved, i32::MAX);
        assert!(
            (host.solution(1440., 380.).unwrap().0.split_groups[0].actual_center - split.legal_end)
                .abs()
                < 0.1
        );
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
