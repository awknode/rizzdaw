//! Mix Map: inspect the workspace signal path or edit the selected channel's routes.
#[cfg(feature = "workspace-experimental")]
#[path = "routing/graph.rs"]
mod graph;
#[cfg(feature = "workspace-experimental")]
#[path = "routing/map.rs"]
mod map;
#[cfg(feature = "workspace-experimental")]
#[path = "routing/overview.rs"]
mod overview;
#[cfg(feature = "workspace-experimental")]
pub use overview::workspace_view;
#[cfg(feature = "workspace-experimental")]
#[path = "routing/send.rs"]
mod send;
#[cfg(all(test, feature = "workspace-experimental"))]
#[path = "routing/tests.rs"]
mod tests;

use super::{Palette, Studio};
use rizz_core::{Track, TrackId};
use rizz_engine::mix::{Role, v2};
use rizzdaw_rune::controller::routing::map_fields;
use rune::{El, el};
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    #[cfg(not(feature = "workspace-experimental"))]
    source: Option<TrackId>,
    page: usize,
    #[cfg(feature = "workspace-experimental")]
    editing: bool,
    #[cfg(feature = "workspace-experimental")]
    detail: bool,
    #[cfg(feature = "workspace-experimental")]
    hovered: Option<TrackId>,
    #[cfg(feature = "workspace-experimental")]
    send: Option<send::Selection>,
    #[cfg(feature = "workspace-experimental")]
    projection: std::cell::RefCell<map::Cache>,
}

#[derive(Clone, Copy)]
enum Edge {
    Output,
    #[cfg(not(feature = "workspace-experimental"))]
    Send(f32),
    #[cfg(feature = "workspace-experimental")]
    Send(Option<send::Edit>),
    Duck(f32),
}

fn connect(source: &Arc<Track>, edge: Edge, dest: Option<TrackId>) -> impl Fn(&mut Studio) + use<> {
    let source = source.clone();
    move |s| {
        let id = source.id();
        let check = |c: &rizzdaw_rune::controller::Controller| -> anyhow::Result<()> {
            anyhow::ensure!(
                c.project()
                    .track(id)
                    .is_some_and(|t| Arc::ptr_eq(t, &source)),
                "Channel changed; choose the route again"
            );
            Ok(())
        };
        match edge {
            Edge::Output => s.run(|c| {
                check(c)?;
                c.set_mix_output(id, dest)
            }),
            #[cfg(not(feature = "workspace-experimental"))]
            Edge::Send(db) => s.run(|c| {
                check(c)?;
                c.set_mix_send(id, dest, db)
            }),
            #[cfg(feature = "workspace-experimental")]
            Edge::Send(edit) => {
                if let Some(edit) = edit {
                    edit.commit(s, &source, dest);
                }
            }
            Edge::Duck(db) => s.run(|c| {
                check(c)?;
                c.set_mix_duck(id, dest, db)
            }),
        }
    }
}

fn channel(index: usize, t: &Track) -> String {
    let name: String = t.name().chars().take(18).collect();
    format!("{:02}   {name}", index + 1)
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    #[cfg(feature = "workspace-experimental")]
    {
        let (min_w, min_h) = if s.routing.editing {
            (1080., 270.)
        } else {
            (570., 318.)
        };
        let (width, height) = (w.max(min_w * p.scale), h.max(min_h * p.scale));
        let body = if s.routing.editing {
            editor(s, p, width, height)
        } else {
            map::view(s, p, width, height)
        };
        map::viewport(body, [width, height], [w, h])
    }
    #[cfg(not(feature = "workspace-experimental"))]
    editor(s, p, w, h)
}

#[cfg(feature = "workspace-experimental")]
fn select(s: &mut Studio, id: TrackId) -> bool {
    let Some(i) = s.song.doc().tracks().iter().position(|t| t.id() == id) else {
        return false;
    };
    if s.track != i {
        s.routing.send = None;
    }
    s.select_track(i);
    s.reveal_track();
    s.routing.hovered = None;
    true
}

