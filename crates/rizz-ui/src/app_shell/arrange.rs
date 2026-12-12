//! Arrange view shell (T-15a spike; the editing behaviour is T-20).
//!
//! This view renders:
//! - the ruler with the loop region and playhead;
//! - track headers with M/S buttons and mini meters;
//! - the timeline grid and clips, whose waveforms are drawn on the GPU by
//!   [`crate::widgets::waveform`];
//! - smooth, inertial zoom anchored at the cursor (§6.1 principle 1, R-UI-01).
//!
//! Controls:
//! - Ctrl+wheel (or a touchpad pinch) zooms;
//! - the wheel scrolls vertically and Shift+wheel horizontally;
//! - Alt+wheel changes the track height;
//! - middle-drag pans, with fling inertia.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, epaint::RectShape,
};

use super::Intents;
use super::transport::samples_to_ticks;
use crate::keymap::CommandId;
use crate::model::{ModelAction, TransportCmd, UiModel};
use crate::theme::{self, ACCENT_A, ACCENT_B, BG, Icon, PANEL, STROKE, TEXT, TEXT_DIM, lerp_color};
use crate::widgets::meter::Orientation;
use crate::widgets::waveform::{WaveformBatch, WaveformClip};
use crate::widgets::{Button, StereoMeter};

const TICKS_PER_BAR: f64 = 3840.0;
/// Width of the track-header column.
pub const HEADER_WIDTH: f32 = 208.0;
/// Height of the ruler.
pub const RULER_HEIGHT: f32 = 30.0;
/// Clip header strip height.
const CLIP_HEADER: f32 = 16.0;
/// Zoom smoothing time constant (seconds).
const ZOOM_TAU: f64 = 0.055;

/// Track height limits (R-UI-01).
pub const TRACK_HEIGHT_RANGE: (f32, f32) = (32.0, 240.0);

/// Arrange view state: zoom, scroll and their animation targets.
#[derive(Debug, Clone)]
pub struct ArrangeView {
    zoom_log: f64,
    zoom_target: f64,
    scroll_x: f64,
    scroll_x_target: f64,
    scroll_y: f32,
    scroll_y_target: f32,
    fling: Vec2,
    anchor: Option<(f64, f32)>,
    /// Track height in points.
    pub track_height: f32,
    fitted: bool,
    loop_drag: Option<f64>,
    /// Follow the playhead while playing.
    pub follow: bool,
    view_width: f32,
}

impl Default for ArrangeView {
    fn default() -> Self {
        let z = (0.05f64).ln();
        Self {
            zoom_log: z,
            zoom_target: z,
            scroll_x: 0.0,
            scroll_x_target: 0.0,
            scroll_y: 0.0,
            scroll_y_target: 0.0,
            fling: Vec2::ZERO,
            anchor: None,
            track_height: 64.0,
            fitted: false,
            loop_drag: None,
            follow: true,
            view_width: 1000.0,
        }
    }
}

/// Zoom limits in pixels per tick (R-UI-01): 1 px per bar to 1 px per 4 samples.
#[must_use]
pub fn zoom_limits(bpm: f64, rate: u32) -> (f64, f64) {
    let samples_per_tick = 60.0 * f64::from(rate.max(1)) / (bpm.max(1.0) * 960.0);
    (1.0 / TICKS_PER_BAR, samples_per_tick / 4.0)
}

impl ArrangeView {
    /// A fresh view with the given track height.
    #[must_use]
    pub fn with_track_height(h: f32) -> Self {
        Self {
            track_height: h.clamp(TRACK_HEIGHT_RANGE.0, TRACK_HEIGHT_RANGE.1),
            ..Self::default()
        }
    }

    /// Pixels per tick right now.
    #[must_use]
    pub fn px_per_tick(&self) -> f64 {
        self.zoom_log.exp()
    }

    /// Target pixels per tick.
    #[must_use]
    pub fn target_px_per_tick(&self) -> f64 {
        self.zoom_target.exp()
    }

    /// Tick at the left edge of the timeline.
    #[must_use]
    pub fn scroll_ticks(&self) -> f64 {
        self.scroll_x
    }

