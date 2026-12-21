//! One immutable frame of the map. Positions are in map units, never pixels.
use super::*;
use rizz_engine::mix::v2;
use rizz_ui::model::MeterReading;
use std::collections::{HashMap, HashSet};

pub(super) const CARD: Vec2 = vec2(222., 100.);
const ROW: f32 = 128.;

pub(super) struct Node {
    pub id: Option<TrackId>,
    pub name: String,
    pub color: Color32,
    pub patch: Patch,
    pub routing: v2::Patch,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub meter: MeterReading,
    pub rect: Rect,
}

impl Node {
    pub fn kind(&self) -> &'static str {
        if self.id.is_none() {
            return "OUTPUT";
        }
        match self.patch.role {
            Role::Track => "TRACK",
            Role::Group if self.routing.role == v2::Role::Return => "RETURN",
            Role::Group => "GROUP",
            Role::Echo => "ECHO",
            Role::Room => "ROOM",
        }
    }

    pub fn icon(&self) -> Icon {
        if self.id.is_none() {
            return Icon::Headphones;
        }
        match self.patch.role {
            Role::Track => Icon::AudioWaveform,
            Role::Group => Icon::SlidersHorizontal,
            Role::Echo => Icon::Repeat,
            Role::Room => Icon::Sparkles,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Route {
    Main,
    Copy,
    Space,
    Key,
}

impl Route {
    pub fn get(self, p: &Patch) -> Option<TrackId> {
        match self {
            Self::Main => p.output,
            Self::Copy => p.send,
            Self::Space => p.duck_from,
            Self::Key => None,
        }
    }

    pub fn set(self, p: &mut Patch, id: Option<TrackId>) {
        match self {
            Self::Main => p.output = id,
            Self::Copy => p.send = id,
            Self::Space => p.duck_from = id,
            Self::Key => {} // Keys are edited on their device, not via audio ports.
        }
    }

    pub fn color(self, source: Color32) -> Color32 {
        match self {
            Self::Main => source,
            Self::Copy => PINK,
            Self::Space => GOLD,
            Self::Key => LILAC,
        }
    }
}

pub(super) struct Graph {
    pub nodes: Vec<Node>,
    /// (from, to, kind), including control signals in signal-flow order.
    pub edges: Vec<(usize, usize, Route)>,
    index: HashMap<Option<TrackId>, usize>,
}

impl Graph {
    pub fn read(session: &Session) -> Result<Self, String> {
        let mut nodes = vec![];
        for (i, t) in session.doc().tracks.iter().enumerate() {
            let routing = v2::Patch::read(&session.document().tracks()[i])
                .map_err(|e| format!("Can't read the connections for {}: {e}", t.name))?;
            let patch = Session::map_fields(&routing);
            let color = match patch.role {
                Role::Group => LILAC,
                Role::Echo => PINK,
                Role::Room => TEAL,
                Role::Track => {
                    if theme::contrast_ratio(t.color, theme::RAISED) < 4.5 {
                        theme::lerp_color(t.color, TEXT, 0.4)
                    } else {
                        t.color
                    }
                }
            };
            nodes.push(Node {
                id: Some(t.id),
                name: if t.name.trim().is_empty() {
                    format!("Track {}", i + 1)
                } else {
                    t.name.clone()
                },
                color,
                patch,
                routing,
                volume: t.volume_db,
                pan: t.pan,
                mute: t.mute,
                solo: t.solo,
                meter: session.track_meter(i),
                rect: Rect::NOTHING,
            });
        }
        nodes.push(Node {
            id: None,
            name: "Final mix".into(),
            color: TEAL,
            patch: Patch::default(),
            routing: v2::Patch::default(),
            volume: session.doc().master_volume_db,
            pan: 0.,
            mute: false,
            solo: false,
            meter: session.master_meter(),
            rect: Rect::NOTHING,
        });
        let index: HashMap<_, _> = nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let mut edges = vec![];
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.id.is_some()) {
            for send in &n.routing.sends {
                if let Some(&to) = index.get(&Some(send.target)) {
                    edges.push((i, to, Route::Copy));
                }
            }
            for key in &n.routing.device_keys {
                if let Some(&from) = index.get(&Some(key.source)) {
                    edges.push((from, i, Route::Key));
                }
            }
            for route in [Route::Main, Route::Space] {
                let target = route.get(&n.patch);
                if route != Route::Main && target.is_none() {
                    continue;
                }
                // Match the compiler's legacy missing-link fallback. Keep the
                // original ID in the inspector so the user can repair it.
                let j = match index.get(&target) {
                    Some(&j) => j,
                    None if route == Route::Main => nodes.len() - 1,
                    None => continue,
                };
                edges.push(if route == Route::Space {
                    (j, i, route)
                } else {
                    (i, j, route)
                });
            }
        }
        layout(&mut nodes);
        Ok(Self {
            nodes,
            edges,
            index,
        })
    }

    pub fn find(&self, id: Option<TrackId>) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// Walk in either direction, but never turn around at a shared destination.
    pub fn connected(&self, start: usize, upstream: bool) -> HashSet<usize> {
        let mut links = vec![Vec::new(); self.nodes.len()];
        for &(a, b, _) in &self.edges {
            if upstream {
                links[b].push(a);
            } else {
                links[a].push(b);
            }
        }
        let mut visited = HashSet::from([start]);
        let mut stack = vec![start];
        while let Some(at) = stack.pop() {
            for &next in &links[at] {
                if visited.insert(next) {
                    stack.push(next);
                }
            }
        }
        visited
    }

    pub fn eligible(&self, from: usize, route: Route) -> Vec<Result<(), &'static str>> {
        // A duck connection points *from* the track listed in the picker.
        let blocked = self.connected(from, route != Route::Space);
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let p = &self.nodes[from].patch;
                if i == from {
                    Err("Choose another card.")
                } else if n.id.is_none() && route != Route::Main {
                    Err("Choose a track or group.")
                } else if n.id.is_some()
                    && route == Route::Main
                    && n.routing.role != v2::Role::Group
                {
                    Err("Sound can go to a group or the Final mix. For effects, send a copy.")
                } else if route == Route::Copy && n.patch.role == Role::Track {
                    Err("Send a copy to a group, echo or room.")
                } else if blocked.contains(&i) {
                    Err("This would send sound back into itself. Choose another card.")
                } else if n.id.is_some()
                    && ((route == Route::Copy && p.output == n.id)
                        || (route == Route::Main
                            && self.nodes[from]
                                .routing
                                .sends
                                .iter()
                                .any(|s| Some(s.target) == n.id)))
                {
                    Err("The sound and its copy need different destinations.")
                } else if route == Route::Copy
                    && self.nodes[from]
                        .routing
                        .sends
                        .iter()
                        .skip(1)
                        .any(|s| Some(s.target) == n.id)
                {
                    Err("A second send already uses this destination.")
                } else {
                    Ok(())
                }
            })
            .collect()
    }
}