fn editor(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let tracks = s.song.doc().tracks();
    let mut panel = el().size(w, h).fill(p.panel).child(
        p.label("Mix Map", 22., 700., p.accent)
            .absolute(24. * u, 16. * u),
    );
    #[cfg(feature = "workspace-experimental")]
    {
        panel = panel.child(
            p.control("route-map", "‹ Signal flow", 114., false, |s| {
                s.routing.editing = false;
            })
            .absolute(142. * u, 16. * u),
        );
    }
    for (i, role) in [Role::Group, Role::Echo, Role::Room]
        .into_iter()
        .enumerate()
    {
        panel = panel.child(
            p.control(
                &format!("add-{role:?}"),
                &format!("+ {role:?}"),
                104.,
                false,
                move |s| {
                    s.run(|c| c.add_mix_bus(role).map(|_| ()));
                },
            )
            .absolute(w - (356. - i as f32 * 112.) * u, 16. * u),
        );
    }
    if tracks.is_empty() {
        return panel.child(
            p.label("Add a track or bus to begin routing.", 14., 500., p.dim)
                .absolute(24. * u, 68. * u),
        );
    }
    #[cfg(feature = "workspace-experimental")]
    let index = s.track.min(tracks.len() - 1);
    #[cfg(not(feature = "workspace-experimental"))]
    let index = s
        .routing
        .source
        .and_then(|id| tracks.iter().position(|t| t.id() == id))
        .unwrap_or(s.track.min(tracks.len() - 1));
    let source = &tracks[index];
    let routing = match v2::Patch::read(source) {
        Ok(patch) => patch,
        Err(e) => return panel.child(p.label(e, 14., 600., p.dim).absolute(24. * u, 68. * u)),
    };
    let patch = map_fields(&routing);
    let name = |target: Option<TrackId>, fallback: &str| match target {
        None => fallback.to_owned(),
        Some(id) => tracks
            .iter()
            .enumerate()
            .find(|(_, t)| t.id() == id)
            .map_or_else(|| "Missing".into(), |(i, t)| channel(i, t)),
    };
    let col = (w / u - 48.) / 4.;
    let x = |i: usize| (24. + i as f32 * col) * u;
    let width = col - 10.;
    #[cfg(feature = "workspace-experimental")]
    let Some(send_editor) = send::Editor::new(s, source.id(), routing.idle_send_db) else {
        return panel.child(
            p.label("Channel routing unavailable", 14., 600., p.dim)
                .absolute(24. * u, 68. * u),
        );
    };
    #[cfg(feature = "workspace-experimental")]
    let (send_name, send_value, send, send_target, send_db, send_max) = {
        panel = panel.child(send_editor.selector(p));
        let edit = send_editor.edit;
        let target = send_editor.target();
        let title = match edit {
            Some(e) => format!("Send {}", e.index + 1),
            None => "Send".into(),
        };
        let value = if edit.is_none() {
            "Choose a send above".into()
        } else {
            name(target, "Choose destination")
        };
        (
            title,
            value,
            Edge::Send(edit),
            target,
            edit.map_or(0., |e| e.db),
            6.,
        )
    };
    #[cfg(not(feature = "workspace-experimental"))]
    let (send_name, send_value, send, send_target, send_db, send_max) = (
        String::from("Send"),
        name(patch.send, "Off"),
        Edge::Send(patch.send_db),
        patch.send,
        patch.send_db,
        0.,
    );
    let send_title = format!("{}  →", send_name.to_uppercase());
    let headings = [
        ("SOURCE", channel(index, source)),
        ("OUTPUT  →", name(patch.output, "Final Mix")),
        (send_title.as_str(), send_value),
        ("DUCK FROM  ←", name(patch.duck_from, "Off")),
    ];
    for (i, (title, value)) in headings.into_iter().enumerate() {
        panel = panel
            .child(p.label(title, 11., 650., p.dim).absolute(x(i), 60. * u))
            .child(p.label(value, 15., 650., p.accent).absolute(x(i), 80. * u));
    }
    let duck = Edge::Duck(patch.duck_db);
    for (i, (label, edge, active)) in [
        ("Final Mix", Edge::Output, patch.output.is_none()),
        ("Send off", send, send_target.is_none()),
        ("Ducking off", duck, patch.duck_from.is_none()),
    ]
    .into_iter()
    .enumerate()
    {
        #[cfg(feature = "workspace-experimental")]
        if i == 1 {
            if let Some(edit) = send_editor.edit
                && send_target.is_some()
            {
                panel = panel.child(edit.controls(p, source, x(2), width, send_target));
            }
            continue;
        }
        panel = panel.child(
            p.control(
                &format!("clear-route-{i}"),
                label,
                width,
                active,
                connect(source, edge, None),
            )
            .absolute(x(i + 1), 154. * u),
        );
    }
    for (i, target, db, min, max) in [
        (2, send_target, send_db, -60., send_max),
        (3, patch.duck_from, patch.duck_db, 0., 24.),
    ] {
        if target.is_none() {
            continue;
        }
        panel = panel.child(
            p.label(format!("{db:.1} dB"), 13., 600., p.dim)
                .absolute(x(i), 114. * u),
        );
        for (j, delta) in [-1., -0.1, 0.1, 1.].into_iter().enumerate() {
            let next = (db + delta).clamp(min, max);
            let edge = if i == 2 {
                #[cfg(feature = "workspace-experimental")]
                {
                    Edge::Send(send_editor.edit.map(|e| send::Edit { db: next, ..e }))
                }
                #[cfg(not(feature = "workspace-experimental"))]
                Edge::Send(next)
            } else {
                Edge::Duck(next)
            };
            panel = panel.child(
                p.control(
                    &format!("level-{i}-{j}"),
                    &format!("{delta:+}"),
                    39.,
                    false,
                    connect(source, edge, target),
                )
                .label(format!(
                    "{} {delta:+} dB",
                    if i == 2 { send_name.as_str() } else { "Duck" }
                ))
                .absolute(x(i) + (width - 172. + 43. * j as f32) * u, 108. * u),
            );
        }
    }
    let rows = ((h / u - 196.) / 34.).floor().max(1.) as usize;
    let pages = tracks.len().div_ceil(rows);
    let page = s.routing.page.min(pages - 1);
    panel = panel.child(
        p.label(
            format!("Channels   {} / {pages}", page + 1),
            13.,
            550.,
            p.dim,
        )
        .absolute(x(0), 159. * u),
    );
    if page > 0 {
        panel = panel.child(
            p.control("route-prev", "Prev", 54., false, move |s| {
                s.routing.page = page - 1
            })
            .absolute(x(0) + 124. * u, 154. * u),
        );
    }
    if page + 1 < pages {
        panel = panel.child(
            p.control("route-next", "Next", 54., false, move |s| {
                s.routing.page = page + 1
            })
            .absolute(x(0) + 184. * u, 154. * u),
        );
    }
    for (i, t) in tracks.iter().enumerate().skip(page * rows).take(rows) {
        let y = (192. + 34. * (i % rows) as f32) * u;
        let id = t.id();
        let title = channel(i, t);
        panel = panel.child(
            p.control(
                &format!("source-{id}"),
                &title,
                width,
                i == index,
                move |s| {
                    #[cfg(feature = "workspace-experimental")]
                    select(s, id);
                    #[cfg(not(feature = "workspace-experimental"))]
                    {
                        s.routing.source = Some(id);
                    }
                },
            )
            .label(format!("Select channel {}: {}", i + 1, t.name()))
            .absolute(x(0), y),
        );
        if i == index {
            #[cfg(feature = "workspace-experimental")]
            let role = routing.role;
            #[cfg(not(feature = "workspace-experimental"))]
            let role = patch.role;
            panel = panel.child(
                p.label(format!("{role:?}   /   selected source"), 13., 550., p.dim)
                    .absolute(x(1), y + 5. * u),
            );
            continue;
        }
        let Ok(target) = v2::Patch::read(t) else {
            continue;
        };
        let dest = Some(id);
        // The legacy fields collapse returns into groups. Modern returns can
        // take sends but can never be a channel's main output.
        #[cfg(feature = "workspace-experimental")]
        let output_allowed =
            target.role == v2::Role::Group && !routing.sends.iter().any(|send| send.target == id);
        #[cfg(not(feature = "workspace-experimental"))]
        let output_allowed = map_fields(&target).role == Role::Group && patch.send != dest;
        #[cfg(feature = "workspace-experimental")]
        let send_label = format!("{send_name} to {:?}", target.role);
        #[cfg(feature = "workspace-experimental")]
        let send_allowed = send_editor.permits(id);
        #[cfg(not(feature = "workspace-experimental"))]
        let send_allowed = target.role != v2::Role::Track && patch.output != dest;
        #[cfg(not(feature = "workspace-experimental"))]
        let send_label = format!("Send to {:?}", map_fields(&target).role);
        for (j, (allowed, label, edge, active)) in [
            (
                output_allowed,
                "Route to group".to_owned(),
                Edge::Output,
                patch.output == dest,
            ),
            (send_allowed, send_label, send, send_target == dest),
            (
                true,
                "Use as duck source".to_owned(),
                duck,
                patch.duck_from == dest,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if allowed {
                panel = panel.child(
                    p.control(
                        &format!("route-{j}-{id}"),
                        &label,
                        width,
                        active,
                        connect(source, edge, dest),
                    )
                    .label(format!("{label}: {title}"))
                    .absolute(x(j + 1), y),
                );
            }
        }
    }
    panel
}
