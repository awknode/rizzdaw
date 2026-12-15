//! The arrange timeline (SPEC R-UI-01, R-UI-02, R-DOC-03, §6.3).
//!
//! Rendering is GPU-accelerated (waveforms through
//! [`crate::widgets::waveform`]) and every edit goes through
//! [`ModelAction::Edit`] with undo gestures (§3.4): one continuous drag is
//! exactly one undo entry.
//!
//! # Interactions (R-UI-01)
//!
//! - drag a clip body to move it (snaps to [`ArrangeView::grid`]; Alt
//!   disables snap while held); a single clip can be dragged across tracks;
//! - drag the left/right edges to trim;
//! - drag the top corners to fade in/out;
//! - drag the top-centre grip vertically for clip gain;
//! - `S` splits at the playhead, Ctrl+click splits at the mouse;
//! - Ctrl+drag a clip body to copy its audio range to the sampler;
//! - in the desktop app, right-click any clip or grip for clip and selection actions;
//! - right-click in the lanes to arm recording at that position (Alt bypasses snap);
//! - marquee drag selects, Shift adds; click selects, Shift-click toggles;
//! - the snap ghost previews the drop position;
//! - ruler: click seeks, drag sets the loop region;
//! - overview: click seeks, drag pans, drag a viewport edge or scroll to zoom;
//! - Ctrl+wheel or pinch zooms at the cursor, the wheel scrolls vertically,
//!   Shift+wheel horizontally, middle-drag pans with inertia;
//! - Alt+wheel or dragging a header's bottom edge resizes track height.
//!
//! # Import (R-UI-02)
//!
//! External file drops and files dragged from the browser panel emit
//! [`ModelAction::ImportFiles`]. The view cannot decode audio; the action is
//! the documented seam that `apps/rizzdaw` (T-22) wires.

mod arm;
mod comp;
mod context;
pub use context::Stretch;
use context::crossfade_toggle;
#[cfg(test)]
mod context_tests;
mod edge;
mod folders;
mod music;
mod navigation;
mod overview;
mod sections;
use edge::TrimDrag;
mod take;

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, epaint::RectShape,
};

use crate::app_shell::Intents;
use crate::app_shell::transport::samples_to_ticks;
use crate::keymap::CommandId;
use crate::model::{FileDragPayload, ModelAction, Selection, TransportCmd, UiModel};
use crate::theme::{self, ACCENT_A, ACCENT_B, BG, Icon, PANEL, STROKE, TEXT, TEXT_DIM, lerp_color};
use crate::widgets::meter::Orientation;
use crate::widgets::waveform::{WaveformBatch, WaveformClip};
use crate::widgets::{Button, StereoMeter};
use rizz_core::edit::{EditCommand, TrimEdge};
use rizz_core::{ClipId, Ticks};

const TICKS_PER_BAR: f64 = 3840.0;
/// Width of the track-header column.
pub const HEADER_WIDTH: f32 = 208.0;
/// Height of the ruler.
pub const RULER_HEIGHT: f32 = 30.0;

// Share the fixed header width; no control should obscure another hit target.
fn corner_controls(corner: Rect) -> [Rect; 6] {
    let mut left = corner.left() + 4.;
    [58., 28., 28., 24., 20., 32.].map(|width| {
        let r = Rect::from_min_size(Pos2::new(left, corner.top() + 4.), Vec2::new(width, 22.));
        left += width + 2.;
        r
    })
}
/// Clip header strip height.
const CLIP_HEADER: f32 = 16.0;
/// Width of the trim edge zones in points.
const TRIM_W: f32 = 6.0;
/// Size of the fade corner zones in points.
const FADE_W: f32 = 12.0;
/// Zoom smoothing time constant (seconds).
const ZOOM_TAU: f64 = 0.055;

/// Track height limits (R-UI-01).
pub const TRACK_HEIGHT_RANGE: (f32, f32) = (32.0, 240.0);

/// The snapping grid (R-UI-01: bar, beat or 1/16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GridStep {
    /// One bar (3840 ticks).
    Bar,
    /// One beat (960 ticks).
    #[default]
    Beat,
    /// One sixteenth note (240 ticks).
    Sixteenth,
}

impl GridStep {
    /// Grid step in ticks.
    #[must_use]
    pub const fn ticks(self) -> i64 {
        match self {
            Self::Bar => 3840,
            Self::Beat => 960,
            Self::Sixteenth => 240,
        }
    }

    /// Short label ("1/16").
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Beat => "Beat",
            Self::Sixteenth => "1/16",
        }
    }
}

/// What the pointer is currently dragging inside the lanes.
#[derive(Debug, Clone, Default)]
enum Drag {
    #[default]
    None,
    Move(MoveDrag),
    Trim(TrimDrag),
    Fade(FadeDrag),
    Gain(GainDrag),
}

#[derive(Debug, Clone)]
struct MoveDrag {
    original_lane: usize,
    /// `(clip, original start)` of every moving clip.
    clips: Vec<(ClipId, i64)>,
    primary: ClipId,
    /// Ticks from the primary clip start to the grab point.
    grab_offset: f64,
    /// Whether the primary may change lanes (single-clip drags only).
    vertical: bool,
}

#[derive(Debug, Clone, Copy)]
struct FadeDrag {
    clip: ClipId,
    fade_in_edge: bool,
}

#[derive(Debug, Clone, Copy)]
struct GainDrag {
    clip: ClipId,
    start_db: f32,
    start_y: f32,
}

/// Marquee (rubber-band) selection state.
#[derive(Debug, Clone)]
struct Marquee {
    start: Pos2,
    /// Selection to restore when the rectangle retracts to empty space.
    base: Selection,
}

/// Arrange view state: zoom, scroll, editing interaction state.
#[derive(Debug, Clone)]
pub struct ArrangeView {
    /// A scripted launch or explicit project should open directly on the lanes.
    pub skip_welcome: bool,
    /// Editable sources projected by the native host, keyed by stable clip ID.
    pub previews: std::sync::Arc<crate::model::visual::ClipPreviews>,
    /// Prefer the audio waveform even for editable musical clips.
    pub waveform_only: bool,
    /// Native arrangement navigator, persisted in the workspace layout.
    pub overview_open: bool,
    overview_drag: Option<overview::Drag>,
    /// Native recorder feedback; never creates a document track or clip.
    pub take: Option<crate::model::take::TakeView>,
    /// One-frame host request: audition a take starting at a project tick.
    pub audition: Option<(ClipId, i64)>,
    /// Host preview in progress, for the lane's Stop button.
    pub auditioning: Option<ClipId>,
    folded_takes: std::collections::HashSet<ClipId>,
    comp_drag: Option<(ClipId, f64)>,
    /// The desktop host supports arming one recording destination at a time.
    pub show_arm: bool,
    /// One-frame request to toggle the destination by stable track ID.
    pub toggle_arm: Option<rizz_core::TrackId>,
    /// Linear input peaks for the current take, including explicit level checks.
    pub input_peaks: Option<[f32; 2]>,
    last_take: Option<take::Focus>,
    reveal: bool,
    keyboard_selection: Option<Selection>,
    folder_editor: Option<folders::Editor>,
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
    sections: sections::Editor,
    /// Follow the playhead while playing.
    pub follow: bool,
    view_width: f32,
    lane_height: f32,
    /// The shell draws its modals after the lanes; egui only reports last frame's.
    pub(crate) shell_modal_open: bool,
    /// Snap-to-grid enabled (Alt disables it while held).
    pub snap: bool,
    /// Create equal-power transitions when moving or trimming audio onto audio.
    pub auto_crossfade: bool,
    /// The snapping grid.
    pub grid: GridStep,
    drag: Drag,
    marquee: Option<Marquee>,
    /// One-frame candidate. Only the host document can distinguish synth
    /// clips from ordinary audio sharing the same backing media.
    pub(crate) clicked_clip: Option<ClipId>,
    /// One-frame request to arm recording at a fixed position in the desktop app.
    pub record_here: Option<crate::model::take::TakeTarget>,
    /// One-frame request to render a new backing file for an audio clip.
    pub stretch: Option<Stretch>,
    /// Snap ghost: `(start ticks, lane)` of the primary dragged clip.
    ghost: Option<(i64, usize)>,
}