    /// Whether zoom/scroll is still animating.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        (self.zoom_target - self.zoom_log).abs() > 1e-4
            || (self.scroll_x_target - self.scroll_x).abs() * self.px_per_tick() > 0.05
            || (self.scroll_y_target - self.scroll_y).abs() > 0.05
            || self.fling.length() > 1.0
    }

    /// Multiplies the zoom target by `e^amount`, anchored at the timeline x
    /// offset `anchor_x` (points from the left edge of the lanes).
    pub fn zoom_by(&mut self, amount: f64, anchor_x: f32) {
        if self.anchor.is_none() {
            let tick = self.scroll_x + f64::from(anchor_x) / self.px_per_tick();
            self.anchor = Some((tick, anchor_x));
        } else if let Some((_, ax)) = &mut self.anchor {
            *ax = anchor_x;
        }
        self.zoom_target += amount;
    }

    /// Sets the zoom target directly (pixels per tick), anchored at `anchor_x`.
    pub fn set_zoom_target(&mut self, px_per_tick: f64, anchor_x: f32) {
        let amount = px_per_tick.max(1e-9).ln() - self.zoom_target;
        self.zoom_by(amount, anchor_x);
    }

    /// Jumps to a zoom (pixels per tick) and left-edge tick without animation.
    pub fn set_view(&mut self, px_per_tick: f64, scroll_ticks: f64) {
        self.fitted = true;
        self.anchor = None;
        self.zoom_log = px_per_tick.max(1e-9).ln();
        self.zoom_target = self.zoom_log;
        self.scroll_x = scroll_ticks;
        self.scroll_x_target = scroll_ticks;
    }

    /// Fits `0..end_ticks` into `width` points (animated).
    pub fn zoom_to_fit(&mut self, end_ticks: f64, width: f32) {
        let end = end_ticks.max(8.0 * TICKS_PER_BAR) + 2.0 * TICKS_PER_BAR;
        self.anchor = None;
        self.zoom_target = (f64::from(width.max(100.0)) / end).ln();
        self.scroll_x_target = 0.0;
    }

    /// Handles view commands (zoom keys). Returns `true` if handled.
    pub fn command(&mut self, id: CommandId, end_ticks: f64) -> bool {
        let anchor = self.view_width * 0.5;
        match id {
            CommandId::ZoomIn => self.zoom_by(0.5f64.exp().ln() * 0.8, anchor),
            CommandId::ZoomOut => self.zoom_by(-0.4, anchor),
            CommandId::ZoomReset => self.zoom_to_fit(end_ticks, self.view_width),
            _ => return false,
        }
        true
    }

    fn step(&mut self, dt: f64, reduce_motion: bool, limits: (f64, f64)) {
        let (lo, hi) = (limits.0.ln(), limits.1.ln());
        self.zoom_target = self.zoom_target.clamp(lo, hi);
        let k = if reduce_motion {
            1.0
        } else {
            1.0 - (-dt / ZOOM_TAU).exp()
        };
        self.zoom_log += (self.zoom_target - self.zoom_log) * k;
        if (self.zoom_target - self.zoom_log).abs() < 1e-4 {
            self.zoom_log = self.zoom_target;
        }
        if let Some((tick, ax)) = self.anchor {
            self.scroll_x = tick - f64::from(ax) / self.px_per_tick();
            self.scroll_x_target = self.scroll_x;
            if self.zoom_log == self.zoom_target {
                self.anchor = None;
            }
        } else {
            // Fling inertia (points per second → ticks).
            if self.fling.length() > 1.0 {
                self.scroll_x_target -= f64::from(self.fling.x) * dt / self.px_per_tick();
                self.scroll_y_target -= self.fling.y * dt as f32;
                self.fling *= (-dt as f32 * 6.0).exp();
            } else {
                self.fling = Vec2::ZERO;
            }
            self.scroll_x += (self.scroll_x_target - self.scroll_x) * k;
        }
        self.scroll_y += (self.scroll_y_target - self.scroll_y) * k as f32;
        if (self.scroll_y_target - self.scroll_y).abs() < 0.05 {
            self.scroll_y = self.scroll_y_target;
        }
    }

    /// Draws the arrange area into `rect`.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, model: &dyn UiModel, intents: &mut Intents) {
        let doc = model.doc();
        let status = model.engine();
        let rate = status.sample_rate.max(1);
        let limits = zoom_limits(doc.tempo_bpm, rate);
        let id = ui.scope_id().with("arrange");

        let ruler = Rect::from_min_max(
            Pos2::new(rect.left() + HEADER_WIDTH, rect.top()),
            Pos2::new(rect.right(), rect.top() + RULER_HEIGHT),
        );
        let lanes = Rect::from_min_max(Pos2::new(ruler.left(), ruler.bottom()), rect.max);
        let headers = Rect::from_min_max(
            Pos2::new(rect.left(), lanes.top()),
            Pos2::new(lanes.left(), rect.bottom()),
        );
        self.view_width = lanes.width();
        if !self.fitted && lanes.width() > 50.0 {
            self.zoom_to_fit(doc.end_ticks() as f64, lanes.width());
            self.zoom_log = self.zoom_target;
            self.scroll_x = self.scroll_x_target;
            self.fitted = true;
        }

        // ---- Input -------------------------------------------------------
        let lanes_resp = ui.interact(lanes, id.with("lanes"), Sense::click_and_drag());
        let hovered = ui.rect_contains_pointer(lanes) || ui.rect_contains_pointer(headers);
        let (zoom, scroll, mods, dt, pointer) = ui.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta,
                i.modifiers,
                f64::from(i.stable_dt.min(0.05)),
                i.pointer.hover_pos(),
            )
        });
        if hovered {
            let ax = pointer.map_or(lanes.width() * 0.5, |p| (p.x - lanes.left()).max(0.0));
            if (zoom - 1.0).abs() > 1e-4 {
                self.zoom_by(f64::from(zoom.ln()) * 2.0, ax);
            }
            if mods.alt && scroll.y.abs() > 0.0 {
                self.track_height = (self.track_height + scroll.y * 0.25)
                    .clamp(TRACK_HEIGHT_RANGE.0, TRACK_HEIGHT_RANGE.1);
            } else {
                if scroll.x.abs() > 0.0 {
                    self.anchor = None;
                    self.scroll_x_target -= f64::from(scroll.x) / self.px_per_tick();
                }
                if scroll.y.abs() > 0.0 {
                    self.scroll_y_target -= scroll.y;
                }
            }
        }
        if lanes_resp.dragged_by(egui::PointerButton::Middle) {
            let d = lanes_resp.drag_delta();
            self.anchor = None;
            self.fling = Vec2::ZERO;
            self.scroll_x -= f64::from(d.x) / self.px_per_tick();
            self.scroll_x_target = self.scroll_x;
            self.scroll_y -= d.y;
            self.scroll_y_target = self.scroll_y;
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        }
        if lanes_resp.drag_stopped_by(egui::PointerButton::Middle) {
            self.fling = ui.input(|i| i.pointer.velocity());
        }

        // Follow playhead.
        let play_ticks = samples_to_ticks(status.position_samples, doc.tempo_bpm, rate);
        if status.playing && self.follow && self.anchor.is_none() {
            let view_ticks = f64::from(lanes.width()) / self.target_px_per_tick();
            if play_ticks > self.scroll_x_target + view_ticks * 0.92
                || play_ticks < self.scroll_x_target
            {
                self.scroll_x_target = play_ticks - view_ticks * 0.08;
            }
        }

        // Clamp scroll.
        let content_h = doc.tracks.len() as f32 * self.track_height;
        let max_y = (content_h - lanes.height() + 48.0).max(0.0);
        self.scroll_y_target = self.scroll_y_target.clamp(0.0, max_y);
        let end = (doc.end_ticks() as f64).max(16.0 * TICKS_PER_BAR) + 8.0 * TICKS_PER_BAR;
        let view_ticks = f64::from(lanes.width()) / self.target_px_per_tick();
        self.scroll_x_target = self
            .scroll_x_target
            .clamp(-TICKS_PER_BAR * 0.25, (end - view_ticks * 0.5).max(0.0));

        self.step(dt, theme::Theme::reduce_motion(ui.ctx()), limits);
        if self.is_animating() {
            ui.ctx().request_repaint();
        }

        let ppt = self.px_per_tick();
        let x_of = |t: f64| lanes.left() + ((t - self.scroll_x) * ppt) as f32;
        let tick_at = |x: f32| self.scroll_x + f64::from(x - lanes.left()) / ppt;

        // ---- Ruler ---------------------------------------------------------
        let ruler_resp = ui.interact(ruler, id.with("ruler"), Sense::click_and_drag());
        if ruler_resp.clicked()
            && let Some(p) = ruler_resp.interact_pointer_pos()
        {
            let t = snap_ticks(tick_at(p.x).max(0.0), ppt);
            intents.action(ModelAction::Transport(TransportCmd::Seek(
                rizz_core::Ticks(t as i64),
            )));
        }
        if ruler_resp.drag_started()
            && let Some(p) = ruler_resp.interact_pointer_pos()
        {
            self.loop_drag = Some(snap_ticks(tick_at(p.x).max(0.0), ppt));
        }
        if let (Some(a), Some(p)) = (self.loop_drag, ruler_resp.interact_pointer_pos())
            && ruler_resp.dragged()
        {
            let b = snap_ticks(tick_at(p.x).max(0.0), ppt);
            if (b - a).abs() >= 1.0 {
                let (s, e) = if a < b { (a, b) } else { (b, a) };
                intents.action(ModelAction::Transport(TransportCmd::SetLoop(
                    Some((rizz_core::Ticks(s as i64), rizz_core::Ticks(e as i64))),
                    true,
                )));
            }
        }
        if ruler_resp.drag_stopped() {
            self.loop_drag = None;
        }
        ruler_resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Slider,
                true,
                "Timeline ruler: click to seek, drag to set loop",
            )
        });

        let p = ui.painter();
        // Header column corner.
        let corner = Rect::from_min_max(rect.min, Pos2::new(lanes.left(), ruler.bottom()));
        p.rect_filled(corner, 0, PANEL);
        p.text(
            Pos2::new(corner.left() + 14.0, corner.center().y),
            Align2::LEFT_CENTER,
            format!("TRACKS  {}", doc.tracks.len()),
            theme::semibold(theme::FONT_SMALL),
            TEXT_DIM,
        );
        p.rect_filled(ruler, 0, PANEL);
        let rp = ui.painter_at(ruler);
        let bar_px = TICKS_PER_BAR * ppt;
        let mut label_every = 1i64;
        while (label_every as f64) * bar_px < 56.0 {
            label_every *= 2;
        }
        let first_bar = (self.scroll_x / TICKS_PER_BAR).floor().max(0.0) as i64;
        let last_bar = (tick_at(ruler.right()) / TICKS_PER_BAR).ceil() as i64;
        let mut line_every = 1i64;
        while (line_every as f64) * bar_px < 10.0 {
            line_every *= 2;
        }

        // Loop region on the ruler.
        if let Some((a, b)) = doc.loop_range {
            let (xa, xb) = (x_of(a as f64), x_of(b as f64));
            let r = Rect::from_min_max(
                Pos2::new(xa, ruler.top() + 4.0),
                Pos2::new(xb, ruler.top() + 10.0),
            );
            theme::paint_gradient(&rp, r, 3, if doc.loop_enabled { 0.9 } else { 0.25 });
        }
        let mut bar = first_bar - first_bar % line_every;
        while bar <= last_bar {
            let x = theme::snap(&rp, x_of(bar as f64 * TICKS_PER_BAR));
            let major = bar % label_every == 0;
            rp.vline(
                x,
                (ruler.bottom() - if major { 10.0 } else { 5.0 })..=ruler.bottom(),
                Stroke::new(
                    1.0,
                    if major {
                        TEXT_DIM.gamma_multiply(0.6)
                    } else {
                        STROKE
                    },
                ),
            );
            if major {
                rp.text(
                    Pos2::new(x + 4.0, ruler.bottom() - 4.0),
                    Align2::LEFT_BOTTOM,
                    format!("{}", bar + 1),
                    theme::mono(10.5),
                    TEXT_DIM,
                );
            }
            bar += line_every;
        }
        // Beat ticks and labels when zoomed in.
        let beat_px_r = bar_px / 4.0;
        if beat_px_r >= 14.0 {
            let fb = (self.scroll_x / 960.0).floor().max(0.0) as i64;
            let lb = (tick_at(ruler.right()) / 960.0).ceil() as i64;
            for b in fb..=lb {
                if b % 4 == 0 {
                    continue;
                }
                let x = theme::snap(&rp, x_of(b as f64 * 960.0));
                rp.vline(
                    x,
                    (ruler.bottom() - 4.0)..=ruler.bottom(),
                    Stroke::new(1.0, STROKE),
                );
                if beat_px_r >= 64.0 {
                    rp.text(
                        Pos2::new(x + 4.0, ruler.bottom() - 4.0),
                        Align2::LEFT_BOTTOM,
                        format!("{}.{}", b / 4 + 1, b % 4 + 1),
                        theme::mono(9.5),
                        TEXT_DIM.gamma_multiply(0.8),
                    );
                }
            }
        }
        p.hline(
            ruler.x_range(),
            theme::snap(p, ruler.bottom() - 0.5),
            Stroke::new(1.0, STROKE),
        );

        // ---- Lanes background and grid ------------------------------------
        let lp = ui.painter_at(lanes);
        lp.rect_filled(lanes, 0, BG);
        if doc.tracks.is_empty() {
            self.empty_state(ui, lanes);
        }
        let first_track = (self.scroll_y / self.track_height).floor().max(0.0) as usize;
        let visible_tracks =
            ((lanes.height() / self.track_height).ceil() as usize + 2).min(doc.tracks.len());
        let track_range = first_track..(first_track + visible_tracks).min(doc.tracks.len());
        let lane_y = |i: usize| lanes.top() + i as f32 * self.track_height - self.scroll_y;

        // Alternate 4-bar group shading.
        let group = 4 * line_every.max(1);
        let mut g = first_bar - first_bar % group;
        while g <= last_bar {
            if (g / group) % 2 == 1 {
                let r = Rect::from_min_max(
                    Pos2::new(x_of(g as f64 * TICKS_PER_BAR), lanes.top()),
                    Pos2::new(x_of((g + group) as f64 * TICKS_PER_BAR), lanes.bottom()),
                );
                lp.rect_filled(r, 0, Color32::from_white_alpha(3));
            }
            g += group;
        }
        let beat_px = bar_px / 4.0;
        let mut shapes = Vec::with_capacity(256);
        if beat_px >= 14.0 {
            let first_beat = (self.scroll_x / 960.0).floor().max(0.0) as i64;
            let last_beat = (tick_at(lanes.right()) / 960.0).ceil() as i64;
            for b in first_beat..=last_beat {
                if b % 4 == 0 {
                    continue;
                }
                let x = theme::snap(&lp, x_of(b as f64 * 960.0));
                shapes.push(Shape::vline(
                    x,
                    lanes.y_range(),
                    Stroke::new(1.0, Color32::from_white_alpha(6)),
                ));
            }
        }
        let mut bar = first_bar - first_bar % line_every;
        while bar <= last_bar {
            let x = theme::snap(&lp, x_of(bar as f64 * TICKS_PER_BAR));
            shapes.push(Shape::vline(
                x,
                lanes.y_range(),
                Stroke::new(1.0, Color32::from_white_alpha(12)),
            ));
            bar += line_every;
        }
        for i in track_range.clone() {
            let y = theme::snap(&lp, lane_y(i + 1) - 0.5);
            shapes.push(Shape::hline(
                lanes.x_range(),
                y,
                Stroke::new(1.0, Color32::from_white_alpha(10)),
            ));
        }
        lp.extend(shapes);

        // Loop region overlay.
        if let Some((a, b)) = doc.loop_range
            && doc.loop_enabled
        {
            let r = Rect::from_min_max(
                Pos2::new(x_of(a as f64), lanes.top()),
                Pos2::new(x_of(b as f64), lanes.bottom()),
            );
            lp.rect_filled(r, 0, ACCENT_A.gamma_multiply(0.05));
        }

        // ---- Clips ----------------------------------------------------------
        let atlas = model.peaks();
        let mut batch = WaveformBatch::new(id.value(), atlas.clone());
        let mut clip_shapes = Vec::with_capacity(512);
        let mut text_jobs = Vec::new();
        let secs_per_tick = 60.0 / (doc.tempo_bpm * 960.0);
        for i in track_range.clone() {
            let track = &doc.tracks[i];
            let y0 = lane_y(i) + 2.0;
            let y1 = lane_y(i + 1) - 3.0;
            let alpha = if track.mute { 0.45 } else { 1.0 };
            for clip in &track.clips {
                let x0 = x_of(clip.start as f64);
                let x1 = x_of((clip.start + clip.length) as f64);
                if x1 < lanes.left() - 2.0 || x0 > lanes.right() + 2.0 {
                    continue;
                }
                let color = clip.color.unwrap_or(track.color);
                let body = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1.max(x0 + 1.0), y1));
                let fill = lerp_color(BG, color, 0.16).gamma_multiply(alpha);
                clip_shapes.push(Shape::Rect(RectShape::new(
                    body,
                    4,
                    fill,
                    Stroke::new(1.0, lerp_color(BG, color, 0.55).gamma_multiply(alpha)),
                    StrokeKind::Inside,
                )));
                let show_header = body.height() >= 36.0;
                let wave_top = if show_header {
                    let head = Rect::from_min_max(
                        body.min,
                        Pos2::new(body.right(), body.top() + CLIP_HEADER),
                    );
                    clip_shapes.push(Shape::Rect(RectShape::filled(
                        head,
                        CornerRadius {
                            nw: 4,
                            ne: 4,
                            sw: 0,
                            se: 0,
                        },
                        lerp_color(BG, color, 0.38).gamma_multiply(alpha),
                    )));
                    if body.width() > 36.0 {
                        text_jobs.push((head, clip.name.clone(), alpha, clip.media.is_none()));
                    }
                    head.bottom() + 1.0
                } else {
                    body.top() + 2.0
                };
                let wave = Rect::from_min_max(
                    Pos2::new(body.left() + 1.0, wave_top),
                    Pos2::new(body.right() - 1.0, body.bottom() - 2.0),
                );
                match clip.media {
                    Some(m) if m < atlas.media.len() && wave.height() > 2.0 => {
                        let rate_m = f64::from(atlas.media[m].native_rate);
                        let samples_per_point = secs_per_tick * rate_m / ppt;
                        batch.push(
                            &WaveformClip {
                                rect: wave,
                                color,
                                media: m,
                                sample_at_x0: clip.source_offset as f64
                                    + f64::from(wave.left() - x0) * samples_per_point,
                                samples_per_point,
                                gain: 10f32.powf(clip.gain_db / 20.0),
                                opacity: alpha,
                            },
                            lanes,
                        );
                    }
                    None => {
                        // Missing-media placeholder (R-UI-07).
                        clip_shapes.push(Shape::Rect(RectShape::filled(
                            wave,
                            2,
                            theme::DANGER.gamma_multiply(0.08),
                        )));
                    }
                    _ => {}
                }
            }
        }
        lp.extend(clip_shapes);
        batch.paint(&lp);
        for (head, name, alpha, missing) in text_jobs {
            let tp = lp.with_clip_rect(head.shrink2(Vec2::new(6.0, 0.0)).intersect(lanes));
            let label = if missing {
                format!("⚠ {name} — media missing")
            } else {
                name
            };
            // Sticky name: stays visible when the clip starts off-screen.
            let x = head.left().max(lanes.left()) + 6.0;
            tp.text(
                Pos2::new(x, head.center().y),
                Align2::LEFT_CENTER,
                label,
                theme::medium(10.5),
                TEXT.gamma_multiply(alpha),
            );
        }

        // ---- Playhead -------------------------------------------------------
        let px = x_of(play_ticks);
        if px >= lanes.left() - 1.0 && px <= lanes.right() + 1.0 {
            let x = theme::snap(&lp, px);
            lp.rect_filled(
                Rect::from_min_max(
                    Pos2::new(x - 3.0, lanes.top()),
                    Pos2::new(x + 3.0, lanes.bottom()),
                ),
                0,
                ACCENT_B.gamma_multiply(0.07),
            );
            lp.vline(
                x,
                lanes.y_range(),
                Stroke::new(1.0, Color32::from_rgb(0xFF, 0xF1, 0xF6)),
            );
            let tri = vec![
                Pos2::new(x - 6.0, ruler.bottom() - 10.0),
                Pos2::new(x + 6.0, ruler.bottom() - 10.0),
                Pos2::new(x, ruler.bottom()),
            ];
            rp.add(Shape::convex_polygon(tri, ACCENT_B, Stroke::NONE));
            rp.vline(
                x,
                (ruler.bottom() - 2.0)..=ruler.bottom(),
                Stroke::new(1.0, TEXT),
            );
        }

        // ---- Track headers ----------------------------------------------------
        self.track_headers(ui, headers, model, intents, track_range, &lane_y);
    }

    fn track_headers(
        &self,
        ui: &mut Ui,
        headers: Rect,
        model: &dyn UiModel,
        intents: &mut Intents,
        range: std::ops::Range<usize>,
        lane_y: &dyn Fn(usize) -> f32,
    ) {
        let doc = model.doc();
        let p = ui.painter_at(headers);
        p.rect_filled(headers, 0, PANEL);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(headers));
        child.set_clip_rect(headers.intersect(ui.clip_rect()));
        for i in range {
            let t = &doc.tracks[i];
            let row = Rect::from_min_max(
                Pos2::new(headers.left(), lane_y(i)),
                Pos2::new(headers.right(), lane_y(i + 1)),
            );
            let cp = child.painter();
            cp.rect_filled(
                Rect::from_min_max(
                    row.min + Vec2::new(0.0, 2.0),
                    Pos2::new(row.left() + 3.0, row.bottom() - 3.0),
                ),
                CornerRadius {
                    nw: 0,
                    ne: 2,
                    sw: 0,
                    se: 2,
                },
                t.color,
            );
            cp.hline(
                row.x_range(),
                theme::snap(cp, row.bottom() - 0.5),
                Stroke::new(1.0, Color32::from_white_alpha(10)),
            );
            let compact = row.height() < 44.0;
            let name_y = if compact {
                row.center().y
            } else {
                row.top() + 18.0
            };
            let name_rect = Rect::from_min_max(
                Pos2::new(row.left() + 14.0, name_y - 9.0),
                Pos2::new(row.right() - 64.0, name_y + 9.0),
            );
            cp.with_clip_rect(name_rect.intersect(headers)).text(
                Pos2::new(name_rect.left(), name_y),
                Align2::LEFT_CENTER,
                &t.name,
                theme::medium(theme::FONT_BODY),
                if t.mute { TEXT_DIM } else { TEXT },
            );
            let btn = Vec2::new(24.0, 20.0);
            let m_rect = Rect::from_center_size(Pos2::new(row.right() - 46.0, name_y), btn);
            let s_rect = Rect::from_center_size(Pos2::new(row.right() - 18.0, name_y), btn);
            if child
                .put(
                    m_rect,
                    Button::new("M")
                        .min_size(btn)
                        .selected(t.mute)
                        .accent(theme::WARNING)
                        .tooltip(format!("Mute {}", t.name)),
                )
                .clicked()
            {
                intents.action(ModelAction::SetMute(i, !t.mute));
            }
            if child
                .put(
                    s_rect,
                    Button::new("S")
                        .min_size(btn)
                        .selected(t.solo)
                        .accent(theme::SUCCESS)
                        .tooltip(format!("Solo {}", t.name)),
                )
                .clicked()
            {
                intents.action(ModelAction::SetSolo(i, !t.solo));
            }
            if !compact {
                let mr = Rect::from_min_size(
                    Pos2::new(row.left() + 14.0, row.top() + 34.0),
                    Vec2::new(row.width() - 32.0, 7.0),
                );
                if mr.bottom() < row.bottom() - 2.0 {
                    child.put(
                        mr,
                        StereoMeter::new(
                            ("track-meter", i),
                            model.track_meter(i),
                            format!("{} level", t.name),
                        )
                        .orientation(Orientation::Horizontal)
                        .size(mr.size())
                        .enabled(!t.mute),
                    );
                }
            }
        }
        let sep = theme::snap(&p, headers.right() - 0.5);
        ui.painter().vline(
            sep,
            (headers.top() - RULER_HEIGHT)..=headers.bottom(),
            Stroke::new(1.0, STROKE),
        );
    }

    fn empty_state(&self, ui: &mut Ui, lanes: Rect) {
        let p = ui.painter_at(lanes);
        let card = Rect::from_center_size(lanes.center(), Vec2::new(420.0, 150.0));
        // Dashed drop zone.
        let dash = Stroke::new(1.0, lerp_color(STROKE, ACCENT_A, 0.4));
        let pts = [
            card.left_top(),
            card.right_top(),
            card.right_bottom(),
            card.left_bottom(),
            card.left_top(),
        ];
        p.extend(Shape::dashed_line(&pts, dash, 6.0, 5.0));
        let ic = Rect::from_center_size(
            Pos2::new(card.center().x, card.top() + 40.0),
            Vec2::splat(36.0),
        );
        theme::paint_gradient(&p, ic, 10, 0.9);
        Icon::AudioWaveform.paint(ui, ic, 20.0, Color32::WHITE);
        p.text(
            Pos2::new(card.center().x, card.top() + 80.0),
            Align2::CENTER_CENTER,
            "Drop audio files here or press Ctrl+O",
            theme::semibold(theme::FONT_HEADING),
            TEXT,
        );
        p.text(
            Pos2::new(card.center().x, card.top() + 106.0),
            Align2::CENTER_CENTER,
            "WAV, FLAC, MP3 and OGG files become clips on new tracks",
            theme::body(theme::FONT_SMALL),
            TEXT_DIM,
        );
        let _ = Id::NULL;
    }
}

