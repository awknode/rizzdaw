//! Native slice editor. The draft follows selection; printing commits audio.
use super::{Page, Palette, Studio};
use rizz_core::{ClipId, MediaId};
use rizz_engine::rack::Rack;
use rune::{El, Shape, canvas, el};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Source {
    clip: ClipId,
    media: MediaId,
    offset: usize,
    frames: usize,
}

impl Source {
    fn even(self) -> [usize; 17] {
        std::array::from_fn(|i| self.frames * i / 16)
    }
}

// Seek a sharp stereo energy rise near each beat division. Disjoint search
// windows keep quiet beats on the grid and never collapse adjacent slices.
fn snap_attacks(left: &[f32], right: &[f32], rate: u32, mut cuts: [usize; 17]) -> [usize; 17] {
    let radius = (left.len() / 48).min(rate as usize / 12);
    let window = (rate as usize / 500).min(radius);
    if window == 0 {
        return cuts;
    }
    let level = |i: usize| left[i].abs().max(right[i].abs());
    for edge in &mut cuts[1..16] {
        let lo = *edge - radius;
        let hi = *edge + radius;
        let mut before: f32 = (lo - window..lo).map(level).sum();
        let mut after: f32 = (lo..lo + window).map(level).sum();
        let mut best = window as f32 * 0.01;
        for i in lo..=hi {
            let score = after - 2. * before;
            if score > best {
                best = score;
                *edge = i;
            }
            before += level(i) - level(i - window);
            after += level(i + window) - level(i);
        }
    }
    cuts
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Strike {
    pad: usize,
    velocity: u8,
    repeats: u8,
}

fn ordered() -> [Option<Strike>; 16] {
    std::array::from_fn(|pad| {
        Some(Strike {
            pad,
            velocity: 127,
            repeats: 1,
        })
    })
}

pub struct State {
    pad: usize,
    pitch: [i8; 16],
    attack: [u16; 16],
    decay: [u16; 16],
    gain: [i8; 16],
    reverse: [bool; 16],
    cuts: Option<(Source, [usize; 17])>,
    nudge: usize,
    velocity: u8,
    repeats: u8,
    swing: u8,
    steps: [Option<Strike>; 16],
}

impl Default for State {
    fn default() -> Self {
        Self {
            pad: 0,
            pitch: [0; 16],
            attack: [0; 16],
            decay: [0; 16],
            gain: [0; 16],
            reverse: [false; 16],
            cuts: None,
            nudge: 128,
            velocity: 127,
            repeats: 1,
            swing: 0,
            steps: ordered(),
        }
    }
}

impl State {
    fn boundaries(&self, source: Source) -> [usize; 17] {
        self.cuts
            .filter(|(src, _)| *src == source)
            .map_or_else(|| source.even(), |(_, cuts)| cuts)
    }

    fn move_cut(&mut self, source: Source, edge: usize, forward: bool) {
        let mut cuts = self.boundaries(source);
        let lo = if edge == 0 { 0 } else { cuts[edge - 1] + 1 };
        let hi = if edge == 16 {
            source.frames
        } else {
            cuts[edge + 1] - 1
        };
        cuts[edge] = if forward {
            cuts[edge].saturating_add(self.nudge).min(hi)
        } else {
            cuts[edge].saturating_sub(self.nudge).max(lo)
        };
        self.cuts = Some((source, cuts));
    }

    fn place(&mut self, i: usize) {
        let hit = Strike {
            pad: self.pad,
            velocity: self.velocity,
            repeats: self.repeats,
        };
        self.steps[i] = (self.steps[i] != Some(hit)).then_some(hit);
    }

    fn rack(&self) -> anyhow::Result<Rack> {
        let mut rack = Rack::preset("empty").map_err(anyhow::Error::msg)?;
        rack.resize(16, 16).map_err(anyhow::Error::msg)?;
        rack.swing = self.swing;
        for (i, pad) in rack.pads.iter_mut().enumerate() {
            pad.sound = format!("slice:{}", i + 1);
            pad.pitch = self.pitch[i];
            pad.attack_ms = self.attack[i];
            pad.decay_ms = self.decay[i];
            pad.gain_db = f32::from(self.gain[i]);
            for (col, step) in self.steps.iter().enumerate() {
                if let Some(hit) = step.filter(|hit| hit.pad == i) {
                    pad.steps[col] = hit.velocity;
                    pad.expression[0].ratchets[col] = hit.repeats;
                }
            }
        }
        Ok(rack)
    }
}

fn print(s: &mut Studio, source: Source, single: bool) {
    let mut printed = None;
    let rack = s.sampler.rack();
    let hit = single.then_some(s.sampler.pad);
    let reverse = s.sampler.reverse;
    let cuts = s.sampler.boundaries(source);
    s.run(|ctl| {
        printed = Some(ctl.print_sampler_cuts(source.clip, &rack?, hit, cuts, reverse)?);
        Ok(())
    });
    if let Some(id) = printed
        && let Some(index) = s.song.doc().tracks()[s.track]
            .clips()
            .iter()
            .position(|c| c.id() == id)
    {
        s.select_clip(s.track, index);
        s.switch(Page::Arrange);
        s.seek(s.anchor);
        if s.notice.is_empty() {
            s.notice = "Sampler print added at track end".into();
        }
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    view_inner(s, p, w, h)
        .accepts_payload(|_: &Studio, payload| payload.is::<super::browser::BrowserFileDrag>())
        .on_payload_drop_as(
            |s: &mut Studio,
             drag: &super::browser::BrowserFileDrag,
             _point: rune::PointerEvent,
             tx: &mut rune::Tx| {
                let tick = s.position;
                let track = (!s.song.doc().tracks().is_empty()).then_some(s.track);
                super::browser::start_file_import(
                    s,
                    &drag.path,
                    track,
                    tick,
                    super::browser::ImportDestination::Sampler,
                );
                tx.instant();
            },
        )
}

fn view_inner(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let a = &s.sampler;
    let mut panel = el().key("slice-editor").size(w, h).fill(p.panel).child(
        p.label("SLICE SAMPLER", 14., 780., p.accent)
            .absolute(20. * u, 20. * u),
    );
    let Some((track, clip)) = s
        .song
        .doc()
        .tracks()
        .get(s.track)
        .and_then(|t| t.clips().get(s.clip).map(|c| (t, c)))
    else {
        return panel.child(
            p.label(
                "Select an audio clip in Arrange to map its slices.",
                16.,
                600.,
                p.dim,
            )
            .absolute(20. * u, 76. * u),
        );
    };
    let id = clip.id();
    let name: String = format!("{}   /   {}", track.name(), clip.name())
        .chars()
        .take(40)
        .collect();
    panel = panel.child(p.label(name, 15., 650., p.dim).absolute(176. * u, 19. * u));
    let (audio, range) = match s.song.ctl.sampler_region(id) {
        Ok(region) => region,
        Err(e) => {
            return panel.child(
                p.label(e.to_string(), 15., 650., p.dim)
                    .absolute(20. * u, 76. * u),
            );
        }
    };
    let frames = range.len();
    let source = Source {
        clip: id,
        media: clip.media(),
        offset: range.start,
        frames,
    };
    let cuts = a.boundaries(source);
    let pad = a.pad;
    let rate = audio.sample_rate();
    let pitch = (w - 36. * u) / 16.;
    let wave_h = h - 364. * u;
    let y = 56. * u + wave_h;
    let edit_y = y + 36. * u;
    for (k, name) in ["Start", "End"].iter().enumerate() {
        let edge = pad + k;
        let x = (20. + k as f32 * 188.) * u;
        panel = panel.child(
            p.label(format!("{name} {}", cuts[edge]), 12., 650., p.dim)
                .absolute(x + 36. * u, edit_y + 6. * u),
        );
        for (forward, sign, offset) in [(false, "−", 0.), (true, "+", 148.)] {
            panel = panel.child(
                p.control(
                    &format!("sampler-cut-{k}-{forward}"),
                    sign,
                    28.,
                    false,
                    move |s| {
                        s.sampler.move_cut(source, edge, forward);
                    },
                )
                .absolute(x + offset * u, edit_y),
            );
        }
    }
    let input = audio.clone();
    let input_range = range.clone();
    panel = panel
        .child(
            p.control(
                "sampler-nudge",
                &format!("± {} frames", a.nudge),
                112.,
                false,
                |s| {
                    s.sampler.nudge = match s.sampler.nudge {
                        1 => 128,
                        128 => 1024,
                        _ => 1,
                    };
                },
            )
            .absolute(398. * u, edit_y),
        )
        .child(
            p.control("sampler-snap", "Snap attacks", 112., false, move |s| {
                let left = &input.channel(0)[input_range.clone()];
                let right = &input.channel(input.num_channels() - 1)[input_range.clone()];
                s.sampler.cuts = Some((source, snap_attacks(left, right, rate, source.even())));
            })
            .absolute(520. * u, edit_y),
        )
        .child(
            p.control("sampler-even", "Even cuts", 90., false, |s| {
                s.sampler.cuts = None
            })
            .absolute(642. * u, edit_y),
        )
        .child(
            p.label(
                format!(
                    "Pad {:02}  ·  {:.1} ms",
                    pad + 1,
                    (cuts[pad + 1] - cuts[pad]) as f64 * 1000. / f64::from(rate)
                ),
                12.,
                650.,
                p.dim,
            )
            .absolute(748. * u, edit_y + 6. * u),
        )
        .child(
            p.control(
                "sampler-reverse-pad",
                "Reverse pad",
                112.,
                a.reverse[pad],
                move |s| s.sampler.reverse[pad] = !s.sampler.reverse[pad],
            )
            .absolute(w - 132. * u, edit_y),
        );
    panel = panel
        .child(
            p.label(
                format!(
                    "PRE-GAIN     {:.3} s    /    {} Hz",
                    frames as f64 / f64::from(rate),
                    rate
                ),
                12.,
                650.,
                p.dim,
            )
            .absolute(w - 414. * u, 21. * u),
        )
        .child(
            p.control(
                "sampler-reverse",
                "Reverse all",
                132.,
                a.reverse.iter().all(|&r| r),
                |s| {
                    let reverse = !s.sampler.reverse.iter().all(|&r| r);
                    s.sampler.reverse.fill(reverse);
                },
            )
            .absolute(w - 152. * u, 14. * u),
        );

    // Bound waveform work even on a long clip. Every bin is inside the
    // exact half-open region used by the engine's slice voice.
    for i in 0..16 {
        let x = 20. * u + i as f32 * pitch;
        let active = i == a.pad;
        let start = range.start + cuts[i];
        let n = cuts[i + 1] - cuts[i];
        let mut wave = Shape::new();
        let color = if active { p.accent } else { p.dim };
        for j in 0..24 {
            let bin = if a.reverse[i] { 23 - j } else { j };
            let lo = start + n * bin / 24;
            let hi = (start + n * (bin + 1) / 24).max(lo + 1);
            let peak = (lo..hi)
                .step_by((hi - lo).div_ceil(64))
                .map(|k| {
                    audio.channel(0)[k]
                        .abs()
                        .max(audio.channel(audio.num_channels() - 1)[k].abs())
                })
                .fold(0., f32::max)
                .clamp(0.015, 1.);
            wave = wave.rounded_rect(
                [j as f32 * 3., 50. * (1. - peak), 2., 100. * peak],
                0.5,
                color,
            );
        }
        let width = pitch - 4. * u;
        panel = panel
            .child(
                el().size(width, wave_h)
                    .fill(if active {
                        p.bg.mix(p.accent, 0.14)
                    } else {
                        p.bg
                    })
                    .absolute(x, 48. * u)
                    .child(canvas(wave.view_box(72., 100.)).size(width, wave_h)),
            )
            .child(
                p.control(
                    &format!("sampler-pad-{i}"),
                    &format!("{}{:02}", if a.reverse[i] { "← " } else { "" }, i + 1),
                    width / u,
                    active,
                    move |s| s.sampler.pad = i,
                )
                .absolute(x, y),
            )
            .child(
                p.label(
                    format!("{:02}", i + 1),
                    12.,
                    650.,
                    if i % 4 == 0 { p.accent } else { p.dim },
                )
                .absolute(x + 4. * u, y + 167. * u),
            )
            .child(
                p.control(
                    &format!("sampler-step-{i}"),
                    &a.steps[i].map_or_else(
                        || "–".into(),
                        |v| {
                            if v.repeats == 1 {
                                format!("{:02}", v.pad + 1)
                            } else {
                                format!("{:02} ×{}", v.pad + 1, v.repeats)
                            }
                        },
                    ),
                    width / u,
                    a.steps[i].is_some_and(|v| v.pad == pad),
                    move |s| s.sampler.place(i),
                )
                .absolute(x, y + 190. * u),
            );
        if let Some(hit) = a.steps[i] {
            panel = panel.child(
                el().size(width * f32::from(hit.velocity) / 127., 3. * u)
                    .fill(p.accent)
                    .absolute(x, y + 221. * u),
            );
        }
    }
    let y = y + 40. * u;
    panel = panel.child(
        p.label(format!("PAD {:02}", pad + 1), 13., 750., p.accent)
            .absolute(20. * u, y + 52. * u),
    );
    let values = [
        format!("Pitch {:+} st", a.pitch[pad]),
        format!("Gain {:+} dB", a.gain[pad]),
        if a.decay[pad] == 0 {
            "Full tail".into()
        } else {
            format!("Decay {} ms", a.decay[pad])
        },
        format!("Swing {}%", a.swing),
        format!("Attack {} ms", a.attack[pad]),
    ];
    for (k, label) in values.iter().enumerate() {
        let x = 110. * u + k as f32 * (w - 110. * u) / values.len() as f32;
        panel = panel.child(
            p.label(label, 13., 650., p.dim)
                .absolute(x + 40. * u, y + 52. * u),
        );
        for (delta, sign, offset) in [(-1, "−", 0.), (1, "+", 157.)] {
            panel = panel.child(
                p.control(
                    &format!("sampler-adjust-{k}-{delta}"),
                    sign,
                    30.,
                    false,
                    move |s| {
                        let a = &mut s.sampler;
                        match k {
                            0 => a.pitch[pad] = (a.pitch[pad] + delta).clamp(-12, 12),
                            1 => a.gain[pad] = (a.gain[pad] + delta).clamp(-60, 6),
                            2 => {
                                a.decay[pad] = a.decay[pad]
                                    .saturating_add_signed(i16::from(delta) * 25)
                                    .min(2000)
                            }
                            3 => a.swing = a.swing.saturating_add_signed(delta * 5).min(60),
                            _ => {
                                a.attack[pad] = a.attack[pad]
                                    .saturating_add_signed(i16::from(delta) * 5)
                                    .min(200)
                            }
                        }
                    },
                )
                .absolute(x + offset * u, y + 46. * u),
            );
        }
    }
    panel
        .child(
            p.label(
                "1 BAR    /    Tap to place · repeat to clear",
                13.,
                650.,
                p.dim,
            )
            .absolute(20. * u, y + 96. * u),
        )
        .child(
            p.control(
                "sampler-velocity",
                &format!("Velocity {}", a.velocity),
                106.,
                false,
                |s| {
                    s.sampler.velocity = match s.sampler.velocity {
                        127 => 96,
                        96 => 64,
                        64 => 32,
                        _ => 127,
                    };
                },
            )
            .absolute(306. * u, y + 88. * u),
        )
        .child(
            p.control(
                "sampler-repeats",
                &format!("Repeat ×{}", a.repeats),
                98.,
                false,
                |s| {
                    s.sampler.repeats = s.sampler.repeats % 4 + 1;
                },
            )
            .absolute(420. * u, y + 88. * u),
        )
        .child(
            p.control("sampler-sequence", "In order", 88., false, |s| {
                s.sampler.steps = ordered()
            })
            .absolute(w - 298. * u, y + 88. * u),
        )
        .child(
            p.control("sampler-flip", "Flip order", 88., false, |s| {
                s.sampler.steps.reverse()
            })
            .absolute(w - 202. * u, y + 88. * u),
        )
        .child(
            p.control("sampler-clear", "Clear", 78., false, |s| {
                s.sampler.steps.fill(None)
            })
            .absolute(w - 106. * u, y + 88. * u),
        )
        .child(
            p.label(
                "Print appends a new audio clip at track end. Only printed audio is saved.",
                13.,
                600.,
                p.dim,
            )
            .absolute(20. * u, y + 211. * u),
        )
        .child(
            p.control("sampler-print-pad", "Print pad", 112., false, move |s| {
                print(s, source, true)
            })
            .absolute(w - 272. * u, y + 203. * u),
        )
        .child(
            p.control("sampler-print-bar", "Print bar", 130., true, move |s| {
                print(s, source, false)
            })
            .absolute(w - 150. * u, y + 203. * u),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack_snap_uses_right_channel_and_leaves_quiet_edges_on_grid() {
        let left = vec![0.; 16000];
        let mut right = left.clone();
        right[1111..1211].fill(0.5);
        let grid = std::array::from_fn(|i| i * 1000);
        let snapped = snap_attacks(&left, &right, 48000, grid);
        assert_eq!(snapped[1], 1111);
        assert_eq!(snapped[2..], grid[2..]);
    }

    #[test]
    fn manual_edits_cannot_cross_neighbors_or_follow_a_retrim() {
        let source = Source {
            clip: ClipId::new(),
            media: MediaId::new(),
            offset: 0,
            frames: 1600,
        };
        let mut draft = State::default();
        draft.move_cut(source, 1, true);
        assert_eq!(draft.boundaries(source)[1], 199);
        draft.move_cut(source, 2, false);
        assert_eq!(draft.boundaries(source)[2], 200);
        assert_eq!(
            draft.boundaries(Source {
                offset: 1,
                ..source
            })[1],
            100
        );
    }

    #[test]
    fn changing_a_strike_updates_expression_and_flip_moves_it_with_the_note() -> anyhow::Result<()>
    {
        let mut draft = State {
            velocity: 64,
            repeats: 3,
            ..Default::default()
        };
        draft.place(0);
        draft.steps.reverse();
        let rack = draft.rack()?;
        rack.validate().map_err(anyhow::Error::msg)?;
        assert_eq!(rack.pads[0].steps[15], 64);
        assert_eq!(rack.pads[0].expression[0].ratchets[15], 3);
        assert_eq!(rack.pads[0].steps[0], 0);
        draft.place(15);
        assert!(draft.steps[15].is_none());
        Ok(())
    }

    #[test]
    fn placing_replaces_and_toggling_clears_without_retuning_other_slices() -> anyhow::Result<()> {
        let mut draft = State {
            pad: 15,
            ..Default::default()
        };
        draft.pitch[15] = -12;
        draft.attack[15] = 50;
        draft.place(0);
        let rack = draft.rack()?;
        rack.validate().map_err(anyhow::Error::msg)?;
        assert_eq!(rack.pads[0].steps[0], 0);
        assert_eq!(rack.pads[0].pitch, 0);
        assert_eq!(rack.pads[15].steps[0], 127);
        assert_eq!(rack.pads[15].sound, "slice:16");
        assert_eq!(rack.pads[15].pitch, -12);
        assert_eq!(rack.pads[15].attack_ms, 50);
        draft.place(0);
        assert!(draft.rack()?.pads.iter().all(|pad| pad.steps[0] == 0));
        Ok(())
    }
}
