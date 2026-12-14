//! Selection and edit dock. Keep the live timeline above the commands.
use super::{Page, Palette, Studio};
use rizz_core::{
    Clip, FadeShape, PPQ,
    edit::{ClipboardContents, TrimEdge},
};
use rune::{El, Key, KeyEvent, el};

#[derive(Default)]
pub struct State {
    pub group: std::collections::BTreeSet<rizz_core::ClipId>,
    clipboard: ClipboardContents,
    grid: usize,
    pub ghost: Option<[f32; 4]>,
}
const STEPS: [(&str, i64); 5] = [
    ("1/16", PPQ / 4),
    ("1/8", PPQ / 2),
    ("Beat", PPQ),
    ("Bar", 4 * PPQ),
    ("Tick", 1),
];

impl Studio {
    pub fn selected(&self) -> Option<&Clip> {
        self.song
            .doc()
            .tracks()
            .get(self.track)?
            .clips()
            .get(self.clip)
            .map(AsRef::as_ref)
    }
    pub(super) fn move_to(&mut self, id: rizz_core::ClipId, from: usize, to: usize, dx: i64) {
        let Some(track) = self.song.doc().tracks().get(to) else {
            return;
        };
        let dest = (from != to).then_some(track.id());
        self.run(|c| c.move_clip_to(id, dx, dest));
        if let Some(index) = self.song.doc().tracks()[to]
            .clips()
            .iter()
            .position(|c| c.id() == id)
        {
            self.select_clip(to, index);
        }
    }
    pub(super) fn drag_step(&self) -> i64 {
        STEPS[self.edit.grid].1
    }
    pub(super) fn apply_action(&mut self, cmd: &str) {
        let step = STEPS[self.edit.grid].1;
        let pos = self.position;
        let bpm = self.song.doc().tempo().get();
        let count = self.song.doc().tracks().len();
        match cmd {
            "select-all" => {
                self.edit.group = self
                    .song
                    .doc()
                    .tracks()
                    .iter()
                    .flat_map(|t| t.clips())
                    .map(|c| c.id())
                    .collect();
                if self.selected().is_none()
                    && let Some(i) = self
                        .song
                        .doc()
                        .tracks()
                        .iter()
                        .position(|t| !t.clips().is_empty())
                {
                    self.track = i;
                    self.clip = 0;
                }
                return;
            }
            "step" => {
                self.edit.grid = (self.edit.grid + 1) % STEPS.len();
                return;
            }
            "tempo-up" | "tempo-down" => {
                return self.run(|c| c.set_tempo(bpm + if cmd == "tempo-up" { 1. } else { -1. }));
            }
            "loop" => {
                let enabled = !self.song.doc().loop_enabled();
                let range = self
                    .song
                    .doc()
                    .loop_range()
                    .map(|(a, b)| (a.get(), b.get()))
                    .unwrap_or((0, self.song.end as i64));
                return self.run(|c| c.set_loop(Some(range), enabled));
            }
            "loop-1" | "loop-2" | "loop-4" | "loop-8" => {
                let bars = match cmd {
                    "loop-1" => 1,
                    "loop-2" => 2,
                    "loop-4" => 4,
                    _ => 8,
                };
                let start = pos / (4 * PPQ) * (4 * PPQ);
                return self.run(|c| {
                    c.set_loop(Some((start, start.saturating_add(bars * 4 * PPQ))), true)
                });
            }
            "track-add" => {
                self.run(|c| c.add_track(&format!("Audio {}", count + 1)).map(drop));
                if self.song.doc().tracks().len() > count {
                    self.select_track(count);
                    self.first = (count + 1).saturating_sub(self.visible_rows.get());
                }
                return;
            }
            _ => {}
        }
        let Some(track) = self.song.doc().tracks().get(self.track).map(|t| t.id()) else {
            self.notice = "Add a track first".into();
            return;
        };
        let mut select = None;
        if cmd == "paste" {
            let contents = self.edit.clipboard.clone();
            self.run(|c| {
                select = Some(c.paste_clip(&contents, track, pos)?);
                Ok(())
            });
        } else if matches!(cmd, "track-up" | "track-down") {
            let target = if cmd == "track-up" {
                self.track.saturating_sub(1)
            } else {
                (self.track + 1).min(count - 1)
            };
            self.run(|c| c.reorder_track(track, target));
            self.first = self
                .first
                .min(self.track)
                .max((self.track + 1).saturating_sub(self.visible_rows.get()));
        } else {
            let Some(clip) = self.selected() else {
                self.notice = "Select a clip first".into();
                return;
            };
            let id = clip.id();
            let mut range = (clip.start().get(), clip.end().get());
            let mut ids = vec![id];
            if self.edit.group.len() > 1 {
                if !matches!(cmd, "copy" | "cut" | "duplicate" | "delete" | "loop-clip") {
                    self.notice = "Select one clip for this edit".into();
                    return;
                }
                for other in self
                    .song
                    .doc()
                    .tracks()
                    .iter()
                    .flat_map(|t| t.clips())
                    .filter(|c| self.edit.group.contains(&c.id()) && c.id() != id)
                {
                    ids.push(other.id());
                    range.0 = range.0.min(other.start().get());
                    range.1 = range.1.max(other.end().get());
                }
            }
            let (a, b, curve) = (
                clip.fade_in().get(),
                clip.fade_out().get(),
                clip.fade_shape(),
            );
            let mut copied = None;
            self.run(|c| match cmd {
                "cut" | "copy" => {
                    let data = c.copy_selection(&ids)?;
                    if cmd == "cut" {
                        c.delete_selection(&ids)?;
                    }
                    copied = Some(data);
                    Ok(())
                }
                "duplicate" => {
                    select = Some(c.duplicate_selection(&ids)?);
                    Ok(())
                }
                "split" => {
                    select = Some(c.split_clip(id, pos)?);
                    Ok(())
                }
                "delete" => c.delete_selection(&ids),
                "left" => c.move_clip(id, -step),
                "right" => c.move_clip(id, step),
                "start-earlier" => c.trim_clip(id, TrimEdge::Start, -step),
                "start-later" => c.trim_clip(id, TrimEdge::Start, step),
                "end-earlier" => c.trim_clip(id, TrimEdge::End, -step),
                "end-later" => c.trim_clip(id, TrimEdge::End, step),
                "fade-in" => c.set_fade(id, a.saturating_add(step), b, curve),
                "fade-out" => c.set_fade(id, a, b.saturating_add(step), curve),
                "reset-fades" => c.set_fade(id, 0, 0, curve),
                "curve" => c.set_fade(
                    id,
                    a,
                    b,
                    if curve == FadeShape::Linear {
                        FadeShape::EqualPower
                    } else {
                        FadeShape::Linear
                    },
                ),
                "loop-clip" => c.set_loop(Some(range), true),
                _ => anyhow::bail!("Unknown edit"),
            });
            if let Some(data) = copied {
                self.edit.clipboard = data;
                self.notice = "Clip on clipboard  /  Paste at playhead".into();
            }
        }
        if let Some(id) = select
            && let Some(index) = self.song.doc().tracks()[self.track]
                .clips()
                .iter()
                .position(|c| c.id() == id)
        {
            self.select_clip(self.track, index);
        }
    }
}

