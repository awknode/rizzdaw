//! Mix Map: one row per channel, columns show the selected channel's connections.
use super::{Palette, Studio};
use rizz_core::{Track, TrackId};
use rizz_engine::mix::{Role, v2};
use rizzdaw_rune::controller::routing::map_fields;
use rune::{El, el};
use std::sync::Arc;

#[derive(Default)]
pub struct State {
    source: Option<TrackId>,
    page: usize,
}

#[derive(Clone, Copy)]
enum Edge {
    Output,
    Send(f32),
    Duck(f32),
}

fn connect(source: &Arc<Track>, edge: Edge, dest: Option<TrackId>) -> impl Fn(&mut Studio) + use<> {
    let source = source.clone();
    move |s| {
        let id = source.id();
        s.run(|c| {
            anyhow::ensure!(
                c.project()
                    .track(id)
                    .is_some_and(|t| Arc::ptr_eq(t, &source)),
                "Channel changed; choose the route again"
            );
            match edge {
                Edge::Output => c.set_mix_output(id, dest),
                Edge::Send(db) => c.set_mix_send(id, dest, db),
                Edge::Duck(db) => c.set_mix_duck(id, dest, db),
            }
        });
    }
}

fn channel(index: usize, t: &Track) -> String {
    let name: String = t.name().chars().take(18).collect();
    format!("{:02}   {name}", index + 1)
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let tracks = s.song.doc().tracks();
    let mut panel = el().size(w, h).fill(p.panel).child(
        p.label("Mix Map", 22., 700., p.accent)
            .absolute(24. * u, 16. * u),
    );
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
    let index = s
        .routing
        .source
        .and_then(|id| tracks.iter().position(|t| t.id() == id))
        .unwrap_or(s.track.min(tracks.len() - 1));
    let source = &tracks[index];
    let patch = match v2::Patch::read(source).map(|p| map_fields(&p)) {
        Ok(patch) => patch,
        Err(e) => return panel.child(p.label(e, 14., 600., p.dim).absolute(24. * u, 68. * u)),
    };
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
    let headings = [
        ("SOURCE", channel(index, source)),
        ("OUTPUT  →", name(patch.output, "Final Mix")),
        ("SEND  →", name(patch.send, "Off")),
        ("DUCK FROM  ←", name(patch.duck_from, "Off")),
    ];
    for (i, (title, value)) in headings.into_iter().enumerate() {
        panel = panel
            .child(p.label(title, 11., 650., p.dim).absolute(x(i), 60. * u))
            .child(p.label(value, 15., 650., p.accent).absolute(x(i), 80. * u));
    }
    let send = Edge::Send(patch.send_db);
    let duck = Edge::Duck(patch.duck_db);
    for (i, (label, edge, active)) in [
        ("Final Mix", Edge::Output, patch.output.is_none()),
        ("Send off", send, patch.send.is_none()),
        ("Ducking off", duck, patch.duck_from.is_none()),
    ]
    .into_iter()
    .enumerate()
    {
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
        (2, patch.send, patch.send_db, -60., 0.),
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
                    if i == 2 { "Send" } else { "Duck" }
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
                move |s| s.routing.source = Some(id),
            )
            .label(format!("Select channel {}: {}", i + 1, t.name()))
            .absolute(x(0), y),
        );
        if i == index {
            panel = panel.child(
                p.label(
                    format!("{:?}   /   selected source", patch.role),
                    13.,
                    550.,
                    p.dim,
                )
                .absolute(x(1), y + 5. * u),
            );
            continue;
        }
        let Ok(target) = v2::Patch::read(t).map(|p| map_fields(&p)) else {
            continue;
        };
        let dest = Some(id);
        for (j, (allowed, label, edge, active)) in [
            (
                target.role == Role::Group && patch.send != dest,
                "Route to group".to_owned(),
                Edge::Output,
                patch.output == dest,
            ),
            (
                target.role != Role::Track && patch.output != dest,
                format!("Send to {:?}", target.role),
                send,
                patch.send == dest,
            ),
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
