//! Pedalboard canvas: the serial insert chain as wired pedal nodes.
//!
//! The board replaces the vertical chain list: each device is a mini pedal
//! enclosure in family colors, chained left to right by sagging patch cables
//! from the track input jack to the output jack. Nodes are in-app drag
//! sources and the strip is their drop target, so reordering is one direct
//! gesture with live insertion feedback; library entries drag in as new
//! insertions at the gap under the pointer. Nothing mutates mid-drag — the
//! document changes once, on drop, as a single undoable edit.
//!
//! Layout is auto-flow in chain order only: the serial chain IS the spatial
//! arrangement, so there is no persisted free-form position state.

use std::sync::Arc;

use rizz_core::edit::DeviceTarget;
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{Anim, Color, El, LineCap, Shape, TextStyle, canvas, el, text};

use super::Studio;
use super::fx::{PedalColors, dark, light, pedal_colors};

/// In-app payload carried by a board node drag: reorder this device.
pub struct DeviceDrag {
    pub device: DeviceId,
}

/// In-app payload carried by a library entry drag: insert a new device.
pub struct LibraryDrag {
    pub kind: BuiltinKind,
}

/// Node width in points. Consistent sizing is what makes the strip read as
/// signal flow rather than a pile of boxes.
pub const NODE_W: f32 = 96.0;
pub const NODE_H: f32 = 62.0;
/// Horizontal cable run between two neighboring nodes.
pub const GAP: f32 = 36.0;
pub const STRIDE: f32 = NODE_W + GAP;
/// Left padding inside the scrolled content.
const PAD: f32 = 20.0;
/// Cable run from the input jack to the first node's input.
const RUN_IN: f32 = 44.0;
/// Cable run from the last node's output to the output jack.
const RUN_OUT: f32 = 46.0;
/// Cable run across an empty board.
const EMPTY_RUN: f32 = 240.0;
/// X of the first node's left edge in content coordinates.
const X0: f32 = PAD + RUN_IN;

const MICRO: TextStyle = TextStyle::new(10.0, 650.0).lh(12.0);

/// Content width for a chain of `len` devices.
pub fn content_width(len: usize) -> f32 {
    if len == 0 {
        return PAD + EMPTY_RUN + PAD;
    }
    X0 + (len - 1) as f32 * STRIDE + NODE_W + RUN_OUT + PAD
}

/// Insertion gap under content-space `x` for a chain of `len` devices.
/// Gap `j` inserts before the node currently at index `j`; `j == len` appends
/// before the output jack. Gap centers sit halfway across each cable run.
pub fn insertion_at(x: f32, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    ((x - (X0 - GAP / 2.0)) / STRIDE)
        .round()
        .clamp(0.0, len as f32) as usize
}

/// Content-space x of insertion gap `j`'s center line.
pub fn gap_x(j: usize) -> f32 {
    X0 - GAP / 2.0 + j as f32 * STRIDE
}

fn chain(s: &Studio, target: DeviceTarget) -> Option<&[Arc<DeviceSlot>]> {
    match target {
        DeviceTarget::Master => Some(s.song.doc().master().devices()),
        DeviceTarget::Track(id) => Some(
            s.song
                .doc()
                .tracks()
                .iter()
                .find(|t| t.id() == id)?
                .devices(),
        ),
    }
}

/// Cubic bezier patch cable from `(x1, y)` to `(x2, y)`, sampled as a point
/// series. Control points sit partway along the run and `sag` below the jack
/// line, so the cable leaves each plug nearly straight, dips through the
/// belly, and rises back into the far plug: the classic patch-cable droop.
fn cable_points(x1: f32, x2: f32, y: f32, sag: f32) -> Vec<[f32; 2]> {
    let dx = x2 - x1;
    let (c1x, c2x) = (x1 + dx * 0.35, x2 - dx * 0.35);
    let cy = y + sag;
    let mut points = Vec::with_capacity(17);
    for i in 0..=16 {
        let t = i as f32 / 16.0;
        let u = 1.0 - t;
        let bx = u * u * u * x1 + 3.0 * u * u * t * c1x + 3.0 * u * t * t * c2x + t * t * t * x2;
        let by = u * u * u * y + 3.0 * u * u * t * cy + 3.0 * u * t * t * cy + t * t * t * y;
        points.push([bx, by]);
    }
    points
}

