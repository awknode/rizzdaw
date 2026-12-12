//! Stereo peak/RMS meter with peak-hold and clip latch (R-UI-03).
//!
//! Ballistics run at the frame rate with interpolation:
//! - attack is instant;
//! - release falls at [`RELEASE_DB_PER_S`];
//! - peak-hold lasts [`HOLD_SECONDS`], then falls at [`HOLD_FALL_DB_PER_S`];
//! - the clip latch turns on at ≥ 0 dBFS and stays on until the meter is
//!   clicked (or activated with Space/Enter).

use egui::{
    Color32, Mesh, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, Widget,
    WidgetInfo,
};

use super::InteractState;
use crate::model::MeterReading;
use crate::theme::{self, BG, DANGER, STROKE, SUCCESS, WARNING, lerp_color};

/// Bottom of the meter scale (dBFS).
pub const FLOOR_DB: f32 = -60.0;
/// Top of the meter scale (dBFS).
pub const CEIL_DB: f32 = 6.0;
/// Release rate of the bars.
pub const RELEASE_DB_PER_S: f32 = 24.0;
/// Peak-hold time.
pub const HOLD_SECONDS: f32 = 1.5;
/// Peak-hold fall rate after the hold time.
pub const HOLD_FALL_DB_PER_S: f32 = 20.0;

/// Linear amplitude to dBFS, floored at [`FLOOR_DB`].
#[must_use]
pub fn lin_to_db(v: f32) -> f32 {
    if v <= 0.0 {
        FLOOR_DB
    } else {
        (20.0 * v.log10()).max(FLOOR_DB)
    }
}

/// Meter ballistics state for one stereo meter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterBallistics {
    /// Displayed peak per channel (dB).
    pub peak: [f32; 2],
    /// Displayed RMS per channel (dB).
    pub rms: [f32; 2],
    /// Peak-hold value per channel (dB).
    pub hold: [f32; 2],
    /// Seconds since the hold was set.
    pub hold_age: [f32; 2],
    /// Clip latch.
    pub clipped: bool,
}

impl Default for MeterBallistics {
    fn default() -> Self {
        Self {
            peak: [FLOOR_DB; 2],
            rms: [FLOOR_DB; 2],
            hold: [FLOOR_DB; 2],
            hold_age: [0.0; 2],
            clipped: false,
        }
    }
}

impl MeterBallistics {
    /// Advances by `dt` seconds with a new reading. Returns `true` while
    /// anything is still moving (the caller requests a repaint).
    pub fn update(&mut self, r: &MeterReading, dt: f32) -> bool {
        let peaks = [lin_to_db(r.peak_l), lin_to_db(r.peak_r)];
        let rmss = [lin_to_db(r.rms_l), lin_to_db(r.rms_r)];
        let mut moving = false;
        for ch in 0..2 {
            let fall = |cur: f32, target: f32| {
                if target >= cur {
                    target
                } else {
                    (cur - RELEASE_DB_PER_S * dt).max(target)
                }
            };
            self.peak[ch] = fall(self.peak[ch], peaks[ch]);
            self.rms[ch] = fall(self.rms[ch], rmss[ch]);
            if peaks[ch] >= self.hold[ch] {
                self.hold[ch] = peaks[ch];
                self.hold_age[ch] = 0.0;
            } else {
                self.hold_age[ch] += dt;
                if self.hold_age[ch] > HOLD_SECONDS {
                    self.hold[ch] = (self.hold[ch] - HOLD_FALL_DB_PER_S * dt).max(self.peak[ch]);
                }
            }
            if peaks[ch] >= 0.0 {
                self.clipped = true;
            }
            moving |= self.peak[ch] > peaks[ch] + 0.01
                || self.rms[ch] > rmss[ch] + 0.01
                || self.hold[ch] > self.peak[ch] + 0.01;
        }
        moving
    }
}

/// Meter orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    /// Bars grow upwards (mixer strip).
    Vertical,
    /// Bars grow rightwards (track header mini meter).
    Horizontal,
}

/// A stereo meter widget.
#[must_use = "add it with `ui.add(...)`"]
pub struct StereoMeter {
    reading: MeterReading,
    size: Vec2,
    orientation: Orientation,
    label: String,
    id_salt: u64,
    enabled: bool,
}

impl StereoMeter {
    /// A meter for `reading`. `id_salt` keeps its ballistics across frames.
    pub fn new(
        id_salt: impl egui::AsIdSalt,
        reading: MeterReading,
        label: impl Into<String>,
    ) -> Self {
        Self {
            reading,
            size: Vec2::new(14.0, 160.0),
            orientation: Orientation::Vertical,
            label: label.into(),
            id_salt: egui::IdSalt::new(id_salt).value(),
            enabled: true,
        }
    }
    /// Size in points.
    pub fn size(mut self, size: Vec2) -> Self {
        self.size = size;
        self
    }
    /// Orientation.
    pub fn orientation(mut self, o: Orientation) -> Self {
        self.orientation = o;
        self
    }
    /// Enables or disables the meter (disabled = dimmed, e.g. muted track).
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
}

