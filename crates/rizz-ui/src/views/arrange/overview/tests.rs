use super::*;
use crate::{RizzUi, app_shell::Workspace, model::MockModel};
use egui::Pos2;
use egui_kittest::{Harness, kittest::Queryable};

struct Host {
    shell: Option<RizzUi>,
    model: MockModel,
    locked: bool,
}

impl Host {
    fn view(&self) -> &ArrangeView {
        &self.shell.as_ref().unwrap().arrange
    }
}

fn setup() -> Harness<'static, Host> {
    let mut model = MockModel::demo(9);
    let doc = model.doc_mut();
    doc.loop_range = Some((3840, 7680));
    for track in &mut doc.tracks {
        track.clips.truncate(1);
        track.clips[0].start = 0;
        track.clips[0].length = 8 * 3840;
    }
    // 8 bars plus 2 bars of breathing room. Start zoomed into bars 1–5.
    let mut h = Harness::builder()
        .with_size(vec2(1280., 720.))
        .with_context_setup(theme::install)
        .build_ui_state(
            |ui, host: &mut Host| {
                let shell = host.shell.get_or_insert_with(|| {
                    let mut shell = RizzUi::new(ui.ctx());
                    shell.enable_app_menu();
                    shell
                });
                shell.ui_in_workspace(
                    ui,
                    &mut host.model,
                    Workspace {
                        locked: host.locked,
                        ..Default::default()
                    },
                );
            },
            Host {
                shell: None,
                model,
                locked: false,
            },
        );
    h.run_steps(3);
    let view = &mut h.state_mut().shell.as_mut().unwrap().arrange;
    view.set_view(f64::from(view.view_width) / 19_200., 0.);
    h.run_steps(2);
    h
}

fn point(r: Rect, fraction: f32) -> Pos2 {
    pos2(r.left() + r.width() * fraction, r.center().y)
}

fn gesture(h: &mut Harness<'_, Host>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(2);
}

#[test]
fn inspector_reflows_the_map_without_overlapping_ruler_controls() {
    let mut h = setup();
    let width = h.get_by_label("Arrangement overview").rect().width();
    h.key_press(egui::Key::I);
    h.run_steps(3);
    assert!(h.get_by_label("Arrangement overview").rect().width() < width);
    let controls = [
        "Sections and markers",
        "+ Folder",
        "Toggle arrangement overview",
        "Automatic crossfades",
        "Toggle snap to grid",
        "Snap grid setting",
    ]
    .map(|label| h.get_by_label(label).rect());
    for pair in controls.windows(2) {
        assert!(pair[0].right() <= pair[1].left(), "{pair:?}");
    }
    h.get_by_label("Inspector").click();
    h.run_steps(3);
    assert_eq!(h.get_by_label("Arrangement overview").rect().width(), width);
    assert!(h.state().model.log.is_empty());
}

#[test]
fn seek_snaps_and_reveals_without_editing_or_selecting_underlying_clips() {
    let mut h = setup();
    let r = h.get_by_label("Arrangement overview").rect();
    let pos = point(r, 0.803);
    gesture(&mut h, pos, pos);
    assert_eq!(
        h.state().model.log,
        [ModelAction::Transport(TransportCmd::Seek(Ticks(30_720)))]
    );
    assert!((h.state().view().scroll_ticks() - 21_120.).abs() < 1.);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    gesture(&mut h, pos, pos);
    assert_eq!(
        h.state().model.log.last(),
        Some(&ModelAction::Transport(TransportCmd::Seek(Ticks(30_835))))
    );
    assert!(!h.state().model.is_dirty());
}

#[test]
fn pan_resize_and_pinch_keep_their_anchors_and_emit_no_actions() {
    let mut h = setup();
    let r = h.get_by_label("Arrangement overview").rect();
    let window = |h: &Harness<'_, Host>| {
        let view = h.state().view();
        let start = view.scroll_ticks();
        (
            start.round() as i64,
            (start + f64::from(view.view_width) / view.px_per_tick()).round() as i64,
        )
    };
    gesture(&mut h, point(r, 0.2), point(r, 0.4));
    assert_eq!(window(&h), (7680, 26_880));
    gesture(&mut h, point(r, 0.2), point(r, 0.3));
    assert_eq!(window(&h), (11_520, 26_880));
    gesture(&mut h, point(r, 0.7), point(r, 0.6));
    assert_eq!(window(&h), (11_520, 23_040));
    h.hover_at(point(r, 0.4));
    h.step();
    h.event(egui::Event::Zoom(2.));
    h.step();
    let (left, right) = window(&h);
    assert!(right - left < 11_520);
    assert!((left + (right - left) / 3 - 15_360).abs() <= 1);
    assert!(h.state().model.log.is_empty());
}

#[test]
fn toggle_restores_the_lane_space_and_lock_blocks_navigation() {
    let mut h = setup();
    let height = h.state().view().lane_height;
    h.get_by_label("Toggle arrangement overview").click();
    h.run_steps(3);
    assert!(h.query_by_label("Arrangement overview").is_none());
    assert!(h.state().view().lane_height > height);
    h.get_by_label("Toggle arrangement overview").click();
    h.run_steps(3);
    let r = h.get_by_label("Arrangement overview").rect();
    h.state_mut().locked = true;
    h.run_steps(2);
    gesture(&mut h, point(r, 0.3), point(r, 0.5));
    assert_eq!(h.state().view().scroll_ticks(), 0.);
    assert!(h.state().model.log.is_empty());
}
