//! Command palette (R-UI-05): Ctrl+K and a fuzzy search over every command
//! (with shortcut hints), recent files, and insertable devices and plugins.

use egui::{
    Align2, Color32, Context, Id, Key, Pos2, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Vec2,
    WidgetInfo, text::LayoutJob,
};

use crate::keymap::{self, COMMANDS, CommandId};
use crate::theme::{
    self, ACCENT_A, BG, Elevation, Icon, RADIUS_CONTROL, RADIUS_PANEL, RAISED, STROKE, TEXT,
    TEXT_DIM,
};

/// What a palette entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteItem {
    /// Run a command.
    Command(CommandId),
    /// Open a recent project file.
    RecentFile(String),
    /// Insert a device or plugin on the selected track.
    Device(String),
}

/// One searchable entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteEntry {
    /// The action.
    pub item: PaletteItem,
    /// Main label.
    pub label: String,
    /// Right-hand hint (shortcut, "Recent file", ...).
    pub hint: String,
    /// Extra keywords that also match.
    pub keywords: String,
    /// Category icon.
    pub icon: Icon,
}

/// Builds the entry list from the command registry plus dynamic items.
#[must_use]
pub fn entries(recent: &[String], devices: &[String]) -> Vec<PaletteEntry> {
    let mut v: Vec<PaletteEntry> = COMMANDS
        .iter()
        .map(|c| PaletteEntry {
            item: PaletteItem::Command(c.id),
            label: c.label.to_owned(),
            hint: c
                .shortcut
                .as_ref()
                .map(keymap::format_shortcut)
                .unwrap_or_default(),
            keywords: format!("{} {}", c.group.label(), c.keywords),
            icon: Icon::Command,
        })
        .collect();
    v.extend(recent.iter().map(|f| PaletteEntry {
        item: PaletteItem::RecentFile(f.clone()),
        label: f.clone(),
        hint: "Open recent".to_owned(),
        keywords: "recent project open".to_owned(),
        icon: Icon::FolderOpen,
    }));
    v.extend(devices.iter().map(|d| PaletteEntry {
        item: PaletteItem::Device(d.clone()),
        label: d.clone(),
        hint: "Insert on track".to_owned(),
        keywords: "device plugin effect add".to_owned(),
        icon: Icon::Plug,
    }));
    v
}

/// Fuzzy subsequence score of `query` in `text` (case-insensitive).
///
/// Returns `None` when `query` is not a subsequence of `text`. Higher is
/// better. Contiguous runs, matches at word starts and matches at the start
/// of the text score extra; unmatched characters cost a little.
/// `positions` receives the matched character indices (for highlighting).
#[must_use]
pub fn fuzzy_score(query: &str, text: &str, positions: &mut Vec<usize>) -> Option<i32> {
    positions.clear();
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().collect();
    let tl: Vec<char> = t
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let mut qi = 0;
    let mut score = 0i32;
    let mut prev: Option<usize> = None;
    for (i, c) in tl.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            let word_start = i == 0 || !t[i - 1].is_alphanumeric();
            let mut s = 10;
            if word_start {
                s += 15;
            }
            if i == 0 {
                s += 10;
            }
            if let Some(p) = prev {
                if p + 1 == i {
                    s += 12;
                } else {
                    s -= ((i - p - 1) as i32).min(8);
                }
            }
            score += s;
            positions.push(i);
            prev = Some(i);
            qi += 1;
        }
    }
    if qi == q.len() {
        Some(score - (t.len() as i32 - q.len() as i32).max(0) / 4)
    } else {
        positions.clear();
        None
    }
}

/// Ranks `entries` for `query`: the best matches first, ties in registry
/// order. An exact label word beats an exact keyword, which in turn beats
/// a scattered subsequence. Fuzzy keywords still incur a penalty.
#[must_use]
pub fn rank(query: &str, entries: &[PaletteEntry]) -> Vec<(usize, Vec<usize>)> {
    let mut scored = Vec::new();
    let query = query.trim();
    let whole_word = |s: &str| {
        s.split_whitespace()
            .any(|word| word.eq_ignore_ascii_case(query))
    };
    let mut pos = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let label = fuzzy_score(query, &e.label, &mut pos);
        if let Some(s) = label.filter(|_| whole_word(&e.label)) {
            scored.push(((2, s), i, pos.clone()));
        } else if whole_word(&e.keywords) {
            scored.push(((1, 0), i, Vec::new()));
        } else if let Some(s) = label {
            scored.push(((0, s), i, pos.clone()));
        } else if let Some(s) = fuzzy_score(query, &e.keywords, &mut pos) {
            scored.push(((0, s - 40), i, Vec::new()));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i, p)| (i, p)).collect()
}

/// Command palette state.
#[derive(Debug, Clone, Default)]
pub struct CommandPalette {
    /// Whether the palette is open.
    pub open: bool,
    /// Current query.
    pub query: String,
    selected: usize,
    just_opened: bool,
}

