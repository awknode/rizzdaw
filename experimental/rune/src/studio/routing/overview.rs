//! Compose-only, read-only inputs for the selected channel. Graph hover
//! previews another path without changing which channel owns these inputs.
use super::{Palette, Studio, graph, map};
use crate::workspace_ui::key_routes::{self, KeyMeter, KeyRoute, KeyRoutesModel};
use rizz_core::{Document, Track, TrackId};
use rizz_engine::mix::v2::{Patch, Tap};
use rune::{Cx, El, ScrollSpec, col, el, row};

// Read saved bindings, not graph links: a deleted source has no edge to draw
// but its unresolved assignment still belongs in the overview.
pub(super) fn inputs(
    doc: &Document,
    owner: &Track,
    revision: u64,
) -> Result<KeyRoutesModel, String> {
    let patch = Patch::read(owner)?;
    let mut routes = Vec::new();
    let mut add = |source: TrackId, tap, input: String, target_name, meter| {
        let track = doc.track(source);
        routes.push(KeyRoute {
            route_id: format!("{input}-{source}"),
            source_name: track.map_or_else(
                || format!("Missing track {source}"),
                |t| t.name().to_owned(),
            ),
            target_name,
            pre_fader: tap == Tap::PreFader,
            resolved: track.is_some(),
            meter,
        });
    };
    // Studio's track meters cannot tell us the level at either detector.
    // Duck has no key meter; insert key peaks aren't in Studio telemetry.
    if let Some(source) = patch.duck_from {
        add(
            source,
            patch.duck.key_tap,
            "duck".into(),
            format!("{} · Duck", owner.name()),
            KeyMeter::Unsupported,
        );
    }
    for key in patch.device_keys {
        let target = owner
            .devices()
            .iter()
            .enumerate()
            .find(|(_, d)| d.id() == key.device);
        let device = match target {
            Some((i, slot)) => format!("{:02} {}", i + 1, graph::device_name(slot.kind())),
            None => format!("Missing device {}", key.device),
        };
        add(
            key.source,
            key.tap,
            key.device.to_string(),
            format!("{} · {device}", owner.name()),
            KeyMeter::NoReading,
        );
    }
    Ok(KeyRoutesModel {
        key: format!("mix-map-{}", owner.id()),
        routes,
        revision,
    })
}

pub fn workspace_view(s: &Studio, cx: &mut Cx<Studio>, p: &Palette, w: f32, h: f32) -> El {
    if s.routing.editing {
        return super::view(s, p, w, h);
    }
    let doc = s.song.doc();
    let Some(owner) = doc.tracks().get(s.track) else {
        return super::view(s, p, w, h);
    };
    let Ok(model) = inputs(doc, owner, s.song.ctl.document_revision()) else {
        // The map already reports malformed routing. Don't claim it's empty.
        return super::view(s, p, w, h);
    };

    // Panel::render guarantees the Compose minimum. Keep the graph and its
    // connection shortcuts stationary as selection changes; scroll long lists
    // and names inside the footer rather than covering the graph.
    let u = p.scale;
    let footer = 44. * u.max(1.);
    let width = w - 36. * u;
    let strip = key_routes::view(s, cx, s.direction().tokens(), &model);
    let rows = row().w(width).scroll_x().child(strip);
    let overview = col()
        .key(format!("route-inputs-{}", owner.id()))
        .size(width, footer - 6.)
        .scroll(ScrollSpec::default())
        .child(rows);
    el().size(w, h)
        .fill(p.panel)
        .child(map::view(s, p, w, h - footer).absolute(0., 0.))
        .child(overview.absolute(18. * u, h - footer))
}