fn db_t(db: f32) -> f32 {
    ((db - FLOOR_DB) / (CEIL_DB - FLOOR_DB)).clamp(0.0, 1.0)
}

impl Widget for StereoMeter {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(self.size, Sense::click());
        let id = ui.make_persistent_id(self.id_salt);
        let mut b: MeterBallistics = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        if b.update(&self.reading, dt) {
            ui.ctx().request_repaint();
        }
        if response.clicked() {
            b.clipped = false;
        }
        ui.data_mut(|d| d.insert_temp(id, b));
        let label = self.label.clone();
        let level = f64::from(b.peak[0].max(b.peak[1]));
        let clipped = b.clipped;
        response.widget_info(|| {
            let mut i = WidgetInfo::new(Role::Meter);
            i.label = Some(label.clone());
            i.value = Some(level);
            i.current_text_value = Some(if clipped {
                format!("{level:.1} dBFS, clipped")
            } else {
                format!("{level:.1} dBFS")
            });
            i
        });
        if ui.is_rect_visible(rect) {
            let st = InteractState::new(ui, &response, self.enabled);
            paint_meter(ui, rect, &b, self.orientation, &st);
        }
        response.on_hover_text(format!(
            "{} — click to reset the clip indicator",
            self.label
        ))
    }
}

fn meter_color(t: f32) -> Color32 {
    let t0 = db_t(-18.0);
    let t1 = db_t(-6.0);
    let t2 = db_t(0.0);
    if t < t0 {
        SUCCESS
    } else if t < t1 {
        lerp_color(SUCCESS, WARNING, (t - t0) / (t1 - t0))
    } else if t < t2 {
        lerp_color(WARNING, DANGER, (t - t1) / (t2 - t1))
    } else {
        DANGER
    }
}

/// Paints a meter with ballistics `b`.
pub fn paint_meter(ui: &Ui, rect: Rect, b: &MeterBallistics, o: Orientation, st: &InteractState) {
    let p = ui.painter();
    let alpha = if st.enabled { 1.0 } else { 0.35 };
    let led = 5.0;
    let (bars_rect, led_rect) = match o {
        Orientation::Vertical => (
            Rect::from_min_max(Pos2::new(rect.left(), rect.top() + led + 2.0), rect.max),
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), led)),
        ),
        Orientation::Horizontal => (
            Rect::from_min_max(rect.min, Pos2::new(rect.right() - led - 2.0, rect.bottom())),
            Rect::from_min_max(Pos2::new(rect.right() - led, rect.top()), rect.max),
        ),
    };
    p.rect_filled(led_rect, 1, if b.clipped { DANGER } else { BG });
    let gap = 2.0;
    for ch in 0..2 {
        let r = match o {
            Orientation::Vertical => {
                let w = (bars_rect.width() - gap) / 2.0;
                Rect::from_min_size(
                    Pos2::new(bars_rect.left() + ch as f32 * (w + gap), bars_rect.top()),
                    Vec2::new(w, bars_rect.height()),
                )
            }
            Orientation::Horizontal => {
                let h = (bars_rect.height() - gap) / 2.0;
                Rect::from_min_size(
                    Pos2::new(bars_rect.left(), bars_rect.top() + ch as f32 * (h + gap)),
                    Vec2::new(bars_rect.width(), h),
                )
            }
        };
        p.rect_filled(r, 1, BG);
        let seg = |t: f32| -> Rect {
            match o {
                Orientation::Vertical => {
                    Rect::from_min_max(Pos2::new(r.left(), r.bottom() - r.height() * t), r.max)
                }
                Orientation::Horizontal => {
                    Rect::from_min_max(r.min, Pos2::new(r.left() + r.width() * t, r.bottom()))
                }
            }
        };
        let tp = db_t(b.peak[ch]);
        let tr = db_t(b.rms[ch]);
        paint_level(p, seg(tp), o, r, 0.45 * alpha);
        paint_level(p, seg(tr), o, r, alpha);
        let th = db_t(b.hold[ch]);
        if th > 0.0 {
            let c = meter_color(th).gamma_multiply(alpha);
            match o {
                Orientation::Vertical => {
                    let y = r.bottom() - r.height() * th;
                    p.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(r.left(), y - 1.0),
                            Pos2::new(r.right(), y + 1.0),
                        ),
                        0,
                        c,
                    );
                }
                Orientation::Horizontal => {
                    let x = r.left() + r.width() * th;
                    p.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(x - 1.0, r.top()),
                            Pos2::new(x + 1.0, r.bottom()),
                        ),
                        0,
                        c,
                    );
                }
            }
        }
    }
    // 0 dB reference.
    let t0 = db_t(0.0);
    match o {
        Orientation::Vertical => {
            let y = theme::snap(p, bars_rect.bottom() - bars_rect.height() * t0);
            p.hline(bars_rect.x_range(), y, Stroke::new(1.0, STROKE));
        }
        Orientation::Horizontal => {
            let x = theme::snap(p, bars_rect.left() + bars_rect.width() * t0);
            p.vline(x, bars_rect.y_range(), Stroke::new(1.0, STROKE));
        }
    }
    if st.focused {
        theme::paint_focus_ring(p, rect, 2);
    } else if st.hover > 0.0 {
        p.rect_stroke(
            rect.expand(1.0),
            2,
            Stroke::new(1.0, STROKE.gamma_multiply(st.hover)),
            StrokeKind::Outside,
        );
    }
}