/// One cable span: a dark outer casing pass under a colored jacket pass, with
/// metal plug collars at both ends drawn over the jack rings.
fn cable(shape: Shape, x1: f32, x2: f32, y: f32, jacket: Color) -> Shape {
    let sag = ((x2 - x1) * 0.55).clamp(9.0, 24.0);
    let points = cable_points(x1, x2, y, sag);
    let shape = shape
        .stroke_with(
            points.clone(),
            false,
            5.4,
            LineCap::Round,
            Color::BLACK.alpha(0.52),
        )
        .stroke_with(points, false, 3.0, LineCap::Round, jacket);
    let mut out = shape;
    for cx in [x1, x2] {
        out = out
            .rounded_rect([cx - 3.4, y - 3.4, 6.8, 6.8], 3.4, Color::srgb(0x8d9299))
            .rounded_rect([cx - 3.4, y - 3.4, 6.8, 2.6], 1.3, Color::WHITE.alpha(0.14));
    }
    out
}

/// A panel jack: metal ring with a dark center hole.
fn jack(shape: Shape, cx: f32, cy: f32) -> Shape {
    shape
        .rounded_rect([cx - 5.2, cy - 5.2, 10.4, 10.4], 5.2, Color::srgb(0x565b63))
        .rounded_rect(
            [cx - 5.2, cy - 5.2, 10.4, 4.0],
            2.0,
            Color::WHITE.alpha(0.10),
        )
        .rounded_rect(
            [cx - 2.4, cy - 2.4, 4.8, 4.8],
            2.4,
            Color::BLACK.alpha(0.85),
        )
}

