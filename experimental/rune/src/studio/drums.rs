//! Drum source editor. The current document owns all cells, including undo.
use super::{Palette, Studio};
use rune::{El, Tx, el};

pub struct State {
    velocity: u8,
    paint: bool,
    bank: usize,
    bar: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            velocity: 100,
            paint: false,
            bank: 0,
            bar: 0,
        }
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let doc = s.song.doc();
    let mut panel = el().key("drum-grid").size(w, h).fill(p.panel).child(
        p.label("RIZZ RACK", 14., 780., p.accent)
            .absolute(20. * u, 19. * u),
    );
    let mut clips = Vec::new();
    for (i, track) in doc.tracks().iter().enumerate() {
        for (j, clip) in track.clips().iter().enumerate() {
            if clip
                .passthrough()
                .as_json()
                .is_some_and(|json| json.contains("\"org.rizzdaw.rack\""))
            {
                clips.push((i, j));
            }
        }
    }
    let count = clips.len();
    if count == 0 {
        return panel.child(
            p.label(
                "Open a project with embedded drum clips, such as Night Market.",
                16.,
                600.,
                p.dim,
            )
            .absolute(20. * u, 74. * u),
        );
    }
    let current = clips
        .iter()
        .position(|&pair| pair == (s.track, s.clip))
        .unwrap_or(0);
    let (lane, index) = clips[current];
    let track = &doc.tracks()[lane];
    let clip = &track.clips()[index];
    let id = clip.id();
    for (key, label, x, dest) in [
        ("drum-prev", "‹ Clip", 128., (current + count - 1) % count),
        ("drum-next", "Clip ›", 270., (current + 1) % count),
    ] {
        let (i, j) = clips[dest];
        panel = panel.child(
            p.control(key, label, 68., false, move |s| {
                s.select_clip(i, j);
                s.drums.bank = 0;
                s.drums.bar = 0;
            })
            .absolute(x * u, 14. * u),
        );
    }
    let title = format!("{}   /   {}", track.name(), clip.name())
        .chars()
        .take(31)
        .collect::<String>();
    let tick = clip.start().get();
    panel = panel
        .child(
            p.label(format!("{} / {count}", current + 1), 12., 650., p.dim)
                .absolute(208. * u, 20. * u),
        )
        .child(p.label(title, 15., 700., p.dim).absolute(356. * u, 18. * u))
        .child(
            p.label(
                format!("At bar {}", tick / (rizz_core::PPQ * 4) + 1),
                12.,
                650.,
                p.dim,
            )
            .absolute(w - 225. * u, 20. * u),
        )
        .child(
            p.control("drum-cue", "Cue clip", 110., false, move |s| {
                s.select_clip(lane, index);
                s.seek(tick);
            })
            .absolute(w - 130. * u, 14. * u),
        );
    let rack = match s.song.ctl.drum_rack(id) {
        Ok(rack) => rack,
        Err(error) => {
            return panel.child(
                p.label(error.to_string(), 15., 600., p.dim)
                    .absolute(20. * u, 80. * u),
            );
        }
    };

    let velocity = s.drums.velocity;
    let paint = s.drums.paint;
    panel = panel
        .child(
            p.label("VELOCITY", 12., 700., p.dim)
                .absolute(20. * u, 67. * u),
        )
        .child(
            p.control("drum-softer", "−", 32., false, |s| {
                s.drums.velocity = (s.drums.velocity - 1).max(1)
            })
            .absolute(108. * u, 60. * u),
        )
        .child(
            p.label(format!("{velocity:03}"), 14., 730., p.accent)
                .absolute(151. * u, 66. * u),
        )
        .child(
            p.control("drum-louder", "+", 32., false, |s| {
                s.drums.velocity = (s.drums.velocity + 1).min(127)
            })
            .absolute(190. * u, 60. * u),
        )
        .child(
            p.control("drum-toggle", "Toggle", 78., !paint, |s| {
                s.drums.paint = false
            })
            .absolute(470. * u, 60. * u),
        )
        .child(
            p.control("drum-paint", "Paint", 74., paint, |s| s.drums.paint = true)
                .absolute(554. * u, 60. * u),
        );
    for (i, v) in [40, 80, 100, 127].into_iter().enumerate() {
        panel = panel.child(
            p.control(
                &format!("drum-velocity-{v}"),
                &v.to_string(),
                46.,
                velocity == v,
                move |s| s.drums.velocity = v,
            )
            .absolute((244. + i as f32 * 52.) * u, 60. * u),
        );
    }
    let bar = s.drums.bar.min(rack.bars() as usize - 1);
    let banks = rack.pads.len().div_ceil(4);
    let bank = s.drums.bank.min(banks - 1);
    let rows = (rack.pads.len() - bank * 4).min(4);
    let next = (bank + 1) % banks;
    if banks > 1 {
        panel = panel.child(
            p.control(
                "drum-bank",
                &format!("Pads {} / {banks}  ›", bank + 1),
                108.,
                false,
                move |s| s.drums.bank = next,
            )
            .absolute(w - 360. * u, 60. * u),
        );
    }
    for page in 0..rack.bars() as usize {
        panel = panel.child(
            p.control(
                &format!("drum-bar-{page}"),
                &format!("Bar {}", page + 1),
                52.,
                bar == page,
                move |s| s.drums.bar = page,
            )
            .absolute(w - (244. - page as f32 * 57.) * u, 60. * u),
        );
    }

    let left = 146. * u;
    let pitch = (w - left - 14. * u) / 16.;
    let height = (h - 182. * u) / 4.;
    for col in 0..16 {
        let x = left + col as f32 * pitch;
        let down = col % 4 == 0;
        let step = bar * 16 + col;
        panel = panel.child(
            p.label(
                format!("{:02}", step + 1),
                12.,
                700.,
                if down { p.accent } else { p.dim },
            )
            .absolute(x + pitch / 2. - 10. * u, 110. * u),
        );
        for row in 0..rows {
            let pad_index = bank * 4 + row;
            let pad = &rack.pads[pad_index];
            let y = 136. * u + row as f32 * height;
            let color = if rack.audible(pad_index) {
                p.accent
            } else {
                p.dim
            };
            if col == 0 {
                let tag = if !rack.audible(pad_index) {
                    "   off"
                } else if pad.solo {
                    "   solo"
                } else {
                    ""
                };
                panel = panel.child(
                    p.label(
                        format!("{:02}   {}{tag}", pad_index + 1, pad.sound),
                        14.,
                        700.,
                        color,
                    )
                    .absolute(20. * u, y + height * 0.5 - 11. * u),
                );
            }
            let source = if pad.cycle == 0 {
                step
            } else {
                step % usize::from(pad.cycle)
            };
            let value = pad.page(source / 16)[source % 16];
            let hit = value != 0;
            let target = if paint || !hit { velocity } else { 0 };
            let width = pitch - if col % 4 == 3 { 10. * u } else { 5. * u };
            let cell_h = height - 6. * u;
            let fill = if hit {
                p.panel.mix(color, 0.52 + 0.48 * f32::from(value) / 127.)
            } else {
                p.bg.mix(p.dim, if down { 0.20 } else { 0.09 })
            };
            let mut cell = el()
                .key(format!("drum-step-{pad_index}-{step}"))
                .role("button")
                .label(format!(
                    "Pad {} {}, step {}, velocity {value}",
                    pad_index + 1,
                    pad.sound,
                    step + 1
                ))
                .size(width, cell_h)
                .center()
                .radius(5. * u)
                .fill(fill)
                .focusable(true)
                .focus_ring(2., 1., color)
                .hover_fill(fill.mix(color, 0.32))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.select_clip(lane, index);
                    s.run(|ctl| ctl.set_drum_step(id, pad_index, step, target));
                    tx.instant();
                });
            if hit {
                cell = cell
                    .child(p.label(value.to_string(), 13., 700., p.bg))
                    .child(
                        el().size((width - 12. * u) * f32::from(value) / 127., 3. * u)
                            .fill(p.bg)
                            .absolute(6. * u, cell_h - 8. * u),
                    );
            }
            panel = panel.child(cell.absolute(x, y));
        }
    }
    let hint = if paint {
        "Paint sets each step to the selected velocity."
    } else {
        "Click to add or clear a hit. Choose Paint to change its velocity."
    };
    panel
        .child(
            p.label(hint, 12., 600., p.dim)
                .absolute(20. * u, h - 31. * u),
        )
        .child(
            p.label(
                format!(
                    "1/16    ·    Swing {}%    ·    {} steps",
                    rack.swing,
                    rack.steps()
                ),
                12.,
                650.,
                p.accent,
            )
            .absolute(w - 233. * u, h - 31. * u),
        )
}
