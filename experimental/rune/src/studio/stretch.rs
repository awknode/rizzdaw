//! Draft edits are local. Only Print changes the selected clip.
use super::{Palette, Studio};
use rizz_media::stretch::{Marker, Mode, Transform, estimate};
use rune::{El, Shape, canvas, el};

pub struct State {
    percent: i32,
    settings: Transform,
    active: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            percent: 100,
            settings: Transform::default(),
            active: 0,
        }
    }
}

impl State {
    // Insert into the widest interval with room on both axes.
    fn insert(&mut self) {
        let points = &mut self.settings.markers;
        if points.len() >= 8 {
            return;
        }
        let mut a = Marker {
            source: 0,
            destination: 0,
        };
        let mut best = None;
        let mut width = 1;
        for (i, b) in points
            .iter()
            .copied()
            .chain([Marker {
                source: 1000,
                destination: 1000,
            }])
            .enumerate()
        {
            let gap = (b.source - a.source).min(b.destination - a.destination);
            if gap > width {
                width = gap;
                best = Some((
                    i,
                    Marker {
                        source: a.source.midpoint(b.source),
                        destination: a.destination.midpoint(b.destination),
                    },
                ));
            }
            a = b;
        }
        if let Some((i, m)) = best {
            self.active = i;
            points.insert(i, m);
        }
    }

