//! Channel map. The view owns no routing data or saved layout coordinates.

use std::sync::{Arc, Weak};

use rizz_core::{Document, TrackId};
use rizz_engine::mix::v2::Role;
use rune::{Color, El, Key, LineCap, ScrollSpec, Shape, Tx, canvas, col, el, row};

use super::graph::{Graph, Kind};
use super::{Palette, Studio, select};
use crate::Page;

pub(super) fn viewport(body: El, [width, height]: [f32; 2], [w, h]: [f32; 2]) -> El {
    let mut body = body.min_w(width).min_h(height);
    if width > w {
        body = row().size(w, height).min_h(height).scroll_x().child(body);
    }
    if height > h {
        body = col().size(w, h).scroll(ScrollSpec::default()).child(body);
    }
    body
}

#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Seat {
    pub x: f32,
    pub y: f32,
    column: usize,
}

pub(super) struct Layout {
    pub size: [f32; 2],
    pub seats: Vec<Seat>,
    pub card: [f32; 2],
    scale: f32,
}

impl Layout {
    pub fn new(graph: &Graph, [w, h]: [f32; 2], u: f32, detail: bool) -> Self {
        let cols = graph.columns.len() as f32;
        let rows = graph.columns.iter().map(Vec::len).max().unwrap_or(1) as f32;
        // Leave a clear outside lane above and below every column for
        // direct-to-master paths that skip over buses. Keep dense maps
        // scrollable rather than reducing labels to unreadable specks.
        let natural = [(cols - 1.) * 264. + 218., rows * 110. + 60.];
        let k = if detail {
            1.25 * u
        } else {
            (w / natural[0]).min(h / natural[1]).clamp(0.72 * u, u)
        };
        let width = w.max(natural[0] * k);
        let height = h.max(natural[1] * k);
        let card = [174. * k, 78. * k];
        let step = ((width - 218. * k) / (cols - 1.).max(1.)).min(370. * k);
        let x0 = (width - card[0] - (cols - 1.) * step) * 0.5;
        let mut seats = vec![Seat::default(); graph.roles.len() + 1];
        for (column, nodes) in graph.columns.iter().enumerate() {
            let pitch = ((height - 60. * k) / nodes.len() as f32).min(178. * k);
            let y0 = (height - card[1] - (nodes.len() - 1) as f32 * pitch) * 0.5;
            for (row, &i) in nodes.iter().enumerate() {
                seats[i] = Seat {
                    x: x0 + column as f32 * step,
                    y: y0 + row as f32 * pitch,
                    column,
                };
            }
        }
        Self {
            size: [width, height],
            seats,
            card,
            scale: k,
        }
    }

    fn path(&self, from: usize, to: usize, ports: [f32; 2], lane: usize) -> Vec<[f32; 2]> {
        let (a, b) = (self.seats[from], self.seats[to]);
        let (x, end) = (a.x + self.card[0], b.x - 4. * self.scale);
        let y = a.y + self.card[1] * ports[0];
        let dest = b.y + self.card[1] * ports[1];
        if b.column > a.column + 1 {
            let margin = (13. + 6. * (lane % 4) as f32) * self.scale;
            let rail = if y < self.size[1] / 2. {
                margin
            } else {
                self.size[1] - margin
            };
            let dx = (25. + 5. * (lane % 4) as f32) * self.scale;
            let r = 9. * self.scale * (rail - y).signum();
            return vec![
                [x, y],
                [x + dx - r.abs(), y],
                [x + dx, y + r],
                [x + dx, rail - r],
                [x + dx + r.abs(), rail],
                [end - dx - r.abs(), rail],
                [end - dx, rail - r],
                [end - dx, dest + r],
                [end - dx + r.abs(), dest],
                [end, dest],
            ];
        }
        // Smoothstep gives a horizontal tangent at both ports.
        (0..=24)
            .map(|i| {
                let t = i as f32 / 24.;
                [x + (end - x) * t, y + (dest - y) * t * t * (3. - 2. * t)]
            })
            .collect()
    }
}

fn tint(p: &Palette, kind: Kind) -> Color {
    match kind {
        Kind::Main => p.accent,
        Kind::Send => Color::srgb(0xc3abff),
        Kind::Cue => Color::srgb(0xffbf78),
    }
}

enum Stroke {
    Solid(Vec<[f32; 2]>),
    Broken(Vec<[[f32; 2]; 2]>),
}