pub fn shortcut(s: &mut Studio, event: &KeyEvent) -> bool {
    if !matches!(s.page, Page::Arrange | Page::Edit) {
        return false;
    }
    let action = match &event.key {
        Key::Command('a') => "select-all",
        Key::Command('c') => "copy",
        Key::Command('x') => "cut",
        Key::Command('v') => "paste",
        Key::Command('d') => "duplicate",
        Key::Delete => "delete",
        Key::Text(k) if k == "s" => "split",
        Key::Text(k) if k == "l" => "loop",
        Key::Text(k) if k == "i" => {
            s.detail = !s.detail;
            s.switch(Page::Arrange);
            return true;
        }
        Key::Command('+' | '=') => {
            s.zoom_at(true, None);
            return true;
        }
        Key::Command('-') => {
            s.zoom_at(false, None);
            return true;
        }
        Key::Command('0') => {
            s.zoom = 1;
            s.left = 0.;
            return true;
        }
        _ => return false,
    };
    s.apply_action(action);
    true
}

pub fn dock(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el().key("edit-dock").size(w, h).fill(p.panel);
    let clip = s.selected();
    let desc = clip.map_or_else(
        || "No clip selected".to_string(),
        |c| {
            format!(
                "{}    /    {} ticks    /    fades  {} : {}",
                c.name().chars().take(28).collect::<String>(),
                c.length().get(),
                c.fade_in().get(),
                c.fade_out().get()
            )
        },
    );
    let grid = format!("Step  {}", STEPS[s.edit.grid].0);
    let curve = if clip.is_some_and(|c| c.fade_shape() == FadeShape::Linear) {
        "Linear"
    } else {
        "Equal power"
    };
    let groups: [(&str, &[(&str, &str)]); 4] = [
        (
            "CLIP",
            &[
                ("copy", "Copy"),
                ("cut", "Cut"),
                ("paste", "Paste"),
                ("duplicate", "Duplicate"),
                ("split", "Split here"),
                ("delete", "Delete"),
            ],
        ),
        (
            "POSITION",
            &[
                ("step", &grid),
                ("left", "Move −"),
                ("right", "Move +"),
                ("start-earlier", "Start −"),
                ("start-later", "Start +"),
                ("end-earlier", "End −"),
                ("end-later", "End +"),
            ],
        ),
        (
            "FADES",
            &[
                ("fade-in", "Fade in +"),
                ("fade-out", "Fade out +"),
                ("curve", curve),
                ("reset-fades", "Clear fades"),
            ],
        ),
        (
            "SESSION",
            &[
                ("track-add", "Add track"),
                ("track-up", "Track up"),
                ("track-down", "Track down"),
                ("loop-clip", "Loop clip"),
                ("loop-1", "1 bar"),
                ("loop-2", "2 bars"),
                ("loop-4", "4 bars"),
                ("loop-8", "8 bars"),
            ],
        ),
    ];
    for (row, (name, commands)) in groups.into_iter().enumerate() {
        let y = 12. + row as f32 * 36.;
        panel = panel.child(
            p.label(name, 11., 700., p.dim)
                .absolute(18. * u, (y + 7.) * u),
        );
        for (i, &(key, label)) in commands.iter().enumerate() {
            panel = panel.child(
                p.control(key, label, 104., key == "step", move |s| {
                    s.apply_action(key)
                })
                .absolute((126. + 110. * i as f32) * u, y * u),
            );
        }
    }
    panel
        .child(
            p.label(desc, 12., 600., p.accent)
                .absolute(806. * u, 19. * u),
        )
        .child(
            p.label("Split and paste use the playhead", 12., 500., p.dim)
                .absolute(592. * u, 91. * u),
        )
}

