//! Feedback states (R-UI-07): toasts, banners, activity indicators and empty
//! states.
//!
//! Toasts slide in and fade (honouring Reduce Motion), stack in the
//! bottom-right corner, and expire on their own. Expiry is scheduled with
//! `request_repaint_after`, so an idle window with a visible toast does not
//! redraw continuously (R-PERF-03).

use egui::{
    Align2, Color32, Context, Id, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo,
};

use crate::model::Banner;
use crate::theme::{
    self, DANGER, Elevation, Icon, RADIUS_PANEL, RAISED, STROKE, SUCCESS, TEXT, TEXT_DIM, WARNING,
};

/// Severity of a toast or banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Neutral information.
    Info,
    /// A confirmation ("Saved").
    Success,
    /// Something needs attention.
    Warning,
    /// An error.
    Error,
}

impl Kind {
    /// Accent colour.
    #[must_use]
    pub fn color(self) -> Color32 {
        match self {
            Self::Info => theme::ACCENT_A,
            Self::Success => SUCCESS,
            Self::Warning => WARNING,
            Self::Error => DANGER,
        }
    }

    /// Icon.
    #[must_use]
    pub fn icon(self) -> Icon {
        match self {
            Self::Info => Icon::Info,
            Self::Success => Icon::CircleCheck,
            Self::Warning => Icon::TriangleAlert,
            Self::Error => Icon::CircleX,
        }
    }
}

/// One toast.
#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    /// Unique id.
    pub id: u64,
    /// Severity.
    pub kind: Kind,
    /// Message.
    pub text: String,
    /// Creation time (egui input time, seconds).
    pub created: f64,
    /// Lifetime in seconds.
    pub duration: f64,
    dismissed: bool,
}

/// The toast stack.
#[derive(Debug, Clone, Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
    pending: Vec<(Kind, String)>,
}

/// Width of a toast.
const TOAST_W: f32 = 340.0;
/// Fade time.
const FADE: f64 = 0.18;

impl Toasts {
    /// Queues a toast. It appears on the next [`Toasts::show`].
    pub fn push(&mut self, kind: Kind, text: impl Into<String>) {
        self.pending.push((kind, text.into()));
    }

    /// Visible toasts.
    #[must_use]
    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    /// Whether no toast is visible or pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.pending.is_empty()
    }

    /// Draws the toasts stacked upwards from the bottom-right of `area`.
    pub fn show(&mut self, ctx: &Context, area: Rect) {
        let now = ctx.input(|i| i.time);
        for (kind, text) in self.pending.drain(..) {
            self.next_id += 1;
            let duration = match kind {
                Kind::Error => 8.0,
                Kind::Warning => 6.0,
                _ => 3.5,
            };
            self.items.push(Toast {
                id: self.next_id,
                kind,
                text,
                created: now,
                duration,
                dismissed: false,
            });
        }
        // Keep at most 4.
        let excess = self.items.len().saturating_sub(4);
        self.items.drain(..excess);
        self.items
            .retain(|t| !t.dismissed && now - t.created < t.duration + FADE);

        let reduce = theme::Theme::reduce_motion(ctx);
        let mut y = area.bottom() - 12.0;
        let mut soonest = f64::INFINITY;
        let mut animating = false;
        for t in self.items.iter_mut().rev() {
            let age = now - t.created;
            let remaining = t.duration - age;
            let a_in = if reduce {
                1.0
            } else {
                (age / FADE).clamp(0.0, 1.0)
            };
            let a_out = if reduce {
                if remaining > 0.0 { 1.0 } else { 0.0 }
            } else {
                (remaining / FADE + 1.0).clamp(0.0, 1.0)
            };
            let alpha = (a_in.min(a_out)) as f32;
            if a_in < 1.0 || remaining < 0.0 {
                animating = true;
            } else {
                soonest = soonest.min(remaining);
            }
            let ease = 1.0 - (1.0 - a_in as f32).powi(3);
            let slide = (1.0 - ease) * 24.0;
            let h = 48.0;
            let rect = Rect::from_min_size(
                Pos2::new(area.right() - TOAST_W - 12.0 + slide, y - h),
                Vec2::new(TOAST_W, h),
            );
            y -= h + 8.0;
            let id = Id::unique(("rizz-toast", t.id));
            egui::Area::new(id)
                .order(egui::Order::Tooltip)
                .fixed_pos(rect.min)
                .show(ctx, |ui| {
                    let resp = paint_toast(ui, rect, t.kind, &t.text, alpha);
                    if resp.clicked() {
                        t.dismissed = true;
                    }
                });
        }
        if animating {
            ctx.request_repaint();
        } else if soonest.is_finite() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(soonest.max(0.0)));
        }
    }
}