impl Default for ArrangeView {
    fn default() -> Self {
        let z = (0.05f64).ln();
        Self {
            previews: Default::default(),
            waveform_only: false,
            skip_welcome: false,
            overview_open: true,
            overview_drag: None,
            take: None,
            audition: None,
            auditioning: None,
            folded_takes: Default::default(),
            comp_drag: None,
            show_arm: false,
            toggle_arm: None,
            input_peaks: None,
            last_take: None,
            reveal: false,
            keyboard_selection: None,
            folder_editor: None,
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
            sections: Default::default(),
            follow: true,
            view_width: 1000.0,
            lane_height: 0.,
            shell_modal_open: false,
            snap: true,
            auto_crossfade: false,
            grid: GridStep::default(),
            drag: Drag::None,
            marquee: None,
            clicked_clip: None,
            record_here: None,
            stretch: None,
            ghost: None,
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
        let end = overview::fit_span(end_ticks);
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
            CommandId::ToggleAutoCrossfade => self.auto_crossfade = !self.auto_crossfade,
            _ => return false,
        }
        true
    }

    /// Translates a keyboard edit command into model actions, or returns
    /// `None` if the command is not arrange-specific (the caller then
    /// forwards it to the model as-is). Nudging moves the selection by one
    /// grid step (R-UI-08); vertical nudges move clips to the adjacent track.
    /// Every multi-edit command is wrapped in one undo gesture. A blocked
    /// nudge is handled but produces no actions.
    #[must_use]
    pub fn command_actions(&self, id: CommandId, model: &dyn UiModel) -> Option<Vec<ModelAction>> {
        self.checked_command_actions(id, model)
            .unwrap_or_else(|_| Some(Vec::new()))
    }

    /// Like `command_actions`, with a user-facing reason for rejected nudges.
    pub(crate) fn checked_command_actions(
        &self,
        id: CommandId,
        model: &dyn UiModel,
    ) -> Result<Option<Vec<ModelAction>>, &'static str> {
        if id == CommandId::Crossfade {
            let clips = model.selection().clips;
            let enabled = crossfade_toggle(model.doc(), &clips)
                .ok_or("Partially overlap two audio clips on one track and select either one.")?;
            return Ok(Some(vec![ModelAction::Crossfade { clips, enabled }]));
        }
        let (dx, dy, label) = match id {
            CommandId::NudgeLeft => (-self.grid.ticks(), 0, "Nudge Clip"),
            CommandId::NudgeRight => (self.grid.ticks(), 0, "Nudge Clip"),
            CommandId::NudgeUp => (0, -1, "Move Clip"),
            CommandId::NudgeDown => (0, 1, "Move Clip"),
            _ if crate::keymap::spec(id).group == crate::keymap::Group::Navigate => {
                return navigation::destination(id, model);
            }
            _ => return Ok(None),
        };
        let sel = model.selection();
        if sel.is_empty() {
            return Err("Select clips before nudging.");
        }
        let doc = model.doc();
        // Build the complete gesture before dispatch: a blocked clip must
        // never leave the rest of the group moving on its own.
        let mut actions = Vec::with_capacity(sel.clips.len() + 2);
        let rows = folders::Rows::new(doc);
        actions.push(ModelAction::BeginGesture(label.to_owned()));
        for &clip in &sel.clips {
            let (ti, ci) = doc
                .find_clip(clip)
                .ok_or("Selection changed. Reselect clips.")?;
            let to_track = if dy == 0 {
                let c = &doc.tracks[ti].clips[ci];
                if c.start < -dx {
                    return Err("Nudge would cross the project start.");
                }
                if c.start
                    .checked_add(dx)
                    .and_then(|s| s.checked_add(c.length))
                    .is_none()
                {
                    return Err("Nudge would exceed the timeline.");
                }
                None
            } else {
                let dest = rows.adjacent(ti, dy).and_then(|i| doc.tracks.get(i));
                let Some(track) = dest else {
                    return Err(if dy < 0 {
                        "Selection reaches the first track."
                    } else {
                        "Selection reaches the last track."
                    });
                };
                Some(track.id)
            };
            actions.push(ModelAction::Edit(EditCommand::MoveClip {
                clip,
                dx: Ticks(dx),
                to_track,
            }));
        }
        if self.auto_crossfade {
            actions.push(ModelAction::Crossfade {
                clips: sel.clips,
                enabled: true,
            });
        }
        actions.push(ModelAction::EndGesture);
        Ok(Some(actions))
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

    /// Snap `t` to the configured grid if snapping is on and Alt is not held.
    fn snap_tick(&self, t: f64, snap_off: bool) -> f64 {
        if self.snap && !snap_off {
            let g = self.grid.ticks() as f64;
            (t / g).round() * g
        } else {
            t.round()
        }
    }

    /// Draws the arrange area into `rect`.
    pub fn show(&mut self, ui: &mut Ui, rect: Rect, model: &dyn UiModel, intents: &mut Intents) {
        self.show_workspace(ui, rect, model, intents, false);
    }

