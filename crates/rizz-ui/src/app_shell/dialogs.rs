//! Modal dialogs: the unsaved-changes guard (R-UI-09) and Help → Shortcuts
//! (R-UI-08).

use egui::{Align2, Color32, Context, Id, Key, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};

use crate::keymap::{COMMANDS, Group, format_shortcut};
use crate::theme::{
    self, BG, Elevation, Icon, RADIUS_PANEL, RAISED, STROKE, TEXT, TEXT_DIM, WARNING,
};
use crate::widgets::{Button, ButtonKind};

mod native;

/// Native workspace help. Returns false on dismissal.
pub(super) fn shortcuts_window_native(ctx: &Context) -> bool {
    native::show(ctx)
}

/// The action waiting behind the unsaved-changes guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardedAction {
    /// New project.
    New,
    /// Open a project (file dialog).
    Open,
    /// Open a specific recent file.
    OpenRecent(String),
    /// Keep Files origin through Save, Don't Save and asynchronous resume.
    OpenBrowserSong(String),
    /// Close the window.
    Close,
}

/// The user's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsavedChoice {
    /// Save, then continue.
    Save,
    /// Discard changes, then continue.
    DontSave,
    /// Abort.
    Cancel,
}

/// Unsaved-changes dialog state.
#[derive(Debug, Clone, Default)]
pub struct UnsavedDialog {
    pending: Option<GuardedAction>,
    title: String,
    focus_requested: bool,
}

impl UnsavedDialog {
    /// Opens the dialog for `action` on the project titled `title`.
    pub fn open(&mut self, action: GuardedAction, title: &str) {
        self.pending = Some(action);
        self.title = title.to_owned();
        self.focus_requested = false;
    }

    /// Whether the dialog is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    /// The pending action.
    #[must_use]
    pub fn pending(&self) -> Option<&GuardedAction> {
        self.pending.as_ref()
    }

    /// Draws the dialog. Returns the choice and the action it applies to.
    pub fn show(&mut self, ctx: &Context) -> Option<(UnsavedChoice, GuardedAction)> {
        let action = self.pending.clone()?;
        let mut choice = None;
        let (enter, esc) =
            ctx.input_mut(|i| (false, i.consume_key(egui::Modifiers::NONE, Key::Escape)));
        let _ = enter;
        if esc {
            choice = Some(UnsavedChoice::Cancel);
        }
        let verb = match action {
            GuardedAction::Close => "closing",
            GuardedAction::New => "creating a new project",
            GuardedAction::Open
            | GuardedAction::OpenRecent(_)
            | GuardedAction::OpenBrowserSong(_) => "opening another project",
        };
        let modal = egui::Modal::new(Id::unique("rizz-unsaved"))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(egui::Frame::NONE);
        let resp = modal.show(ctx, |ui| {
            let size = Vec2::new(460.0, 176.0);
            ui.set_min_size(size);
            ui.set_max_size(size);
            let rect = ui.max_rect();
            let p = ui.painter();
            theme::paint_shadow(p, rect, RADIUS_PANEL + 4, Elevation::Overlay);
            p.rect(rect, RADIUS_PANEL + 4, RAISED, Stroke::new(1.0, STROKE), StrokeKind::Inside);
            let ic = Rect::from_min_size(rect.min + Vec2::new(20.0, 22.0), Vec2::splat(32.0));
            p.rect_filled(ic, 8, WARNING.gamma_multiply(0.16));
            Icon::TriangleAlert.paint(ui, ic, 18.0, WARNING);
            p.text(
                Pos2::new(rect.left() + 68.0, rect.top() + 26.0),
                Align2::LEFT_TOP,
                format!("Save changes to “{}”?", self.title),
                theme::semibold(theme::FONT_HEADING),
                TEXT,
            );
            p.text(
                Pos2::new(rect.left() + 68.0, rect.top() + 52.0),
                Align2::LEFT_TOP,
                format!("You have unsaved changes. They will be lost if you\ncontinue {verb} without saving."),
                theme::body(theme::FONT_BODY),
                TEXT_DIM,
            );
            let by = rect.bottom() - 46.0;
            let save_r = Rect::from_min_size(Pos2::new(rect.right() - 20.0 - 96.0, by), Vec2::new(96.0, 30.0));
            let dont_r = Rect::from_min_size(Pos2::new(save_r.left() - 8.0 - 116.0, by), Vec2::new(116.0, 30.0));
            let cancel_r = Rect::from_min_size(Pos2::new(dont_r.left() - 8.0 - 88.0, by), Vec2::new(88.0, 30.0));
            if ui.put(cancel_r, Button::new("Cancel").min_size(cancel_r.size())).clicked() {
                choice = Some(UnsavedChoice::Cancel);
            }
            if ui
                .put(dont_r, Button::new("Don’t Save").kind(ButtonKind::Danger).min_size(dont_r.size()))
                .clicked()
            {
                choice = Some(UnsavedChoice::DontSave);
            }
            let save = ui.put(save_r, Button::new("Save").kind(ButtonKind::Primary).min_size(save_r.size()));
            if !self.focus_requested {
                save.request_focus();
                self.focus_requested = true;
            }
            if save.clicked() {
                choice = Some(UnsavedChoice::Save);
            }
        });
        if resp.should_close() && choice.is_none() {
            choice = Some(UnsavedChoice::Cancel);
        }
        let c = choice?;
        self.pending = None;
        Some((c, action))
    }
}

