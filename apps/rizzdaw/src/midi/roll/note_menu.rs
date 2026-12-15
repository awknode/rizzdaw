use super::{Grid, LILAC, MAX_NOTES, MINT, MidiStudio, Note, pitch};
use egui::{Button, Modifiers, PointerButton, Popup, Response, RichText, Ui};

// Pattern edits can invalidate indices while a popup or pointer press is active.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    index: usize,
    revision: u64,
}

impl MidiStudio {
    pub(super) fn note_menu(&mut self, ui: &Ui, response: &Response, grid: &Grid, blocked: bool) {
        let id = Popup::default_response_id(response);
        if self.recording()
            || self.view.drag.is_some()
            || !ui.is_enabled()
            || ui.ctx().text_edit_focused()
            || !ui.input(|i| i.focused)
            || !ui.memory(|m| m.allows_interaction(ui.layer_id()))
        {
            self.view.erase = None;
            self.view.menu = None;
            Popup::close_id(ui.ctx(), id);
            return;
        }

        let revision = self.revision();
        let hit = || {
            let p = response.interact_pointer_pos()?;
            if !response.contains_pointer()
                || !response.interact_rect.contains(p)
                || !grid.rect.contains(p)
            {
                return None;
            }
            grid.hit(p, &self.pattern.notes)
                .map(|index| Target { index, revision })
        };
        if !blocked && ui.input(|i| i.modifiers == Modifiers::ALT) {
            if ui.input(|i| i.pointer.primary_pressed()) {
                self.view.erase = hit();
            }
            if response.clicked_by(PointerButton::Primary)
                && let Some(target) = self.view.erase.take()
                && hit() == Some(target)
            {
                self.delete_note(target.index);
                return;
            }
        }
        if blocked || !ui.input(|i| i.pointer.primary_down()) {
            self.view.erase = None;
        }

        if response.secondary_clicked() {
            self.view.menu = if !blocked || Popup::is_id_open(ui.ctx(), id) {
                hit()
            } else {
                None
            };
            if let Some(target) = self.view.menu {
                self.view.selected = Some(target.index);
            }
        }
        let Some(target) = self
            .view
            .menu
            .filter(|t| t.revision == revision && t.index < self.pattern.notes.len())
        else {
            Popup::close_id(ui.ctx(), id);
            self.view.menu = None;
            return;
        };
        response.context_menu(|ui| self.note_actions(ui, target.index));
        if !Popup::is_id_open(ui.ctx(), id) {
            self.view.menu = None;
        }
    }

    fn delete_note(&mut self, index: usize) {
        let before = self.pattern.clone();
        self.pattern.notes.remove(index);
        self.view.selected = None;
        self.checkpoint(before);
    }

    fn adjacent_copy(&self, note: Note) -> Result<Note, &'static str> {
        if self.view.lock && !self.pattern.in_scale(note.key) {
            return Err("Fit the note to the scale before duplicating it");
        }
        if self.pattern.notes.len() >= MAX_NOTES {
            return Err("Pattern full");
        }
        let start = note.start + note.duration;
        let end = start + note.duration;
        if end > self.length_ticks() {
            return Err("Extend the pattern to fit another note");
        }
        if self
            .pattern
            .notes
            .iter()
            .any(|n| n.key == note.key && n.start < end && n.start + n.duration > start)
        {
            return Err("Another note occupies this pitch immediately after the note");
        }
        Ok(Note { start, ..note })
    }

    fn note_actions(&mut self, ui: &mut Ui, index: usize) {
        let note = self.pattern.notes[index];
        ui.set_min_width(156.);
        ui.spacing_mut().interact_size.y = 23.;
        ui.colored_label(
            MINT,
            format!("{}   ·   Velocity {}", pitch(note.key), note.velocity),
        );
        let copy = self.adjacent_copy(note);
        let duplicate = ui
            .add_enabled(
                copy.is_ok(),
                Button::new(RichText::new("Duplicate note").color(LILAC)),
            )
            .on_hover_text("Place a copy immediately after this note");
        if let Err(reason) = copy {
            duplicate.on_disabled_hover_text(reason);
        } else if let Ok(copy) = copy
            && duplicate.clicked()
        {
            let before = self.pattern.clone();
            self.view.selected = Some(self.pattern.notes.len());
            self.pattern.notes.push(copy);
            self.checkpoint(before);
            ui.close();
            return;
        }
        ui.separator();
        for (label, velocity) in [
            ("Soft · 48", 48),
            ("Normal · 96", 96),
            ("Accent · 127", 127),
        ] {
            if ui
                .selectable_label(note.velocity == velocity, label)
                .clicked()
            {
                let before = self.pattern.clone();
                self.pattern.notes[index].velocity = velocity;
                self.checkpoint(before);
                ui.close();
                return;
            }
        }
        ui.separator();
        if ui
            .button("Delete note")
            .on_hover_text("Alt+click a note to erase it directly")
            .clicked()
        {
            self.delete_note(index);
            ui.close();
        }
    }
}

#[test]
fn duplicate_respects_capacity_pitch_and_pattern_end() {
    let mut studio = MidiStudio::default();
    let note = Note {
        key: 60,
        velocity: 96,
        start: 6720,
        duration: 480,
    };
    let copy = Note {
        start: 7200,
        ..note
    };
    studio.pattern.notes = vec![note, Note { key: 61, ..copy }];
    assert_eq!(studio.adjacent_copy(note), Ok(copy));
    assert!(studio.adjacent_copy(copy).is_err());
    studio.pattern.notes.push(Note {
        start: 7440,
        duration: 240,
        ..copy
    });
    assert!(studio.adjacent_copy(note).is_err());
    studio.pattern.notes = vec![note; MAX_NOTES];
    assert!(studio.adjacent_copy(note).is_err());
}
