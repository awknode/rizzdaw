use super::{
    AQUA, BG, Button, DragValue, LILAC, RichText, Sampler, TEXT, TEXT_DIM, Ui, field, note_name,
    signal, vec2,
};
use crate::sampler::{Layer, Loaded, layers::LIMIT};

impl Sampler {
    pub(super) fn keyboard(&mut self, ui: &mut Ui, height: f32) {
        ui.horizontal_wrapped(|ui| {
            signal::section(ui, "LAYER", AQUA);
            for i in 0..=self.others.len() {
                let p = self.layer(i).0;
                let name = p
                    .source
                    .path()
                    .and_then(|p| p.file_name()?.to_str())
                    .unwrap_or("Demo");
                let details = format!(
                    "{name} · {}–{} · velocity {}–{} · RR {}",
                    note_name(p.zone.keys[0]),
                    note_name(p.zone.keys[1]),
                    p.zone.velocity[0],
                    p.zone.velocity[1],
                    p.zone.group
                );
                if ui
                    .selectable_label(i == self.active, format!("{:02}", i + 1))
                    .on_hover_text(details)
                    .clicked()
                {
                    self.select_layer(i);
                }
            }
            let room = !self.loading() && self.others.len() + 1 < LIMIT;
            if ui
                .add_enabled(room, Button::new("Add sample…"))
                .on_hover_text("Add a pitched layer · or Ctrl-drag from the timeline")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Audio", &["wav", "flac", "mp3", "ogg"])
                    .pick_file()
                && let Err(e) = self.add_layer(path, None)
            {
                self.message = e;
            }
            if ui
                .add_enabled(room, Button::new("Duplicate"))
                .on_hover_text("Copy this layer, including its mapping")
                .clicked()
            {
                self.install_layers(Loaded {
                    layers: vec![Layer {
                        patch: self.patch.clone(),
                        audio: self.audio.clone(),
                    }],
                    active: 0,
                    append: true,
                });
            }
            if ui
                .add_enabled(
                    !self.loading() && !self.others.is_empty(),
                    Button::new("Remove layer"),
                )
                .clicked()
            {
                self.remove_layer();
            }
            ui.separator();
            if ui
                .button("Detect pitch")
                .on_hover_text("Estimate a single sustained note in this slice and set its root")
                .clicked()
            {
                let p = &mut self.patch;
                let pitch = self.audio.as_ref().and_then(|audio| {
                    audio.pitch(
                        p.edges[p.selected],
                        p.edges[p.selected + 1],
                        p.source.rate(),
                    )
                });
                if let Some((key, hz)) = pitch {
                    p.pitched = true;
                    p.root = key;
                    self.octave = key / 12;
                    self.message = format!("{hz:.1} Hz · root {} · before Pitch", note_name(key));
                } else {
                    self.message = "No steady pitch · select a sustained note".into();
                }
            }
        });
        let p = &mut self.patch;
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut p.pitched, "Chromatic")
                .on_hover_text("On: transpose this slice · off: consecutive slices from root");
            p.prune();
            field(ui, "Root", DragValue::new(&mut p.root).range(0..=112));
            let z = &mut p.zone;
            let [lo, hi] = &mut z.keys;
            field(ui, "Key from", DragValue::new(lo).range(0..=*hi));
            field(ui, "to", DragValue::new(hi).range(*lo..=127));
            let [lo, hi] = &mut z.velocity;
            field(ui, "Velocity from", DragValue::new(lo).range(1..=*hi));
            field(ui, "to", DragValue::new(hi).range(*lo..=127));
            let label = ui.label(signal::field("Round robin")).id;
            ui.add(DragValue::new(&mut z.group).range(0..=4))
                .labelled_by(label)
                .on_hover_text(
                    "0 stacks matching layers · 1–4 alternate within a group for each key",
                );
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut p.sustain, "Loop gate")
                .on_hover_text("Repeat during grid and MIDI notes; keyboard previews play once");
            let [lo, hi] = &mut p.zone.window;
            field(
                ui,
                "Loop in",
                DragValue::new(lo).range(0..=*hi - 1).suffix("%"),
            );
            field(
                ui,
                "Loop out",
                DragValue::new(hi).range(*lo + 1..=100).suffix("%"),
            );
            ui.checkbox(&mut p.zone.bounce, "Ping-pong");
            ui.separator();
            field(
                ui,
                "Play velocity",
                DragValue::new(&mut self.velocity).range(1..=127),
            );
            if ui
                .add_enabled(self.octave > 0, Button::new("Oct −"))
                .clicked()
            {
                self.octave -= 1;
            }
            if ui
                .add_enabled(self.octave < 10, Button::new("Oct +"))
                .clicked()
            {
                self.octave += 1;
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            ui.spacing_mut().button_padding.x = 1.;
            let width = ((ui.available_width() + 2.) / 12.).floor() - 2.;
            let first = self.octave * 12;
            for key in first..=(first + 11).min(127) {
                let sharp = matches!(key % 12, 1 | 3 | 6 | 8 | 10);
                let mapped = p.zone.accepts(key, self.velocity)
                    && (p.pitched || (p.root..p.root + p.count() as u8).contains(&key));
                let fill = if key == p.root {
                    AQUA
                } else if sharp {
                    BG
                } else if mapped {
                    TEXT
                } else {
                    TEXT_DIM
                };
                let text = if sharp && key != p.root { TEXT } else { BG };
                let name = format!("{}\n{key}", note_name(key));
                let button = Button::new(RichText::new(name).monospace().color(text))
                    .fill(fill)
                    .stroke((if mapped { 2. } else { 0. }, LILAC))
                    .min_size(vec2(width, height));
                if ui
                    .add(button)
                    .on_hover_text("Play matching layers · outline shows this layer's zone")
                    .clicked()
                    && self.triggers.len() < 32
                {
                    self.triggers.push((key, self.velocity));
                }
            }
        });
    }
}