/// Fills `level` (a sub-rect of `full`) with the meter colour ramp.
fn paint_level(p: &egui::Painter, level: Rect, o: Orientation, full: Rect, alpha: f32) {
    if level.width() <= 0.0 || level.height() <= 0.0 {
        return;
    }
    let stops = [0.0, db_t(-18.0), db_t(-6.0), db_t(0.0), 1.0];
    let mut mesh = Mesh::default();
    let top_t = match o {
        Orientation::Vertical => (full.bottom() - level.top()) / full.height(),
        Orientation::Horizontal => (level.right() - full.left()) / full.width(),
    }
    .clamp(0.0, 1.0);
    let mut ts: Vec<f32> = stops.iter().copied().filter(|t| *t < top_t).collect();
    ts.push(top_t);
    for w in ts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (ca, cb) = (
            meter_color(a).gamma_multiply(alpha),
            meter_color(b).gamma_multiply(alpha),
        );
        let base = mesh.vertices.len() as u32;
        match o {
            Orientation::Vertical => {
                let ya = full.bottom() - full.height() * a;
                let yb = full.bottom() - full.height() * b;
                mesh.colored_vertex(Pos2::new(full.left(), ya), ca);
                mesh.colored_vertex(Pos2::new(full.right(), ya), ca);
                mesh.colored_vertex(Pos2::new(full.right(), yb), cb);
                mesh.colored_vertex(Pos2::new(full.left(), yb), cb);
            }
            Orientation::Horizontal => {
                let xa = full.left() + full.width() * a;
                let xb = full.left() + full.width() * b;
                mesh.colored_vertex(Pos2::new(xa, full.top()), ca);
                mesh.colored_vertex(Pos2::new(xa, full.bottom()), ca);
                mesh.colored_vertex(Pos2::new(xb, full.bottom()), cb);
                mesh.colored_vertex(Pos2::new(xb, full.top()), cb);
            }
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(v: f32) -> MeterReading {
        MeterReading {
            peak_l: v,
            peak_r: v,
            rms_l: v * 0.5,
            rms_r: v * 0.5,
        }
    }

    #[test]
    fn attack_is_instant_release_is_24_db_per_s() {
        let mut b = MeterBallistics::default();
        b.update(&reading(1.0 / 2.0), 0.016);
        let db_half = 20.0 * 0.5f32.log10();
        assert!((b.peak[0] - db_half).abs() < 1e-4);
        // Silence for 0.5 s: falls 12 dB.
        b.update(&reading(0.0), 0.5);
        assert!((b.peak[0] - (db_half - 12.0)).abs() < 1e-3);
    }

    #[test]
    fn hold_lasts_1_5_s_then_falls() {
        let mut b = MeterBallistics::default();
        b.update(&reading(0.5), 0.0);
        let h = b.hold[0];
        b.update(&reading(0.0), 1.4);
        assert!((b.hold[0] - h).abs() < 1e-6);
        b.update(&reading(0.0), 0.2);
        assert!(b.hold[0] < h);
    }

    #[test]
    fn clip_latches_at_0_dbfs() {
        let mut b = MeterBallistics::default();
        b.update(&reading(0.99), 0.016);
        assert!(!b.clipped);
        b.update(&reading(1.0), 0.016);
        assert!(b.clipped);
        b.update(&reading(0.0), 5.0);
        assert!(b.clipped, "latch persists until reset");
    }

    #[test]
    fn idle_meter_stops_requesting_repaints() {
        let mut b = MeterBallistics::default();
        b.update(&reading(0.8), 0.016);
        let mut steps = 0;
        while b.update(&reading(0.0), 0.016) {
            steps += 1;
            assert!(steps < 1000);
        }
        assert!(!b.update(&reading(0.0), 0.016));
    }
}