/// The board strip for one chain. `w`/`h` is the panel size the devices view
/// grants it: a full-width top strip on the tall page, a full-height left
/// column in the compact bottom slot.
pub fn view(
    s: &Studio,
    t: Tokens,
    target: DeviceTarget,
    slots: &[Arc<DeviceSlot>],
    locked: bool,
    w: f32,
    h: f32,
) -> El {
    let len = slots.len();
    let caption_h = 24.0;
    let strip_h = (h - caption_h).max(40.0);
    let content_w = content_width(len).max(w - 2.0);
    // Node row vertically centered, nudged up so the sagging cables have room
    // to droop below the jack line without touching the strip floor.
    let node_y = ((strip_h - NODE_H) / 2.0 - 5.0).max(6.0);
    let jack_y = node_y + NODE_H / 2.0;

    // ── Cables and jacks, one vector pass behind the nodes ────────────────
    let mut wires = Shape::new();
    // Pedalboard rails: two dark strips the pedals sit on.
    let rail_y = node_y + NODE_H + 7.0;
    wires = wires
        .rounded_rect(
            [4.0, node_y - 4.0, content_w - 8.0, 3.0],
            1.5,
            Color::BLACK.alpha(0.30),
        )
        .rounded_rect(
            [4.0, rail_y, content_w - 8.0, 3.0],
            1.5,
            Color::BLACK.alpha(0.30),
        );
    let in_x = PAD;
    wires = jack(wires, in_x, jack_y);
    let out_x = if len == 0 {
        PAD + EMPTY_RUN
    } else {
        X0 + (len - 1) as f32 * STRIDE + NODE_W + RUN_OUT
    };
    wires = jack(wires, out_x, jack_y);
    if len == 0 {
        wires = cable(wires, in_x, out_x, jack_y, Color::srgb(0x3a3f47));
    } else {
        wires = cable(wires, in_x, X0, jack_y, Color::srgb(0x3a3f47));
        for (i, slot) in slots.iter().enumerate() {
            let x = X0 + i as f32 * STRIDE;
            wires = jack(wires, x, jack_y);
            wires = jack(wires, x + NODE_W, jack_y);
            let jacket = match slot.kind() {
                DeviceKind::Builtin(kind) => {
                    let c = pedal_colors(*kind);
                    dark(c.accent, 0.30)
                }
                DeviceKind::Clap { .. } => Color::srgb(0x555c6e),
            };
            let dimmed = !slot.enabled();
            let jacket = if dimmed { dark(jacket, 0.45) } else { jacket };
            if i + 1 < len {
                wires = cable(wires, x + NODE_W, x + STRIDE, jack_y, jacket);
            } else {
                wires = cable(wires, x + NODE_W, out_x, jack_y, jacket);
            }
        }
    }

    let mut content = el().key("fx-board-content").size(content_w, strip_h).child(
        canvas(wires.view_box(content_w, strip_h))
            .size(content_w, strip_h)
            .absolute(0.0, 0.0),
    );

    // Terminator labels.
    for (cx, name) in [(in_x, "IN"), (out_x, "OUT")] {
        content = content.child(
            el().size(28.0, 12.0)
                .absolute(cx - 14.0, jack_y + 12.0)
                .center()
                .a11y_hidden()
                .child(text(name).font(MICRO).color(t.secondary)),
        );
    }

    if len == 0 {
        content = content.child(
            el().size(content_w.min(w - 8.0), strip_h)
                .absolute(0.0, 0.0)
                .center()
                .child(
                    text(if locked {
                        "Frozen track".to_owned()
                    } else {
                        "Empty chain   ·   click or drag an add-to-chain device".to_owned()
                    })
                    .font(CAPTION)
                    .color(t.secondary),
                ),
        );
    }

    // ── Nodes ─────────────────────────────────────────────────────────────
    for (i, slot) in slots.iter().enumerate() {
        let x = X0 + i as f32 * STRIDE;
        content = content.child(node(s, t, slot, i, len, locked, x, node_y));
    }

    // ── Live insertion feedback ───────────────────────────────────────────
    if let Some(j) = s.fx.insertion.filter(|j| *j <= len) {
        let bx = gap_x(j);
        content = content.child(
            el().key("board-insert")
                .absolute(bx - 2.0, node_y - 6.0)
                .size(4.0, NODE_H + 12.0)
                .radius(2.0)
                .fill(t.accent)
                .shadow(0.0, 7.0, t.accent.alpha(0.65))
                .frame_motion(Anim::INSTANT)
                .transition(rune::Transition::none())
                .a11y_hidden(),
        );
    }

    let scroll = s.fx.board_scroll.clone();
    let strip = el()
        .key("fx-board-strip")
        .size(w - 2.0, strip_h)
        .absolute(1.0, caption_h)
        .scroll_x()
        .on_scroll_offset(move |pos| scroll.set(pos.offset[0]))
        .accepts_payload(move |_s: &Studio, payload| {
            !locked && (payload.is::<DeviceDrag>() || payload.is::<LibraryDrag>())
        })
        .on_payload_hover(move |s: &mut Studio, hover, tx: &mut rune::Tx| {
            if hover.left() {
                if s.fx.insertion.take().is_some() {
                    tx.instant();
                }
                return;
            }
            let Some(point) = hover.point() else {
                return;
            };
            let len = chain(s, target).map_or(0, <[_]>::len);
            let j = insertion_at(point.x + s.fx.board_scroll.get(), len);
            if s.fx.insertion != Some(j) {
                s.fx.insertion = Some(j);
                tx.instant();
            }
        })
        .on_payload_drop_as(
            move |s: &mut Studio,
                  drag: &DeviceDrag,
                  point: rune::PointerEvent,
                  tx: &mut rune::Tx| {
                s.fx.insertion = None;
                let Some(slots) = chain(s, target) else {
                    return;
                };
                let len = slots.len();
                let j = insertion_at(point.x + s.fx.board_scroll.get(), len);
                let Some(i) = slots.iter().position(|d| d.id() == drag.device) else {
                    return;
                };
                // `move_builtin` wants the final position after removal: a
                // gap past the dragged node closes up by one behind it.
                let final_index = if j > i { j - 1 } else { j };
                if final_index != i {
                    s.run(|c| c.move_builtin(target, drag.device, final_index));
                }
                tx.instant();
            },
        )
        .on_payload_drop_as(
            move |s: &mut Studio,
                  drag: &LibraryDrag,
                  point: rune::PointerEvent,
                  tx: &mut rune::Tx| {
                s.fx.insertion = None;
                let len = chain(s, target).map_or(0, <[_]>::len);
                let j = insertion_at(point.x + s.fx.board_scroll.get(), len);
                let kind = drag.kind;
                let mut added = None;
                s.run(|c| {
                    added = Some(c.insert_builtin(target, j, kind)?);
                    Ok(())
                });
                if added.is_some() {
                    s.fx.select(added);
                }
                tx.instant();
            },
        )
        .child(content);

    el().key("fx-board")
        .role("group")
        .label("Signal chain pedalboard")
        .size(w, h)
        .fill(t.panel)
        .radius(t.panel_radius)
        .child(
            text(format!("SIGNAL CHAIN    /    {len}"))
                .font(LABEL)
                .color(t.secondary)
                .absolute(14.0, 5.0),
        )
        .child(strip)
}