/// Paints one toast card. Returns its response (click to dismiss).
pub fn paint_toast(ui: &mut Ui, rect: Rect, kind: Kind, text: &str, alpha: f32) -> Response {
    let resp = ui.allocate_rect(rect, Sense::click());
    let t = text.to_owned();
    resp.widget_info(|| WidgetInfo::labeled(Role::Alert, true, &t));
    let mut p = ui.painter().clone();
    p.set_opacity(alpha);
    theme::paint_shadow(&p, rect, RADIUS_PANEL, Elevation::Overlay);
    p.rect(
        rect,
        RADIUS_PANEL,
        RAISED,
        Stroke::new(1.0, STROKE),
        StrokeKind::Inside,
    );
    let bar = Rect::from_min_size(
        rect.min + Vec2::new(0.0, 10.0),
        Vec2::new(3.0, rect.height() - 20.0),
    );
    p.rect_filled(bar, 2, kind.color());
    let ic = Rect::from_center_size(
        Pos2::new(rect.left() + 26.0, rect.center().y),
        Vec2::splat(18.0),
    );
    kind.icon()
        .image(18.0, kind.color().gamma_multiply(alpha))
        .paint_at(ui, ic);
    p.with_clip_rect(rect.shrink(4.0)).text(
        Pos2::new(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        theme::medium(theme::FONT_BODY),
        TEXT,
    );
    Icon::X
        .image(14.0, TEXT_DIM.gamma_multiply(alpha))
        .paint_at(
            ui,
            Rect::from_center_size(
                Pos2::new(rect.right() - 18.0, rect.center().y),
                Vec2::splat(14.0),
            ),
        );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Text, kind and action label of a banner.
#[must_use]
pub fn banner_content(b: &Banner) -> (Kind, &'static str, Option<&'static str>) {
    match b {
        Banner::DeviceLost => (
            Kind::Error,
            "Audio device lost — playback stopped.",
            Some("Reconnect"),
        ),
        Banner::ReadOnlyNewerVersion => (
            Kind::Warning,
            "This project was saved by a newer RizzDAW and is open read-only.",
            Some("Save a copy"),
        ),
        Banner::NullAudio => (
            Kind::Info,
            "Null audio device — no sound is output (--null-audio).",
            None,
        ),
    }
}

/// Paints a full-width banner. Returns `true` if its action was clicked.
pub fn banner(ui: &mut Ui, b: &Banner) -> bool {
    let (kind, text, action) = banner_content(b);
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Alert, true, text));
    let p = ui.painter();
    p.rect_filled(rect, 0, kind.color().gamma_multiply(0.14));
    p.hline(
        rect.x_range(),
        theme::snap(p, rect.bottom() - 0.5),
        Stroke::new(1.0, kind.color().gamma_multiply(0.5)),
    );
    let ic = Rect::from_center_size(
        Pos2::new(rect.left() + 22.0, rect.center().y),
        Vec2::splat(16.0),
    );
    kind.icon().paint(ui, ic, 16.0, kind.color());
    p.text(
        Pos2::new(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        theme::medium(theme::FONT_BODY),
        TEXT,
    );
    let mut clicked = false;
    if let Some(label) = action {
        let br = Rect::from_center_size(
            Pos2::new(rect.right() - 70.0, rect.center().y),
            Vec2::new(116.0, 24.0),
        );
        clicked = ui
            .put(
                br,
                crate::widgets::Button::new(label).min_size(Vec2::new(116.0, 24.0)),
            )
            .clicked();
    }
    clicked
}

/// A small spinner plus label ("Saving…", "Decoding 3 files…").
pub fn activity_indicator(ui: &mut Ui, label: &str) -> Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::body(theme::FONT_SMALL), TEXT_DIM);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 20.0, 18.0), Sense::hover());
    let l = label.to_owned();
    resp.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &l));
    let c = Pos2::new(rect.left() + 6.0, rect.center().y);
    let t = ui.input(|i| i.time) as f32;
    let reduce = theme::Theme::reduce_motion(ui.ctx());
    let start = if reduce { 0.0 } else { t * 6.0 };
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let a = start + i as f32 / 16.0 * 4.4;
            c + Vec2::angled(a) * 5.0
        })
        .collect();
    theme::paint_gradient_polyline(ui.painter(), &pts, 1.6, 1.0);
    ui.painter().galley(
        Pos2::new(rect.left() + 18.0, rect.center().y - g.size().y * 0.5),
        g,
        TEXT_DIM,
    );
    if !reduce {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
    resp
}

