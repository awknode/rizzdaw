//! Keep clip and peak memory across layout changes, including dock ↔ full.
use super::*;
use crate::views::update_meter_ballistics;
use crate::widgets::{
    InteractState,
    meter::{FLOOR_DB, MeterBallistics, Orientation, paint_meter},
};

#[derive(Debug, Default)]
pub(super) struct Levels {
    bars: MeterBallistics,
    maximum: Option<f32>,
}

fn db(value: f32) -> String {
    if value <= FLOOR_DB {
        "−∞".into()
    } else {
        format!("{value:.1}")
    }
}

#[test]
fn x10_strip_combines_only_live_reductions() {
    let mut view = MixerView::default();
    view.include_gain_change(None, false, -36.);
    view.include_gain_change(None, true, f32::NAN);
    assert!(view.reduction.is_empty());
    for db in [-3., -7., 6., -2.] {
        view.include_gain_change(None, true, db);
    }
    assert_eq!(view.reduction.get(&None), Some(&7.));
}

impl MixerView {
    /// Fold each fresh signed dynamics reading into the strip's reduction
    /// display after the host clears the map and fills compressor values.
    /// Positive band boosts never cancel another device's reduction.
    pub fn include_gain_change(&mut self, id: Option<TrackId>, enabled: bool, change_db: f32) {
        if enabled && change_db.is_finite() {
            let reduction = self.reduction.entry(id).or_default();
            *reduction = reduction.max(-change_db);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn meter(
        &mut self,
        ui: &mut Ui,
        id: Option<TrackId>,
        name: &str,
        reading: StereoMeterData,
        rect: Rect,
        fader: Rect,
        enabled: bool,
    ) {
        let wide = rect.width() >= 132.;
        let space = rect.right() - fader.right();
        let width = (space - if wide { 34. } else { 14. }).clamp(14., 48.);
        let bars = Rect::from_min_size(
            egui::pos2(fader.right() + 7., fader.top() + 4.),
            vec2(width, fader.height() - 28.),
        );
        let response = ui.interact(bars, ui.make_persistent_id(("levels", id)), Sense::click());
        let state = self.levels.entry(id).or_default();
        let b = &mut state.bars;
        if update_meter_ballistics(b, reading, ui.input(|i| i.stable_dt.min(0.1))) {
            ui.ctx().request_repaint();
        }
        let peak = b.peak[0].max(b.peak[1]);
        if peak > FLOOR_DB {
            state.maximum = Some(peak.max(state.maximum.unwrap_or(FLOOR_DB)));
        }
        let max = state.maximum.map(db).unwrap_or_else(|| "−∞".into());
        let tint = if b.clipped {
            theme::DANGER
        } else {
            theme::signal::AQUA
        };
        let gr = self.reduction.get(&id).copied();
        let details = format!(
            "{name} · dBFS\n             L         R\nPeak    {}     {}\nRMS     {}     {}\nMax  {max}{}\nClick to clear peak and clip",
            db(b.peak[0]),
            db(b.peak[1]),
            db(b.rms[0]),
            db(b.rms[1]),
            gr.map_or(String::new(), |v| format!("\nGain reduction  {v:.1} dB"))
        );
        response.widget_info(|| {
            let mut info = egui::WidgetInfo::new(egui::Role::Meter);
            info.label = Some(format!("{name} level"));
            info.value = Some(peak.into());
            info.current_text_value = Some(format!(
                "{} dBFS, max {max}{}{}",
                db(peak),
                if b.clipped { ", clipped" } else { "" },
                gr.map_or(String::new(), |v| format!(", gain reduction {v:.1} dB"))
            ));
            info
        });
        let mut reset = response.clicked();
        if ui.is_rect_visible(bars) {
            paint_meter(
                ui,
                bars,
                b,
                Orientation::Vertical,
                &InteractState::new(ui, &response, enabled),
            );
            if wide && bars.height() >= 104. {
                for n in [0, -12, -24, -36, -48] {
                    let y = bars.top() + 7. + (6 - n) as f32 / 66. * (bars.height() - 7.);
                    ui.painter().text(
                        egui::pos2(bars.right() + 4., y),
                        Align2::LEFT_CENTER,
                        n.to_string(),
                        theme::medium(10.),
                        TEXT_DIM,
                    );
                }
            }
        }
        response.on_hover_text(&details);
        if id.is_none() || rect.height() >= 236. {
            let row = Rect::from_min_size(
                egui::pos2(rect.left() + 5., fader.bottom() + 3.),
                vec2(rect.width() - 10., 18.),
            );
            let clear = ui.interact(row, ui.make_persistent_id(("max", id)), Sense::click());
            clear.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Clear {name} peak"))
            });
            reset |= clear.clicked();
            ui.painter().rect_filled(
                row,
                4,
                if clear.hovered() || clear.has_focus() {
                    STROKE
                } else {
                    theme::BG
                },
            );
            let title = if b.clipped { "CLIP" } else { "MAX" };
            ui.painter().text(
                row.center(),
                Align2::CENTER_CENTER,
                format!("{title}  {max}"),
                theme::semibold(11.),
                tint,
            );
            clear.on_hover_text(details);
            if id.is_none() && rect.height() >= 236. {
                ui.painter().text(
                    row.center() + vec2(0., 24.),
                    Align2::CENTER_CENTER,
                    format!("RMS   {}   {}", db(b.rms[0]), db(b.rms[1])),
                    theme::medium(11.),
                    TEXT,
                );
            }
        }
        if let Some(value) = gr {
            let r = Rect::from_min_size(bars.left_top() - vec2(5., 0.), vec2(3., bars.height()));
            ui.painter().rect_filled(r, 1, theme::BG);
            ui.painter().rect_filled(
                Rect::from_min_size(r.min, vec2(3., r.height() * (value / 24.).clamp(0., 1.))),
                1,
                WARNING,
            );
            if space >= 54. {
                ui.painter().text(
                    egui::pos2(fader.right() + space / 2., fader.bottom() - 10.),
                    Align2::CENTER_CENTER,
                    format!("GR {value:.1}"),
                    theme::medium(10.),
                    WARNING,
                );
            }
        }
        if reset {
            *state = Levels::default();
            ui.ctx().request_repaint();
        }
    }
}