struct Wire {
    stroke: Stroke,
    arrow: [[f32; 2]; 3],
}

impl Wire {
    fn new(path: Vec<[f32; 2]>, kind: Kind, k: f32) -> Self {
        let [x, y] = path[path.len() - 1];
        let arrow = [[x - 5. * k, y - 4. * k], [x, y], [x - 5. * k, y + 4. * k]];
        if kind == Kind::Main {
            return Self {
                stroke: Stroke::Solid(path),
                arrow,
            };
        }
        let mut segments = Vec::new();
        let (period, dash) = if kind == Kind::Send {
            (13. * k, 7. * k)
        } else {
            (7. * k, 0.6 * k)
        };
        // Long runs on tall banks must not generate thousands of tiny
        // strokes each. Keep the pattern, widening its spacing as needed.
        let length: f32 = path
            .windows(2)
            .map(|pair| (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]))
            .sum();
        let period = period.max(length / 160.);
        let dash = if kind == Kind::Send {
            dash.max(0.5 * period)
        } else {
            dash
        };
        let mut offset = 0.;
        for segment in path.windows(2) {
            let [x, y] = segment[0];
            let [x2, y2] = segment[1];
            let length = (x2 - x).hypot(y2 - y);
            if length <= 0. {
                continue;
            }
            let point = |d: f32| [x + (x2 - x) * d / length, y + (y2 - y) * d / length];
            while offset < length {
                if offset + dash > 0. {
                    segments.push([point(offset.max(0.)), point((offset + dash).min(length))]);
                }
                offset += period;
            }
            offset -= length;
            if offset > period - dash {
                offset -= period;
            }
        }
        Self {
            stroke: Stroke::Broken(segments),
            arrow,
        }
    }

    fn paint(&self, mut shape: Shape, color: Color, k: f32) -> Shape {
        match &self.stroke {
            Stroke::Solid(points) => {
                shape = shape.stroke_with(points.clone(), false, 2.3 * k, LineCap::Round, color)
            }
            Stroke::Broken(segments) => {
                for points in segments {
                    shape =
                        shape.stroke_with(points.to_vec(), false, 2. * k, LineCap::Round, color);
                }
            }
        }
        shape.stroke_with(self.arrow.to_vec(), false, 2.2 * k, LineCap::Round, color)
    }
}