/// Draws Help → Shortcuts from the single keymap table. Returns `false` when
/// the window should close.
pub fn shortcuts_window(ctx: &Context) -> bool {
    let mut keep = !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let modal = egui::Modal::new(Id::unique("rizz-shortcuts"))
        .backdrop_color(Color32::from_black_alpha(140))
        .frame(egui::Frame::NONE);
    let resp = modal.show(ctx, |ui| {
        let screen = ui.ctx().content_rect();
        let size = (screen.size() - Vec2::splat(40.0))
            .min(Vec2::new(760.0, 600.0))
            .max(Vec2::splat(1.0));
        ui.set_min_size(size);
        ui.set_max_size(size);
        let rect = ui.max_rect();
        let p = ui.painter().clone();
        theme::paint_shadow(&p, rect, RADIUS_PANEL + 4, Elevation::Overlay);
        p.rect(
            rect,
            RADIUS_PANEL + 4,
            RAISED,
            Stroke::new(1.0, STROKE),
            StrokeKind::Inside,
        );
        p.text(
            rect.min + Vec2::new(24.0, 22.0),
            Align2::LEFT_TOP,
            "Keyboard Shortcuts",
            theme::semibold(18.0),
            TEXT,
        );
        let close = Rect::from_min_size(
            Pos2::new(rect.right() - 44.0, rect.top() + 16.0),
            Vec2::splat(28.0),
        );
        if ui
            .put(close, Button::icon(Icon::X, "Close shortcuts"))
            .clicked()
        {
            keep = false;
        }
        // Keep the heading and close button visible while the list scrolls.
        // The painter alone does not reserve space for the final shortcut.
        let body = Rect::from_min_size(
            rect.min + Vec2::new(24.0, 64.0),
            (size - Vec2::new(48.0, 80.0)).max(Vec2::splat(1.0)),
        );
        let mut list = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .min_scrolled_height(0.0)
            .auto_shrink([false, false])
            .show(&mut list, shortcut_rows);
    });
    if resp.should_close() {
        keep = false;
    }
    keep
}

fn shortcut_rows(ui: &mut Ui) {
    let groups = [
        Group::Transport,
        Group::Edit,
        Group::File,
        Group::View,
        Group::Help,
    ];
    let p = ui.painter().clone();
    let rect = ui.available_rect_before_wrap();
    let two_columns = rect.width() >= 650.0;
    let col_w = if two_columns {
        (rect.width() - 24.0) / 2.0
    } else {
        rect.width()
    };
    let mut cols = [rect.top(); 2];
    for g in groups {
        let rows: Vec<_> = COMMANDS
            .iter()
            .filter(|c| c.group == g && c.shortcut.is_some() && !native::TOOLS.contains(&c.id))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let col = usize::from(two_columns && cols[1] < cols[0]);
        let x = rect.left() + col as f32 * (col_w + 24.0);
        let mut y = cols[col];
        p.text(
            Pos2::new(x, y),
            Align2::LEFT_TOP,
            g.label().to_uppercase(),
            theme::semibold(theme::FONT_SMALL),
            TEXT_DIM,
        );
        y += 22.0;
        for c in rows {
            p.text(
                Pos2::new(x, y + 11.0),
                Align2::LEFT_CENTER,
                c.label,
                theme::body(theme::FONT_BODY),
                TEXT,
            );
            if let Some(sc) = c.shortcut {
                key_caps(
                    ui,
                    &p,
                    Pos2::new(x + col_w, y + 11.0),
                    &format_shortcut(&sc),
                );
            }
            y += 26.0;
        }
        cols[col] = y + 14.0;
    }
    ui.set_min_height(cols[0].max(cols[1]) - rect.top() - 14.0);
}

/// Paints `Ctrl+Shift+S` as key caps, right-aligned at `right_center`.
fn key_caps(_ui: &Ui, p: &egui::Painter, right_center: Pos2, text: &str) {
    let parts: Vec<&str> = if text == "Ctrl++" {
        vec!["Ctrl", "+"]
    } else {
        text.split('+').collect()
    };
    let mut x = right_center.x;
    for part in parts.iter().rev() {
        let g = p.layout_no_wrap((*part).to_owned(), theme::mono(10.5), TEXT);
        let w = g.size().x + 12.0;
        let r = Rect::from_min_size(Pos2::new(x - w, right_center.y - 10.0), Vec2::new(w, 20.0));
        p.rect(r, 4, BG, Stroke::new(1.0, STROKE), StrokeKind::Inside);
        p.hline(
            r.shrink(2.0).x_range(),
            r.bottom() - 1.0,
            Stroke::new(1.0, STROKE),
        );
        p.galley(r.center() - g.size() * 0.5, g, TEXT);
        x -= w + 4.0;
    }
}