/// Paints an empty-state block centred in `rect`: icon tile, title, hint.
pub fn empty_state(ui: &mut Ui, rect: Rect, icon: Icon, title: &str, hint: &str) {
    let p = ui.painter_at(rect);
    let c = rect.center();
    let ic = Rect::from_center_size(Pos2::new(c.x, c.y - 30.0), Vec2::splat(36.0));
    p.rect(ic, 10, RAISED, Stroke::new(1.0, STROKE), StrokeKind::Inside);
    icon.paint(ui, ic, 18.0, TEXT_DIM);
    p.text(
        Pos2::new(c.x, c.y + 8.0),
        Align2::CENTER_CENTER,
        title,
        theme::semibold(theme::FONT_BODY),
        TEXT,
    );
    p.text(
        Pos2::new(c.x, c.y + 28.0),
        Align2::CENTER_CENTER,
        hint,
        theme::body(theme::FONT_SMALL),
        TEXT_DIM,
    );
}

/// Placeholder card for a device whose plugin is missing (R-UI-07). The
/// saved state is kept; the card offers to locate the plugin. Returns `true`
/// when "Locate…" is clicked.
pub fn missing_plugin_card(ui: &mut Ui, plugin_name: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(240.0, 120.0), Sense::hover());
    let label = format!("Missing plugin: {plugin_name}");
    resp.widget_info(|| WidgetInfo::labeled(Role::Group, true, &label));
    let p = ui.painter();
    p.rect_filled(rect, RADIUS_PANEL, RAISED.gamma_multiply(0.6));
    let pts = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    p.extend(egui::Shape::dashed_line(
        &pts,
        Stroke::new(1.0, WARNING.gamma_multiply(0.6)),
        5.0,
        4.0,
    ));
    let ic = Rect::from_min_size(rect.min + Vec2::new(14.0, 14.0), Vec2::splat(18.0));
    Icon::Plug.paint(ui, ic, 16.0, WARNING);
    p.text(
        Pos2::new(rect.left() + 40.0, rect.top() + 23.0),
        Align2::LEFT_CENTER,
        plugin_name,
        theme::semibold(theme::FONT_BODY),
        TEXT,
    );
    p.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 52.0),
        Align2::LEFT_CENTER,
        "Plugin not found — state is kept",
        theme::body(theme::FONT_SMALL),
        TEXT_DIM,
    );
    let br = Rect::from_min_size(
        Pos2::new(rect.left() + 14.0, rect.bottom() - 40.0),
        Vec2::new(96.0, 26.0),
    );
    ui.put(
        br,
        crate::widgets::Button::new("Locate…").min_size(br.size()),
    )
    .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_expire_and_cap_at_four() {
        let ctx = Context::default();
        let mut t = Toasts::default();
        for i in 0..6 {
            t.push(Kind::Info, format!("t{i}"));
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            t.show(
                ui.ctx(),
                Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            );
        });
        out.textures_delta.clear();
        assert_eq!(t.items().len(), 4);
        assert_eq!(t.items()[0].text, "t2");
        let raw = egui::RawInput {
            time: Some(100.0),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            t.show(
                ui.ctx(),
                Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            );
        });
        out.textures_delta.clear();
        assert!(t.items().is_empty());
    }

    #[test]
    fn banner_texts() {
        assert_eq!(banner_content(&Banner::DeviceLost).0, Kind::Error);
        assert!(
            banner_content(&Banner::ReadOnlyNewerVersion)
                .1
                .contains("read-only")
        );
    }
}