    pub(crate) fn show_workspace(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        model: &dyn UiModel,
        intents: &mut Intents,
        native: bool,
    ) {
        self.clicked_clip = None;
        self.audition = None;
        self.record_here = None;
        self.stretch = None;
        let doc = model.doc();
        let status = model.engine();
        let rate = status.sample_rate.max(1);
        let limits = zoom_limits(doc.tempo_bpm, rate);
        let id = ui.scope_id().with("arrange");
        let clip_rect = ui.clip_rect();
        let (rect, footer) =
            overview::layout(rect, native && self.overview_open && !doc.tracks.is_empty());

        let ruler = Rect::from_min_max(
            Pos2::new(rect.left() + HEADER_WIDTH, rect.top()),
            Pos2::new(rect.right(), rect.top() + RULER_HEIGHT),
        );
        let cue_rows = sections::Rows::new(doc, native, rect.bottom() - ruler.bottom());
        let lanes = Rect::from_min_max(
            Pos2::new(ruler.left(), ruler.bottom() + cue_rows.height()),
            rect.max,
        );
        let headers = Rect::from_min_max(
            Pos2::new(rect.left(), lanes.top()),
            Pos2::new(lanes.left(), rect.bottom()),
        );
        let rows = folders::Rows::new(doc).with_passes(doc, &self.folded_takes);
        let take =
            take::Focus::resolve(self.take.as_ref().filter(|_| native), doc).map(|mut focus| {
                focus.index = rows.take_row(focus.index);
                focus
            });
        let shrunk = lanes.width() < self.view_width || lanes.height() < self.lane_height;
        self.view_width = lanes.width();
        if !self.fitted && lanes.width() > 50.0 {
            self.zoom_to_fit(doc.end_ticks() as f64, lanes.width());
            self.zoom_log = self.zoom_target;
            self.scroll_x = self.scroll_x_target;
            self.fitted = true;
        }

        // ---- Input -------------------------------------------------------
        let lanes_resp = ui.interact(lanes, id.with("lanes"), Sense::click_and_drag());
        let menu_id = lanes_resp.id.with("clip_menu");
        let menu_open = egui::Popup::is_id_open(ui.ctx(), menu_id);
        let mut menu_trigger = None;
        let primary_drag =
            |r: &egui::Response| !menu_open && r.drag_started_by(egui::PointerButton::Primary);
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
        if hovered && ui.is_enabled() {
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
        if status.playing && self.follow && self.anchor.is_none() && !take.is_some_and(|t| t.live) {
            let view_ticks = f64::from(lanes.width()) / self.target_px_per_tick();
            if play_ticks > self.scroll_x_target + view_ticks * 0.92
                || play_ticks < self.scroll_x_target
            {
                self.scroll_x_target = play_ticks - view_ticks * 0.08;
            }
        }

        // Clamp scroll.
        let extra_row = take.is_some_and(|t| t.target.track.is_none());
        let content_h = (rows.0.len() + usize::from(extra_row)) as f32 * self.track_height;
        let max_y = (content_h - lanes.height() + 48.0).max(0.0);
        // Opening or enlarging Studio can cover the very row that opened it.
        // Reveal it once on shrink; don't fight subsequent manual scrolling.
        if native
            && take.is_none()
            && lanes.height() < self.lane_height
            && lanes.height() > 0.
            && let [id] = model.selection().clips.as_slice()
            && let Some((index, _)) = doc.find_clip(*id)
            && let Some(index) = rows.row(index)
        {
            let top = index as f32 * self.track_height;
            let spare = (lanes.height() - self.track_height).max(0.);
            self.scroll_y_target = self.scroll_y_target.clamp(top - spare, top);
            self.scroll_y = self.scroll_y_target;
            self.fling.y = 0.;
        }
        self.lane_height = lanes.height();
        self.scroll_y_target = self.scroll_y_target.clamp(0.0, max_y);
        let end = (doc.end_ticks() as f64)
            .max(take.map_or(0., |t| t.tail))
            .max(16.0 * TICKS_PER_BAR)
            + 8.0 * TICKS_PER_BAR;
        let view_ticks = f64::from(lanes.width()) / self.target_px_per_tick();
        self.scroll_x_target = self
            .scroll_x_target
            .clamp(-TICKS_PER_BAR * 0.25, (end - view_ticks * 0.5).max(0.0));

        self.step(dt, theme::Theme::reduce_motion(ui.ctx()), limits);
        self.reveal_selection(ui, model, lanes, &rows);
        self.reveal_take(take, lanes, shrunk);
        if let Some(footer) = footer {
            self.overview(ui, footer, model, intents, play_ticks, limits);
            // Clips and row handles in partially visible lanes must not receive
            // pointer events through the navigator (including its margins).
            ui.set_clip_rect(clip_rect.intersect(rect));
        } else {
            self.overview_drag = None;
        }
        if self.is_animating() {
            ui.ctx().request_repaint();
        }

        let ppt = self.px_per_tick();
        // Copy the view scalars so the geometry closures do not borrow `self`.
        let (scroll_x, scroll_y, track_height) = (self.scroll_x, self.scroll_y, self.track_height);
        let x_of = |t: f64| lanes.left() + ((t - scroll_x) * ppt) as f32;
        let tick_at = |x: f32| scroll_x + f64::from(x - lanes.left()) / ppt;
        let lane_y = |i: usize| lanes.top() + i as f32 * track_height - scroll_y;
        let lane_at = |y: f32| f64::from((y - lanes.top() + scroll_y) / track_height).floor();
        let track_at = |y: f32| rows.track(lane_at(y) as usize).map(|i| doc.tracks[i].id);

        // ---- Ruler ---------------------------------------------------------
        let ruler_resp = ui.interact(ruler, id.with("ruler"), Sense::click_and_drag());
        if ruler_resp.clicked()
            && let Some(p) = ruler_resp.interact_pointer_pos()
        {
            let t = self.snap_tick(tick_at(p.x).max(0.0), mods.alt);
            intents.action(ModelAction::Transport(TransportCmd::Seek(
                rizz_core::Ticks(t as i64),
            )));
        }
        if ruler_resp.drag_started()
            && let Some(p) = ui
                .input(|inp| inp.pointer.press_origin())
                .or_else(|| ruler_resp.interact_pointer_pos())
        {
            self.loop_drag = Some(self.snap_tick(tick_at(p.x).max(0.0), mods.alt));
            intents.action(ModelAction::BeginGesture("Set Loop".to_owned()));
        }
        if let (Some(a), Some(p)) = (self.loop_drag, ruler_resp.interact_pointer_pos())
            && ruler_resp.dragged()
        {
            let b = self.snap_tick(tick_at(p.x).max(0.0), mods.alt);
            if (b - a).abs() >= 1.0 {
                let (s, e) = if a < b { (a, b) } else { (b, a) };
                intents.action(ModelAction::Edit(EditCommand::SetLoop {
                    range: Some((rizz_core::Ticks(s as i64), rizz_core::Ticks(e as i64))),
                    enabled: true,
                }));
            }
        }
        if ruler_resp.drag_stopped() {
            self.loop_drag = None;
            intents.action(ModelAction::EndGesture);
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
        let [_, folder, overview, crossfade, snap, grid] = corner_controls(corner);
        p.rect_filled(corner, 0, PANEL);
        if native {
            let at = ruler_resp
                .interact_pointer_pos()
                .filter(|_| ruler_resp.secondary_clicked())
                .map(|p| self.snap_tick(tick_at(p.x).max(0.), mods.alt) as i64);
            self.section_controls(ui, corner, cue_rows, doc, intents, at, play_ticks, &x_of);
            self.folder_controls(ui, folder, model, intents);
            self.overview_toggle(ui, overview, intents);
        } else {
            p.text(
                Pos2::new(corner.left() + 14.0, corner.center().y),
                Align2::LEFT_CENTER,
                format!("TRACKS  {}", doc.tracks.len()),
                theme::semibold(theme::FONT_SMALL),
                TEXT_DIM,
            );
        }
        let p = ui.painter();
        if native {
            let r = crossfade;
            let response = ui.interact(r, id.with("auto_crossfade"), Sense::click());
            if response.clicked() {
                self.auto_crossfade = !self.auto_crossfade;
            }
            let on = self.auto_crossfade;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Switch, true, on, "Automatic crossfades")
            });
            p.rect(
                r,
                4,
                if on {
                    ACCENT_A
                } else if response.hovered() {
                    STROKE
                } else {
                    BG
                },
                Stroke::new(1., STROKE),
                StrokeKind::Inside,
            );
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                "XF",
                theme::semibold(11.),
                TEXT,
            );
            response.on_hover_text("Automatic crossfades · Move or trim two audio clips into a partial overlap on one track to blend them. Otherwise the later clip wins. Right-click either clip to add or remove a transition.");
        }
        let grid_rect = if native {
            grid
        } else {
            Rect::from_center_size(
                Pos2::new(corner.right() - 30.0, corner.center().y),
                Vec2::new(44.0, 20.0),
            )
        };
        let grid_resp = ui.interact(grid_rect, id.with("grid"), Sense::click());
        grid_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Snap grid setting")
        });
        if grid_resp.clicked() {
            self.grid = match self.grid {
                GridStep::Bar => GridStep::Beat,
                GridStep::Beat => GridStep::Sixteenth,
                GridStep::Sixteenth => GridStep::Bar,
            };
        }
        let ghov = grid_resp.hovered();
        p.rect(
            grid_rect,
            4,
            if self.snap {
                lerp_color(BG, ACCENT_A, if ghov { 0.35 } else { 0.22 })
            } else {
                PANEL
            },
            Stroke::new(1.0, STROKE),
            StrokeKind::Inside,
        );
        p.text(
            grid_rect.center(),
            Align2::CENTER_CENTER,
            if self.snap { self.grid.label() } else { "off" },
            theme::mono(9.5),
            if self.snap { TEXT } else { TEXT_DIM },
        );
        // Snap toggle next to it.
        let snap_rect = if native {
            snap
        } else {
            Rect::from_center_size(
                Pos2::new(corner.right() - 66.0, corner.center().y),
                Vec2::new(26.0, 20.0),
            )
        };
        let snap_resp = ui.interact(snap_rect, id.with("snap"), Sense::click());
        snap_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, "Toggle snap to grid")
        });
        if snap_resp.clicked() {
            self.snap = !self.snap;
        }
        Icon::Magnet.paint(
            ui,
            snap_rect.shrink(4.0),
            12.0,
            if self.snap { ACCENT_A } else { TEXT_DIM },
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
        if !native && doc.tracks.is_empty() {
            self.empty_state(ui, lanes);
        }
        let first_track = (self.scroll_y / self.track_height).floor().max(0.0) as usize;
        let visible_tracks =
            ((lanes.height() / self.track_height).ceil() as usize + 2).min(rows.0.len());
        let track_range = first_track..(first_track + visible_tracks).min(rows.0.len());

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
        let sel = model.selection();
        let atlas = model.peaks();
        let mut batch = WaveformBatch::new(id.value(), atlas.clone());
        let mut clip_shapes = Vec::with_capacity(512);
        let mut text_jobs = Vec::new();
        let previews = self.previews.clone();
        let secs_per_tick = 60.0 / (doc.tempo_bpm * 960.0);
        let mut drag_started = false;
        let mut keyboard_clip = None;
        // Scrolled-off handles must not steal clicks from the ruler, cues or headers.
        let lane_clip = ui.clip_rect();
        ui.set_clip_rect(lane_clip.intersect(lanes));
        let comp = comp::Canvas {
            lanes,
            x_of: &x_of,
            tick_at: &tick_at,
            atlas: &atlas,
            samples_scale: secs_per_tick / ppt,
        };
        for i in track_range.clone() {
            let row = Rect::from_x_y_ranges(lanes.x_range(), lane_y(i) + 2.0..=lane_y(i + 1) - 3.0);
            let track_index = match &rows.0[i] {
                folders::Row::Pass(index, stack, pass) => {
                    self.take_lane(
                        ui,
                        row,
                        &doc.tracks[*index],
                        stack,
                        *pass,
                        &comp,
                        &mut batch,
                        intents,
                    );
                    continue;
                }
                folders::Row::Track(index) => *index,
                folders::Row::Group(_, members) => {
                    let row = Rect::from_x_y_ranges(lanes.x_range(), lane_y(i)..=lane_y(i + 1));
                    folders::summary(&lp, row, doc, members, &x_of);
                    continue;
                }
            };
            let track = &doc.tracks[track_index];
            let y0 = lane_y(i) + 2.0;
            let y1 = lane_y(i + 1) - 3.0;
            let alpha = if track.mute { 0.45 } else { 1.0 };
            let mut stacks = track.comps.iter().peekable();
            for (ci, clip) in track.clips.iter().enumerate() {
                if let Some(stack) = stacks.peek()
                    && ci >= stack.sources.start
                {
                    if ci == stack.sources.start {
                        self.comp_summary(ui, row, track, stack, &comp, &mut batch);
                    }
                    if ci + 1 == stack.overlays.end {
                        stacks.next();
                    }
                    continue;
                }
                let x0 = x_of(clip.start as f64);
                let x1 = x_of(clip.end() as f64);
                if x1 < lanes.left() - 2.0 || x0 > lanes.right() + 2.0 {
                    continue;
                }
                let color = clip.color.unwrap_or(track.color);
                let body = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1.max(x0 + 1.0), y1));
                let source = if native && clip.media.is_some_and(|m| m < atlas.media.len()) {
                    previews.get(&clip.id)
                } else {
                    None
                };
                let preview = source.filter(|_| !self.waveform_only);

                // --- Interaction zones (before painting; z-order within the
                // clip is registration order, so specific zones come last).
                let clip_key = |zone: &str| id.with(("clip", clip.id.as_uuid(), zone));
                let body_resp = ui.interact(body, clip_key("body"), Sense::click_and_drag());
                let selected = sel.contains(clip.id);
                if selected && self.keyboard_selection.is_some() {
                    keyboard_clip = Some(body);
                }
                body_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Canvas,
                        true,
                        format!("clip {}", clip.name),
                    )
                });
                ui.ctx().accesskit_node_builder(body_resp.id, |n| {
                    n.set_selected(selected);
                    if let Some(p) = source {
                        n.set_description(music::description(&p.music));
                    }
                });
                let grip = (body.width() * 0.25).min(if native { 9. } else { TRIM_W });
                let trim_l_rect =
                    Rect::from_min_max(body.min, Pos2::new(body.left() + grip, body.bottom()));
                let trim_r_rect =
                    Rect::from_min_max(Pos2::new(body.right() - grip, body.top()), body.max);
                let trim_l = ui.interact(trim_l_rect, clip_key("trim_l"), Sense::click_and_drag());
                let trim_r = ui.interact(trim_r_rect, clip_key("trim_r"), Sense::click_and_drag());
                if native && source.is_none() {
                    trim_l
                        .clone()
                        .on_hover_text("Drag to trim the start · Alt bypasses snap");
                    trim_r.clone().on_hover_text(
                        "Drag to trim the end · Shift-drag to repeat · Alt bypasses snap",
                    );
                }
                let fade_in_rect = Rect::from_min_max(
                    body.min,
                    Pos2::new(
                        (body.left() + FADE_W).min(body.right()),
                        (body.top() + FADE_W).min(body.bottom()),
                    ),
                );
                let fade_out_rect = Rect::from_min_max(
                    Pos2::new((body.right() - FADE_W).max(body.left()), body.top()),
                    Pos2::new(body.right(), (body.top() + FADE_W).min(body.bottom())),
                );
                let fade_in_r =
                    ui.interact(fade_in_rect, clip_key("fade_in"), Sense::click_and_drag());
                let fade_out_r =
                    ui.interact(fade_out_rect, clip_key("fade_out"), Sense::click_and_drag());
                let grip_rect = Rect::from_center_size(
                    Pos2::new(body.center().x, body.top() + 6.0),
                    Vec2::new(22.0, 10.0),
                );
                let gain_r = ui.interact(
                    grip_rect.intersect(body),
                    clip_key("gain"),
                    Sense::click_and_drag(),
                );
                if native
                    && let Some(hit) = [
                        &body_resp,
                        &gain_r,
                        &trim_l,
                        &trim_r,
                        &fade_in_r,
                        &fade_out_r,
                    ]
                    .into_iter()
                    .find(|r| r.secondary_clicked())
                    && ui.rect_contains_pointer(body.intersect(lanes))
                {
                    menu_trigger = Some((Some(clip.id), hit.clone()));
                }

                if let Some(p) = source {
                    music::hover(
                        &clip.name,
                        &p.music,
                        [
                            (&body_resp, "move"),
                            (&gain_r, "adjust gain"),
                            (&trim_l, "trim start"),
                            (&trim_r, "trim end · Shift-drag to repeat"),
                            (&fade_in_r, "fade in"),
                            (&fade_out_r, "fade out"),
                        ],
                    );
                }

                for (r, cursor) in [
                    (&trim_l, CursorIcon::ResizeHorizontal),
                    (&trim_r, CursorIcon::ResizeHorizontal),
                    (&fade_in_r, CursorIcon::ResizeHorizontal),
                    (&fade_out_r, CursorIcon::ResizeHorizontal),
                    (&gain_r, CursorIcon::ResizeVertical),
                ] {
                    if r.hovered() {
                        ui.ctx().set_cursor_icon(cursor);
                    }
                }

                // --- Drag starts.
                if native && primary_drag(&body_resp) && mods.ctrl {
                    body_resp.dnd_set_drag_payload(clip.id);
                    drag_started = true;
                } else if primary_drag(&body_resp)
                    && let Some(pos) = ui
                        .input(|inp| inp.pointer.press_origin())
                        .or_else(|| body_resp.interact_pointer_pos())
                {
                    let cur = model.selection();
                    let in_sel = cur.contains(clip.id);
                    if !in_sel {
                        let mut clips = if mods.shift {
                            cur.clips.clone()
                        } else {
                            Vec::new()
                        };
                        clips.push(clip.id);
                        intents.action(ModelAction::Select(Selection {
                            clips,
                            track: Some(track.id),
                        }));
                    } else if cur.track != Some(track.id) {
                        let mut s2 = cur.clone();
                        s2.track = Some(track.id);
                        intents.action(ModelAction::Select(s2));
                    }
                    let moving: Vec<(ClipId, i64)> = if in_sel && cur.clips.len() > 1 {
                        cur.clips
                            .iter()
                            .filter_map(|cid| {
                                doc.find_clip(*cid)
                                    .map(|(ti, ci)| (*cid, doc.tracks[ti].clips[ci].start))
                            })
                            .collect()
                    } else {
                        vec![(clip.id, clip.start)]
                    };
                    self.drag = Drag::Move(MoveDrag {
                        original_lane: track_index,
                        clips: moving,
                        primary: clip.id,
                        grab_offset: tick_at(pos.x) - clip.start as f64,
                        vertical: !(in_sel && cur.clips.len() > 1),
                    });
                    intents.action(ModelAction::BeginGesture("Move Clip".to_owned()));
                    drag_started = true;
                }
                if (primary_drag(&trim_l) || primary_drag(&trim_r))
                    && let Some(pos) = ui.input(|inp| inp.pointer.press_origin())
                {
                    let edge = if trim_l.drag_started() {
                        TrimEdge::Start
                    } else {
                        TrimEdge::End
                    };
                    self.drag = Drag::Trim(TrimDrag::new(clip, edge, tick_at(pos.x), mods.shift));
                    drag_started = true;
                }
                if (primary_drag(&fade_in_r) || primary_drag(&fade_out_r)) && !drag_started {
                    self.drag = Drag::Fade(FadeDrag {
                        clip: clip.id,
                        fade_in_edge: fade_in_r.drag_started(),
                    });
                    intents.action(ModelAction::BeginGesture("Clip Fade".to_owned()));
                    drag_started = true;
                }
                if primary_drag(&gain_r)
                    && !drag_started
                    && let Some(pos) = ui
                        .input(|inp| inp.pointer.press_origin())
                        .or_else(|| gain_r.interact_pointer_pos())
                {
                    self.drag = Drag::Gain(GainDrag {
                        clip: clip.id,
                        start_db: clip.gain_db,
                        start_y: pos.y,
                    });
                    intents.action(ModelAction::BeginGesture("Clip Gain".to_owned()));
                    drag_started = true;
                }

                // --- Clicks: select / split.
                // The gain, fade and trim grips sit above the clip body. A
                // stationary primary click there should still open the clip.
                let grip_click = native
                    && mods.is_none()
                    && [&gain_r, &trim_l, &trim_r, &fade_in_r, &fade_out_r]
                        .iter()
                        .any(|r| r.clicked());
                if !menu_open && (body_resp.clicked() || grip_click) {
                    if mods.ctrl {
                        // Ctrl+click splits at the mouse (R-UI-01).
                        if let Some(pos) = body_resp.interact_pointer_pos() {
                            let t = tick_at(pos.x).round() as i64;
                            if t > clip.start && t < clip.end() {
                                intents.action(ModelAction::Edit(EditCommand::split(
                                    clip.id,
                                    Ticks(t),
                                )));
                            }
                        }
                    } else if mods.shift {
                        let mut s2 = sel.clone();
                        if let Some(at) = s2.clips.iter().position(|c| *c == clip.id) {
                            s2.clips.remove(at);
                        } else {
                            s2.clips.push(clip.id);
                        }
                        s2.track = Some(track.id);
                        intents.action(ModelAction::Select(s2));
                    } else {
                        intents.action(ModelAction::Select(Selection::single(clip.id, track.id)));
                        if native && mods.is_none() {
                            self.clicked_clip = Some(clip.id);
                        }
                    }
                }

                // --- Painting.
                let fill = lerp_color(BG, color, 0.16).gamma_multiply(alpha);
                let stroke = if selected {
                    Stroke::new(1.5, lerp_color(color, Color32::WHITE, 0.55))
                } else {
                    Stroke::new(1.0, lerp_color(BG, color, 0.55).gamma_multiply(alpha))
                };
                clip_shapes.push(Shape::Rect(RectShape::new(
                    body,
                    4,
                    fill,
                    stroke,
                    StrokeKind::Inside,
                )));
                if selected {
                    clip_shapes.push(Shape::Rect(RectShape::filled(
                        body,
                        4,
                        Color32::from_white_alpha(10),
                    )));
                }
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
                        lerp_color(BG, color, if native { 0.24 } else { 0.38 })
                            .gamma_multiply(alpha),
                    )));
                    if body.width() > 36.0 || preview.is_some() {
                        text_jobs.push((
                            head,
                            clip.name.clone(),
                            alpha,
                            clip.media.is_none(),
                            preview,
                        ));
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
                    Some(_) if let Some(p) = preview => {
                        music::paint(
                            &mut clip_shapes,
                            p,
                            music::Canvas {
                                wave,
                                viewport: lanes,
                                start: x0,
                                length: clip.length,
                                ppt,
                                color,
                                alpha,
                            },
                        );
                    }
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

                // Fades: diagonal lines plus a darkened wedge (R-UI-01).
                if wave.height() > 4.0 {
                    let wpp = ppt; // ticks per point conversion below
                    let fi_px = (clip.fade_in as f64 * wpp) as f32;
                    let fo_px = (clip.fade_out as f64 * wpp) as f32;
                    let fade_stroke = Stroke::new(1.0, Color32::from_white_alpha(140));
                    if fi_px > 1.0 {
                        let x = (wave.left() + fi_px).min(wave.right());
                        clip_shapes.push(Shape::line_segment(
                            [
                                Pos2::new(wave.left(), wave.bottom()),
                                Pos2::new(x, wave.top()),
                            ],
                            fade_stroke,
                        ));
                        clip_shapes.push(Shape::convex_polygon(
                            vec![
                                Pos2::new(wave.left(), wave.top()),
                                Pos2::new(x, wave.top()),
                                Pos2::new(wave.left(), wave.bottom()),
                            ],
                            Color32::from_black_alpha(30),
                            Stroke::NONE,
                        ));
                        // Fade-in corner handle dot.
                        clip_shapes.push(Shape::circle_filled(
                            Pos2::new(body.left() + 5.0, body.top() + 5.0),
                            2.5,
                            Color32::from_white_alpha(120),
                        ));
                    }
                    if fo_px > 1.0 {
                        let x = (wave.right() - fo_px).max(wave.left());
                        clip_shapes.push(Shape::line_segment(
                            [
                                Pos2::new(x, wave.top()),
                                Pos2::new(wave.right(), wave.bottom()),
                            ],
                            fade_stroke,
                        ));
                        clip_shapes.push(Shape::convex_polygon(
                            vec![
                                Pos2::new(x, wave.top()),
                                Pos2::new(wave.right(), wave.top()),
                                Pos2::new(wave.right(), wave.bottom()),
                            ],
                            Color32::from_black_alpha(30),
                            Stroke::NONE,
                        ));
                        clip_shapes.push(Shape::circle_filled(
                            Pos2::new(body.right() - 5.0, body.top() + 5.0),
                            2.5,
                            Color32::from_white_alpha(120),
                        ));
                    }
                    // Clip gain line (R-UI-01).
                    if clip.gain_db != 0.0 {
                        let gy = (wave.center().y - clip.gain_db * 1.5)
                            .clamp(wave.top() + 1.0, wave.bottom() - 1.0);
                        clip_shapes.push(Shape::line_segment(
                            [Pos2::new(wave.left(), gy), Pos2::new(wave.right(), gy)],
                            Stroke::new(1.0, Color32::from_white_alpha(90)),
                        ));
                    }
                }
                // Gain grip pill at the top centre.
                if native
                    && (selected || trim_l.hovered() || trim_r.hovered())
                    && body.width() >= 20.
                {
                    for (x, r) in [(body.left() + 3., &trim_l), (body.right() - 3., &trim_r)] {
                        let center = Pos2::new(x, body.center().y + 4.);
                        clip_shapes.push(Shape::Rect(RectShape::filled(
                            Rect::from_center_size(center, Vec2::new(3., 14.)),
                            2,
                            if r.hovered() {
                                theme::signal::AQUA
                            } else {
                                Color32::from_white_alpha(135)
                            },
                        )));
                    }
                }
                if show_header && body.width() > 60.0 {
                    clip_shapes.push(Shape::Rect(RectShape::filled(
                        Rect::from_center_size(
                            Pos2::new(body.center().x, body.top() + 5.0),
                            Vec2::new(14.0, 4.0),
                        ),
                        2,
                        Color32::from_white_alpha(if gain_r.hovered() { 160 } else { 70 }),
                    )));
                }
                if body_resp.has_focus() {
                    theme::paint_focus_ring(&lp, body, 4);
                }
            }
        }
        ui.set_clip_rect(lane_clip);
        lp.extend(clip_shapes);
        batch.paint(&lp);
        // Paint above both waveforms, even if the outgoing clip is obscured.
        for i in track_range.clone() {
            let Some(index) = rows.track(i) else { continue };
            for (_, a, b) in doc.tracks[index].crossings() {
                if b.crossfade_from != Some(a.id) {
                    continue;
                }
                let area = Rect::from_min_max(
                    Pos2::new(x_of(b.start as f64), lane_y(i) + CLIP_HEADER + 3.),
                    Pos2::new(x_of(a.end() as f64), lane_y(i + 1) - 4.),
                );
                if !lanes.intersects(area) {
                    continue;
                }
                lp.rect_filled(area, 0, BG.gamma_multiply(0.55));
                let stroke = Stroke::new(1.5, theme::signal::AQUA);
                lp.line_segment([area.left_top(), area.right_bottom()], stroke);
                lp.line_segment([area.left_bottom(), area.right_top()], stroke);
            }
        }
        for (head, name, alpha, missing, preview) in text_jobs {
            let tp = lp.with_clip_rect(head.shrink2(Vec2::new(6.0, 0.0)).intersect(lanes));
            let label = if missing {
                format!("{name} — media missing")
            } else {
                name
            };
            // Sticky name: stays visible when the clip starts off-screen.
            if native {
                let mut title = title_slot(head, lanes);
                if let Some(p) = preview {
                    music::badge(&tp, &p.music, head, lanes, &mut title, alpha);
                }
                if let Some(slot) = title {
                    let galley = clip_title(&tp, label, slot.width(), 11., TEXT);
                    tp.with_clip_rect(slot).galley(
                        Pos2::new(slot.left(), head.center().y - galley.size().y * 0.5),
                        galley,
                        TEXT,
                    );
                }
                continue;
            }
            let x = head.left().max(lanes.left()) + 6.0;
            let color = TEXT.gamma_multiply(alpha);
            let room = head.right().min(lanes.right()) - x - 6.;
            if room > 0. {
                let galley = clip_title(&tp, label, room, 10.5, color);
                tp.galley(
                    Pos2::new(x, head.center().y - galley.size().y * 0.5),
                    galley,
                    color,
                );
            }
        }

        if native && lanes_resp.secondary_clicked() && ui.rect_contains_pointer(lanes) {
            menu_trigger.get_or_insert_with(|| (None, lanes_resp.clone()));
        }
        if menu_open || menu_trigger.is_some() {
            let trigger = menu_trigger.and_then(|(clip, hit)| {
                let pos = hit.interact_pointer_pos().filter(|p| lanes.contains(*p))?;
                let at = self.snap_tick(tick_at(pos.x).max(0.), mods.alt) as i64;
                let track = track_at(pos.y);
                Some(context::Trigger {
                    clip,
                    hit,
                    take: crate::model::take::TakeTarget { track, at },
                })
            });
            self.clip_menu(
                ui,
                trigger,
                &lanes_resp,
                model,
                intents,
                play_ticks.round() as i64,
            );
        }

        // ---- Active clip drags ---------------------------------------------
        self.update_drag(
            ui, model, intents, &rows, lanes, &x_of, &tick_at, &lane_at, mods.alt,
        );

        // ---- Marquee ---------------------------------------------------------
        if primary_drag(&lanes_resp)
            && !drag_started
            && matches!(self.drag, Drag::None)
            && let Some(pos) = ui
                .input(|inp| inp.pointer.press_origin())
                .or_else(|| lanes_resp.interact_pointer_pos())
        {
            let track = sel.track.or_else(|| track_at(pos.y));
            let clips = if mods.shift {
                sel.clips.clone()
            } else {
                Vec::new()
            };
            self.marquee = Some(Marquee {
                start: pos,
                base: Selection { clips, track },
            });
        }
        if let Some(mq) = &self.marquee {
            let released = lanes_resp.drag_stopped_by(egui::PointerButton::Primary);
            if (released || lanes_resp.dragged_by(egui::PointerButton::Primary))
                && let Some(pos) = lanes_resp.interact_pointer_pos()
            {
                let rect = Rect::from_two_pos(mq.start, pos);
                let mut clips = mq.base.clips.clone();
                if rect.width() > 2.0 || rect.height() > 2.0 {
                    for (ti, row) in rows.0.iter().enumerate() {
                        let folders::Row::Track(index) = row else {
                            continue;
                        };
                        let t = &doc.tracks[*index];
                        let lane = Rect::from_min_max(
                            Pos2::new(lanes.left(), lane_y(ti)),
                            Pos2::new(lanes.right(), lane_y(ti + 1)),
                        );
                        if lane.bottom() < rect.top() || lane.top() > rect.bottom() {
                            continue;
                        }
                        for c in &t.clips {
                            let cr = Rect::from_min_max(
                                Pos2::new(x_of(c.start as f64), lane_y(ti)),
                                Pos2::new(x_of(c.end() as f64), lane_y(ti + 1)),
                            );
                            if cr.intersects(rect) && !mq.base.contains(c.id) {
                                clips.push(c.id);
                            }
                        }
                    }
                }
                let track = mq.base.track;
                if clips != sel.clips || track != sel.track {
                    intents.action(ModelAction::Select(Selection { clips, track }));
                }
                let mp = ui.painter();
                mp.rect(
                    rect,
                    2,
                    ACCENT_A.gamma_multiply(0.08),
                    Stroke::new(1.0, ACCENT_A.gamma_multiply(0.7)),
                    StrokeKind::Inside,
                );
            }
            if released {
                self.marquee = None;
            }
        }
        // Click on empty space clears the clip selection (and selects the track).
        if !menu_open
            && lanes_resp.clicked()
            && self.marquee.is_none()
            && let Some(pos) = lanes_resp.interact_pointer_pos()
            && !(extra_row && lane_at(pos.y) == rows.0.len() as f64)
        {
            let track = track_at(pos.y);
            if !sel.is_empty() || track.is_some() {
                intents.action(ModelAction::Select(Selection {
                    clips: Vec::new(),
                    track,
                }));
            }
        }

        // ---- Snap ghost -------------------------------------------------------
        if let Some((start, lane)) = self.ghost {
            let x = theme::snap(&lp, x_of(start as f64));
            lp.vline(
                x,
                lanes.y_range(),
                Stroke::new(1.0, ACCENT_B.gamma_multiply(0.8)),
            );
            if let Drag::Move(mv) = &self.drag
                && let Some((ti, ci)) = doc.find_clip(mv.primary)
            {
                let pc = &doc.tracks[ti].clips[ci];
                let w = (pc.length as f64 * ppt) as f32;
                let gy = lane_y(lane);
                lp.rect(
                    Rect::from_min_size(
                        Pos2::new(x, gy + 2.0),
                        Vec2::new(w, self.track_height - 5.0),
                    ),
                    4,
                    ACCENT_A.gamma_multiply(0.10),
                    Stroke::new(1.0, ACCENT_A.gamma_multiply(0.5)),
                    StrokeKind::Inside,
                );
            }
        }

        // ---- External / browser file drops (R-UI-02) --------------------------
        self.file_drops(
            ui,
            intents,
            &lanes,
            &tick_at,
            &track_at,
            &lanes_resp,
            mods.alt,
        );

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
        if let Some(body) = keyboard_clip {
            theme::paint_focus_ring(&lp, body, theme::RADIUS_CONTROL);
        }
        self.track_headers(ui, headers, model, intents, &rows, track_range, &lane_y);
        if let (Some(focus), Some(take)) = (take, &self.take) {
            let row = Rect::from_min_max(
                Pos2::new(lanes.left(), lane_y(focus.index)),
                Pos2::new(lanes.right(), lane_y(focus.index + 1)),
            );
            take::paint(
                ui,
                take,
                headers,
                lanes,
                row,
                x_of(focus.target.at as f64),
                x_of(focus.tail),
            );
        } else if native && doc.tracks.is_empty() && !self.skip_welcome {
            welcome(ui, lanes, intents);
        }
        ui.set_clip_rect(clip_rect);
    }

    /// Per-frame update of an active clip drag; emits incremental edit
    /// commands inside the gesture begun at drag start.
    #[allow(clippy::too_many_arguments)]
    fn update_drag(
        &mut self,
        ui: &mut Ui,
        model: &dyn UiModel,
        intents: &mut Intents,
        rows: &folders::Rows<'_>,
        lanes: Rect,
        x_of: &dyn Fn(f64) -> f32,
        tick_at: &dyn Fn(f32) -> f64,
        lane_at: &dyn Fn(f32) -> f64,
        alt: bool,
    ) {
        let released = ui.input(|i| i.pointer.any_released());
        let pos = ui.input(|i| i.pointer.hover_pos());
        let doc = model.doc();
        match self.drag.clone() {
            Drag::None => {}
            Drag::Move(mv) => {
                if released || pos.is_none() {
                    if self.auto_crossfade
                        && mv.clips.iter().any(|&(id, start)| {
                            doc.find_clip(id).is_some_and(|(ti, ci)| {
                                doc.tracks[ti].clips[ci].start != start
                                    || (mv.vertical && ti != mv.original_lane)
                            })
                        })
                    {
                        intents.action(ModelAction::Crossfade {
                            clips: mv.clips.iter().map(|c| c.0).collect(),
                            enabled: true,
                        });
                    }
                    self.drag = Drag::None;
                    self.ghost = None;
                    intents.action(ModelAction::EndGesture);
                } else if let Some(pos) = pos {
                    let mut desired = tick_at(pos.x) - mv.grab_offset;
                    desired = self.snap_tick(desired, alt);
                    let Some((pti, pci)) = doc.find_clip(mv.primary) else {
                        self.drag = Drag::None;
                        self.ghost = None;
                        intents.action(ModelAction::EndGesture);
                        return;
                    };
                    let pcur = &doc.tracks[pti].clips[pci];
                    // Current positions shift as edits land, so compute the
                    // correcting delta against the *current* document.
                    let mut dx = (desired.max(0.) as i64) - pcur.start;
                    // Never move any clip before tick 0.
                    for (cid, _) in &mv.clips {
                        if let Some((ti, ci)) = doc.find_clip(*cid) {
                            let cur = &doc.tracks[ti].clips[ci];
                            dx = dx.clamp(-cur.start, i64::MAX - cur.end());
                        }
                    }
                    // Vertical target lane for single-clip drags.
                    let target_lane = if mv.vertical {
                        let l = lane_at(pos.y);
                        let n = rows.0.len() as f64;
                        if l >= 0.0 && n > 0.0 {
                            rows.track((l.min(n - 1.0).max(0.0)) as usize)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if dx != 0 {
                        for (cid, _) in &mv.clips {
                            let to_track = if mv.clips.len() == 1 {
                                target_lane.map(|l| doc.tracks[l].id)
                            } else {
                                None
                            };
                            intents.action(ModelAction::Edit(EditCommand::MoveClip {
                                clip: *cid,
                                dx: Ticks(dx),
                                to_track,
                            }));
                        }
                    } else if mv.clips.len() == 1
                        && let Some(l) = target_lane
                        && l != pti
                    {
                        intents.action(ModelAction::Edit(EditCommand::MoveClip {
                            clip: mv.primary,
                            dx: Ticks(0),
                            to_track: Some(doc.tracks[l].id),
                        }));
                    }
                    self.ghost = rows
                        .row(target_lane.unwrap_or(pti))
                        .map(|lane| (pcur.start + dx, lane));
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                }
            }
            Drag::Trim(tr) => {
                if pos.is_none() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.drag = Drag::None;
                } else if let Some(pos) = pos
                    && let Some((ti, ci)) = doc.find_clip(tr.clip)
                {
                    let cur = &doc.tracks[ti].clips[ci];
                    let target =
                        self.snap_tick(tick_at(pos.x) - tr.grab_offset, alt).max(0.) as i64;
                    let change = tr.change(cur, model, target);
                    if released {
                        self.drag = Drag::None;
                        change.commit(cur, self.auto_crossfade, intents);
                    } else if let Some(row) = rows.row(ti) {
                        let top = lanes.top() + row as f32 * self.track_height - self.scroll_y + 2.;
                        change.paint(ui, lanes, top, self.track_height - 5., cur, x_of);
                    }
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                } else {
                    self.drag = Drag::None;
                }
            }
            Drag::Fade(fd) => {
                if released || pos.is_none() {
                    self.drag = Drag::None;
                    intents.action(ModelAction::EndGesture);
                } else if let Some(pos) = pos
                    && let Some((ti, ci)) = doc.find_clip(fd.clip)
                {
                    let cur = &doc.tracks[ti].clips[ci];
                    let t = tick_at(pos.x);
                    let (mut fi, mut fo) = (cur.fade_in, cur.fade_out);
                    if fd.fade_in_edge {
                        fi = (self.snap_tick(t, alt) as i64 - cur.start).clamp(0, cur.length - fo);
                    } else {
                        fo = (cur.end() - self.snap_tick(t, alt) as i64).clamp(0, cur.length - fi);
                    }
                    if fi != cur.fade_in || fo != cur.fade_out {
                        intents.action(ModelAction::Edit(EditCommand::SetFade {
                            clip: fd.clip,
                            fade_in: Ticks(fi),
                            fade_out: Ticks(fo),
                            shape: cur.fade_shape,
                        }));
                    }
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                }
            }
            Drag::Gain(gn) => {
                if released || pos.is_none() {
                    self.drag = Drag::None;
                    intents.action(ModelAction::EndGesture);
                } else if let Some(pos) = pos
                    && let Some((ti, ci)) = doc.find_clip(gn.clip)
                {
                    let cur = &doc.tracks[ti].clips[ci];
                    let db = (gn.start_db + (gn.start_y - pos.y) / 4.0).clamp(-48.0, 24.0);
                    if (db - cur.gain_db).abs() > 0.01
                        && let Some(v) = rizz_core::Db::new(db)
                    {
                        intents.action(ModelAction::Edit(EditCommand::SetClipGain {
                            clip: gn.clip,
                            gain_db: v,
                        }));
                    }
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                }
            }
        }
    }

    /// Handles external file drops and browser-panel file drags (R-UI-02).
    #[allow(clippy::too_many_arguments)]
    fn file_drops(
        &mut self,
        ui: &mut Ui,
        intents: &mut Intents,
        lanes: &Rect,
        tick_at: &dyn Fn(f32) -> f64,
        track_at: &dyn Fn(f32) -> Option<rizz_core::TrackId>,
        lanes_resp: &egui::Response,
        alt: bool,
    ) {
        use crate::app_shell::docks::{
            LibraryMailbox, LibraryTarget, MidiDestination, MidiPlacement, MidiSource, SoundKind,
        };
        let native = lanes_resp.dnd_hover_payload::<SoundKind>().is_some();
        let midi = lanes_resp.dnd_hover_payload::<MidiSource>().is_some();
        let browser = native || midi || lanes_resp.dnd_hover_payload::<FileDragPayload>().is_some();
        let (hovering, dropping) = ui.input(|i| {
            (
                !i.raw.hovered_files.is_empty(),
                !i.raw.dropped_files.is_empty(),
            )
        });
        if !(browser || hovering || dropping) {
            return;
        }
        // Raw OS drops bypass egui widget hit-testing. Check the clipped layer
        // for both feedback and release, not Response::hovered (false during
        // drags) or the existence of a previous file-hover event.
        if self.shell_modal_open
            || ui.ctx().any_popup_open()
            || !lanes_resp.enabled()
            || ui.memory(|m| m.top_modal_layer().is_some())
            || !ui.rect_contains_pointer(*lanes)
        {
            return;
        }
        let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        if browser || hovering {
            let lp = ui.painter_at(*lanes);
            lp.rect(
                *lanes,
                0,
                ACCENT_A.gamma_multiply(0.05),
                Stroke::new(1.5, ACCENT_A.gamma_multiply(0.6)),
                StrokeKind::Inside,
            );
        }
        if midi {
            if !dropping
                && let Some(track) = track_at(pos.y)
                && let Some(source) = lanes_resp.dnd_release_payload::<MidiSource>()
            {
                MidiPlacement {
                    source: (*source).clone(),
                    destination: MidiDestination::Lane(
                        track,
                        self.snap_tick(tick_at(pos.x).max(0.0), alt) as i64,
                    ),
                }
                .send(ui.ctx());
            }
            return;
        }
        if native {
            if let Some(track) = track_at(pos.y)
                && let Some(kind) = lanes_resp.dnd_release_payload::<SoundKind>()
            {
                LibraryMailbox::send(ui.ctx(), *kind, LibraryTarget::Track(track));
            }
            return;
        }
        // Empty space requests new tracks (R-UI-02).
        let track = track_at(pos.y);
        let at_ticks = self.snap_tick(tick_at(pos.x).max(0.0), alt) as i64;
        if let Some(payload) = lanes_resp.dnd_release_payload::<FileDragPayload>() {
            intents.action(ModelAction::ImportBrowserAudio {
                path: payload.path.clone(),
                track,
                at_ticks,
            });
        } else if dropping {
            let paths = ui.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            });
            intents.action(ModelAction::ImportFiles {
                paths,
                track,
                at_ticks,
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn track_headers(
        &mut self,
        ui: &mut Ui,
        headers: Rect,
        model: &dyn UiModel,
        intents: &mut Intents,
        rows: &folders::Rows<'_>,
        range: std::ops::Range<usize>,
        lane_y: &dyn Fn(usize) -> f32,
    ) {
        let doc = model.doc();
        let p = ui.painter_at(headers);
        p.rect_filled(headers, 0, PANEL);
        let id = ui.scope_id().with("headers");
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(headers));
        child.set_clip_rect(headers.intersect(ui.clip_rect()));
        for i in range {
            let mut row = Rect::from_min_max(
                Pos2::new(headers.left(), lane_y(i)),
                Pos2::new(headers.right(), lane_y(i + 1)),
            );
            let i = match &rows.0[i] {
                folders::Row::Pass(index, stack, pass) => {
                    self.take_header(&mut child, row, &doc.tracks[*index], stack, *pass, intents);
                    continue;
                }
                folders::Row::Track(index) => *index,
                folders::Row::Group(folder, members) => {
                    self.folder_header(&mut child, row, folder, members, doc, intents);
                    continue;
                }
            };
            let t = &doc.tracks[i];
            if t.folder.is_some() {
                p.vline(row.left() + 5., row.y_range(), Stroke::new(2., ACCENT_A));
                row.min.x += 12.;
            }
            // Row click selects the track (device chain panel target).
            let row_resp = child.interact(row, id.with(("row", t.id.as_uuid())), Sense::click());
            let selected = model.selection().track == Some(t.id);
            row_resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::ListItem, true, format!("track {}", t.name))
            });
            ui.ctx()
                .accesskit_node_builder(row_resp.id, |n| n.set_selected(selected));
            if row_resp.clicked() {
                intents.action(ModelAction::Select(Selection {
                    clips: Vec::new(),
                    track: Some(t.id),
                }));
            }
            if selected {
                p.rect_filled(row, 0, Color32::from_white_alpha(5));
            }
            if row_resp.has_focus() || (selected && self.keyboard_selection.is_some()) {
                theme::paint_focus_ring(&p, row.shrink(3.0), theme::RADIUS_CONTROL);
            }
            // Bottom edge resizes the track height (R-UI-01).
            let edge = Rect::from_min_max(
                Pos2::new(row.left(), row.bottom() - 3.0),
                Pos2::new(row.right(), row.bottom() + 1.0),
            );
            let edge_resp = child.interact(edge, id.with(("resize", i)), Sense::drag());
            if edge_resp.hovered() || edge_resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if edge_resp.dragged() {
                let d = edge_resp.drag_delta().y;
                self.track_height =
                    (self.track_height + d).clamp(TRACK_HEIGHT_RANGE.0, TRACK_HEIGHT_RANGE.1);
            }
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
            let armed = self
                .take
                .as_ref()
                .is_some_and(|take| take.target.track == Some(t.id));
            let name_rect = Rect::from_min_max(
                Pos2::new(row.left() + 14.0, name_y - 9.0),
                Pos2::new(
                    row.right() - if self.show_arm { 92. } else { 64. },
                    name_y + 9.0,
                ),
            );
            super::track_title(
                &child,
                &row_resp,
                name_rect,
                Align2::LEFT_CENTER,
                &t.name,
                theme::medium(theme::FONT_BODY),
                if t.mute { TEXT_DIM } else { TEXT },
            );
            let btn = Vec2::new(24.0, 20.0);
            if self.show_arm {
                let rect = Rect::from_center_size(Pos2::new(row.right() - 74., name_y), btn);
                self.arm_button(&mut child, t, rect, armed);
            }
            let m_rect = Rect::from_center_size(Pos2::new(row.right() - 46.0, name_y), btn);
            let s_rect = Rect::from_center_size(Pos2::new(row.right() - 18.0, name_y), btn);
            if child
                .put(
                    m_rect,
                    Button::new("M")
                        .min_size(btn)
                        .selected(t.mute)
                        .accent(theme::WARNING)
                        .full_name(format!("Mute track {}", t.name)),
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
                        .full_name(format!("Solo track {}", t.name)),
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
                    if armed && let Some(peaks) = self.input_peaks {
                        arm::input_meter(&mut child, t, mr, peaks);
                        continue;
                    }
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
    }
}

