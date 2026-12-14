//! A retained, silent pattern lab. All examples share one window-local model.

use std::f32::consts::{FRAC_PI_4, PI};

use rune::tok::space::{S1, S2, S3, S6};
use rune::{Color, Cx, El, LineCap, Phase, ScrollSpec, Shape, canvas, col, el, row, spacer, text};

use crate::design::{
    CAPTION, CONTROL_H, Direction, HAIRLINE, LABEL, NUMBER, SECTION, TITLE, Tokens,
};

const SOURCES: [&str; 3] = ["Sub kick", "Rim echo", "Closed hat"];
const PATTERNS: [u16; 3] = [0x4911, 0x1090, 0x5555];

#[derive(Clone, Copy, Default, PartialEq)]
struct Channel {
    steps: u16,
    muted: bool,
    gain: f32,
    pan: f32,
}

impl Channel {
    fn new(steps: u16) -> Self {
        Self {
            steps,
            ..Self::default()
        }
    }

    // Illustrate headroom for identical -3 dBFS hits, never sample a real meter queue.
    fn peaks(self) -> [f32; 2] {
        if self.muted || self.steps == 0 {
            return [f32::NEG_INFINITY; 2];
        }
        let angle = (1.0 + self.pan / 100.0) * FRAC_PI_4;
        [angle.cos(), angle.sin()].map(|gain| self.gain - 3.0 + 20.0 * gain.max(0.0).log10())
    }
}

pub struct Gallery {
    pub direction: Direction,
    pub reduce_motion: bool,
    selected: usize,
    channels: [Channel; 3],
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            direction: Direction::default(),
            reduce_motion: false,
            selected: 0,
            channels: PATTERNS.map(Channel::new),
        }
    }
}

/// Rune `AppSpec` view. Its event handlers require a `Gallery` root state.
pub fn gallery(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    let t = s.direction.tokens();
    let system = cx.system_reduced_motion();
    let reduced = system || s.reduce_motion;
    cx.reduced_motion(reduced);
    let width = cx.window_size().0;
    let stacked = width < 1000.0;
    let pair = |left: El, right: El| {
        if stacked {
            col().gap(S3).child(left).child(right)
        } else {
            row().gap(S3).child(left.w(340.0)).child(right.grow(1.0))
        }
    };
    let hints = text("Tab moves between controls    /    Arrows navigate or adjust    /    Space or Enter activates")
        .font(CAPTION).color(t.secondary).wrap();
    let content = col()
        .padding(S6)
        .gap(S3)
        .child(toolbar(s, t, system))
        .child(pair(source_list(s, t), pattern(s, t, width < 660.0)))
        .child(pair(strip(s, t), output(s, t)))
        .child(hints);
    let mut page = col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(t.background)
        .scroll(ScrollSpec::default())
        .child(content);
    if reduced {
        page = page.instant_changes();
    }
    page
}

fn panel(t: Tokens, title: &'static str, aside: El) -> El {
    col()
        .key(title)
        .role("group")
        .label(title)
        .gap(S3)
        .padding(t.inset)
        .radius(t.panel_radius)
        .fill(t.panel)
        .border(HAIRLINE, t.stroke)
        .child(
            row()
                .h(CONTROL_H)
                .center_y()
                .gap(S2)
                .child(text(title).font(SECTION).color(t.text))
                .child(spacer())
                .child(aside),
        )
}

/// A button can be a command (no checked state) or a latched choice.
fn button(t: Tokens, label: &'static str, checked: Option<bool>, enabled: bool) -> El {
    let active = checked == Some(true);
    let ink = if active {
        t.background
    } else if enabled {
        t.text
    } else {
        t.secondary
    };
    let mut face = row()
        .key(label)
        .role("button")
        .label(label)
        .center()
        .h(CONTROL_H)
        .px(S3)
        .radius(t.control_radius)
        .border(HAIRLINE, if active { t.accent } else { t.stroke })
        .fill(if active {
            t.accent
        } else if enabled {
            t.raised
        } else {
            t.panel
        })
        .child(text(label).font(LABEL).color(ink));
    if let Some(on) = checked {
        face = face.checked(on);
    }
    if enabled {
        t.interactive(face).press_on_return()
    } else {
        face.disabled(true)
    }
}

