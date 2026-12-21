//! Accessible, paged controls and optional live overlays. UI thread only.
mod auto_filter;
mod crush;
mod pump;
mod shaper;
mod squash;
use super::{BassReading, BuiltinKind as K, DeviceCardData, theme};
use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

fn value(d: &DeviceCardData, key: &str) -> f32 {
    d.param(key).map_or(0., |p| p.desc.clamp(p.value))
}

fn trace(ui: &Ui, r: Rect, values: impl Iterator<Item = f32>, ink: egui::Color32) {
    let samples: Vec<_> = values.collect();
    let intervals = samples.len().saturating_sub(1).max(1) as f32;
    let points = samples
        .into_iter()
        .enumerate()
        .map(|(i, x)| {
            pos2(
                r.left() + r.width() * i as f32 / intervals,
                r.bottom() - x.clamp(0., 1.) * r.height(),
            )
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(1.6, ink)));
}

pub(super) fn panel(
    ui: &mut Ui,
    d: &DeviceCardData,
    kind: K,
    width: f32,
    live: Option<&BassReading>,
) -> Option<Vec<usize>> {
    let labels: &[&str] = match kind {
        K::Squash => &["Global", "Low", "Mid", "High"],
        K::Pump => &["Motion", "Points 1–8", "9–16", "Tension 1–8", "9–16"],
        K::AutoFilter => &["Filter", "LFO", "Follower"],
        K::Shaper | K::Crush => &[],
        _ => return None,
    };
    let id = ui.make_persistent_id((d.id, "bass page"));
    let mut page = ui.data(|m| m.get_temp::<usize>(id)).unwrap_or_default();
    if !labels.is_empty() {
        ui.horizontal(|ui| {
            for (i, label) in labels.iter().enumerate() {
                ui.selectable_value(&mut page, i, *label);
            }
        });
        ui.data_mut(|m| m.insert_temp(id, page));
    }
    let (r, response) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
    ui.painter().rect_filled(r, 3, theme::BG);
    let r = r.shrink(3.);
    let (hint, indices) = match kind {
        K::Squash => (
            squash::draw(ui, r, live),
            if page == 0 {
                (0..7).chain([28]).collect()
            } else {
                (page * 7..page * 7 + 7).collect()
            },
        ),
        K::Pump => {
            let start = 4 + page.saturating_sub(1) * 8;
            (
                pump::draw(ui, r, d, live),
                if page == 0 {
                    (0..4).collect()
                } else {
                    (start..start + 8).collect()
                },
            )
        }
        K::Shaper => (shaper::draw(ui, r, d), (0..d.params.len()).collect()),
        K::Crush => (crush::draw(ui, r, d, live), (0..d.params.len()).collect()),
        K::AutoFilter => (
            auto_filter::draw(ui, r, d, live),
            match page {
                0 => 0..5,
                1 => 5..10,
                _ => 10..13,
            }
            .collect(),
        ),
        _ => return None,
    };
    response.on_hover_text(hint);
    Some(indices)
}
