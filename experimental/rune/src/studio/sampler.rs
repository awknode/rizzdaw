//! Native slice editor. The draft follows selection; printing commits audio.
use super::{Page, Palette, Studio};
use rizz_core::ClipId;
use rizz_engine::rack::Rack;
use rune::{El, Shape, canvas, el};

pub struct State {
    pad: usize,
    pitch: [i8; 16],
    decay: [u16; 16],
    gain: [i8; 16],
    reverse: bool,
    swing: u8,
    steps: [Option<usize>; 16],
}

impl Default for State {
    fn default() -> Self {
        Self {
            pad: 0,
            pitch: [0; 16],
            decay: [0; 16],
            gain: [0; 16],
            reverse: false,
            swing: 0,
            steps: std::array::from_fn(Some),
        }
    }
}

impl State {
    fn place(&mut self, i: usize) {
        self.steps[i] = (self.steps[i] != Some(self.pad)).then_some(self.pad);
    }

    fn rack(&self) -> anyhow::Result<Rack> {
        let mut rack = Rack::preset("empty").map_err(anyhow::Error::msg)?;
        rack.resize(16, 16).map_err(anyhow::Error::msg)?;
        rack.swing = self.swing;
        for (i, pad) in rack.pads.iter_mut().enumerate() {
            pad.sound = format!("slice:{}", i + 1);
            pad.pitch = self.pitch[i];
            pad.decay_ms = self.decay[i];
            pad.gain_db = f32::from(self.gain[i]);
            pad.steps = self.steps.map(|hit| if hit == Some(i) { 127 } else { 0 });
        }
        Ok(rack)
    }
}

fn print(s: &mut Studio, source: ClipId, single: bool) {
    let mut printed = None;
    let rack = s.sampler.rack();
    let hit = single.then_some(s.sampler.pad);
    let reverse = s.sampler.reverse;
    s.run(|ctl| {
        printed = Some(ctl.print_sampler(source, &rack?, hit, reverse)?);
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
    let rate = audio.sample_rate();
    let pitch = (w - 36. * u) / 16.;
    let wave_h = h - 324. * u;
    let y = 56. * u + wave_h;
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
            p.control("sampler-reverse", "Reverse slices", 132., a.reverse, |s| {
                s.sampler.reverse = !s.sampler.reverse
            })
            .absolute(w - 152. * u, 14. * u),
        );

    // Bound waveform work even on a long clip. Every bin is inside the
    // exact half-open region used by the engine's slice voice.
    for i in 0..16 {
        let x = 20. * u + i as f32 * pitch;
        let active = i == a.pad;
        let start = range.start + frames * i / 16;
        let n = range.start + frames * (i + 1) / 16 - start;
        let mut wave = Shape::new();
        let color = if active { p.accent } else { p.dim };
        for j in 0..24 {
            let bin = if a.reverse { 23 - j } else { j };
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
                    &format!("{:02}", i + 1),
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
                .absolute(x + 4. * u, y + 127. * u),
            )
            .child(
                p.control(
                    &format!("sampler-step-{i}"),
                    &a.steps[i].map_or_else(|| "–".into(), |v| format!("{:02}", v + 1)),
                    width / u,
                    a.steps[i] == Some(a.pad),
                    move |s| s.sampler.place(i),
                )
                .absolute(x, y + 150. * u),
            );
    }
    let pad = a.pad;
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
    ];
    for (k, label) in values.iter().enumerate() {
        let x = 110. * u + k as f32 * (w - 110. * u) / 4.;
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
                            _ => a.swing = a.swing.saturating_add_signed(delta * 5).min(60),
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
                "1 BAR    /    Choose a pad above, then tap a step to replace or clear it.",
                13.,
                650.,
                p.dim,
            )
            .absolute(20. * u, y + 96. * u),
        )
        .child(
            p.control("sampler-sequence", "In order", 88., false, |s| {
                s.sampler.steps = std::array::from_fn(Some)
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
                print(s, id, true)
            })
            .absolute(w - 272. * u, y + 203. * u),
        )
        .child(
            p.control("sampler-print-bar", "Print bar", 130., true, move |s| {
                print(s, id, false)
            })
            .absolute(w - 150. * u, y + 203. * u),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placing_replaces_and_toggling_clears_without_retuning_other_slices() -> anyhow::Result<()> {
        let mut draft = State {
            pad: 15,
            ..Default::default()
        };
        draft.pitch[15] = -12;
        draft.place(0);
        let rack = draft.rack()?;
        rack.validate().map_err(anyhow::Error::msg)?;
        assert_eq!(rack.pads[0].steps[0], 0);
        assert_eq!(rack.pads[0].pitch, 0);
        assert_eq!(rack.pads[15].steps[0], 127);
        assert_eq!(rack.pads[15].sound, "slice:16");
        assert_eq!(rack.pads[15].pitch, -12);
        draft.place(0);
        assert!(draft.rack()?.pads.iter().all(|pad| pad.steps[0] == 0));
        Ok(())
    }
}