#[allow(clippy::too_many_arguments)]
fn node(
    s: &Studio,
    t: Tokens,
    slot: &Arc<DeviceSlot>,
    i: usize,
    len: usize,
    locked: bool,
    x: f32,
    y: f32,
) -> El {
    let id = slot.id();
    let enabled = slot.enabled();
    let selected = s.fx.device == Some(id);
    let dragging = s.fx.dragging == Some(id);
    let (name, colors, external) = match slot.kind() {
        DeviceKind::Builtin(kind) => (kind.label().to_owned(), pedal_colors(*kind), false),
        DeviceKind::Clap { plugin_name, .. } => {
            let enclosure = Color::srgb(0x23252e);
            (
                if plugin_name.is_empty() {
                    "External".to_owned()
                } else {
                    plugin_name.clone()
                },
                PedalColors {
                    enclosure,
                    edge: enclosure.mix(Color::BLACK, 0.48),
                    accent: Color::srgb(0x8f9bb5),
                    ink: Color::srgb(0xd7dae2),
                    metal: Color::srgb(0xa8adb0),
                },
                true,
            )
        }
    };
    let bypassed = !enabled;
    let (enclosure, top, bottom, ink) = if bypassed {
        (
            dark(colors.enclosure, 0.42),
            dark(colors.enclosure, 0.30),
            dark(colors.enclosure, 0.62),
            colors.ink.mix(colors.enclosure, 0.45),
        )
    } else {
        (
            colors.enclosure,
            light(colors.enclosure, 0.10),
            dark(colors.enclosure, 0.40),
            colors.ink,
        )
    };
    let led_color = if enabled {
        colors.accent
    } else {
        dark(colors.edge, 0.30)
    };
    let short: String = name.chars().take(13).collect();
    let mut face = el()
        .key(format!("board-node-{id}"))
        .role("button")
        .label(format!(
            "{name}, insert {} of {len}{}",
            i + 1,
            if bypassed { ", bypassed" } else { "" }
        ))
        .size(NODE_W, NODE_H)
        .absolute(x, y)
        .radius(8.0)
        .fill(enclosure)
        .gradient(top, bottom)
        .border(
            if selected { 1.6 } else { 1.1 },
            if selected { t.accent } else { colors.edge },
        )
        .shadow(2.0, 7.0, Color::BLACK.alpha(0.40))
        // Position badge.
        .child(
            text(format!("{:02}", i + 1))
                .font(MICRO)
                .color(ink.alpha(0.55))
                .absolute(6.0, 4.0),
        )
        // LED.
        .child(
            el().size(7.0, 7.0)
                .absolute(NODE_W - 14.0, 6.0)
                .radius(3.5)
                .fill(led_color)
                .shadow(
                    0.0,
                    if enabled { 8.0 } else { 0.0 },
                    colors.accent.alpha(if enabled { 0.8 } else { 0.0 }),
                )
                .a11y_hidden(),
        )
        // Name centered across the enclosure's waist.
        .child(
            el().size(NODE_W, 14.0)
                .absolute(0.0, 24.0)
                .center()
                .a11y_hidden()
                .child(text(short).font(MICRO).color(ink).max_lines(1)),
        )
        // Footswitch dot.
        .child(
            el().size(10.0, 10.0)
                .absolute(NODE_W / 2.0 - 5.0, NODE_H - 16.0)
                .radius(5.0)
                .fill(if bypassed {
                    dark(colors.metal, 0.30)
                } else {
                    light(colors.metal, 0.08)
                })
                .border(0.9, Color::BLACK.alpha(0.55))
                .a11y_hidden(),
        );
    if external {
        face = face.child(
            el().size(26.0, 9.0)
                .absolute(NODE_W - 32.0, NODE_H - 15.0)
                .radius(2.5)
                .fill(Color::BLACK.alpha(0.35))
                .center()
                .a11y_hidden()
                .child(
                    text("CLAP")
                        .font(TextStyle::new(7.0, 700.0).lh(9.0))
                        .color(colors.ink.alpha(0.7)),
                ),
        );
    }
    if dragging {
        face = face.child(
            el().size(NODE_W, NODE_H)
                .absolute(0.0, 0.0)
                .radius(8.0)
                .fill(Color::BLACK.alpha(0.45))
                .a11y_hidden(),
        );
    }
    face = face
        .focusable(true)
        .focus_ring(2.0, 1.0, t.text)
        .hover_border(if selected { t.accent } else { colors.ink })
        .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            s.fx.select(Some(id));
            tx.instant();
        });
    if s.fx.reveal == Some(id) {
        // A freshly inserted or freshly clicked node is revealed once it has a
        // measured rect: mount-time scroll requests fire before layout knows
        // where the node is, so the reveal waits for the first layout pass.
        face = face.on_layout_tx(move |s: &mut Studio, _, tx: &mut rune::Tx| {
            if s.fx.reveal == Some(id) {
                s.fx.reveal = None;
                tx.scroll_into_view_in("fx-board-strip", format!("board-node-{id}"));
            }
        });
    }
    if !locked && !external {
        face = face
            .drag_payload(DeviceDrag { device: id })
            .on_payload_drag_start(move |s: &mut Studio, _, tx: &mut rune::Tx| {
                s.fx.dragging = Some(id);
                tx.instant();
            })
            .on_payload_drag_end(move |s: &mut Studio, _, tx: &mut rune::Tx| {
                s.fx.dragging = None;
                s.fx.insertion = None;
                tx.instant();
            });
    }
    face
}

