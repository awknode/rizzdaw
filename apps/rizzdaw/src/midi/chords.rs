//! Chord stamps are ordinary pattern notes. Menu preferences never enter the song.
use super::{
    BAR, MidiStudio, Note, Pattern, Scale,
    roll::{NAMES, pitch},
};
use rizz_engine::music::scale::{Scale as Mode, degree_to_key};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Quality {
    #[default]
    Triad,
    Seventh,
    Sus2,
    Sus4,
    Add9,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Voice {
    #[default]
    Close,
    Open,
    Drop2,
    Spread,
}
#[derive(Clone, Copy)]
struct Stamp {
    degree: i32,
    octave: i32,
    quality: Quality,
    inversion: u8,
    voice: Voice,
    ms: u32,
    down: bool,
    beat: u32,
    beats: u32,
}
impl Default for Stamp {
    fn default() -> Self {
        Self {
            degree: 1,
            octave: 4,
            quality: Quality::Triad,
            inversion: 0,
            voice: Voice::Close,
            ms: 0,
            down: false,
            beat: 1,
            beats: 1,
        }
    }
}

fn mode(p: &Pattern) -> Mode {
    match p.scale {
        Scale::Chromatic | Scale::Major => Mode::Major,
        Scale::Minor => Mode::NaturalMinor,
        Scale::Dorian => Mode::Dorian,
        Scale::Pentatonic => Mode::MajorPentatonic,
    }
}

impl Stamp {
    fn keys(self, p: &Pattern) -> Result<Vec<u8>, &'static str> {
        let stack: &[i32] = match self.quality {
            Quality::Triad => &[0, 2, 4],
            Quality::Seventh => &[0, 2, 4, 6],
            Quality::Sus2 => &[0, 1, 4],
            Quality::Sus4 => &[0, 3, 4],
            Quality::Add9 => &[0, 2, 4, 8],
        };
        // Pentatonic roots are degrees 1, 2, 3, 5 and 6 of the parent major
        // scale. Stack thirds there, then require every tone in the chosen key.
        let (scale, degree) = if p.scale == Scale::Pentatonic {
            let degree = match self.degree {
                1..=3 => self.degree,
                4 | 5 => self.degree + 1,
                _ => return Err("Pentatonic has five degrees"),
            };
            (Mode::Major, degree)
        } else {
            (mode(p), self.degree)
        };
        let mut notes = Vec::new();
        for offset in stack {
            let k = degree_to_key(p.root, scale, degree + offset, self.octave)
                .ok_or("Choose a lower octave")?;
            if !p.in_scale(k) {
                return Err("Chord needs a missing scale tone · try another quality or degree");
            }
            notes.push(i32::from(k));
        }
        for _ in 0..self.inversion {
            let mut k = notes.remove(0);
            while k <= notes[notes.len() - 1] {
                k += 12;
            }
            notes.push(k);
        }
        let last = notes.len() - 1;
        match self.voice {
            Voice::Close => {}
            Voice::Open => notes[1] += 12,
            Voice::Drop2 => notes[last - 1] -= 12,
            Voice::Spread => {
                notes[0] -= 12;
                notes[last] += 12;
            }
        }
        notes.sort_unstable();
        notes
            .into_iter()
            .map(|k| {
                u8::try_from(k)
                    .ok()
                    .filter(|&key| key < 128 && p.in_scale(key))
                    .ok_or("Voicing outside MIDI range")
            })
            .collect()
    }

    fn stage(self, p: &Pattern, bpm: f64, degrees: &[i32]) -> Result<Pattern, &'static str> {
        if !bpm.is_finite() || bpm <= 0. || self.ms > 120 {
            return Err("Invalid tempo or strum");
        }
        let span = f64::from(self.ms) * bpm * 960. / 60000.;
        let length = self.beats * 960;
        let mut result = p.clone();
        for (i, &degree) in degrees.iter().enumerate() {
            let start = (self.beat - 1) * 960 + i as u32 * length;
            if start + length > p.bars * BAR || span.round() >= f64::from(length) {
                return Err("Extend the pattern or shorten the chord or strum");
            }
            let mut keys = Self { degree, ..self }.keys(p)?;
            if self.down {
                keys.reverse();
            }
            let gaps = (keys.len() - 1) as f64;
            for (j, key) in keys.into_iter().enumerate() {
                // Round each absolute offset once, keeping a common release.
                let offset = (span * j as f64 / gaps).round() as u32;
                result.notes.push(Note {
                    start: start + offset,
                    duration: length - offset,
                    key,
                    velocity: 96,
                });
            }
        }
        result
            .valid()
            .then_some(result)
            .ok_or("Chord would exceed the note budget")
    }
}

fn name(keys: &[u8]) -> String {
    let mask = keys.iter().fold(0u16, |m, k| m | (1 << (k % 12)));
    let shapes: &[(&[u8], &str)] = &[
        (&[0, 4, 7], ""),
        (&[0, 3, 7], "m"),
        (&[0, 3, 6], "dim"),
        (&[0, 4, 8], "aug"),
        (&[0, 4, 7, 11], "maj7"),
        (&[0, 4, 7, 10], "7"),
        (&[0, 3, 7, 10], "m7"),
        (&[0, 3, 6, 10], "m7♭5"),
        (&[0, 2, 7], "sus2"),
        (&[0, 5, 7], "sus4"),
        (&[0, 2, 4, 7], "add9"),
        (&[0, 2, 3, 7], "madd9"),
    ];
    for &k in keys {
        for &(shape, suffix) in shapes {
            if shape.iter().fold(0u16, |m, d| m | (1 << ((k + d) % 12))) == mask {
                return format!("{}{suffix}", NAMES[(k % 12) as usize]);
            }
        }
    }
    keys.iter()
        .take(5)
        .map(|&k| pitch(k))
        .collect::<Vec<_>>()
        .join(" ")
}