fn toolbar(s: &Gallery, t: Tokens, system: bool) -> El {
    let mut choices = row()
        .gap(S2)
        .flex_wrap()
        .focus_group()
        .focus_follows()
        .role("group")
        .label("Design direction");
    for direction in Direction::ALL {
        let selected = direction == s.direction;
        choices = choices.child(
            button(t, direction.name(), Some(selected), true)
                .focus_selected(selected)
                .on_press(move |s: &mut Gallery| s.direction = direction),
        );
    }
    let motion = if system {
        button(t, "Reduced by system", Some(true), false)
    } else {
        button(t, "Reduce motion", Some(s.reduce_motion), true)
            .on_press(|s: &mut Gallery| s.reduce_motion = !s.reduce_motion)
    };
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(S3)
        .pb(S3)
        .child(
            col()
                .gap(S1)
                .child(text("RizzDAW   /   Rune").font(NUMBER).color(t.accent))
                .child(text("Component gallery").font(TITLE).color(t.text)),
        )
        .child(choices)
        .child(motion)
}

fn source_list(s: &Gallery, t: Tokens) -> El {
    let mut list = col()
        .role("listbox")
        .label("Select channel")
        .focus_group()
        .focus_follows()
        .gap(S2);
    for (i, name) in SOURCES.into_iter().enumerate() {
        let channel = s.channels[i];
        let selected = i == s.selected;
        let color = t.tracks[i];
        let status = if channel.muted {
            "Muted".to_owned()
        } else {
            format!("{:02} hits", channel.steps.count_ones())
        };
        let item = row()
            .key(name)
            .h(52.0)
            .px(S3)
            .gap(S3)
            .center_y()
            .radius(t.control_radius)
            .role("option")
            .label(format!("{name}, {status}"))
            .checked(selected)
            .focus_selected(selected)
            .fill(if selected { t.raised } else { t.panel })
            .border(HAIRLINE, if selected { color } else { t.stroke })
            .child(el().size(S1, 24.0).radius(2.0).fill(color))
            .child(
                text(name)
                    .font(LABEL)
                    .color(if selected { color } else { t.text }),
            )
            .child(spacer())
            .child(text(status).font(NUMBER).color(t.secondary));
        list = list.child(
            t.interactive(item)
                .press_on_return()
                .on_press(move |s: &mut Gallery| s.selected = i),
        );
    }
    panel(
        t,
        "Channels",
        text(format!("{:02} / {:02}", s.selected + 1, SOURCES.len()))
            .font(NUMBER)
            .color(t.secondary),
    )
    .child(list)
}

fn pattern(s: &Gallery, t: Tokens, compact: bool) -> El {
    let index = s.selected;
    let channel = s.channels[index];
    let color = t.tracks[index];
    let mut grid = col()
        .key("steps")
        .role("group")
        .label("Pattern steps")
        .focus_group()
        .gap(S2);
    let per_row = if compact { 8 } else { 16 };
    for start in (0..16).step_by(per_row) {
        let mut pads = row().gap(S2);
        for i in start..start + per_row {
            let bit = 1_u16 << i;
            let on = channel.steps & bit != 0;
            let pad = col()
                .key(format!("step-{}", i + 1))
                .grow(1.0)
                .h(44.0)
                .center()
                .gap(S1)
                .role("button")
                .label(format!("Step {}", i + 1))
                .checked(on)
                .radius(t.control_radius)
                .border(HAIRLINE, if on { color } else { t.stroke })
                .fill(if on {
                    color
                } else if i % 4 == 0 {
                    t.raised
                } else {
                    t.background
                })
                .child(text(format!("{:02}", i + 1)).font(NUMBER).color(if on {
                    t.background
                } else {
                    t.secondary
                }))
                .child(
                    el().size(12.0, 2.0)
                        .fill(if on { t.background } else { t.stroke }),
                );
            pads = pads.child(
                t.interactive(pad)
                    .press_on_return()
                    .on_press(move |s: &mut Gallery| s.channels[index].steps ^= bit),
            );
        }
        grid = grid.child(pads);
    }
    let tools = row()
        .gap(S2)
        .child(
            button(t, "Rotate", None, true)
                .help("Move every hit one step later, wrapping at 16")
                .on_press(move |s: &mut Gallery| {
                    let steps = &mut s.channels[index].steps;
                    *steps = steps.rotate_left(1);
                }),
        )
        .child(
            button(t, "Clear", None, true)
                .on_press(move |s: &mut Gallery| s.channels[index].steps = 0),
        );
    let preview = if channel.steps == 0 {
        row().center().child(
            text("Choose a step below to add a hit")
                .font(LABEL)
                .color(t.secondary),
        )
    } else {
        envelope(
            channel.steps,
            if channel.muted { t.secondary } else { color },
            t,
        )
    };
    panel(t, "Pattern", tools)
        .child(
            preview
                .h(116.0)
                .w_full()
                .radius(t.control_radius)
                .fill(t.background),
        )
        .child(grid)
}