#[cfg(test)]
mod tests {
    use rizz_core::{BuiltinKind, DeviceKind};
    use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::score::Score;

    fn page_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let score = Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(score),
            |s, _: &mut Cx<Studio>| crate::fx::view(s, 1100., 760.),
            (1100., 760.),
            Env::new(true, 1.),
        ))
    }

    fn compact_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let score = Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(score),
            |s, _: &mut Cx<Studio>| crate::fx::view(s, 1100., 430.),
            (1100., 430.),
            Env::new(true, 1.),
        ))
    }

    fn ids(rt: &Runtime<Studio>) -> Vec<DeviceId> {
        rt.state.song.doc().tracks()[1]
            .devices()
            .iter()
            .map(|d| d.id())
            .collect()
    }

    fn escape(rt: &mut Runtime<Studio>) {
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
    }

    /// Geometry: gap indices snap to the cable-run centers, boundaries fall
    /// halfway across each node.

    #[test]
    fn insertion_index_geometry() {
        assert_eq!(insertion_at(0.0, 3), 0);
        assert_eq!(insertion_at(gap_x(0), 3), 0);
        assert_eq!(insertion_at(gap_x(1), 3), 1);
        assert_eq!(insertion_at(gap_x(3), 3), 3);
        assert_eq!(insertion_at(gap_x(3) + 400.0, 3), 3);
        // Node centers sit exactly between their two neighboring gaps.
        let center = X0 + NODE_W / 2.0;
        assert!((center - (gap_x(0) + gap_x(1)) / 2.0).abs() < 0.01);
        assert_eq!(insertion_at(9999.0, 0), 0);
        assert_eq!(insertion_at(-50.0, 2), 0);
    }

    #[test]
    fn click_selects_drag_reorders_undoably_and_escape_cancels() -> anyhow::Result<()> {
        let mut rt = page_runtime()?;
        rt.click("fx-next-track");
        rt.click("fx-add-saturation");
        rt.click("fx-add-delay");
        rt.click("fx-add-filter");
        let original = ids(&rt);
        assert_eq!(original.len(), 3);
        let (a, b, c) = (original[0], original[1], original[2]);

        // The freshly added device is selected; clicking another node follows it.
        assert_eq!(rt.state.fx.device, Some(c));
        rt.click(&format!("board-node-{a}"));
        assert_eq!(rt.state.fx.device, Some(a));

        // Mid-drag the insertion feedback is live, then Escape restores nothing
        // because the document never changed.
        let (x, y) = rt.find(&format!("board-node-{a}")).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 40.0, y);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.is_app_dragging(),
            "node drag crosses the payload threshold"
        );
        assert_eq!(rt.state.fx.dragging, Some(a));
        assert!(rt.state.fx.insertion.is_some());
        assert!(rt.find("board-insert").is_some());
        escape(&mut rt);
        rt.frame(1.0 / 60.0);
        assert!(!rt.is_app_dragging());
        rt.pointer_up(x + 40.0, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(ids(&rt), original, "escape leaves the chain untouched");
        assert_eq!(rt.state.fx.insertion, None);
        assert_eq!(rt.state.fx.dragging, None);
        assert!(rt.find("board-insert").is_none());

        // Drag node A past node B: dropping in the gap after B's seat is gap 2,
        // a final position of 1 after removal. The chain becomes [B, A, C].
        rt.pointer_down(x, y);
        rt.pointer_move(x + 60.0, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(x + 172.0, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.fx.insertion, Some(2));
        rt.pointer_up(x + 172.0, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(ids(&rt), vec![b, a, c], "notice: {}", rt.state.notice);
        assert_eq!(rt.state.fx.device, Some(a), "selection follows the device");

        // The whole reorder is exactly one undoable edit.
        let len_before = rt.state.song.ctl.undo_stack().undo_len();
        rt.state.run(|c| c.undo().map(|_| ()));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            ids(&rt),
            original,
            "undo_len {len_before} -> {} notice: {}",
            rt.state.song.ctl.undo_stack().undo_len(),
            rt.state.notice
        );

        // Dragging a node back onto its own seat is a no-op, not an undo entry.
        // Let the undo's slide-home animation settle before re-reading positions.
        let undo_len = rt.state.song.ctl.undo_stack().undo_len();
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        let (x, y) = rt.find(&format!("board-node-{a}")).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30.0, y);
        rt.pointer_up(x + 30.0, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(ids(&rt), original);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), undo_len);
        Ok(())
    }

    #[test]
    fn library_tile_drags_onto_the_board_at_the_pointed_gap() -> anyhow::Result<()> {
        let mut rt = page_runtime()?;
        rt.click("fx-next-track");
        rt.click("fx-add-saturation");
        rt.click("fx-add-delay");
        let before = ids(&rt);
        assert_eq!(before.len(), 2);

        // Drag the Filter tile into the gap before the first node.
        let (nx, ny) = rt.find(&format!("board-node-{}", before[0])).unwrap();
        let (tx, ty) = rt.find("fx-add-filter").unwrap();
        rt.pointer_down(tx, ty);
        rt.pointer_move(tx - 30.0, ty - 30.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.is_app_dragging());
        rt.pointer_move(nx - 40.0, ny);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.fx.insertion, Some(0));
        rt.pointer_up(nx - 40.0, ny);
        rt.frame(1.0 / 60.0);
        let after = ids(&rt);
        assert_eq!(after.len(), 3);
        assert_eq!(after[1..], before[..]);
        let inserted = after[0];
        assert_eq!(
            rt.state.fx.device,
            Some(inserted),
            "insert selects the new device"
        );
        let slot = &rt.state.song.doc().tracks()[1].devices()[0];
        assert_eq!(slot.kind(), &DeviceKind::Builtin(BuiltinKind::Filter));

        // Releasing a library drag outside the board inserts nothing.
        let (tx, ty) = rt.find("fx-add-reverb").unwrap();
        rt.pointer_down(tx, ty);
        rt.pointer_move(tx - 20.0, ty - 20.0);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(tx - 20.0, ty - 20.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(ids(&rt).len(), 3, "dropping off-target is a cancel");
        Ok(())
    }

    #[test]
    fn bypassed_nodes_are_labeled_and_the_empty_chain_renders() -> anyhow::Result<()> {
        let mut rt = compact_runtime()?;
        rt.click("fx-next-track");
        // Track 1 starts empty: the board shows the empty state without nodes.
        assert!(rt.find("fx-board").is_some());
        assert!(rt.find("fx-board-strip").is_some());
        rt.click("fx-add-chorus");
        let id = ids(&rt)[0];
        fn label(rt: &Runtime<Studio>, key: &str) -> Option<String> {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .and_then(|e| e.label.clone())
        }
        let key = format!("board-node-{id}");
        assert!(!label(&rt, &key).unwrap().contains("bypassed"));
        rt.click("fx-bypass");
        rt.frame(1.0 / 60.0);
        assert!(label(&rt, &key).unwrap().contains("bypassed"));

        // Overflowing the narrow compact column scrolls the freshly inserted
        // (and therefore selected) node back into view.
        rt.click("fx-add-filter");
        rt.click("fx-add-delay");
        rt.settle_all();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.fx.board_scroll.get() > 0.0,
            "compact strip scrolls to the selected node, offset {}",
            rt.state.fx.board_scroll.get()
        );
        Ok(())
    }
}
