//! Studio adapter for the first Compose surface. No project state, drafts,
//! audio readers or services live here. The split is a single host fixture
//! until the independent workspace model is admitted.
use crate::{Palette, Studio, automation, bottom, forge, layout::BottomTab, notes, typing};
use rune::{El, Phase, ScrollSpec, Tx, col, el, row};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Notes,
    Automation,
    Forge,
}

impl Panel {
    fn minimum(self, u: f32) -> (f32, f32) {
        match self {
            Self::Notes => (760. * u, 260. * u),
            Self::Automation => (1080. * u, 460. * u),
            Self::Forge => (480., 244.),
        }
    }

    fn render(self, s: &Studio, p: &Palette, w: f32, h: f32) -> El {
        let (mw, mh) = self.minimum(p.scale);
        let (width, height) = (w.max(mw), h.max(mh));
        let body = match self {
            Self::Notes => notes::view(s, p, width, height),
            Self::Automation => automation::view(s, p, width, height),
            Self::Forge => forge::view(s, width, height),
        };
        // The existing Automation graph subtracts fixed side and tool rows.
        // Protect it from negative geometry until compact chrome is available.
        let body = body.min_w(width).min_h(height);
        let body = if width > w {
            row().size(w, height).min_h(height).scroll_x().child(body)
        } else {
            body
        };
        if height > h {
            col().size(w, h).scroll(ScrollSpec::default()).child(body)
        } else {
            body
        }
    }
}

#[derive(Default)]
pub struct State {
    enabled: bool,
    left: Panel,
    solo: Option<Panel>,
    ratio: Option<f32>,
}

pub fn active(s: &Studio) -> bool {
    s.workspace.enabled && !s.layout.float_editor && s.bottom_tab_visible(BottomTab::Editor)
}

pub fn mounted(s: &Studio, panel: Panel) -> bool {
    active(s)
        && s.workspace.solo.map_or_else(
            || panel == Panel::Forge || panel == s.workspace.left,
            |solo| solo == panel,
        )
}

pub fn open(s: &mut Studio) {
    if !s.bottom_tab_visible(BottomTab::Editor) || s.layout.float_editor {
        return;
    }
    s.workspace.enabled = true;
    if s.layout.bottom_height_editor < 360. {
        s.layout.set_bottom_tab_height(BottomTab::Editor, 360.);
        s.layout.mark();
    }
}

pub fn can_leave(s: &mut Studio) -> bool {
    if s.automation.active() {
        s.notice = "Finish or discard the automation pass first".into();
        return false;
    }
    if mounted(s, Panel::Forge) {
        typing::cancel(s);
    }
    true
}

fn show(s: &mut Studio, panel: Panel, maximize: bool) {
    if !active(s) || (s.automation.active() && panel != Panel::Automation) {
        return;
    }
    let had_forge = mounted(s, Panel::Forge);
    if panel != Panel::Forge {
        s.workspace.left = panel;
    }
    s.workspace.solo = maximize.then_some(panel);
    if had_forge && !mounted(s, Panel::Forge) {
        typing::cancel(s);
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let y = bottom::TAB_STRIP * u;
    let height = (h - y).max(1.);
    let left = s.workspace.left;
    let mut tree = el().key("bottom-slot").size(w, h).fill(p.panel);
    for (key, title, x, panel) in [
        ("compose-notes", "Piano Roll", 8., Panel::Notes),
        ("compose-auto", "Automation", 116., Panel::Automation),
    ] {
        tree = tree.child(
            p.control(key, title, 102., mounted(s, panel), move |s| {
                show(s, panel, false)
            })
            .disabled(s.automation.active() && panel != Panel::Automation)
            .absolute(x * u, 4. * u),
        );
    }
    let solo = s.workspace.solo;
    let mut x = 224.;
    for (key, title, panel) in [
        ("compose-left", "Expand left", left),
        ("compose-forge", "Expand Forge", Panel::Forge),
    ] {
        if solo.is_some_and(|v| v != panel) {
            continue;
        }
        let label = if solo.is_some() {
            "Restore split"
        } else {
            title
        };
        tree = tree.child(
            p.control(key, label, 118., false, move |s| {
                show(s, panel, solo.is_none())
            })
            .disabled(s.automation.active() && panel != Panel::Automation)
            .absolute(x * u, 4. * u),
        );
        x += 124.;
    }
    tree = tree.child(
        p.control("compose-exit", "Single editor", 114., false, |s| {
            if can_leave(s) {
                s.workspace.enabled = false;
                s.workspace.solo = None;
            }
        })
        .disabled(s.automation.active())
        .absolute(w - 122. * u, 4. * u),
    );
    if let Some(panel) = solo {
        return tree.child(panel.render(s, p, w, height).absolute(0., y));
    }

    let gap = 12. * u;
    let span = (w - gap).max(2.);
    let min = left.minimum(u).0;
    let right_min = Panel::Forge.minimum(u).0;
    let (lo, hi) = if min + right_min <= span {
        (min / span, 1. - right_min / span)
    } else {
        (0.4, 0.6)
    };
    let ratio = s.workspace.ratio.unwrap_or(0.5).clamp(lo, hi.max(lo));
    let width = span * ratio;
    tree = tree
        .child(left.render(s, p, width, height).absolute(0., y))
        .child(
            Panel::Forge
                .render(s, p, span - width, height)
                .absolute(width + gap, y),
        );
    if w >= 800. * u {
        for (key, title, x, step) in [
            ("compose-less", "Narrow left", 472., -0.05),
            ("compose-more", "Widen left", 576., 0.05),
        ] {
            tree = tree.child(
                p.control(key, title, 98., false, move |s| {
                    s.workspace.ratio = Some((ratio + step).clamp(lo, hi.max(lo)));
                })
                .absolute(x * u, 4. * u),
            );
        }
    }
    let original = s.workspace.ratio;
    tree.child(
        el().key("compose-divider")
            .role("slider")
            .label(format!("Left editor width {:.0} percent", ratio * 100.))
            .focusable(true)
            .focus_ring(2., -2., p.accent)
            .size(gap, height)
            .absolute(width, y)
            .center()
            .hover_fill(p.accent.alpha(0.22))
            .on_step(move |s: &mut Studio, delta, _| {
                s.workspace.ratio = Some((ratio + delta as f32 * 0.02).clamp(lo, hi.max(lo)));
            })
            .on_double_press(|s: &mut Studio, _: &mut Tx| s.workspace.ratio = None)
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == Phase::Down {
                    d.data = original.unwrap_or(-1.);
                }
                let before = (d.data >= 0.).then_some(d.data);
                let start = before.unwrap_or(0.5).clamp(lo, hi.max(lo));
                s.workspace.ratio = if d.cancelled() {
                    before
                } else {
                    Some((start + d.dx / span).clamp(lo, hi.max(lo)))
                };
                tx.instant();
            })
            .child(
                el().size(3. * u, 52. * u)
                    .radius(1.5)
                    .fill(p.dim)
                    .a11y_hidden(),
            ),
    )
}
