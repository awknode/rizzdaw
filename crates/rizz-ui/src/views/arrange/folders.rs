//! Arrangement-only lane projection. A folder occupies its first member's
//! position; the mixer, engine and all edit intents keep document indices.
use super::*;
use crate::model::{
    DocView,
    folders::{Folder, FolderEdit, check_name},
};
use egui::{pos2, vec2};
use rizz_core::TrackId;
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;

pub(super) enum Row<'a> {
    Track(usize),
    Pass(usize, &'a crate::model::comp::Stack, usize),
    Group(&'a Folder, Vec<usize>),
}

pub(super) struct Rows<'a>(pub Vec<Row<'a>>);

impl<'a> Rows<'a> {
    pub fn new(doc: &'a DocView) -> Self {
        let mut groups = HashMap::<&str, Vec<usize>>::new();
        for (i, track) in doc.tracks.iter().enumerate() {
            if let Some(folder) = &track.folder {
                groups.entry(&folder.name).or_default().push(i);
            }
        }
        let mut rows = Vec::with_capacity(doc.tracks.len() + groups.len());
        for (i, track) in doc.tracks.iter().enumerate() {
            if let Some(folder) = &track.folder {
                if let Some(members) = groups.remove(folder.name.as_str()) {
                    rows.push(Row::Group(folder, members.clone()));
                    rows.extend(
                        members
                            .into_iter()
                            .filter(|&j| !doc.tracks[j].folded())
                            .map(Row::Track),
                    );
                }
            } else {
                rows.push(Row::Track(i));
            }
        }
        Self(rows)
    }

    pub fn with_passes(self, doc: &'a DocView, hidden: &HashSet<ClipId>) -> Self {
        if !doc.tracks.iter().any(|t| !t.comps.is_empty()) {
            return self;
        }
        let mut rows = Vec::new();
        for row in self.0 {
            if let Row::Track(index) = row {
                let track = &doc.tracks[index];
                rows.push(row);
                for stack in &track.comps {
                    if !hidden.contains(&track.clips[stack.sources.start].id) {
                        rows.extend(stack.sources.clone().map(|i| Row::Pass(index, stack, i)));
                    }
                }
            } else {
                rows.push(row);
            }
        }
        Self(rows)
    }

    pub fn track(&self, row: usize) -> Option<usize> {
        match self.0.get(row) {
            Some(Row::Track(i)) => Some(*i),
            _ => None,
        }
    }

    pub fn row(&self, index: usize) -> Option<usize> {
        self.0
            .iter()
            .position(|r| matches!(r, Row::Track(i) if *i == index))
    }

    // If the recording destination is folded, show live feedback on its
    // summary instead of pointing at an unrelated visible track.
    pub fn take_row(&self, index: usize) -> usize {
        self.row(index)
            .or_else(|| {
                self.0
                    .iter()
                    .position(|r| matches!(r, Row::Group(_, members) if members.contains(&index)))
            })
            .unwrap_or(self.0.len())
    }

    pub fn adjacent(&self, index: usize, dy: isize) -> Option<usize> {
        let mut row = self.row(index)?;
        loop {
            row = row.checked_add_signed(dy)?;
            if let Row::Track(i) = self.0.get(row)? {
                return Some(*i);
            }
        }
    }
}