fn layout(nodes: &mut [Node]) {
    let tracks = nodes
        .iter()
        .filter(|n| n.id.is_some() && n.patch.role == Role::Track)
        .count();
    let buses = nodes.len() - tracks - 1;
    let mut row = [0; 2];
    for n in nodes {
        let col = usize::from(n.patch.role != Role::Track);
        let pos = if let Some([x, y]) = n.patch.position {
            pos2(x, y)
        } else if n.id.is_none() {
            pos2(if buses == 0 { 530. } else { 648. }, 0.)
        } else {
            let count = [tracks, buses][col];
            pos2(
                col as f32 * 324.,
                (row[col] as f32 - (count - 1) as f32 * 0.5) * ROW,
            )
        };
        row[col] += 1;
        n.rect = Rect::from_min_size(pos, CARD);
    }
}

pub(super) struct View {
    pub center: Pos2,
    pub zoom: f32,
    pub window: Rect,
}

impl Default for View {
    fn default() -> Self {
        Self {
            window: Rect::NOTHING,
            zoom: 0.,
            center: Pos2::ZERO,
        }
    }
}

impl View {
    const MARGIN: Vec2 = vec2(30., 22.);

    pub fn fit(&mut self, g: &Graph, all: bool) {
        let bounds = g.nodes.iter().fold(Rect::NOTHING, |r, n| r.union(n.rect));
        let available = self.window.shrink2(Self::MARGIN).size();
        let fit = available / bounds.size();
        if !all && fit.min_elem() < 0.75 {
            // Open tall maps at a readable column width, starting at the first row.
            self.zoom = fit.x.clamp(0.75, 1.);
            self.center = bounds.min + available * 0.5 / self.zoom;
        } else {
            self.zoom = fit.min_elem().clamp(0.0001, 1.35);
            self.center = bounds.center();
        }
    }

    /// Pan only the overflowing axes. Center a card if it cannot fit on an axis.
    pub fn reveal(&mut self, card: Rect) {
        let room = (self.window.size() - card.size() * self.zoom) * 0.5 - Self::MARGIN;
        let limit = room.max(Vec2::ZERO) / self.zoom;
        let offset = card.center() - self.center;
        self.center += offset - offset.clamp(-limit, limit);
    }

    pub fn zoom_at(&mut self, point: Pos2, factor: f32) {
        let old = self.zoom;
        self.zoom = (old * factor).clamp(old.min(0.25), 2.25);
        self.center += (point - self.window.center()) * (1. / old - 1. / self.zoom);
    }
    pub fn screen(&self, r: Rect) -> Rect {
        Rect::from_center_size(
            self.window.center() + (r.center() - self.center) * self.zoom,
            r.size() * self.zoom,
        )
    }
}