// Numbered variations must remain distinguishable at narrow zoom levels.
fn clip_title(
    painter: &egui::Painter,
    label: String,
    width: f32,
    size: f32,
    color: egui::Color32,
) -> std::sync::Arc<egui::Galley> {
    // During a zoom sweep every slot changes width every frame. Keep the
    // complete title in egui's layout cache and only constrain shortened text.
    let job = |text| egui::text::LayoutJob::simple_singleline(text, theme::medium(size), color);
    let full = painter.layout_job(job(label));
    if full.size().x <= width {
        return full;
    }
    // The reported size is rounded. At the boundary egui's precise cursor
    // and wrap allowance can still fit the whole title (e.g. "Drums 12").
    if full.size().x - width <= 1.0 {
        let mut exact = job(full.text().to_owned());
        exact.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let fitted = painter.layout_job(exact);
        if !fitted.elided {
            return fitted;
        }
    }
    let name = full.text().trim_end_matches(" — media missing");
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut short = if !stem.is_empty() && stem.len() < name.len() {
        job(format!("{} · {}", &name[stem.len()..], stem.trim_end()))
    } else {
        job(full.text().to_owned())
    };
    short.wrap = egui::text::TextWrapping::truncate_at_width(width);
    painter.layout_job(short)
}

/// Keep names clear of the fade corners and the entire gain *hit box*.
/// When scrolling past the clip start, switch to the space after the grip.
fn title_slot(head: Rect, lanes: Rect) -> Option<Rect> {
    let mut slot = head.shrink2(Vec2::new(FADE_W + 2., 0.)).intersect(lanes);
    if head.width() > 60. {
        let x = head.center().x;
        if x - slot.left() >= slot.right() - x {
            slot.set_right(slot.right().min(x - 14.));
        } else {
            slot.set_left(slot.left().max(x + 14.));
        }
    }
    (slot.width() >= 26. && slot.height() > 0.).then_some(slot)
}