/// One synthetic decay per enabled step. The vector view box scales with the card.
fn envelope(steps: u16, color: Color, t: Tokens) -> El {
    let mut shape = Shape::new().line([0.0, 50.0], [800.0, 50.0], 1.0, LineCap::Butt, t.stroke);
    for i in 0..16 {
        let x = 50.0 * i as f32;
        if i % 4 == 0 {
            shape = shape.line([x, 4.0], [x, 96.0], 1.0, LineCap::Butt, t.stroke);
        }
        if steps & (1 << i) != 0 {
            for j in 0..16 {
                let u = j as f32 / 16.0;
                let h = (1.0 - u).powi(2) * (35.0 + 8.0 * (u * 32.0).cos()) + 1.0;
                let bar = x + 2.0 + 48.0 * u;
                shape = shape.line([bar, 50.0 - h], [bar, 50.0 + h], 2.0, LineCap::Butt, color);
            }
        }
    }
    canvas(shape.view_box(800.0, 100.0))
}

#[derive(Clone, Copy)]
enum Parameter {
    Gain,
    Pan,
}

impl Parameter {
    fn spec(self) -> (&'static str, f32, f32, f32) {
        match self {
            Self::Gain => ("Gain", -24.0, 6.0, 0.5),
            Self::Pan => ("Pan", -100.0, 100.0, 1.0),
        }
    }

    fn value(self, channel: Channel) -> f32 {
        match self {
            Self::Gain => channel.gain,
            Self::Pan => channel.pan,
        }
    }

    fn set(self, channel: &mut Channel, value: f32) {
        let (_, min, max, step) = self.spec();
        let snapped = ((value / step).round() * step).clamp(min, max);
        match self {
            Self::Gain => channel.gain = snapped,
            Self::Pan => channel.pan = snapped,
        }
    }
}

fn dial(s: &Gallery, t: Tokens, param: Parameter) -> El {
    let index = s.selected;
    let (name, min, max, step) = param.spec();
    let value = param.value(s.channels[index]);
    let readout = match param {
        Parameter::Gain => format!("{value:+.1} dB"),
        Parameter::Pan if value == 0.0 => "Centre".to_owned(),
        Parameter::Pan => format!(
            "{:.0}% {}",
            value.abs(),
            if value < 0.0 { "L" } else { "R" }
        ),
    };
    let color = t.tracks[index];
    let face = col()
        .key(name)
        .grow(1.0)
        .center()
        .gap(S2)
        .py(S3)
        .fill(t.raised)
        .radius(t.control_radius)
        .border(HAIRLINE, t.stroke)
        .role("slider")
        .label(name)
        .a11y_value(readout.clone())
        .range_value(value.into(), min.into(), max.into())
        .range_step(step.into())
        .help("Drag vertically or use arrows. Double-click to reset.")
        .child(text(name).font(LABEL).color(t.text))
        .child(knob((value - min) / (max - min), color, t))
        .child(text(readout).font(NUMBER).color(color));
    t.interactive(face)
        .instant_changes()
        .on_step(move |s: &mut Gallery, delta, _| {
            let v = param.value(s.channels[index]) + step * delta as f32;
            param.set(&mut s.channels[index], v);
        })
        .on_step_limit(move |s: &mut Gallery, end, _| {
            param.set(&mut s.channels[index], if end { max } else { min })
        })
        .on_set_value(move |s: &mut Gallery, v, _| param.set(&mut s.channels[index], v as f32))
        .on_drag(move |s: &mut Gallery, d, tx| {
            tx.instant();
            let channel = &mut s.channels[index];
            if d.phase == Phase::Down {
                d.data = param.value(*channel);
            }
            let v = if d.cancelled() {
                d.data
            } else if d.clicks == 2 {
                0.0
            } else {
                d.data - d.dy * (max - min) / 200.0
            };
            param.set(channel, v);
        })
}