fn wires(graph: &Graph, layout: &Layout) -> Vec<Wire> {
    let mut totals = vec![[0; 2]; layout.seats.len()];
    let mut ports = Vec::with_capacity(graph.links.len());
    for link in &graph.links {
        totals[link.from][0] += 1;
        totals[link.to][1] += 1;
        ports.push([totals[link.from][0], totals[link.to][1]]);
    }
    graph
        .links
        .iter()
        .enumerate()
        .map(|(i, link)| {
            let [a, b] = ports[i];
            let ports = [
                a as f32 / (totals[link.from][0] + 1) as f32,
                b as f32 / (totals[link.to][1] + 1) as f32,
            ];
            let path = layout.path(link.from, link.to, ports, i);
            Wire::new(path, link.kind, layout.scale)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
struct Bounds {
    area: [f32; 2],
    scale: f32,
    detail: bool,
}

struct Geometry {
    bounds: Bounds,
    layout: Layout,
    wires: Vec<Wire>,
}

/// One snapshot, one geometry and one trace per Studio. The graph is a
/// pure read of Document. Weak pins identity against address reuse without
/// retaining project history. Palette, selection and edit revisions belong
/// to the live view: undo can restore this exact Arc at a different revision.
#[derive(Default)]
pub(super) struct Cache {
    document: Weak<Document>,
    graph: Option<Result<Graph, String>>,
    geometry: Option<Geometry>,
    trace: Option<(usize, Vec<bool>)>,
    #[cfg(test)]
    pub builds: [usize; 3],
}

pub(super) struct Projection<'a> {
    pub graph: &'a Graph,
    pub layout: &'a Layout,
    wires: &'a [Wire],
    pub active: &'a [bool],
}

impl Cache {
    pub fn project(
        &mut self,
        doc: &Arc<Document>,
        area: [f32; 2],
        scale: f32,
        detail: bool,
        focus: usize,
    ) -> Result<Projection<'_>, &str> {
        if self.document.as_ptr() != Arc::as_ptr(doc) {
            self.document = Arc::downgrade(doc);
            self.graph = None;
            self.geometry = None;
            self.trace = None;
            #[cfg(test)]
            {
                self.builds[0] += 1;
            }
        }
        let graph = self
            .graph
            .get_or_insert_with(|| Graph::read(doc))
            .as_ref()
            .map_err(String::as_str)?;
        let bounds = Bounds {
            area,
            scale,
            detail,
        };
        if self.geometry.as_ref().is_some_and(|g| g.bounds != bounds) {
            self.geometry = None;
        }
        let geometry = self.geometry.get_or_insert_with(|| {
            #[cfg(test)]
            {
                self.builds[1] += 1;
            }
            let layout = Layout::new(graph, area, scale, detail);
            let wires = wires(graph, &layout);
            Geometry {
                bounds,
                layout,
                wires,
            }
        });
        if self.trace.as_ref().is_some_and(|(old, _)| *old != focus) {
            self.trace = None;
        }
        let (_, active) = self.trace.get_or_insert_with(|| {
            #[cfg(test)]
            {
                self.builds[2] += 1;
            }
            (focus, graph.trace(focus))
        });
        Ok(Projection {
            graph,
            layout: &geometry.layout,
            wires: &geometry.wires,
            active,
        })
    }
}

fn cables(projection: &Projection<'_>, p: &Palette) -> El {
    let layout = projection.layout;
    let mut shape = Shape::new();
    for highlighted in [false, true] {
        for (i, link) in projection.graph.links.iter().enumerate() {
            if projection.active[i] != highlighted {
                continue;
            }
            let ink = tint(p, link.kind).alpha(if highlighted { 1. } else { 0.28 });
            shape = projection.wires[i].paint(shape, ink, layout.scale);
        }
    }
    let [w, h] = layout.size;
    canvas(shape.view_box(w, h))
        .size(w, h)
        .absolute(0., 0.)
        .a11y_hidden()
}

fn title(doc: &Document, i: usize) -> String {
    doc.tracks().get(i).map_or_else(
        || "Final Mix".into(),
        |track| format!("{:02}  {}", i + 1, track.name()),
    )
}

fn open_mixer(s: &mut Studio, id: TrackId) {
    if select(s, id) {
        s.switch(Page::Mixer);
    }
}

fn jump(s: &mut Studio, id: TrackId, tx: &mut Tx) {
    if select(s, id) {
        let key = format!("route-node-{id}");
        tx.focus(key.clone(), true);
        tx.scroll_into_view(key);
        tx.instant();
    }
}

fn node_key(s: &mut Studio, id: TrackId, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.alt || ev.mods.cmd || ev.mods.ctrl || ev.mods.logo || ev.mods.shift {
        return false;
    }
    let tracks = s.song.doc().tracks();
    let Some(index) = tracks.iter().position(|t| t.id() == id) else {
        return false;
    };
    let dest = match ev.key {
        Key::Up | Key::Left => index.saturating_sub(1),
        Key::Down | Key::Right => (index + 1).min(tracks.len() - 1),
        Key::Home => 0,
        Key::End => tracks.len() - 1,
        Key::Enter => {
            open_mixer(s, id);
            tx.instant();
            return true;
        }
        _ => return false,
    };
    let id = tracks[dest].id();
    jump(s, id, tx);
    true
}

fn card(s: &Studio, p: &Palette, graph: &Graph, layout: &Layout, i: usize, focus: usize) -> El {
    let doc = s.song.doc();
    let track = doc.tracks().get(i);
    let selected = track.is_some() && i == s.track;
    let name = title(doc, i);
    let role = match graph.roles.get(i) {
        Some(Role::Track) => "TRACK",
        Some(Role::Group) => "GROUP",
        Some(Role::Return) => "RETURN",
        Some(Role::Room) => "ROOM",
        Some(Role::Echo) => "ECHO",
        None => "MASTER",
    };
    let (accent, db, count) = if let Some(t) = track {
        let c = t.color();
        (
            Color::srgb_u8(c.r, c.g, c.b),
            t.volume_db().get(),
            t.devices().len(),
        )
    } else {
        (
            p.accent,
            doc.master().volume_db().get(),
            doc.master().devices().len(),
        )
    };
    let mute = if track.is_some_and(|t| t.mute()) {
        " · MUTE"
    } else {
        ""
    };
    let solo = if track.is_some_and(|t| t.solo()) {
        " · SOLO"
    } else {
        ""
    };
    let detail = format!("{db:+.1} dB   /   {count} FX");
    let [w, h] = layout.card;
    let k = layout.scale;
    let size = k / p.scale;
    let seat = layout.seats[i];
    let node = el()
        .size(w, h)
        .absolute(seat.x, seat.y)
        .radius(8. * k)
        .fill(if selected {
            p.panel.mix(p.accent, 0.07)
        } else {
            p.panel
        })
        .border(
            if selected { 2. } else { 1. },
            if selected {
                p.accent
            } else if i == focus {
                p.ink
            } else {
                p.grid
            },
        )
        .child(
            el().size(14. * k, 4. * k)
                .radius(2. * k)
                .fill(accent)
                .absolute(12. * k, 14. * k)
                .a11y_hidden(),
        )
        .child(
            p.label(format!("{role}{mute}{solo}"), 11. * size, 650., p.dim)
                .absolute(32. * k, 8. * k)
                .a11y_hidden(),
        )
        .child(
            p.label(&name, 15. * size, 650., p.ink)
                .max_w(w - 24. * k)
                .truncate()
                .absolute(12. * k, 27. * k)
                .a11y_hidden(),
        )
        .child(
            p.label(&detail, 12. * size, 500., p.dim)
                .absolute(12. * k, 51. * k)
                .a11y_hidden(),
        );
    let label = format!("{name}, {role}{mute}{solo}, {detail}");
    let Some(track) = track else {
        return node.key("route-final").role("group").label(label);
    };
    let id = track.id();
    let help = format!(
        "{name} · Click to trace, double-click to open Mixer. Arrows select channels; Enter opens Mixer."
    );
    node.key(format!("route-node-{id}"))
        .role("button")
        .label(label)
        .help(help)
        .focusable(true)
        .focus_ring(2., 2., p.ink)
        .hover_border(p.ink)
        .on_hover_change(move |s: &mut Studio, hovering, tx| {
            if hovering || s.routing.hovered == Some(id) {
                s.routing.hovered = hovering.then_some(id);
                tx.instant();
            }
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if select(s, id) {
                tx.focus(format!("route-node-{id}"), false);
                tx.instant();
            }
        })
        .on_double_press(move |s: &mut Studio, tx: &mut Tx| {
            open_mixer(s, id);
            tx.instant();
        })
        .on_key(move |s: &mut Studio, ev, tx| node_key(s, id, ev, tx))
}

fn connections(s: &Studio, p: &Palette, graph: &Graph, focus: usize, width: f32) -> El {
    let doc = s.song.doc();
    let u = p.scale;
    let mut row = row()
        .key("route-connections")
        .size(width, 38. * u)
        .gap(8. * u)
        .scroll_x();
    for &i in &graph.incident[focus] {
        let link = &graph.links[i];
        let (arrow, other) = if link.from == focus {
            ("→", link.to)
        } else {
            ("←", link.from)
        };
        let msg = format!("{} {arrow} {}", link.label, title(doc, other));
        let w = (msg.chars().count() as f32 * 7. + 28.).clamp(128., 350.) * u;
        let mut pill = el()
            .key(format!("route-link-{i}"))
            .size(w, 31. * u)
            .min_w(w)
            .radius(5. * u)
            .fill(p.grid.alpha(0.42))
            .label(msg.clone())
            .help(msg.clone())
            .center()
            .child(
                p.label(&msg, 12., 550., tint(p, link.kind))
                    .max_w(w - 16. * u)
                    .truncate(),
            );
        if let Some(track) = doc.tracks().get(other) {
            let id = track.id();
            pill = pill
                .role("button")
                .focusable(true)
                .focus_ring(2., 1., p.ink)
                .hover_fill(p.grid)
                .on_press(move |s: &mut Studio, tx: &mut Tx| jump(s, id, tx));
        }
        row = row.child(pill);
        if link.kind == Kind::Send && link.from == focus && focus == s.track {
            let owner = doc.tracks()[focus].id();
            let target = doc.tracks()[other].id();
            let revision = s.song.ctl.document_revision();
            row = row.child(
                p.control(
                    &format!("route-edit-send-{target}"),
                    "Edit",
                    48.,
                    false,
                    move |s| {
                        super::send::open(s, owner, target, revision);
                    },
                )
                .min_w(48. * u)
                .label(format!("Edit {msg}")),
            );
        }
    }
    row
}

pub(super) fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let doc = s.song.doc();
    let mut root = el()
        .key("route-graph")
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("Signal flow", 21., 700., p.ink)
                .absolute(18. * u, 12. * u),
        )
        .child(
            p.control("route-edit", "Edit routes", 104., false, |s| {
                s.routing.editing = true;
                s.routing.hovered = None;
                s.routing.page = 0;
            })
            .absolute(w - 120. * u, 12. * u),
        );
    if doc.tracks().is_empty() {
        return root.child(
            p.label("Add a track or bus to begin routing.", 14., 500., p.dim)
                .absolute(18. * u, 70. * u),
        );
    }
    let tracks = doc.tracks();
    let selected = s.track.min(tracks.len() - 1);
    let id = tracks[selected].id();
    let focus = s
        .routing
        .hovered
        .and_then(|id| tracks.iter().position(|t| t.id() == id))
        .unwrap_or(selected);
    let area = [w - 24. * u, h - 168. * u];
    let mut cache = s.routing.projection.borrow_mut();
    let projection = match cache.project(doc, area, u, s.routing.detail, focus) {
        Ok(g) => g,
        Err(message) => {
            return root.child(
                p.label(
                    format!("Cannot display routing: {message}"),
                    14.,
                    600.,
                    p.dim,
                )
                .max_w(w - 36. * u)
                .absolute(18. * u, 70. * u),
            );
        }
    };
    let graph = projection.graph;
    let layout = projection.layout;
    root = root
        .child(
            p.control("route-fit", "Fit", 54., !s.routing.detail, |s| {
                s.routing.detail = false
            })
            .absolute(w - 344. * u, 12. * u),
        )
        .child(
            p.control("route-detail", "Detail", 66., s.routing.detail, |s| {
                s.routing.detail = true
            })
            .absolute(w - 284. * u, 12. * u),
        )
        .child(
            p.control("route-mixer", "Mixer ›", 86., false, move |s| {
                open_mixer(s, id)
            })
            .help(format!("Open {} in Mixer", tracks[selected].name()))
            .absolute(w - 212. * u, 12. * u),
        );
    let mut legend_x = 18.;
    for (kind, label) in [
        (Kind::Main, "Output"),
        (Kind::Send, "Send"),
        (Kind::Cue, "Key / duck"),
    ] {
        let ink = tint(p, kind);
        let line = Wire::new(vec![[1., 7.], [32., 7.]], kind, 1.).paint(Shape::new(), ink, 1.);
        root = root
            .child(
                canvas(line.view_box(34., 14.))
                    .size(34. * u, 14. * u)
                    .absolute(legend_x * u, 56. * u)
                    .a11y_hidden(),
            )
            .child(
                p.label(label, 12., 550., p.dim)
                    .absolute((legend_x + 40.) * u, 54. * u),
            );
        legend_x += 108.;
    }
    let status = if graph.warnings.is_empty() {
        format!(
            "{} channels   /   {} connections",
            tracks.len(),
            graph.links.len()
        )
    } else {
        graph.warnings.join(" · ")
    };
    root = root.child(
        p.label(
            &status,
            12.,
            550.,
            if graph.warnings.is_empty() {
                p.dim
            } else {
                tint(p, Kind::Cue)
            },
        )
        .max_w(w - 390. * u)
        .truncate()
        .help_when_truncated(status)
        .absolute(372. * u, 54. * u),
    );

    let mut scene = el()
        .key("route-scene")
        .size(layout.size[0], layout.size[1])
        .fill(p.bg)
        .radius(8. * u)
        .child(cables(&projection, p));
    for i in 0..=tracks.len() {
        scene = scene.child(card(s, p, graph, layout, i, focus));
    }
    let info = format!(
        "{}   /   {}",
        if focus == selected {
            "SELECTED"
        } else {
            "PREVIEW"
        },
        title(doc, focus)
    );
    root.child(viewport(scene, layout.size, area).absolute(12. * u, 80. * u))
        .child(
            p.label(info, 13., 650., p.ink)
                .max_w(w - 36. * u)
                .truncate()
                .absolute(18. * u, h - 77. * u),
        )
        .child(connections(s, p, graph, focus, w - 36. * u).absolute(18. * u, h - 48. * u))
}
