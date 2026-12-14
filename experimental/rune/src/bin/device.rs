//! Silent, window-local synth → filter experiment. No stream or document.
#![forbid(unsafe_code)]

use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::processor::{ParamBlock, Processor};
use rizz_dsp::{Filter, FilterMode, FilterSettings, filter_params, lin_to_db};
use rizz_engine::inspire::{Tone, Voice, Wave};
use rizzdaw_rune::design::{
    CAPTION, CONTROL_H, Direction, HAIRLINE, LABEL, NUMBER, SECTION, TITLE, Tokens,
};
use rune::{
    AppSpec, Color, Cx, El, LineCap, Phase, ScrollSpec, Shape, canvas, col, row, spacer, text,
};

const RATE: u32 = 48_000;
const FRAMES: usize = 960; // First 20 ms of a held A3.
const PRESETS: [&str; 3] = ["Nova", "Velvet", "Glass"];

fn slot(key: &str) -> usize {
    filter_params()
        .iter()
        .position(|d| d.key == key)
        .expect("built-in filter descriptor")
}

struct Lab {
    tone: Tone,
    params: ParamBlock,
    bypass: bool,
    input: Vec<f32>,
    output: Vec<f32>,
    filter: Filter,
}

impl Default for Lab {
    fn default() -> Self {
        let mut lab = Self {
            tone: Tone::named(PRESETS[0]).expect("native factory tone"),
            params: ParamBlock::from_descs(filter_params()),
            bypass: false,
            input: vec![0.0; FRAMES],
            output: vec![0.0; FRAMES],
            filter: Filter::new(),
        };
        lab.filter.set_sample_rate(RATE, FRAMES);
        lab.synthesize();
        lab
    }
}

impl Lab {
    fn synthesize(&mut self) {
        let voice = Voice::prepare(self.tone, 57, 110, RATE, 120.0).expect("native patch");
        for (frame, x) in self.input.iter_mut().enumerate() {
            *x = voice.at(frame as u64, None, 0.0);
        }
        self.process();
    }

    fn wave(&mut self, second: bool, wave: Wave) {
        let mut patch = self.tone.patch().expect("native patch");
        if second {
            patch.b = wave;
        } else {
            patch.a = wave;
        }
        if let Some(tone) = self.tone.edited(patch) {
            self.tone = tone;
            self.synthesize();
        }
    }

    fn set(&mut self, index: usize, value: f32) {
        self.params.set(index, filter_params()[index].clamp(value));
        self.process();
    }

    fn process(&mut self) {
        // A fresh note at the new settings, not a sweep through past edits.
        self.output.copy_from_slice(&self.input);
        self.filter.reset();
        if !self.bypass {
            let mut right = [0.0; FRAMES];
            right.copy_from_slice(&self.input);
            self.filter
                .process(&mut self.output, &mut right, FRAMES, &self.params);
        }
    }

    fn toggle(&mut self) {
        self.bypass = !self.bypass;
        self.process();
    }
}

fn panel(t: Tokens, title: &'static str, aside: El) -> El {
    col()
        .key(title)
        .role("group")
        .label(title)
        .gap(12.0)
        .padding(t.inset)
        .radius(t.panel_radius)
        .fill(t.panel)
        .border(HAIRLINE, t.stroke)
        .child(
            row()
                .center_y()
                .h(CONTROL_H)
                .child(text(title).font(SECTION).color(t.text))
                .child(spacer())
                .child(aside),
        )
}

fn button(t: Tokens, name: &str, checked: Option<bool>, ink: Color) -> El {
    let active = checked == Some(true);
    let mut b = row()
        .key(name.to_owned())
        .role("button")
        .label(name.to_owned())
        .h(CONTROL_H)
        .px(10.0)
        .center()
        .radius(t.control_radius)
        .fill(if active { ink } else { t.raised })
        .border(HAIRLINE, if active { ink } else { t.stroke })
        .child(
            text(name.to_owned())
                .font(LABEL)
                .color(if active { t.background } else { t.text }),
        );
    if let Some(on) = checked {
        b = b.checked(on);
    }
    t.interactive(b).press_on_return()
}

fn choices(label: &'static str) -> El {
    row()
        .key(label)
        .role("group")
        .label(label)
        .focus_group()
        .focus_follows()
        .flex_wrap()
        .gap(8.0)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |p, x| p.max(x.abs()))
}