/// Compact non-interactive overview in the folder's timeline lane.
pub(super) fn summary(
    p: &egui::Painter,
    row: Rect,
    doc: &DocView,
    members: &[usize],
    x_of: &impl Fn(f64) -> f32,
) {
    let p = p.with_clip_rect(row.intersect(p.clip_rect()));
    p.rect_filled(row, 0, ACCENT_A.gamma_multiply(0.08));
    let band = (row.height() - 12.) / members.len() as f32;
    for (j, &i) in members.iter().enumerate() {
        let t = &doc.tracks[i];
        let y = row.top() + 6. + (j as f32 + 0.5) * band;
        for clip in &t.clips {
            let left = x_of(clip.start as f64).max(row.left());
            let right = x_of(clip.end() as f64).min(row.right());
            if left < right {
                p.hline(
                    left..=right,
                    y,
                    Stroke::new(
                        (band - 1.).clamp(1., 6.),
                        clip.color.unwrap_or(t.color).gamma_multiply(0.75),
                    ),
                );
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Editor {
    previous: Option<String>,
    name: String,
    members: HashSet<TrackId>,
}

impl ArrangeView {
    pub(crate) fn editing_folder(&self) -> bool {
        self.folder_editor.is_some()
    }

    pub(super) fn folder_controls(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        model: &dyn UiModel,
        intents: &mut Intents,
    ) {
        let doc = model.doc();
        if doc.tracks.is_empty() || self.shell_modal_open || !ui.is_enabled() {
            self.folder_editor = None;
            return;
        }
        if ui
            .put(
                rect,
                Button::icon(Icon::Folder, "+ Folder")
                    .min_size(rect.size())
                    .tooltip("Create a track folder from selected tracks or clips"),
            )
            .clicked()
        {
            let sel = model.selection();
            let members = doc
                .tracks
                .iter()
                .filter(|t| {
                    if sel.is_empty() {
                        sel.track == Some(t.id)
                    } else {
                        t.clips.iter().any(|c| sel.contains(c.id))
                    }
                })
                .map(|t| t.id)
                .collect();
            self.folder_editor = Some(Editor {
                previous: None,
                name: String::new(),
                members,
            });
        }
        if let Some(editor) = &mut self.folder_editor
            && editor.show(ui.ctx(), doc, intents)
        {
            self.folder_editor = None;
        }
    }

    pub(super) fn folder_header(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        folder: &Folder,
        members: &[usize],
        doc: &DocView,
        intents: &mut Intents,
    ) {
        let id = ui.scope_id().with(("folder", &folder.name));
        let mut toggle = rect;
        toggle.max.x -= 52.;
        let hit = ui.interact(toggle, id, Sense::click());
        let verb = if folder.collapsed {
            "Expand"
        } else {
            "Collapse"
        };
        let label = format!("{verb} folder {} ({} tracks)", folder.name, members.len());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &label));
        ui.ctx()
            .accesskit_node_builder(hit.id, |n| n.set_expanded(!folder.collapsed));
        if hit.clicked() {
            intents.action(ModelAction::Folder(FolderEdit::Toggle(folder.name.clone())));
        }
        let p = ui.painter();
        p.rect_filled(
            rect,
            0,
            lerp_color(PANEL, ACCENT_A, if hit.hovered() { 0.25 } else { 0.13 }),
        );
        if hit.has_focus() {
            theme::paint_focus_ring(p, toggle.shrink(2.), theme::RADIUS_CONTROL);
        }
        hit.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label);
        let c = pos2(rect.left() + 14., rect.center().y);
        let arrow = if folder.collapsed {
            vec![c + vec2(-2., -5.), c + vec2(3., 0.), c + vec2(-2., 5.)]
        } else {
            vec![c + vec2(-5., -2.), c + vec2(0., 3.), c + vec2(5., -2.)]
        };
        p.add(Shape::line(arrow, Stroke::new(2., TEXT)));
        let count = p.text(
            toggle.right_center() - vec2(4., 0.),
            Align2::RIGHT_CENTER,
            members.len(),
            theme::medium(theme::FONT_SMALL),
            TEXT_DIM,
        );
        toggle.max.x = count.left() - 5.;
        p.with_clip_rect(toggle.intersect(p.clip_rect())).text(
            c + vec2(12., 0.),
            Align2::LEFT_CENTER,
            &folder.name,
            theme::semibold(theme::FONT_BODY),
            TEXT,
        );
        let edit = Rect::from_center_size(rect.right_center() - vec2(27., 0.), vec2(44., 22.));
        if ui
            .put(
                edit,
                Button::new("Edit")
                    .min_size(edit.size())
                    .full_name(format!("Edit folder {}", folder.name)),
            )
            .clicked()
        {
            self.folder_editor = Some(Editor {
                previous: Some(folder.name.clone()),
                name: folder.name.clone(),
                members: members.iter().map(|&i| doc.tracks[i].id).collect(),
            });
        }
    }
}

impl Editor {
    fn show(&mut self, ctx: &egui::Context, doc: &DocView, intents: &mut Intents) -> bool {
        let mut done = false;
        let editing = self.previous.is_some();
        let modal = egui::Modal::new(egui::Id::unique("track-folder-editor")).show(ctx, |ui| {
            ui.set_width(360.);
            ui.heading(if editing {
                "Edit track folder"
            } else {
                "New track folder"
            });
            let label = ui.label("Folder name");
            ui.add(
                egui::TextEdit::singleline(&mut self.name)
                    .desired_width(f32::INFINITY)
                    .char_limit(64),
            )
            .labelled_by(label.id);
            ui.label("Checked tracks move here. Audio routing stays the same.");
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 270.).clamp(72., 310.))
                .show(ui, |ui| {
                    for (i, t) in doc.tracks.iter().enumerate() {
                        let mut checked = self.members.contains(&t.id);
                        let mut text = format!("{}  {}", i + 1, t.name);
                        if let Some(folder) = &t.folder {
                            text.push_str(&format!("  ·  {}", folder.name));
                        }
                        if ui.checkbox(&mut checked, text).changed() {
                            if checked {
                                self.members.insert(t.id);
                            } else {
                                self.members.remove(&t.id);
                            }
                        }
                    }
                });
            ui.separator();
            let valid = check_name(doc, self.previous.as_deref(), self.name.trim()).and({
                if self.members.is_empty() {
                    Err("Choose at least one track.")
                } else {
                    Ok(())
                }
            });
            ui.label(
                valid
                    .err()
                    .map_or_else(|| format!("Tracks: {}", self.members.len()), str::to_owned),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        valid.is_ok(),
                        egui::Button::new(if editing {
                            "Apply changes"
                        } else {
                            "Create folder"
                        }),
                    )
                    .clicked()
                {
                    intents.action(ModelAction::Folder(FolderEdit::Set {
                        previous: self.previous.clone(),
                        name: self.name.clone(),
                        tracks: self.members.iter().copied().collect(),
                    }));
                    done = true;
                }
                if let Some(name) = &self.previous
                    && ui
                        .button("Ungroup")
                        .on_hover_text("Keep tracks and remove this folder")
                        .clicked()
                {
                    intents.action(ModelAction::Folder(FolderEdit::Ungroup(name.clone())));
                    done = true;
                }
                done |= ui.button("Cancel").clicked();
            });
        });
        done || modal.should_close()
    }
}