fn welcome(ui: &mut Ui, lanes: Rect, intents: &mut Intents) {
    use theme::signal::{AQUA, LILAC};
    if lanes.width() < 370. || lanes.height() < 108. {
        return;
    }
    let p = ui.painter_at(lanes);
    let center = lanes.center();
    let tall = lanes.height() >= 208. && lanes.width() >= 470.;
    let size = if tall {
        Vec2::new(456., 192.)
    } else {
        Vec2::new(354., 100.)
    };
    let card = Rect::from_center_size(center, size);
    p.rect(
        card,
        10,
        PANEL,
        Stroke::new(1., lerp_color(STROKE, ACCENT_A, 0.47)),
        StrokeKind::Inside,
    );
    let x = center.x;
    let y = card.top() + if tall { 114. } else { 100. };
    if tall {
        // Keep the drop target available even when starting a new song from scratch.
        let left = card.left() + 20.;
        let right = card.right() - 20.;
        p.text(
            Pos2::new(left, y + 11.),
            Align2::LEFT_CENTER,
            "OR START WITH",
            theme::semibold(11.),
            LILAC,
        );
        p.hline(left + 104. ..=right, y + 11., Stroke::new(1., STROKE));
        for (i, (icon, label, id, color)) in [
            (
                Icon::Activity,
                "Make a beat",
                CommandId::Drums,
                theme::SUCCESS,
            ),
            (Icon::Music, "Write notes", CommandId::MidiStudio, LILAC),
            (Icon::Mic, "Set up a take", CommandId::Record, theme::DANGER),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(
                Pos2::new(left + i as f32 * 141., y + 29.),
                Vec2::new(134., 32.),
            );
            if ui
                .place(
                    r,
                    Button::new(label)
                        .with_icon(icon)
                        .icon_tint(color)
                        .min_size(r.size())
                        .shortcut(crate::keymap::shortcut_text(id)),
                )
                .clicked()
            {
                intents.command(id);
            }
        }
        Icon::AudioWaveform.paint(
            ui,
            Rect::from_center_size(Pos2::new(x - 118., y - 83.), Vec2::splat(24.)),
            22.,
            AQUA,
        );
    }
    p.text(
        Pos2::new(x + if tall { 14. } else { 0. }, y - 83.),
        Align2::CENTER_CENTER,
        "Drop audio files here",
        theme::semibold(18.),
        TEXT,
    );
    p.text(
        Pos2::new(x, y - 61.),
        Align2::CENTER_CENTER,
        "WAV, FLAC, MP3 or OGG  ·  One track per file",
        theme::body(12.),
        TEXT_DIM,
    );
    for (dx, icon, label, id) in [
        (
            -80.,
            Icon::FileAudio,
            "Import Audio…",
            CommandId::ImportAudio,
        ),
        (
            80.,
            Icon::FolderOpen,
            "Open Project…",
            CommandId::OpenProject,
        ),
    ] {
        let r = Rect::from_center_size(Pos2::new(x + dx, y - 28.), Vec2::new(152., 30.));
        if ui
            .place(
                r,
                Button::new(label)
                    .with_icon(icon)
                    .icon_tint(AQUA)
                    .min_size(r.size())
                    .shortcut(crate::keymap::shortcut_text(id)),
            )
            .clicked()
        {
            intents.command(id);
        }
    }
}