const MAX_ROWS: usize = 9;

impl CommandPalette {
    /// Opens the palette with an empty query.
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.just_opened = true;
    }

    /// Toggles the palette.
    pub fn toggle(&mut self) {
        if self.open {
            self.open = false;
        } else {
            self.open();
        }
    }

    /// Draws the palette if open. Returns the chosen item.
    pub fn show(&mut self, ctx: &Context, entries: &[PaletteEntry]) -> Option<PaletteItem> {
        if !self.open {
            return None;
        }
        let ranked = rank(&self.query, entries);
        let n = ranked.len().min(MAX_ROWS);
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        if esc {
            self.open = false;
            return None;
        }
        if n > 0 {
            if down {
                self.selected = (self.selected + 1) % n;
            }
            if up {
                self.selected = (self.selected + n - 1) % n;
            }
        }
        self.selected = self.selected.min(n.saturating_sub(1));
        let mut chosen = if enter && n > 0 {
            Some(entries[ranked[self.selected].0].item.clone())
        } else {
            None
        };

        let screen = ctx.content_rect();
        let w = 640.0f32.min(screen.width() - 48.0);
        let row_h = 40.0;
        let h = 64.0 + row_h * n.max(1) as f32 + 12.0;
        let rect = Rect::from_min_size(
            Pos2::new(
                screen.center().x - w * 0.5,
                screen.top() + screen.height() * 0.14,
            ),
            Vec2::new(w, h),
        );
        let t = theme::animate_bool(ctx, Id::unique("rizz-palette-anim"), true);
        let modal = egui::Modal::new(Id::unique("rizz-palette"))
            .backdrop_color(Color32::from_black_alpha(140))
            .frame(egui::Frame::NONE)
            .area(
                egui::Area::new(Id::unique("rizz-palette-area"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(rect.min + Vec2::new(0.0, (1.0 - t) * -8.0)),
            );
        let resp = modal.show(ctx, |ui| {
            ui.set_min_size(rect.size());
            ui.set_max_size(rect.size());
            let rect = ui.max_rect();
            let mut p = ui.painter().clone();
            p.set_opacity(t);
            theme::paint_shadow(&p, rect, RADIUS_PANEL + 4, Elevation::Overlay);
            p.rect(
                rect,
                RADIUS_PANEL + 4,
                RAISED,
                Stroke::new(1.0, STROKE),
                StrokeKind::Inside,
            );
            // Search field.
            let field = Rect::from_min_size(
                rect.min + Vec2::new(12.0, 12.0),
                Vec2::new(rect.width() - 24.0, 40.0),
            );
            p.rect(
                field,
                RADIUS_CONTROL + 2,
                BG,
                Stroke::new(1.0, ACCENT_A.gamma_multiply(0.6)),
                StrokeKind::Inside,
            );
            Icon::Search.paint(
                ui,
                Rect::from_center_size(
                    Pos2::new(field.left() + 20.0, field.center().y),
                    Vec2::splat(16.0),
                ),
                16.0,
                TEXT_DIM,
            );
            let te_rect = Rect::from_min_max(
                Pos2::new(field.left() + 36.0, field.top() + 4.0),
                Pos2::new(field.right() - 70.0, field.bottom() - 4.0),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(te_rect));
            let te = child.add(
                TextEdit::singleline(&mut self.query)
                    .id(Id::unique("rizz-palette-query"))
                    .hint_text("Type a command, file or device…")
                    .font(theme::body(15.0))
                    .frame(egui::Frame::NONE)
                    .desired_width(te_rect.width())
                    .align(egui::Align2::LEFT_CENTER)
                    .min_size(te_rect.size()),
            );
            ui.ctx()
                .accesskit_node_builder(te.id, |n| n.set_label("Command palette search"));
            if self.just_opened {
                te.request_focus();
                self.just_opened = false;
            }
            if te.changed() {
                self.selected = 0;
            }
            p.text(
                Pos2::new(field.right() - 12.0, field.center().y),
                Align2::RIGHT_CENTER,
                "esc",
                theme::mono(10.5),
                TEXT_DIM,
            );
            // Results.
            let mut y = field.bottom() + 8.0;
            if n == 0 {
                p.text(
                    Pos2::new(rect.center().x, y + row_h * 0.5),
                    Align2::CENTER_CENTER,
                    "No matching commands",
                    theme::body(theme::FONT_BODY),
                    TEXT_DIM,
                );
            }
            for (row, (idx, positions)) in ranked.iter().take(n).enumerate() {
                let e = &entries[*idx];
                let r = Rect::from_min_size(
                    Pos2::new(rect.left() + 8.0, y),
                    Vec2::new(rect.width() - 16.0, row_h - 2.0),
                );
                y += row_h;
                let resp = ui.interact(r, Id::unique(("rizz-palette-row", row)), Sense::click());
                let label = e.label.clone();
                resp.widget_info(|| {
                    WidgetInfo::selected(Role::ListBoxOption, true, row == self.selected, &label)
                });
                if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                    self.selected = row;
                }
                if resp.clicked() {
                    chosen = Some(e.item.clone());
                }
                let sel = row == self.selected;
                if sel {
                    p.rect_filled(r, RADIUS_CONTROL, ACCENT_A.gamma_multiply(0.16));
                    let bar = Rect::from_min_size(
                        r.min + Vec2::new(0.0, 8.0),
                        Vec2::new(3.0, r.height() - 16.0),
                    );
                    theme::paint_gradient(&p, bar, 2, t);
                }
                e.icon.paint(
                    ui,
                    Rect::from_center_size(
                        Pos2::new(r.left() + 22.0, r.center().y),
                        Vec2::splat(16.0),
                    ),
                    16.0,
                    if sel { TEXT } else { TEXT_DIM },
                );
                let job = highlight_job(&e.label, positions);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                p.galley(
                    Pos2::new(r.left() + 42.0, r.center().y - galley.size().y * 0.5),
                    galley,
                    TEXT,
                );
                if !e.hint.is_empty() {
                    let g = p.layout_no_wrap(e.hint.clone(), theme::mono(10.5), TEXT_DIM);
                    let kr = Rect::from_min_size(
                        Pos2::new(r.right() - g.size().x - 22.0, r.center().y - 11.0),
                        Vec2::new(g.size().x + 12.0, 22.0),
                    );
                    p.rect(kr, 4, BG, Stroke::new(1.0, STROKE), StrokeKind::Inside);
                    p.galley(kr.center() - g.size() * 0.5, g, TEXT_DIM);
                }
            }
        });
        if resp.should_close() && chosen.is_none() {
            self.open = false;
        }
        if chosen.is_some() {
            self.open = false;
        }
        chosen
    }
}