pub fn transport(s: &Studio, p: &Palette) -> El {
    let u = p.scale;
    let bpm = s.song.doc().tempo().get();
    let mut tempo = el()
        .key("tempo")
        .role("slider")
        .label("Tempo in BPM")
        .focusable(true)
        .focus_ring(2., 1., p.accent)
        .size(73. * u, 28. * u)
        .a11y_value(format!("{bpm:.1} BPM"))
        .range_value(bpm, 20., 999.)
        .on_step(|s: &mut Studio, step, _| {
            let next = (s.song.doc().tempo().get() + step as f64).clamp(20., 999.);
            s.run(|c| c.set_tempo(next));
        })
        .on_set_value(|s: &mut Studio, value, _| s.run(|c| c.set_tempo(value)));
    for (i, (cmd, text)) in [("tempo-down", "−"), ("tempo-up", "+")]
        .into_iter()
        .enumerate()
    {
        tempo = tempo.child(
            p.control(cmd, text, 34., false, move |s| s.apply_action(cmd))
                .role("presentation")
                .focusable(false)
                .absolute(i as f32 * 39. * u, 0.),
        );
    }
    el().size(146. * u, 28. * u)
        .child(tempo.absolute(0., 0.))
        .child(
            p.control("loop", "Loop", 68., s.song.doc().loop_enabled(), |s| {
                s.apply_action("loop")
            })
            .label("Toggle loop")
            .absolute(78. * u, 0.),
        )
}