fn trace(t: Tokens, label: &'static str, samples: &[f32], scale: f32, ink: Color) -> El {
    let db = lin_to_db(peak(samples));
    let points = samples
        .iter()
        .enumerate()
        .map(|(i, x)| [i as f32, 50.0 - x / scale * 46.0])
        .collect::<Vec<_>>();
    let width = (samples.len() - 1) as f32;
    let shape = Shape::new()
        .line([0.0, 50.0], [width, 50.0], 1.0, LineCap::Butt, t.stroke)
        .stroke(points, 1.6, ink)
        .view_box(width, 100.0);
    col()
        .gap(8.0)
        .child(
            row()
                .child(text(label).font(LABEL).color(ink))
                .child(spacer())
                .child(
                    text(format!("Peak {db:+.1} dBFS"))
                        .font(NUMBER)
                        .color(if db >= 0.0 { t.danger } else { t.text }),
                ),
        )
        .child(
            canvas(shape)
                .h(84.0)
                .w_full()
                .fill(t.background)
                .radius(t.control_radius),
        )
}

fn source(s: &Lab, t: Tokens) -> El {
    let ink = t.tracks[1];
    let mut presets = choices("Factory sound");
    for name in PRESETS {
        let selected = s.tone.name() == name;
        presets = presets.child(
            button(t, name, Some(selected), ink)
                .focus_selected(selected)
                .on_press(move |s: &mut Lab| {
                    s.tone = Tone::named(name).expect("native factory tone");
                    s.synthesize();
                }),
        );
    }
    let patch = s.tone.patch().expect("native patch");
    let mut card = panel(
        t,
        "01   Native synth",
        text(if s.tone.modified() {
            "Edited"
        } else {
            "Factory"
        })
        .font(LABEL)
        .color(ink),
    )
    .child(presets);
    for (second, label, current) in [
        (false, "Oscillator A", patch.a),
        (true, "Oscillator B", patch.b),
    ] {
        let mut waves = choices(label);
        for &wave in Wave::ALL {
            let selected = wave == current;
            waves = waves.child(
                button(t, &format!("{wave:?}"), Some(selected), ink)
                    .key(format!("{label}-{wave:?}"))
                    .focus_selected(selected)
                    .on_press(move |s: &mut Lab| s.wave(second, wave)),
            );
        }
        card = card
            .child(text(label).font(LABEL).color(t.secondary))
            .child(waves);
    }
    let scale = peak(&s.input).max(peak(&s.output)).max(1e-9);
    card.child(trace(t, "Synth input", &s.input, scale, ink))
        .child(trace(
            t,
            if s.bypass {
                "Dry output"
            } else {
                "Filter output"
            },
            &s.output,
            scale,
            t.accent,
        ))
        .child(
            text("A3    /    0–20 ms    /    Shared vertical scale")
                .font(CAPTION)
                .color(t.secondary)
                .wrap(),
        )
}

fn switches(s: &Lab, t: Tokens, d: &ParamDesc) -> El {
    let index = slot(d.key);
    let mut group = choices(d.name);
    for (i, &token) in d.choices.iter().enumerate() {
        let selected = s.params.get(index) == i as f32;
        let name = match token {
            "db_12" => "12 dB/oct".to_owned(),
            "db_24" => "24 dB/oct".to_owned(),
            _ => token.replace('_', " "),
        };
        group = group.child(
            button(t, &name, Some(selected), t.accent)
                .key(token)
                .focus_selected(selected)
                .on_press(move |s: &mut Lab| s.set(index, i as f32)),
        );
    }
    group
}

fn slider(s: &Lab, t: Tokens, index: usize) -> El {
    let d = filter_params()[index];
    let value = s.params.get(index);
    let readout = match d.unit {
        ParamUnit::Hz => format!("{value:.1} Hz"),
        ParamUnit::Db => format!("{value:+.2} dB"),
        _ => format!("{value:.4}"),
    };
    let x = 100.0 * d.normalize(value);
    let track = Shape::new()
        .line([0.0, 5.0], [100.0, 5.0], 3.0, LineCap::Round, t.stroke)
        .line([0.0, 5.0], [x, 5.0], 3.0, LineCap::Round, t.accent)
        .line([x, 1.0], [x, 9.0], 5.0, LineCap::Round, t.text)
        .view_box(100.0, 10.0);
    let face = row()
        .key(d.key)
        .role("slider")
        .label(d.name)
        .a11y_value(readout.clone())
        .range_value(value.into(), d.min.into(), d.max.into())
        .gap(12.0)
        .h(44.0)
        .center_y()
        .px(12.0)
        .radius(t.control_radius)
        .fill(t.raised)
        .border(HAIRLINE, t.stroke)
        .child(text(d.name).font(LABEL).color(t.text).w(84.0))
        .child(canvas(track).grow(1.0).h(12.0))
        .child(text(readout).font(NUMBER).color(t.accent).w(92.0));
    t.interactive(face)
        .instant_changes()
        .on_step(move |s: &mut Lab, delta, _| {
            let n = d.normalize(s.params.get(index));
            s.set(index, d.denormalize(n + delta as f32 / 200.0));
        })
        .on_step_limit(move |s: &mut Lab, end, _| s.set(index, if end { d.max } else { d.min }))
        .on_set_value(move |s: &mut Lab, v, _| s.set(index, v as f32))
        .on_drag(move |s: &mut Lab, drag, tx| {
            tx.instant();
            if drag.phase == Phase::Down {
                drag.data = s.params.get(index);
            }
            let v = if drag.cancelled() {
                drag.data
            } else if drag.clicks == 2 {
                d.default
            } else {
                d.denormalize(d.normalize(drag.data) + drag.dx / 300.0)
            };
            s.set(index, v);
        })
}