// Include both simultaneous attacks and staggered attacks with a common release.
fn lane(p: &Pattern) -> Vec<(u32, String)> {
    let mut events = std::collections::BTreeMap::new();
    for n in &p.notes {
        for event in [(false, n.start), (true, n.start + n.duration)] {
            events.entry(event).or_insert_with(Vec::new).push(n);
        }
    }
    let mut names = std::collections::BTreeMap::new();
    for group in events.values().filter(|g| g.len() >= 3) {
        let mut keys: Vec<_> = group.iter().map(|n| n.key).collect();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() >= 3
            && let Some(start) = group.iter().map(|n| n.start).min()
        {
            names.entry(start).or_insert_with(|| name(&keys));
        }
    }
    names.into_iter().collect()
}

impl MidiStudio {
    #[cfg(test)]
    pub(super) fn stamp_test_strum(&mut self) {
        self.stamp(
            Stamp {
                ms: 120,
                ..Stamp::default()
            },
            120.,
            &[1],
        )
        .unwrap();
    }

    fn stamp(&mut self, settings: Stamp, bpm: f64, degrees: &[i32]) -> Result<(), &'static str> {
        if self.recording() || self.editor_inactive || !self.keys_ready() {
            return Err("Finish the current edit first");
        }
        let next = settings.stage(&self.pattern, bpm, degrees)?;
        let before = std::mem::replace(&mut self.pattern, next);
        self.checkpoint(before);
        self.focus_notes();
        Ok(())
    }

    pub(super) fn chord_menu(&mut self, ui: &mut egui::Ui, bpm: f64) {
        ui.menu_button("Chords", |ui| {
            let id = ui.make_persistent_id("chord settings");
            let mut s = ui.data(|d| d.get_temp::<Stamp>(id)).unwrap_or_default();
            ui.set_width(298.);
            let key = mode(&self.pattern);
            ui.label(format!(
                "{} {key:?} · chromatic uses major",
                NAMES[self.pattern.root as usize]
            ));
            s.degree = s.degree.min(key.intervals().len() as i32);
            ui.add(
                egui::Slider::new(&mut s.degree, 1..=key.intervals().len() as i32).text("Degree"),
            );
            ui.add(egui::Slider::new(&mut s.octave, -1..=9).text("Octave"));
            ui.horizontal_wrapped(|ui| {
                for q in [
                    Quality::Triad,
                    Quality::Seventh,
                    Quality::Sus2,
                    Quality::Sus4,
                    Quality::Add9,
                ] {
                    ui.selectable_value(&mut s.quality, q, format!("{q:?}"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for v in [Voice::Close, Voice::Open, Voice::Drop2, Voice::Spread] {
                    ui.selectable_value(&mut s.voice, v, format!("{v:?}"));
                }
            });
            ui.add(egui::Slider::new(&mut s.inversion, 0..=3).text("Inversion"));
            ui.add(egui::Slider::new(&mut s.ms, 0..=120).text("Strum ms"));
            ui.checkbox(&mut s.down, "Down · high to low");
            ui.add(egui::Slider::new(&mut s.beat, 1..=self.pattern.bars * 4).text("Start beat"));
            ui.add(egui::Slider::new(&mut s.beats, 1..=4).text("Beats per chord"));
            let preview = s.keys(&self.pattern);
            match &preview {
                Ok(keys) => ui.label(format!("{} · {keys:?}", name(keys))),
                Err(reason) => ui.label(*reason),
            };
            if self.pattern.scale == Scale::Pentatonic {
                ui.label("Parent major chords · seven-degree presets unavailable");
            }
            // Glass Orchard: examples/styles/minimal/style.json, lead and bass.
            for (label, degrees) in [
                ("Stamp chord", std::slice::from_ref(&s.degree)),
                ("Light · Glass Orchard  1–3–6–4", &[1, 3, 6, 4][..]),
                ("Bass · 1–6–3–7", &[1, 6, 3, 7]),
                ("Pop · 1–5–6–4", &[1, 5, 6, 4]),
            ] {
                let available = if degrees.len() == 1 {
                    preview.is_ok()
                } else {
                    self.pattern.scale != Scale::Pentatonic
                };
                if ui
                    .add_enabled(available, egui::Button::new(label))
                    .clicked()
                {
                    match self.stamp(s, bpm, degrees) {
                        Ok(()) => ui.close(),
                        Err(e) => self.message = e.into(),
                    }
                }
            }
            ui.separator();
            ui.label("Chord track · bar:beat");
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (tick, label) in lane(&self.pattern) {
                        ui.label(format!(
                            "{}:{} {label}",
                            tick / BAR + 1,
                            tick % BAR / 960 + 1
                        ));
                    }
                });
            });
            ui.data_mut(|d| d.insert_temp(id, s));
        });
    }
}

#[cfg(test)]
mod tests;
