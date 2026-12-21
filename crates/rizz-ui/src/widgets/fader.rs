//! Vertical volume fader on a dB scale (R-UI-03).

use egui::{
    Align2, Color32, CursorIcon, Key, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    Widget, WidgetInfo,
};

use super::InteractState;
use super::value_field::{begin_exact_entry, entry_with, exact_entry_active};
use crate::theme::{
    self, ACCENT_A, BG, RADIUS_CONTROL, RAISED, STROKE, TEXT, TEXT_DIM, lerp_color,
};

/// Lowest finite dB value. Values below it show as −∞.
pub const MIN_DB: f32 = -70.0;
/// Highest fader value (§3.2: +6 dB).
pub const MAX_DB: f32 = 6.0;

/// Maps dB to fader position `0..=1` (fourth-root amplitude law; 0 dB ≈ 0.84).
#[must_use]
pub fn db_to_pos(db: f32) -> f32 {
    if db <= MIN_DB {
        return 0.0;
    }
    let lin = 10f32.powf(db.min(MAX_DB) / 20.0);
    let max = 10f32.powf(MAX_DB / 20.0);
    (lin / max).powf(0.25)
}

/// Inverse of [`db_to_pos`].
#[must_use]
pub fn pos_to_db(pos: f32) -> f32 {
    if pos <= 0.0 {
        return f32::NEG_INFINITY;
    }
    let max = 10f32.powf(MAX_DB / 20.0);
    let db = 20.0 * (pos.min(1.0).powi(4) * max).log10();
    if db <= MIN_DB { f32::NEG_INFINITY } else { db }
}

/// Formats a dB value (`-inf` as `−∞`).
#[must_use]
pub fn format_db(db: f32) -> String {
    if db.is_finite() {
        format!("{db:+.1} dB").replace('-', "−")
    } else {
        "−∞ dB".to_owned()
    }
}

/// A vertical fader.
///
/// - Drag it (hold Shift for fine control).
/// - A double-click resets it to 0 dB.
/// - Ctrl+click or Enter types an exact dB value.
/// - When focused, Up/Down step it by 0.5 dB.
#[must_use = "add it with `ui.add(...)`"]
pub struct Fader<'a> {
    db: &'a mut f32,
    label: String,
    height: f32,
    enabled: bool,
}

impl<'a> Fader<'a> {
    /// A fader editing `db`.
    pub fn new(db: &'a mut f32, label: impl Into<String>) -> Self {
        Self {
            db,
            label: label.into(),
            height: 160.0,
            enabled: true,
        }
    }
    /// Fader height in points.
    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }
    /// Enables or disables the fader.
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
}