fn highlight_job(label: &str, positions: &[usize]) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal = egui::TextFormat {
        font_id: theme::body(14.0),
        color: TEXT,
        ..Default::default()
    };
    let hl = egui::TextFormat {
        font_id: theme::semibold(14.0),
        color: Color32::from_rgb(0xC9, 0xB8, 0xFF),
        ..Default::default()
    };
    for (i, c) in label.chars().enumerate() {
        let f = if positions.contains(&i) {
            hl.clone()
        } else {
            normal.clone()
        };
        job.append(&c.to_string(), 0.0, f);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_required() {
        let mut p = Vec::new();
        assert!(fuzzy_score("sva", "Save As…", &mut p).is_some());
        assert_eq!(p, vec![0, 2, 5]);
        assert!(fuzzy_score("xyz", "Save", &mut p).is_none());
        assert!(p.is_empty());
    }

    #[test]
    fn word_starts_and_prefix_rank_higher() {
        let e = entries(&[], &[]);
        let r = rank("save", &e);
        assert_eq!(e[r[0].0].item, PaletteItem::Command(CommandId::Save));
        let r = rank("tbd", &e);
        assert_eq!(
            e[r[0].0].item,
            PaletteItem::Command(CommandId::ToggleBottomDock)
        );
        let r = rank("zoom in", &e);
        assert_eq!(e[r[0].0].item, PaletteItem::Command(CommandId::ZoomIn));
    }

    #[test]
    fn keywords_match_with_penalty() {
        let e = entries(&[], &[]);
        let r = rank("rewind", &e);
        assert_eq!(
            e[r[0].0].item,
            PaletteItem::Command(CommandId::ReturnToStart)
        );
    }

    #[test]
    fn direct_label_then_alias_then_scattered_mixer_match() {
        let e = entries(&[], &["Rewind".to_owned()]);
        let r = rank("  ReWind  ", &e);
        assert_eq!(e[r[0].0].item, PaletteItem::Device("Rewind".into()));
        assert_eq!(r[0].1, [0, 1, 2, 3, 4, 5]);
        assert_eq!(
            e[r[1].0].item,
            PaletteItem::Command(CommandId::ReturnToStart)
        );
        assert!(r[1].1.is_empty());
        let r = rank("detach", &e);
        assert_eq!(
            e[r[0].0].item,
            PaletteItem::Command(CommandId::ToggleMixerWindow)
        );
    }

    #[test]
    fn recent_files_and_devices_are_searchable() {
        let e = entries(&["Neon Nights.rizz".to_owned()], &["Compressor".to_owned()]);
        let r = rank("neon", &e);
        assert_eq!(
            e[r[0].0].item,
            PaletteItem::RecentFile("Neon Nights.rizz".to_owned())
        );
        let r = rank("comp", &e);
        assert_eq!(e[r[0].0].item, PaletteItem::Device("Compressor".to_owned()));
    }

    #[test]
    fn hints_show_shortcuts() {
        let e = entries(&[], &[]);
        let save = e
            .iter()
            .find(|x| x.item == PaletteItem::Command(CommandId::Save))
            .expect("save");
        assert_eq!(save.hint, "Ctrl+S");
    }
}
