//! Project only solved, active panes. A move chooses a destination without
//! removing the source first; Escape needs no reverse edit or history entry.
use super::{Palette, Studio, active, can_leave, compose::Compose, show};
use rizz_workspace_model::{
    Axis, DropEdge, DropTarget, DropZoneKind, LayoutNode, LayoutSolution, SplitterRect, WindowId,
};
use rune::{Cx, El, Phase, ScrollSpec, Tx, col, el, row};

pub(super) fn toolbar_width(w: f32, u: f32, solo: bool) -> f32 {
    if solo {
        128. * u
    } else if w >= 760. + 504. * u {
        504. * u
    } else if w >= 320. + 384. * u {
        384. * u
    } else {
        264. * u
    }
}

pub(super) fn toggle_move(s: &mut Studio) {
    let begin = !s.workspace.docking;
    if !active(s) || !can_leave(s) {
        return;
    }
    s.workspace.solo = None;
    s.workspace.chrome.active = Some(s.workspace.lower.left().key().into());
    s.workspace.docking = begin;
}

fn targets(
    s: &Studio,
    p: &Palette,
    group: rizz_workspace_model::GroupId,
    width: f32,
    height: f32,
) -> El {
    use DropEdge::*;
    use DropZoneKind::*;
    let panel = s.workspace.lower.left();
    let revision = s.workspace.lower.current().revision();
    let mut options = row().center_y().gap(4.);
    for (label, kind) in [
        ("Left", Edge(Left)),
        ("Above", Edge(Top)),
        ("Tab", Center),
        ("Below", Edge(Bottom)),
        ("Right", Edge(Right)),
    ] {
        let target = DropTarget {
            window: WindowId::MAIN,
            group,
            kind,
        };
        if !s.workspace.lower.can_dock(target) {
            continue;
        }
        let key = format!("compose-drop-{}-{label}", group.0);
        options = options.child(
            p.control_tx(&key, label, 68., kind == Center, move |s, tx| {
                if !active(s)
                    || !s.workspace.docking
                    || s.automation.active()
                    || s.workspace.lower.left() != panel
                    || s.workspace.lower.current().revision() != revision
                {
                    return;
                }
                if s.workspace.lower.dock(target) {
                    show(s, panel, false);
                    tx.focus(format!("wui-tab-{}", panel.key()), true);
                } else {
                    s.notice = "Can't move this tab here · choose another panel".into();
                }
                tx.instant();
            })
            .help(format!("Move {} · {label} in this pane", panel.key())),
        );
    }
    let bar = row()
        .size(width, (40. * p.scale).min(height))
        .scroll_x()
        .child(options);
    el().size(width, height)
        .fill(p.panel.alpha(0.68))
        .border(2., p.accent)
        .center()
        .child(bar.fill(p.panel))
}

fn divider(p: &Palette, split: SplitterRect, root: bool, origin: f32, extent: f32) -> El {
    let group = split.group;
    let vertical = split.axis == Axis::Vertical;
    let rect = split.rect;
    let (x, y, w, h) = (
        rect.x() as f32,
        rect.y() as f32,
        rect.width() as f32,
        rect.height() as f32,
    );
    let center = if vertical { y + h * 0.5 } else { x + w * 0.5 };
    let ratio = (center - origin) / extent;
    let key = if root {
        "compose-divider".into()
    } else {
        format!("compose-divider-{}", group.0)
    };
    let name = if vertical { "Top height" } else { "Left width" };
    let handle = if vertical {
        (52. * p.scale, 3.)
    } else {
        (3., 52. * p.scale)
    };
    el().key(key)
        .role("slider")
        .label(format!("{name} {:.0} percent", ratio * 100.))
        .range_value(f64::from(ratio) * 100., 0., 100.)
        .range_step(2.)
        .cursor(if vertical {
            rune::Cursor::ResizeNs
        } else {
            rune::Cursor::ResizeEw
        })
        .focusable(true)
        .focus_ring(2., -2., p.accent)
        .size(w, h)
        .absolute(x, y)
        .center()
        .hover_fill(p.accent.alpha(0.22))
        .on_step(move |s: &mut Studio, delta, _| {
            s.workspace
                .lower
                .resize_group(group, ratio + delta as f32 * 0.02, true)
        })
        .on_double_press(move |s: &mut Studio, _: &mut Tx| {
            s.workspace.lower.resize_group(group, 0.5, true)
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            if !active(s) || s.workspace.docking {
                return;
            }
            if d.phase == Phase::Down {
                d.data = ratio;
            } else if !s.workspace.lower.previewing() {
                return;
            }
            if d.cancelled() {
                s.workspace.lower.cancel();
            } else {
                let shift = if vertical { d.dy } else { d.dx };
                s.workspace.lower.resize_group(
                    group,
                    d.data + shift / extent,
                    d.phase == Phase::Up,
                );
            }
            tx.instant();
        })
        .child(
            el().size(handle.0, handle.1)
                .radius(1.5)
                .fill(p.dim)
                .a11y_hidden(),
        )
}

// Each drag is relative to its own parent, including nested horizontal
// splits. Derive the child spans from the solved hit rectangle so minima
// clamping never causes a jump at pointer down.
fn dividers(
    mut tree: El,
    p: &Palette,
    layout: &LayoutSolution,
    node: &LayoutNode,
    bounds: [f32; 4],
    root: bool,
) -> El {
    let LayoutNode::Split(g) = node else {
        return tree;
    };
    let Some(split) = layout.splitter_rect(g.id) else {
        return tree;
    };
    let [x, y, w, h] = bounds;
    let r = split.rect;
    let (start, length, first, second) = match g.axis {
        Axis::Horizontal => {
            let right = (r.x() + r.width()) as f32;
            (
                x,
                w,
                [x, y, r.x() as f32 - x, h],
                [right, y, x + w - right, h],
            )
        }
        Axis::Vertical => {
            let bottom = (r.y() + r.height()) as f32;
            (
                y,
                h,
                [x, y, w, r.y() as f32 - y],
                [x, bottom, w, y + h - bottom],
            )
        }
    };
    tree = tree.child(divider(p, split, root, start, length));
    tree = dividers(tree, p, layout, &g.first, first, false);
    dividers(tree, p, layout, &g.second, second, false)
}

pub(super) fn view(s: &Studio, cx: &mut Cx<Studio>, p: &Palette, w: f32, h: f32) -> El {
    let host = &s.workspace.lower;
    let Some((solution, width, height)) = host.solution(w, h) else {
        return el();
    };
    let mut tree = el().size(width, height).min_w(width).min_h(height);
    for pane in solution.panels.iter().filter(|pane| pane.active) {
        let Some(panel) = Compose::panel(pane.panel) else {
            continue;
        };
        let r = pane.rect;
        let (x, y, pw, ph) = (
            r.x() as f32,
            r.y() as f32,
            r.width() as f32,
            r.height() as f32,
        );
        tree = tree.child(
            el().key(format!("compose-pane-{}", panel.key()))
                .size(pw, ph)
                .absolute(x, y)
                .child(panel.render(s, cx, p, pw, ph)),
        );
        if s.workspace.docking {
            tree = tree.child(targets(s, p, pane.group, pw, ph).absolute(x, y));
        }
    }
    if !s.workspace.docking {
        tree = dividers(
            tree,
            p,
            &solution,
            host.current().main(),
            [0., 0., width, height],
            true,
        );
    }
    if width > w {
        tree = row().size(w, height).min_h(height).scroll_x().child(tree);
    }
    if height > h {
        tree = col().size(w, h).scroll(ScrollSpec::default()).child(tree);
    }
    tree
}