impl Widget for Fader<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = Vec2::new(52.0, self.height + 22.0);
        let sense = if self.enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(size, sense);
        let id = response.id;
        let track = Rect::from_min_max(
            Pos2::new(rect.center().x - 3.0, rect.top() + 10.0),
            Pos2::new(rect.center().x + 3.0, rect.top() + self.height - 10.0),
        );
        let readout = Rect::from_min_size(
            Pos2::new(rect.left() - 4.0, rect.bottom() - 18.0),
            Vec2::new(rect.width() + 8.0, 18.0),
        );
        let old = *self.db;
        let mut pos = db_to_pos(*self.db);

        if exact_entry_active(ui, id) {
            if let Some(v) = entry_with(
                ui,
                id,
                readout,
                &(f64::from(MIN_DB)..=f64::from(MAX_DB)),
                |s| super::units::number(s, Some(rizz_core::params::ParamUnit::Db)),
            ) {
                *self.db = v as f32;
                pos = db_to_pos(*self.db);
            }
        } else if self.enabled {
            let ctrl = ui.input(|i| i.modifiers.command);
            if response.double_clicked() {
                *self.db = 0.0;
                pos = db_to_pos(0.0);
            } else if response.clicked() && ctrl {
                begin_exact_entry(ui, id, f64::from(self.db.max(MIN_DB)), 1);
                ui.ctx().request_repaint();
            } else if response.dragged() {
                let fine = if ui.input(|i| i.modifiers.shift) {
                    0.1
                } else {
                    1.0
                };
                pos = (pos - response.drag_delta().y / track.height() * fine).clamp(0.0, 1.0);
                *self.db = pos_to_db(pos);
            } else {
                let steps = super::knob::wheel(ui, &response);
                if steps != 0. {
                    let next = self.db.max(MIN_DB) + steps * 0.5;
                    *self.db = if next <= MIN_DB {
                        f32::NEG_INFINITY
                    } else {
                        next.min(MAX_DB)
                    };
                    pos = db_to_pos(*self.db);
                }
            }
            if response.has_focus() {
                super::lock_arrows(ui, id);
                ui.input(|i| {
                    let base = if self.db.is_finite() {
                        *self.db
                    } else {
                        MIN_DB
                    };
                    if i.key_pressed(Key::ArrowUp) {
                        *self.db = (base + 0.5).min(MAX_DB);
                    }
                    if i.key_pressed(Key::ArrowDown) {
                        let v = base - 0.5;
                        *self.db = if v <= MIN_DB { f32::NEG_INFINITY } else { v };
                    }
                    if i.key_pressed(Key::Home) {
                        *self.db = 0.0;
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    begin_exact_entry(ui, id, f64::from(self.db.max(MIN_DB)), 1);
                }
                pos = db_to_pos(*self.db);
            }
            response = response.on_hover_cursor(CursorIcon::ResizeVertical);
        }
        if *self.db > MAX_DB {
            *self.db = MAX_DB;
        }
        if old.to_bits() != self.db.to_bits() {
            response.mark_changed();
        }
        let db = *self.db;
        let text = format_db(db);
        let label = self.label.clone();
        let enabled = self.enabled;
        response.widget_info(|| {
            let mut i = WidgetInfo::slider(enabled, f64::from(db.max(MIN_DB)), &label);
            i.current_text_value = Some(text.clone());
            i
        });

        if ui.is_rect_visible(rect) {
            let st = InteractState::new(ui, &response, self.enabled);
            let p = ui.painter();
            // Scale ticks.
            for mark in [6.0, 0.0, -6.0, -12.0, -24.0, -48.0] {
                let y = track.bottom() - db_to_pos(mark) * track.height();
                let y = theme::snap(p, y);
                let w = if mark == 0.0 { 7.0 } else { 4.0 };
                p.hline(
                    (track.left() - 6.0 - w)..=(track.left() - 6.0),
                    y,
                    Stroke::new(1.0, if mark == 0.0 { TEXT_DIM } else { STROKE }),
                );
            }
            p.rect_filled(track, 3, BG);
            p.rect_stroke(track, 3, Stroke::new(1.0, STROKE), StrokeKind::Outside);
            let a = theme::animate(ui.ctx(), id.with("pos"), pos, 0.05);
            let fill_top = track.bottom() - a * track.height();
            if a > 0.0 {
                let fill = Rect::from_min_max(Pos2::new(track.left(), fill_top), track.max);
                theme::paint_gradient(p, fill, 3, if st.enabled { 0.9 } else { 0.3 });
            }
            // Thumb.
            let thumb =
                Rect::from_center_size(Pos2::new(rect.center().x, fill_top), Vec2::new(28.0, 14.0));
            theme::paint_shadow(p, thumb, RADIUS_CONTROL, theme::Elevation::Card);
            let tf = lerp_color(
                RAISED,
                TEXT,
                0.12 + 0.1 * st.hover + if st.pressed { 0.1 } else { 0.0 },
            );
            p.rect(
                thumb,
                4,
                if st.enabled { tf } else { RAISED },
                Stroke::new(1.0, lerp_color(STROKE, ACCENT_A, st.hover)),
                StrokeKind::Inside,
            );
            p.hline(
                (thumb.left() + 6.0)..=(thumb.right() - 6.0),
                theme::snap(p, thumb.center().y),
                Stroke::new(
                    1.0,
                    Color32::from_white_alpha(if st.enabled { 160 } else { 50 }),
                ),
            );
            if !exact_entry_active(ui, id) {
                p.text(
                    readout.center(),
                    Align2::CENTER_CENTER,
                    &text,
                    theme::mono(10.5),
                    if st.enabled {
                        TEXT
                    } else {
                        TEXT_DIM.gamma_multiply(0.5)
                    },
                );
            }
            if st.focused {
                theme::paint_focus_ring(p, thumb, 4);
            }
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fader_law_roundtrip() {
        for db in [-60.0f32, -24.0, -6.0, 0.0, 3.0, 6.0] {
            let back = pos_to_db(db_to_pos(db));
            assert!((back - db).abs() < 1e-3, "{db} -> {back}");
        }
        assert!((db_to_pos(MAX_DB) - 1.0).abs() < 1e-6);
        assert_eq!(db_to_pos(f32::NEG_INFINITY), 0.0);
        assert!(pos_to_db(0.0).is_infinite());
    }

    #[test]
    fn db_formatting() {
        assert_eq!(format_db(0.0), "+0.0 dB");
        assert_eq!(format_db(-6.0), "−6.0 dB");
        assert_eq!(format_db(f32::NEG_INFINITY), "−∞ dB");
    }
}