    fn adjust(&mut self, row: usize, delta: i32) {
        let t = &mut self.settings;
        match row {
            0 => self.percent = (self.percent + delta).clamp(50, 200),
            1 => t.semitones = (i32::from(t.semitones) + delta).clamp(-12, 12) as i8,
            2 => t.cents = (i32::from(t.cents) + delta).clamp(-99, 99) as i8,
            _ => {
                let Some(m) = t.markers.get_mut(self.active) else {
                    return;
                };
                let value = if row == 3 {
                    &mut m.source
                } else {
                    &mut m.destination
                };
                let old = *value;
                *value = (i32::from(old) + delta).clamp(1, 999) as u16;
                if t.validate().is_err() {
                    if row == 3 {
                        t.markers[self.active].source = old;
                    } else {
                        t.markers[self.active].destination = old;
                    }
                }
            }
        }
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let mut panel = el().key("stretch-editor").size(w, h).fill(p.panel).child(
        p.label("STRETCH & PITCH", 14., 780., p.accent)
            .absolute(20. * u, 20. * u),
    );
    let Some(clip) = s.selected() else {
        return panel.child(
            p.label("Select an audio clip in Arrange.", 16., 600., p.dim)
                .absolute(20. * u, 70. * u),
        );
    };
    let id = clip.id();
    let (audio, offset, n) = match s.song.ctl.stretch_source(id) {
        Ok(v) => v,
        Err(e) => {
            return panel.child(
                p.label(e.to_string(), 15., 600., p.dim)
                    .absolute(20. * u, 70. * u),
            );
        }
    };
    let a = &s.stretch;
    let t = &a.settings;
    let seconds = n as f64 / f64::from(audio.sample_rate());
    let title: String = clip.name().chars().take(25).collect();
    panel = panel.child(
        p.label(
            format!(
                "{title}    /    {:.3} s  →  {:.3} s    /    {} Hz",
                seconds,
                seconds * f64::from(a.percent) / 100.,
                audio.sample_rate()
            ),
            14.,
            640.,
            p.dim,
        )
        .absolute(184. * u, 19. * u),
    );
    let wave_h = h - 310. * u;
    let mut shape = Shape::new();
    for i in 0..500 {
        let bin = if t.reverse { 499 - i } else { i };
        let lo = offset + n * bin / 500;
        let hi = (offset + n * (bin + 1) / 500)
            .max(lo + 1)
            .min(audio.frames());
        let peak = (lo..hi)
            .step_by(hi.saturating_sub(lo).div_ceil(64).max(1))
            .map(|k| {
                audio.channel(0)[k]
                    .abs()
                    .max(audio.channel(audio.num_channels() - 1)[k].abs())
            })
            .fold(0., f32::max)
            .clamp(0.012, 1.);
        shape = shape.rounded_rect(
            [i as f32 * 2., 42. - peak * 40., 1.4, 80. * peak],
            0.,
            p.dim,
        );
    }
    for (i, m) in t.markers.iter().enumerate() {
        let color = if i == a.active { p.accent } else { p.dim };
        shape = shape
            .rounded_rect([f32::from(m.source) - 1., 0., 2., 84.], 0., color)
            .rounded_rect([f32::from(m.destination) - 1., 86., 2., 14.], 0., color);
    }
    panel = panel.child(
        el().size(w - 40. * u, wave_h)
            .fill(p.bg)
            .absolute(20. * u, 54. * u)
            .child(canvas(shape.view_box(1000., 100.)).size(w - 40. * u, wave_h)),
    );
    let y = h - 240. * u;
    let right = w - 512. * u;
    for (i, (label, mode)) in [
        ("Beats", Mode::Beats),
        ("Balanced", Mode::Balanced),
        ("Tonal", Mode::Tonal),
    ]
    .into_iter()
    .enumerate()
    {
        panel = panel.child(
            p.control(
                &format!("stretch-mode-{i}"),
                label,
                105.,
                t.mode == mode,
                move |s| s.stretch.settings.mode = mode,
            )
            .absolute((20. + 111. * i as f32) * u, y),
        );
    }
    panel = panel
        .child(
            p.control("stretch-reverse", "Reverse", 105., t.reverse, |s| {
                s.stretch.settings.reverse ^= true
            })
            .absolute(353. * u, y),
        )
        .child(
            p.label(
                "WARP    /    Source above · output below",
                13.,
                700.,
                p.accent,
            )
            .absolute(right, y + 6. * u),
        )
        .child(
            p.control("stretch-add", "+ Marker", 92., false, |s| {
                s.stretch.insert()
            })
            .absolute(w - 202. * u, y),
        )
        .child(
            p.control("stretch-remove", "Remove", 84., false, |s| {
                let a = &mut s.stretch;
                if !a.settings.markers.is_empty() {
                    a.settings.markers.remove(a.active);
                    a.active = a.active.saturating_sub(1);
                }
            })
            .absolute(w - 104. * u, y),
        );
    for i in 0..t.markers.len() {
        panel = panel.child(
            p.control(
                &format!("stretch-marker-{i}"),
                &(i + 1).to_string(),
                55.,
                a.active == i,
                move |s| s.stretch.active = i,
            )
            .absolute(right + 62. * u * i as f32, y + 42. * u),
        );
    }
    let mut rows = vec![
        ("Duration", format!("{} %", a.percent), 25),
        ("Semitones", format!("{:+}", t.semitones), 5),
        ("Cents", format!("{:+}", t.cents), 10),
    ];
    if let Some(m) = t.markers.get(a.active) {
        rows.push(("Source", format!("{:.1} %", f32::from(m.source) / 10.), 50));
        rows.push((
            "Output",
            format!("{:.1} %", f32::from(m.destination) / 10.),
            50,
        ));
    } else {
        panel = panel.child(
            p.label(
                "Add a marker to shift a hit without moving the ends.",
                14.,
                600.,
                p.dim,
            )
            .absolute(right, y + 88. * u),
        );
    }
    for (row, (label, value, step)) in rows.into_iter().enumerate() {
        let x = if row < 3 { 20. * u } else { right };
        let top = y + (42. + 42. * (if row < 3 { row } else { row - 2 }) as f32) * u;
        panel = panel
            .child(p.label(label, 14., 650., p.dim).absolute(x, top + 6. * u))
            .child(
                p.label(value, 15., 680., p.accent)
                    .absolute(x + 112. * u, top + 5. * u),
            );
        for (j, delta) in [-step, -1, 1, step].into_iter().enumerate() {
            let text = if row < 3 {
                format!("{delta:+}")
            } else {
                format!("{:+.1}", f64::from(delta) / 10.)
            };
            panel = panel.child(
                p.control(&format!("stretch-{row}-{j}"), &text, 56., false, move |s| {
                    s.stretch.adjust(row, delta)
                })
                .absolute(x + (200. + 62. * j as f32) * u, top),
            );
        }
    }
    let bottom = h - 54. * u;
    panel
        .child(
            p.control(
                "stretch-estimate",
                "Estimate BPM & key",
                162.,
                false,
                move |s| {
                    let result = estimate(&audio, offset, n);
                    let bpm = result
                        .bpm
                        .map_or_else(|| "Unknown BPM".into(), |b| format!("{b:.1} BPM"));
                    s.notice = format!(
                        "Source estimate: {bpm} · {}",
                        result.key.as_deref().unwrap_or("unknown key")
                    );
                },
            )
            .absolute(20. * u, bottom),
        )
        .child(
            p.label(
                "Print writes a new WAV. Undo restores the original clip.",
                13.,
                640.,
                p.dim,
            )
            .absolute(204. * u, bottom + 6. * u),
        )
        .child(
            p.control("stretch-reset", "Reset", 90., false, |s| {
                s.stretch = State::default()
            })
            .absolute(w - 274. * u, bottom),
        )
        .child(
            p.control("stretch-print", "Print to clip", 156., true, move |s| {
                let ratio = f64::from(s.stretch.percent) / 100.;
                let settings = s.stretch.settings.clone();
                s.run(|ctl| ctl.print_stretch(id, ratio, settings));
                if s.notice.is_empty() {
                    s.stretch = State::default();
                    s.notice = "Printed stretch · original audio retained".into();
                }
            })
            .absolute(w - 176. * u, bottom),
        )
}