fn response(s: &Lab, t: Tokens, gain_active: bool) -> El {
    let freq = slot("freq_hz");
    let gain = slot("gain_db");
    let hz = filter_params()[freq];
    let centre = s.params.get(freq);
    let position = hz.normalize(centre);
    let centre_db = s.filter.magnitude_db(centre);
    // Keep the grid fixed across slope changes. Shelf gain at centre is half
    // the plateau gain; use that ratio to keep the marker under the drag.
    let span = 48.0;
    let settings = FilterSettings::from_params(&s.params);
    let sensitivity = if settings.mode == FilterMode::Peak {
        1.0
    } else {
        0.5
    } * settings.slope.sections() as f32;
    let y = |db: f32| (90.0 * (1.0 - db / span)).clamp(1.0, 179.0);
    let mut shape = Shape::new();
    for decade in [20.0, 200.0, 2000.0] {
        for multiple in 1..10 {
            let x = 600.0 * hz.normalize(decade * multiple as f32);
            shape = shape.line(
                [x, 0.0],
                [x, 180.0],
                1.0,
                LineCap::Butt,
                if multiple == 1 { t.stroke } else { t.raised },
            );
        }
    }
    for i in -2..=2 {
        let line = 90.0 + 30.0 * i as f32;
        shape = shape.line(
            [0.0, line],
            [600.0, line],
            1.0,
            LineCap::Butt,
            if i == 0 { t.secondary } else { t.stroke },
        );
    }
    // Include the exact selected frequency so even a narrow notch reaches its minimum.
    let mut curve = (0..=600)
        .map(|x| {
            let db = s.filter.magnitude_db(hz.denormalize(x as f32 / 600.0));
            [x as f32, y(db)]
        })
        .collect::<Vec<_>>();
    let x = 600.0 * position;
    let marker = [x, y(centre_db)];
    if x.fract() == 0.0 {
        curve[x as usize] = marker;
    } else {
        curve.insert(x.ceil() as usize, marker);
    }
    let ink = if s.bypass { t.secondary } else { t.accent };
    let mut fill = curve.clone();
    fill.extend([[600.0, 180.0], [0.0, 180.0]]);
    shape = shape
        .fill(fill, ink.alpha(0.08))
        .stroke(curve, 2.5, ink)
        .line([x, 0.0], [x, 180.0], 1.0, LineCap::Butt, ink)
        .line(marker, [x + 0.1, marker[1]], 10.0, LineCap::Round, ink);
    let mut chart = canvas(shape.view_box(600.0, 180.0))
        .key("response")
        .w_full()
        .h(180.0)
        .fill(t.background)
        .radius(t.control_radius);
    if !s.bypass {
        chart = chart.on_drag(move |s: &mut Lab, drag, tx| {
            tx.instant();
            if drag.phase == Phase::Down {
                drag.set_data_xy([s.params.get(freq), s.params.get(gain)]);
            }
            let [old_hz, old_gain] = drag.data_xy();
            if drag.cancelled() {
                s.params.set(freq, old_hz);
                s.params.set(gain, old_gain);
            } else {
                s.params.set(freq, hz.denormalize(drag.x / drag.w.max(1.0)));
                if gain_active {
                    let db = old_gain - 2.0 * span * drag.dy / drag.h.max(1.0) / sensitivity;
                    s.params.set(gain, filter_params()[gain].clamp(db));
                }
            }
            s.process();
        });
    }
    let mut axis = row().justify_between();
    for tick in ["20 Hz", "200", "2k", "20 kHz"] {
        axis = axis.child(text(tick).font(CAPTION).color(t.secondary));
    }
    col()
        .gap(8.0)
        .child(
            row()
                .justify_between()
                .flex_wrap()
                .gap(8.0)
                .child(
                    text(format!("Response   /   ±{span:.0} dB"))
                        .font(LABEL)
                        .color(t.secondary),
                )
                .child(
                    text(format!("{centre_db:+.2} dB at {centre:.1} Hz"))
                        .font(NUMBER)
                        .color(ink),
                ),
        )
        .child(chart)
        .child(axis)
}