fn knob(fraction: f32, color: Color, t: Tokens) -> El {
    let point = |u: f32, radius: f32| {
        let angle = (0.75 + 1.5 * u) * PI;
        [36.0 + angle.cos() * radius, 36.0 + angle.sin() * radius]
    };
    let arc = |end: f32| {
        (0..=48)
            .map(|i| point(end * i as f32 / 48.0, 30.0))
            .collect::<Vec<_>>()
    };
    let mut shape = Shape::new().stroke(arc(1.0), 5.0, t.stroke);
    if fraction > 0.0 {
        shape = shape.stroke(arc(fraction), 5.0, color);
    }
    canvas(shape.line(
        point(fraction, 10.0),
        point(fraction, 22.0),
        3.0,
        LineCap::Round,
        t.text,
    ))
    .size(72.0, 72.0)
}

fn strip(s: &Gallery, t: Tokens) -> El {
    let i = s.selected;
    let ch = s.channels[i];
    let default = Channel::new(PATTERNS[i]);
    let mut reset =
        button(t, "Reset", None, ch != default).help("Restore this channel and its pattern");
    if ch != default {
        reset = reset.on_press(move |s: &mut Gallery| s.channels[i] = default);
    }
    panel(
        t,
        SOURCES[i],
        row()
            .gap(S2)
            .child(
                button(t, "Mute", Some(ch.muted), true)
                    .on_press(move |s: &mut Gallery| s.channels[i].muted = !s.channels[i].muted),
            )
            .child(reset),
    )
    .child(
        row()
            .gap(S3)
            .child(dial(s, t, Parameter::Gain))
            .child(dial(s, t, Parameter::Pan)),
    )
}

fn output(s: &Gallery, t: Tokens) -> El {
    let ch = s.channels[s.selected];
    let [left, right] = ch.peaks();
    let peak = left.max(right);
    let (status, ink) = if ch.muted {
        ("Muted", t.secondary)
    } else if ch.steps == 0 {
        ("No hits", t.secondary)
    } else if peak >= 0.0 {
        ("Clip", t.danger)
    } else if peak >= -3.0 {
        ("Near limit", t.warning)
    } else {
        ("Headroom", t.ok)
    };
    panel(t, "Stereo preview", text(status).font(LABEL).color(ink))
        .child(
            text("Simulated peaks   /   -3 dBFS per hit   /   No audio output")
                .font(CAPTION)
                .color(t.secondary)
                .wrap(),
        )
        .child(meter(t, "L", left))
        .child(meter(t, "R", right))
        .child(
            text("Drag a dial up or down. Double-click to centre pan or return to unity.")
                .font(CAPTION)
                .color(t.secondary)
                .wrap(),
        )
}

fn meter(t: Tokens, side: &'static str, db: f32) -> El {
    let level = ((db + 48.0) / 48.0).clamp(0.0, 1.0);
    let color = if db >= 0.0 {
        t.danger
    } else if db >= -3.0 {
        t.warning
    } else {
        t.ok
    };
    let value = if db.is_finite() {
        format!("{db:+.1} dBFS")
    } else {
        "Silent".to_owned()
    };
    row()
        .key(side)
        .h(CONTROL_H)
        .center_y()
        .gap(S3)
        .child(text(side).font(NUMBER).color(t.text))
        .child(
            row()
                .grow(1.0)
                .h(12.0)
                .radius(2.0)
                .fill(t.background)
                .child(el().w_frac(level).h_full().radius(2.0).fill(color)),
        )
        .child(text(value).w(96.0).font(NUMBER).color(t.text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_has_constant_power_pan_and_silence() {
        let mut channel = Channel::new(1);
        for db in channel.peaks() {
            assert!((db + 6.01).abs() < 0.01);
        }
        Parameter::Pan.set(&mut channel, -100.0);
        Parameter::Gain.set(&mut channel, 10.0);
        assert_eq!(channel.peaks(), [3.0, f32::NEG_INFINITY]);
        channel.muted = true;
        assert_eq!(channel.peaks(), [f32::NEG_INFINITY; 2]);
        channel.muted = false;
        channel.steps = 0;
        assert_eq!(channel.peaks(), [f32::NEG_INFINITY; 2]);
    }
}