/// Snaps a tick position to the visible grid (bar, beat or 16th).
fn snap_ticks(t: f64, ppt: f64) -> f64 {
    let step = if 240.0 * ppt >= 12.0 {
        240.0
    } else if 960.0 * ppt >= 12.0 {
        960.0
    } else {
        TICKS_PER_BAR
    };
    (t / step).round() * step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_limits_match_r_ui_01() {
        let (lo, hi) = zoom_limits(120.0, 48_000);
        // 1 px per bar.
        assert!((lo * 3840.0 - 1.0).abs() < 1e-12);
        // 1 px per 4 samples: 25 samples per tick at 120 BPM / 48 kHz.
        assert!((hi - 6.25).abs() < 1e-9);
    }

    #[test]
    fn zoom_is_anchored_at_cursor() {
        let mut v = ArrangeView::default();
        v.scroll_x = 3840.0;
        v.scroll_x_target = 3840.0;
        let ax = 300.0f32;
        let before = v.scroll_x + f64::from(ax) / v.px_per_tick();
        v.zoom_by(1.0, ax);
        for _ in 0..200 {
            v.step(1.0 / 144.0, false, zoom_limits(120.0, 48_000));
            let at = v.scroll_x + f64::from(ax) / v.px_per_tick();
            assert!(
                (at - before).abs() < 1e-6,
                "anchor drifted: {at} vs {before}"
            );
        }
        assert!((v.zoom_log - v.zoom_target).abs() < 1e-9);
        assert!(!v.is_animating());
    }

    #[test]
    fn zoom_is_smooth_not_instant() {
        let mut v = ArrangeView::default();
        let start = v.zoom_log;
        v.zoom_by(1.0, 0.0);
        v.step(1.0 / 144.0, false, zoom_limits(120.0, 48_000));
        let progressed = v.zoom_log - start;
        assert!(progressed > 0.0 && progressed < 0.5, "{progressed}");
    }

    #[test]
    fn reduce_motion_zooms_instantly() {
        let mut v = ArrangeView::default();
        v.zoom_by(1.0, 0.0);
        v.step(1.0 / 144.0, true, zoom_limits(120.0, 48_000));
        assert!((v.zoom_log - v.zoom_target).abs() < 1e-12);
    }
}