fn filter_card(s: &Lab, t: Tokens) -> El {
    let mode = FilterSettings::from_params(&s.params).mode;
    let gain_active = matches!(
        mode,
        FilterMode::Peak | FilterMode::LowShelf | FilterMode::HighShelf
    );
    let mut card = panel(
        t,
        "02   Filter",
        button(t, "Bypass", Some(s.bypass), t.warning).on_press(Lab::toggle),
    );
    for d in filter_params().iter().filter(|d| d.is_discrete()) {
        card = card.child(switches(s, t, d));
    }
    card = card.child(response(s, t, gain_active));
    for (index, d) in filter_params().iter().enumerate() {
        if !d.is_discrete() && (d.key != "gain_db" || gain_active) {
            card = card.child(slider(s, t, index));
        }
    }
    let hint = if s.bypass {
        "Bypassed. Edits take effect when you switch the filter back on."
    } else if gain_active {
        "Drag the curve horizontally for frequency and vertically for gain."
    } else {
        "Drag the curve for frequency. Peak and shelf modes also offer gain."
    };
    card.child(text(hint).font(CAPTION).color(t.secondary).wrap())
}

fn view(s: &Lab, cx: &mut Cx<Lab>) -> El {
    let reduced = cx.system_reduced_motion();
    cx.reduced_motion(reduced);
    let t = Direction::Precision.tokens();
    let header = row().center_y().justify_between().gap(12.0).flex_wrap()
        .child(col().gap(4.0)
            .child(text("RizzDAW   /   Rune     •     Offline demo    /    48 kHz    /    No audio output").font(CAPTION).color(t.accent).wrap())
            .child(text("Device lab").font(TITLE).color(t.text)))
        .child(button(t, "Reset all", None, t.accent).on_press(|s: &mut Lab| *s = Lab::default()));
    let cards = if cx.window_size().0 < 1040.0 {
        col().gap(16.0).child(source(s, t)).child(filter_card(s, t))
    } else {
        row()
            .gap(16.0)
            .child(source(s, t).w(400.0))
            .child(filter_card(s, t).grow(1.0))
    };
    let content = col().gap(16.0).padding(20.0).child(header).child(cards)
        .child(text("Drag sliders horizontally   /   Double-click to reset   /   Tab to focus   /   Arrows to adjust   /   Esc to cancel a drag")
            .font(CAPTION).color(t.secondary).wrap());
    let page = col()
        .w_full()
        .h_full()
        .fill(t.background)
        .scroll(ScrollSpec::default())
        .child(content);
    if reduced {
        page.instant_changes()
    } else {
        page
    }
}

fn main() {
    rune::run(AppSpec::new(
        "RizzDAW · Device lab",
        (1220.0, 780.0),
        Lab::default,
        view,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_pass_response_and_bypass_follow_rendered_state() {
        let mut lab = Lab::default();
        assert!(peak(&lab.input) > 0.0);
        assert_ne!(lab.input, lab.output);
        assert!(lab.filter.magnitude_db(100.0).abs() < 0.1);
        assert!((lab.filter.magnitude_db(1000.0) + 3.01).abs() < 0.1);
        assert!(lab.filter.magnitude_db(10_000.0) <= -35.0);
        lab.toggle();
        lab.set(slot("freq_hz"), 220.0);
        assert_eq!(lab.input, lab.output);
        assert_eq!(lab.filter.magnitude_db(220.0), 0.0);
        lab.toggle();
        assert_ne!(lab.input, lab.output);
        assert!((lab.filter.magnitude_db(220.0) + 3.01).abs() < 0.1);
    }

    #[test]
    fn editing_each_oscillator_regenerates_the_note_and_filtered_audio() {
        let mut lab = Lab::default();
        for second in [false, true] {
            let dry = lab.input.clone();
            let wet = lab.output.clone();
            lab.wave(second, Wave::Sine);
            assert_ne!(dry, lab.input);
            assert_ne!(wet, lab.output);
            assert!(lab.output.iter().all(|x| x.is_finite()));
        }
    }
}