#[cfg(test)]
mod file_drop_tests;

#[test]
fn welcome_actions_use_normal_host_dispatch() {
    use egui_kittest::{Harness, kittest::Queryable};
    for (name, command) in [
        ("Set up a take", CommandId::Record),
        ("Write notes", CommandId::MidiStudio),
        ("Make a beat", CommandId::Drums),
    ] {
        let mut h = Harness::builder()
            .with_size(Vec2::new(540., 260.))
            .with_context_setup(theme::install)
            .build_ui_state(
                |ui, intents| welcome(ui, ui.max_rect(), intents),
                Intents::default(),
            );
        h.run_steps(2);
        h.get_by_label(name).click();
        h.run_steps(3);
        assert_eq!(h.state().commands, [command]);
    }
}

#[cfg(test)]
mod selection_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_titles_clear_fade_and_gain_targets_even_when_scrolled() {
        for w in [48., 60., 64., 120., 296., 1024.] {
            let head = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, 16.));
            for scroll in [0., 8., 64., 208., 512.] {
                let lanes = Rect::from_min_size(Pos2::new(scroll, 0.), Vec2::new(640., 240.));
                if let Some(slot) = title_slot(head, lanes) {
                    assert!(lanes.contains_rect(slot));
                    assert!(slot.left() >= 12. && slot.right() <= w - 12.);
                    assert!(
                        w <= 60. || slot.right() < w * 0.5 - 11. || slot.left() > w * 0.5 + 11.
                    );
                } else {
                    assert!(w < 120. || scroll > w - 60.);
                }
            }
        }
    }

    #[test]
    fn zoom_limits_match_r_ui_01() {
        let (lo, hi) = zoom_limits(120.0, 48_000);
        // 1 px per bar.
        assert!((lo * 3840.0 - 1.0).abs() < 1e-12);
        // 1 px per 4 samples: 25 samples per tick at 120 BPM / 48 kHz.
        assert!((hi - 6.25).abs() < 1e-9);
    }

    #[test]
    fn grid_steps_are_musical() {
        assert_eq!(GridStep::Bar.ticks(), 3840);
        assert_eq!(GridStep::Beat.ticks(), 960);
        assert_eq!(GridStep::Sixteenth.ticks(), 240);
    }

    #[test]
    fn snap_rounds_to_grid() {
        let v = ArrangeView::default();
        assert!((v.snap_tick(1000.0, false) - 960.0).abs() < 1e-9);
        assert!(
            (v.snap_tick(1000.0, true) - 1000.0).abs() < 1e-9,
            "Alt disables"
        );
    }

    #[test]
    fn zoom_is_anchored_at_cursor() {
        let mut v = ArrangeView::default();
        v.set_view(0.05, 3840.0);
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
