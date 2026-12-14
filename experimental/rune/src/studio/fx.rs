//! Studio insert rack. Only interaction state lives here; the chain, parameter
//! values and bypass state are always read from the current history snapshot.

use std::sync::Arc;

use rizz_core::edit::DeviceTarget;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document};
use rizzdaw_rune::design::{CAPTION, Direction, LABEL, NUMBER, SECTION, Tokens};
use rune::{Color, El, LineCap, Phase, Shape, canvas, col, el, row, spacer, text};

use super::{Studio, art::Style};

#[derive(Default)]
pub struct State {
    master: bool,
    device: Option<DeviceId>,
    band: usize,
    drag_start: Option<Arc<Document>>,
}

impl State {
    fn select(&mut self, device: Option<DeviceId>) {
        self.device = device;
        self.band = 0;
    }
}

fn button(
    t: Tokens,
    key: impl Into<String>,
    name: &str,
    w: f32,
    selected: bool,
    enabled: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    let key: String = key.into();
    let face = el()
        .key(key)
        .role("button")
        .label(name.to_owned())
        .size(w, 30.)
        .center()
        .radius(t.control_radius)
        .fill(if selected { t.accent } else { t.raised })
        .child(text(name.to_owned()).font(LABEL).color(if selected {
            t.background
        } else if enabled {
            t.text
        } else {
            t.secondary
        }));
    if !enabled {
        return face.disabled(true);
    }
    face.focusable(true)
        .focus_ring(2., 1., t.text)
        .hover_fill(if selected { t.text } else { t.stroke })
        .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            action(s);
            tx.instant();
        })
}

const CHAIN: f32 = 242.;
const LIBRARY: f32 = 286.;

struct Rack<'a> {
    t: Tokens,
    target: DeviceTarget,
    slots: &'a [Arc<DeviceSlot>],
    index: usize,
    locked: bool,
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let t = match s.style {
        Style::Precision => Direction::Precision,
        Style::Instrument => Direction::Instrument,
        Style::Minimal => Direction::Technical,
    }
    .tokens();
    let doc = s.song.doc();
    let track = doc.tracks().get(s.track);
    let (target, slots, locked) = match track.filter(|_| !s.fx.master) {
        Some(track) => (
            DeviceTarget::Track(track.id()),
            track.devices(),
            rizz_engine::freeze::is_frozen(track),
        ),
        None => (DeviceTarget::Master, doc.master().devices(), false),
    };
    let index = slots
        .iter()
        .position(|d| Some(d.id()) == s.fx.device)
        .unwrap_or(0);
    let rack = Rack {
        t,
        target,
        slots,
        index,
        locked,
    };
    let master = target == DeviceTarget::Master;
    let title = if master {
        "Master output".to_owned()
    } else {
        track
            .map(|tr| {
                format!(
                    "{:02}    {}",
                    s.track + 1,
                    tr.name().chars().take(26).collect::<String>()
                )
            })
            .unwrap_or_default()
    };
    let mut panel = el()
        .key("fx-rack")
        .size(w, h)
        .fill(t.background)
        .child(
            button(t, "fx-track", "Track", 80., !master, track.is_some(), |s| {
                s.fx = State::default()
            })
            .absolute(14., 12.),
        )
        .child(
            button(t, "fx-master", "Master", 80., master, true, |s| {
                s.fx = State {
                    master: true,
                    ..Default::default()
                }
            })
            .absolute(100., 12.),
        )
        .child(text(title).font(SECTION).color(t.text).absolute(382., 17.));
    for (key, name, x, dest) in [
        ("fx-prev-track", "‹ Track", 196., s.track.checked_sub(1)),
        ("fx-next-track", "Track ›", 284., s.track.checked_add(1)),
    ] {
        let dest = dest.filter(|i| *i < doc.tracks().len());
        panel = panel.child(
            button(t, key, name, 82., false, dest.is_some(), move |s| {
                if let Some(i) = dest
                    && i < s.song.doc().tracks().len()
                {
                    s.select_track(i);
                    s.fx = State::default();
                }
            })
            .absolute(x, 12.),
        );
    }
    let hint = if locked {
        "Frozen track   /   read only"
    } else {
        "Drag vertically or sideways   ·   Shift for fine control   ·   double-click resets"
    };
    let height = h - 66.;
    panel
        .child(
            text(hint)
                .font(CAPTION)
                .color(if locked { t.warning } else { t.secondary })
                .absolute((w - LIBRARY).max(382.), 20.),
        )
        .child(rack.chain(height).absolute(14., 54.))
        .child(
            rack.inspector(s, w - CHAIN - LIBRARY - 52., height)
                .absolute(CHAIN + 26., 54.),
        )
        .child(rack.library(height).absolute(w - LIBRARY - 14., 54.))
}

#[derive(Clone, Copy)]
struct PedalColors {
    enclosure: Color,
    edge: Color,
    accent: Color,
    ink: Color,
    metal: Color,
}

impl PedalColors {
    fn light(self) -> Color {
        self.enclosure.mix(Color::WHITE, 0.07)
    }

    fn dark(self) -> Color {
        self.enclosure.mix(Color::BLACK, 0.38)
    }

    fn shadow(self) -> Color {
        self.enclosure.mix(Color::BLACK, 0.58)
    }
}

fn pedal_colors(kind: BuiltinKind) -> PedalColors {
    let ink = Color::srgb(0xf4ead7);
    let metal = Color::srgb(0xa8adb0);
    let (enclosure, accent) = match kind {
        // Drive boxes: amber and deep orange-red.
        BuiltinKind::Saturation => (0x713716, 0xffc45f),
        BuiltinKind::Distortion => (0x752418, 0xff7a3d),
        // Modulation: teal, blue and violet are related but never identical.
        BuiltinKind::Chorus => (0x0f525b, 0x64eadb),
        BuiltinKind::Flanger => (0x1b3e73, 0x78b8ff),
        BuiltinKind::Phaser => (0x47326f, 0xc69aff),
        // Time-based effects: deep green and deep blue.
        BuiltinKind::Delay => (0x174a33, 0x75e39a),
        BuiltinKind::Reverb => (0x193c5d, 0x78c8ff),
        // Studio dynamics: related graphite and slate enclosures.
        BuiltinKind::Compressor => (0x2c343c, 0x9ed4ff),
        BuiltinKind::Limiter => (0x2e2a39, 0xffcf91),
        BuiltinKind::Gate => (0x24383b, 0x8ee0c4),
        BuiltinKind::DeEsser => (0x372f3e, 0xffa6c4),
        BuiltinKind::Multiband => (0x292f34, 0xb5c7ff),
        // Utility pedals: cream, nickel, silver and pale violet-grey.
        BuiltinKind::GainPan => (0x5c5543, 0xffdd8a),
        BuiltinKind::Equalizer => (0x4f5752, 0xc7e6bb),
        BuiltinKind::Filter => (0x46525a, 0x9ed4ff),
        BuiltinKind::Imager => (0x4c465a, 0xcfc4ff),
    };
    let enclosure = Color::srgb(enclosure);
    PedalColors {
        enclosure,
        edge: enclosure.mix(Color::BLACK, 0.48),
        accent: Color::srgb(accent),
        ink,
        metal,
    }
}

fn light(c: Color, amount: f32) -> Color {
    c.mix(Color::WHITE, amount)
}

fn dark(c: Color, amount: f32) -> Color {
    c.mix(Color::BLACK, amount)
}

/// Points on the pedal-knob arc: 270° from lower left, clockwise, in canvas
/// coordinates. Forty-eight segments are smooth at the largest knob size and
/// cheap enough to recompute while views redraw.
fn arc_points(size: f32, inset: f32, value: f32) -> Vec<[f32; 2]> {
    let steps = ((48.0 * value.clamp(0.0, 1.0)).ceil() as usize).max(1);
    let radius = size / 2.0 - inset;
    let start = 135f32.to_radians();
    let sweep = 270f32.to_radians() * value.clamp(0.0, 1.0);
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let angle = start + sweep * i as f32 / steps as f32;
        let (sin, cos) = angle.sin_cos();
        points.push([size / 2.0 + radius * cos, size / 2.0 + radius * sin]);
    }
    points
}

fn full_arc(size: f32, inset: f32) -> Vec<[f32; 2]> {
    arc_points(size, inset, 1.0)
}

fn pointer_shape(size: f32, value: f32, color: Color) -> Shape {
    let centre = size / 2.0;
    let angle = (135.0 + 270.0 * value.clamp(0.0, 1.0)).to_radians();
    let (sin, cos) = angle.sin_cos();
    let inner = size * 0.18;
    let outer = size * 0.39;
    Shape::new().segment(
        [centre + inner * cos, centre + inner * sin],
        [centre + outer * cos, centre + outer * sin],
        (size * 0.055).max(2.4),
        LineCap::Round,
        color,
    )
}

fn knob_face(size: f32, normalized: f32, colors: PedalColors, enabled: bool) -> El {
    let track_color = Color::BLACK.alpha(if enabled { 0.42 } else { 0.25 });
    let arc_color = if enabled {
        colors.accent
    } else {
        colors.accent.mix(Color::BLACK, 0.42)
    };
    let stroke_width = (size * 0.075).max(3.5);
    let track = Shape::new().stroke_with(
        full_arc(size, stroke_width * 0.75),
        false,
        stroke_width,
        LineCap::Round,
        track_color,
    );
    let mut value_shape = Shape::new();
    if normalized > 0.002 {
        value_shape = value_shape.stroke_with(
            arc_points(size, stroke_width * 0.75, normalized),
            false,
            stroke_width,
            LineCap::Round,
            arc_color,
        );
    }
    let body_inset = (size * 0.17).max(7.0);
    let body = size - 2.0 * body_inset;
    let cap_inset = size * 0.37;
    let cap = size - 2.0 * cap_inset;
    el().size(size, size)
        .radius(size / 2.0)
        .fill(colors.shadow())
        .shadow(2.0, 8.0, Color::BLACK.alpha(0.34))
        .child(canvas(track).size(size, size).absolute(0.0, 0.0))
        .child(canvas(value_shape).size(size, size).absolute(0.0, 0.0))
        .child(
            el().size(body, body)
                .absolute(body_inset, body_inset)
                .radius(body / 2.0)
                .fill(dark(colors.enclosure, 0.34))
                .gradient(light(colors.enclosure, 0.22), dark(colors.enclosure, 0.48))
                .border(1.0, Color::BLACK.alpha(0.48)),
        )
        .child(
            canvas(pointer_shape(size, normalized, colors.ink))
                .size(size, size)
                .absolute(0.0, 0.0),
        )
        .child(
            el().size(cap, cap)
                .absolute(cap_inset, cap_inset)
                .radius(cap / 2.0)
                .fill(dark(colors.enclosure, 0.52))
                .border(1.0, Color::WHITE.alpha(0.08)),
        )
}

struct ParamControl {
    target: DeviceTarget,
    device: DeviceId,
    desc: ParamDesc,
    value: f32,
    readout: String,
    readonly: bool,
    drag_travel: f32,
    draggable: bool,
}

fn wire_parameter_control(control: El, t: Tokens, spec: ParamControl) -> El {
    let ParamControl {
        target,
        device,
        desc,
        value,
        readout,
        readonly,
        drag_travel,
        draggable,
    } = spec;
    let key = desc.key;
    let mut control = control
        .key(format!("fx-param-{key}"))
        .role("slider")
        .label(desc.name)
        .a11y_value(readout)
        .range_value(value.into(), desc.min.into(), desc.max.into());
    if readonly {
        return control.disabled(true);
    }
    let set = move |s: &mut Studio, v: f32| s.run(|c| c.set_builtin_param(target, device, key, v));
    control = control
        .focusable(true)
        .focus_ring(2., 1., t.text)
        .on_step(move |s: &mut Studio, delta, _| {
            let step = delta as f32;
            let next = if desc.is_discrete() {
                desc.clamp(value + step)
            } else {
                desc.denormalize(desc.normalize(value) + step / 100.)
            };
            set(s, next);
        })
        .on_step_limit(move |s: &mut Studio, end, _| set(s, if end { desc.max } else { desc.min }))
        .on_set_value(move |s: &mut Studio, v, _| {
            if v.is_finite() {
                set(s, desc.clamp(v as f32));
            }
        })
        .on_double_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            set(s, desc.default);
            tx.instant();
        })
        .on_wheel(move |s: &mut Studio, wheel, tx| {
            if wheel.cancelled || wheel.momentum || wheel.mods.cmd || wheel.mods.alt {
                return true;
            }
            let ticks = -wheel
                .ticks
                .unwrap_or_else(|| wheel.unrouted_dy.unwrap_or(wheel.dy) / 40.0);
            if ticks == 0.0 || !ticks.is_finite() {
                return false;
            }
            let next = if desc.is_discrete() {
                desc.clamp(value + ticks.signum())
            } else {
                let amount = ticks / if wheel.mods.shift { 1000.0 } else { 100.0 };
                desc.denormalize(desc.normalize(value) + amount)
            };
            if next != value {
                set(s, next);
                tx.instant();
            }
            true
        });
    if draggable {
        control = control.on_drag(move |s: &mut Studio, d, tx| {
            tx.instant();
            if d.phase == Phase::Down {
                d.data = desc.normalize(value);
                s.fx.drag_start = Some(s.song.doc().clone());
                s.song.ctl.begin_gesture(format!("Adjust {}", desc.name));
            }
            if d.cancelled() {
                if let Some(start) = s.fx.drag_start.take() {
                    s.run(|c| c.cancel_builtin_drag(&start, device, key));
                }
            } else {
                let dominant = if d.dx.abs() > d.dy.abs() { d.dx } else { -d.dy };
                let fine = if d.press_mods().shift { 10.0 } else { 1.0 };
                let steps = (desc.max - desc.min).max(1.0);
                let travel = if desc.is_discrete() {
                    drag_travel.min(34.0 * steps)
                } else {
                    drag_travel
                };
                let next = desc.denormalize(d.data + dominant / (travel * fine));
                set(s, next);
            }
            if d.phase == Phase::Up {
                s.fx.drag_start = None;
                s.song.ctl.end_gesture();
            }
        });
    }
    control
}

/// A small engraved drive-wave mark for tall drive pedals: a clean sine over a
/// clipped, harsher copy. It is decoration only, drawn with the same native
/// vector shape pass as the knobs.
fn drive_art(colors: PedalColors) -> El {
    let width = 320.0;
    let height = 88.0;
    let mut clean = Vec::with_capacity(97);
    let mut driven = Vec::with_capacity(97);
    for i in 0..97 {
        let x = width * i as f32 / 96.0;
        let phase = x / width * std::f32::consts::TAU * 2.0;
        let sine = phase.sin();
        clean.push([x, height * 0.5 - sine * 15.0]);
        let clipped = (sine * 1.9).clamp(-0.72, 0.72);
        driven.push([x, height * 0.5 - clipped * 19.0]);
    }
    let shape = Shape::new()
        .line(
            [0.0, height * 0.5],
            [width, height * 0.5],
            1.0,
            LineCap::Butt,
            Color::BLACK.alpha(0.18),
        )
        .stroke(clean, 2.0, colors.ink.alpha(0.20))
        .stroke(driven, 2.8, colors.accent.alpha(0.34));
    canvas(shape).size(width, height)
}

fn screw(x: f32, y: f32, colors: PedalColors) -> El {
    el().size(8.0, 8.0)
        .absolute(x, y)
        .radius(4.0)
        .fill(dark(colors.metal, 0.20))
        .gradient(light(colors.metal, 0.25), dark(colors.metal, 0.45))
        .border(0.8, Color::BLACK.alpha(0.50))
}

fn footswitch(
    t: Tokens,
    colors: PedalColors,
    target: DeviceTarget,
    device: DeviceId,
    bypass: bool,
    movable: bool,
    compact: bool,
) -> El {
    let (w, h) = if compact { (60.0, 32.0) } else { (76.0, 44.0) };
    let active = !bypass;
    let led = el()
        .size(
            if compact { 8.0 } else { 10.0 },
            if compact { 8.0 } else { 10.0 },
        )
        .radius(if compact { 4.0 } else { 5.0 })
        .fill(if active {
            colors.accent
        } else {
            dark(colors.edge, 0.30)
        })
        .shadow(
            0.0,
            if active { 13.0 } else { 0.0 },
            colors.accent.alpha(if active { 0.82 } else { 0.0 }),
        );
    let cap = if compact { 19.0 } else { 26.0 };
    let switch = el()
        .key("fx-bypass")
        .role("button")
        .label(if bypass { "Bypassed" } else { "Bypass" })
        .checked(bypass)
        .size(w, h)
        .center()
        .radius(9.0)
        .fill(Color::BLACK.alpha(0.36))
        .border(1.2, colors.edge)
        .shadow(2.0, 6.0, Color::BLACK.alpha(0.38))
        .child(
            el().size(cap, cap)
                .radius(cap / 2.0)
                .fill(if bypass {
                    dark(colors.metal, 0.30)
                } else {
                    light(colors.metal, 0.10)
                })
                .gradient(light(colors.metal, 0.34), dark(colors.metal, 0.42))
                .border(1.0, Color::BLACK.alpha(0.58))
                .shadow(1.0, 3.0, Color::BLACK.alpha(0.45)),
        );
    let switch = if movable {
        switch
            .focusable(true)
            .focus_ring(2., 1., t.text)
            .hover_border(colors.ink)
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                s.run(|c| c.set_builtin_enabled(target, device, bypass));
                tx.instant();
            })
    } else {
        switch.disabled(true)
    };
    row().center_y().gap(8.0).child(led).child(switch).child(
        text(if bypass { "OFF" } else { "IN" })
            .font(CAPTION)
            .color(colors.ink),
    )
}

impl Rack<'_> {
    fn chain(&self, h: f32) -> El {
        let t = self.t;
        let count = self.slots.len();
        let rows = ((h - 92.) / 36.).floor().max(1.) as usize;
        let start = self.index / rows * rows;
        let mut list = el()
            .size(CHAIN, h)
            .fill(t.panel)
            .radius(t.panel_radius)
            .child(
                text(format!("SIGNAL CHAIN    /    {count}"))
                    .font(LABEL)
                    .color(t.secondary)
                    .absolute(14., 15.),
            );
        if count == 0 {
            return list.child(
                text("No inserts")
                    .font(SECTION)
                    .color(t.secondary)
                    .absolute(14., 54.),
            );
        }
        for (i, slot) in self.slots.iter().enumerate().skip(start).take(rows) {
            let name = match slot.kind() {
                DeviceKind::Builtin(kind) => kind.label(),
                DeviceKind::Clap { .. } => "External",
            };
            let id = slot.id();
            let state = if slot.enabled() { "" } else { "   /   Off" };
            list = list.child(
                button(
                    t,
                    format!("fx-device-{i}"),
                    &format!("{:02}    {name}{state}", i + 1),
                    CHAIN - 24.,
                    i == self.index,
                    true,
                    move |s| s.fx.select(Some(id)),
                )
                .absolute(12., 45. + (i - start) as f32 * 36.),
            );
        }
        if rows < count {
            for (key, label, x, i) in [
                ("fx-chain-prev", "‹ Previous", 12., start.checked_sub(rows)),
                ("fx-chain-next", "Next ›", 124., Some(start + rows)),
            ] {
                let id = i.and_then(|i| self.slots.get(i)).map(|slot| slot.id());
                list = list.child(
                    button(t, key, label, 106., false, id.is_some(), move |s| {
                        s.fx.select(id)
                    })
                    .absolute(x, h - 42.),
                );
            }
        }
        list
    }

    fn library(&self, h: f32) -> El {
        let t = self.t;
        let target = self.target;
        let index = self.slots.len();
        let mut library = el()
            .size(LIBRARY, h)
            .fill(t.panel)
            .radius(t.panel_radius)
            .child(
                text("ADD TO CHAIN")
                    .font(LABEL)
                    .color(t.secondary)
                    .absolute(14., 15.),
            );
        for (i, kind) in BuiltinKind::ALL.into_iter().enumerate() {
            let key = kind.type_str().trim_start_matches("builtin.");
            library = library.child(
                button(
                    t,
                    format!("fx-add-{key}"),
                    kind.label(),
                    128.,
                    false,
                    !self.locked,
                    move |s| {
                        let mut added = None;
                        s.run(|c| {
                            added = Some(c.insert_builtin(target, index, kind)?);
                            Ok(())
                        });
                        if added.is_some() {
                            s.fx.select(added);
                        }
                    },
                )
                .label(format!("Add {}", kind.label()))
                .absolute(12. + (i % 2) as f32 * 134., 45. + (i / 2) as f32 * 38.),
            );
        }
        library
    }

    fn param_unknown(&self, s: &Studio, device: DeviceId, key: &str) -> bool {
        s.song
            .ctl
            .extensions()
            .params
            .get(&device)
            .is_some_and(|raw| raw.contains_key(key))
    }

    fn knob(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        desc: ParamDesc,
        label: &str,
        size: f32,
        colors: PedalColors,
    ) -> El {
        let key = desc.key;
        let device = slot.id();
        let unknown = self.param_unknown(s, device, key);
        let value = desc.clamp(slot.params().get(key).unwrap_or(desc.default));
        let normalized = desc.normalize(value);
        let mut readout = display(desc, value);
        if unknown {
            readout = "read only".into();
        }
        let enabled = slot.enabled() && !unknown;
        let face = knob_face(size, normalized, colors, enabled);
        let face = wire_parameter_control(
            face,
            self.t,
            ParamControl {
                target: self.target,
                device,
                desc,
                value,
                readout: readout.clone(),
                readonly: self.locked || unknown,
                drag_travel: 145.0,
                draggable: true,
            },
        );
        col()
            .key(format!("fx-knob-{key}"))
            .w(size + 34.0)
            .center()
            .gap(2.0)
            .child(face)
            .child(
                text(label.to_owned())
                    .font(CAPTION)
                    .color(if unknown { self.t.warning } else { colors.ink })
                    .max_lines(1),
            )
            .child(
                text(readout)
                    .font(NUMBER)
                    .color(if enabled {
                        colors.accent
                    } else {
                        colors.ink.mix(colors.enclosure, 0.35)
                    })
                    .max_lines(1),
            )
    }

    fn toggle(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        desc: ParamDesc,
        label: &str,
        colors: PedalColors,
    ) -> El {
        let key = desc.key;
        let device = slot.id();
        let unknown = self.param_unknown(s, device, key);
        let value = desc.clamp(slot.params().get(key).unwrap_or(desc.default));
        let on = value >= 0.5;
        let readonly = self.locked || unknown;
        let face = el()
            .size(32.0, 42.0)
            .radius(7.0)
            .fill(Color::BLACK.alpha(0.30))
            .border(1.0, colors.edge)
            .child(
                el().size(18.0, 15.0)
                    .radius(4.0)
                    .fill(if on {
                        light(colors.metal, 0.16)
                    } else {
                        dark(colors.metal, 0.20)
                    })
                    .gradient(light(colors.metal, 0.26), dark(colors.metal, 0.44))
                    .border(0.8, Color::BLACK.alpha(0.50))
                    .shadow(1.0, 3.0, Color::BLACK.alpha(0.35))
                    .absolute(7.0, if on { 4.0 } else { 23.0 }),
            );
        let mut face = wire_parameter_control(
            face,
            self.t,
            ParamControl {
                target: self.target,
                device,
                desc,
                value,
                readout: display(desc, value),
                readonly,
                drag_travel: 34.0,
                draggable: false,
            },
        );
        if !readonly {
            let target = self.target;
            face = face.on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                s.run(|c| c.set_builtin_param(target, device, key, if on { 0.0 } else { 1.0 }));
                tx.instant();
            });
        }
        col()
            .key(format!("fx-toggle-{key}"))
            .w(54.0)
            .center()
            .gap(2.0)
            .child(face)
            .child(
                text(label.to_owned())
                    .font(CAPTION)
                    .color(if unknown { self.t.warning } else { colors.ink })
                    .max_lines(1),
            )
            .child(
                text(if on { "On" } else { "Off" })
                    .font(NUMBER)
                    .color(if on {
                        colors.accent
                    } else {
                        colors.ink.mix(colors.enclosure, 0.35)
                    }),
            )
    }

    fn grouped(&self, title: &str, controls: Vec<El>, colors: PedalColors, compact: bool) -> El {
        let mut row = row()
            .flex_wrap()
            .center()
            .gap(if compact { 5.0 } else { 9.0 });
        for control in controls {
            row = row.child(control);
        }
        col()
            .key(format!("fx-group-{title}"))
            .gap(if compact { 3.0 } else { 6.0 })
            .padding(if compact { 5.0 } else { 9.0 })
            .radius(10.0)
            .fill(Color::BLACK.alpha(0.12))
            .border(1.0, Color::WHITE.alpha(0.055))
            .child(
                text(title.to_owned())
                    .font(CAPTION)
                    .color(colors.ink.mix(colors.enclosure, 0.20)),
            )
            .child(row)
    }

    /// First migrated pedal: the classic drive box. Hero drive in the middle,
    /// tone and output at its sides, mode and parallel mix as smaller controls.
    fn saturation_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = if compact {
            (58.0, 43.0, 35.0)
        } else {
            (76.0, 54.0, 42.0)
        };
        let find = |key| {
            params
                .iter()
                .copied()
                .find(|d| d.key == key)
                .unwrap_or(params[0])
        };
        if compact {
            row()
                .flex_wrap()
                .justify_center()
                .center_y()
                .gap(7.0)
                .child(self.knob(s, slot, find("mode"), "Mode", small, colors))
                .child(self.knob(s, slot, find("tone"), "Tone", standard, colors))
                .child(self.knob(s, slot, find("drive_db"), "Drive", hero, colors))
                .child(self.knob(s, slot, find("output_db"), "Output", standard, colors))
                .child(self.knob(s, slot, find("mix"), "Mix", small, colors))
        } else {
            let tone_output = row()
                .items_center()
                .gap(24.0)
                .child(self.knob(s, slot, find("tone"), "Tone", standard, colors))
                .child(self.knob(s, slot, find("output_db"), "Output", standard, colors));
            col()
                .items_center()
                .gap(10.0)
                .pt(12.0)
                .child(self.knob(s, slot, find("mode"), "Mode", small, colors))
                .child(self.knob(s, slot, find("drive_db"), "Drive", hero, colors))
                .child(tone_output)
                .child(drive_art(colors))
                .child(self.knob(s, slot, find("mix"), "Mix", small, colors))
        }
    }

    /// Temporary orderly fallback while each remaining device receives its own
    /// pedal layout. It already uses the same knob, toggle, undo, keyboard and
    /// accessibility implementation as the migrated devices.
    fn generic_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = if compact {
            (54.0, 43.0, 35.0)
        } else {
            (68.0, 54.0, 42.0)
        };
        let mut continuous = 0usize;
        let mut controls = Vec::new();
        for desc in params.iter().copied() {
            let control = if desc.choices.len() == 2
                && desc.choices.first() == Some(&"off")
                && desc.choices.get(1) == Some(&"on")
            {
                self.toggle(s, slot, desc, desc.name, colors)
            } else {
                continuous += 1;
                let size = if continuous == 1 {
                    hero
                } else if continuous <= 4 {
                    standard
                } else {
                    small
                };
                self.knob(s, slot, desc, desc.name, size, colors)
            };
            controls.push(control);
        }
        row()
            .flex_wrap()
            .center()
            .gap(if compact { 5.0 } else { 9.0 })
            .child(self.grouped("Controls", controls, colors, compact))
    }

    fn pedal_content(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        kind: BuiltinKind,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        match kind {
            BuiltinKind::Saturation | BuiltinKind::Distortion => {
                self.saturation_layout(s, slot, params, colors, compact)
            }
            _ => self.generic_layout(s, slot, params, colors, compact),
        }
    }

    fn inspector(&self, s: &Studio, w: f32, h: f32) -> El {
        let t = self.t;
        let panel = el().size(w, h).fill(t.panel).radius(t.panel_radius);
        let i = self.index;
        let Some(slot) = self.slots.get(i) else {
            return panel.center().child(
                text(if self.locked {
                    "Frozen track"
                } else {
                    "Choose a built-in on the right to add an insert"
                })
                .font(SECTION)
                .color(t.secondary),
            );
        };
        let DeviceKind::Builtin(kind) = slot.kind() else {
            return panel.center().child(
                text("External device   /   read only")
                    .font(SECTION)
                    .color(t.secondary),
            );
        };
        let target = self.target;
        let device = slot.id();
        let bypass = !slot.enabled();
        let movable = !self.locked;
        let params = rizz_dsp::builtin_params(*kind);
        let colors = pedal_colors(*kind);
        let compact = h < 330.0;
        let inset = if compact { 6.0 } else { 10.0 };
        let available_w = (w - 2.0 * inset).max(1.0);
        let available_h = (h - 2.0 * inset).max(1.0);
        let (pedal_w, pedal_h) = if compact {
            (available_w, available_h)
        } else {
            // Simple drive boxes read best as portrait pedals on the tall Devices
            // page. Complex pedals keep the full horizontal enclosure and are
            // handled by their own layouts below.
            let max_w = match kind {
                BuiltinKind::Saturation | BuiltinKind::Distortion => 560.0,
                _ => available_w,
            };
            (available_w.min(max_w), available_h.min(640.0))
        };
        let pedal_x = (w - pedal_w) / 2.0;
        let pedal_y = (h - pedal_h) / 2.0;
        let header_h = if compact { 30.0 } else { 38.0 };
        let footer_h = if compact { 34.0 } else { 44.0 };

        let mut operations = row().center_y().gap(5.0);
        for (key, name, dest) in [
            ("fx-up", "Up", i.checked_sub(1)),
            ("fx-down", "Down", Some(i + 1)),
        ] {
            let dest = dest.filter(|n| *n < self.slots.len());
            operations = operations.child(
                button(
                    t,
                    key,
                    name,
                    if compact { 40.0 } else { 48.0 },
                    false,
                    movable && dest.is_some(),
                    move |s| {
                        if let Some(index) = dest {
                            s.fx.device = Some(device);
                            s.run(|c| c.move_builtin(target, device, index));
                        }
                    },
                )
                .h(24.0),
            );
        }
        operations = operations.child(
            button(
                t,
                "fx-remove",
                "Remove",
                if compact { 58.0 } else { 68.0 },
                false,
                movable,
                move |s| s.run(|c| c.remove_builtin(target, device)),
            )
            .h(24.0),
        );

        let header = row()
            .h(header_h)
            .center_y()
            .gap(if compact { 6.0 } else { 10.0 })
            .child(
                text("RIZZ")
                    .font(CAPTION)
                    .color(colors.ink.mix(colors.enclosure, 0.25)),
            )
            .child(
                text(kind.label())
                    .font(SECTION)
                    .color(if bypass { t.warning } else { colors.ink })
                    .max_lines(1),
            )
            .child(spacer())
            .child(operations);

        let content = self
            .pedal_content(s, slot, *kind, params, colors, compact)
            .grow(1.0)
            .min_h(0.0);
        let footer = row()
            .h(footer_h)
            .center_y()
            .gap(8.0)
            .child(
                text(if bypass { "BYPASSED" } else { "ACTIVE" })
                    .font(CAPTION)
                    .color(if bypass { t.warning } else { colors.accent }),
            )
            .child(spacer())
            .child(
                text(format!("{} parameters", params.len()))
                    .font(CAPTION)
                    .color(colors.ink.mix(colors.enclosure, 0.25)),
            )
            .child(footswitch(
                t, colors, target, device, bypass, movable, compact,
            ));

        let pedal = col()
            .key(format!("fx-pedal-{}", kind.type_str()))
            .role("group")
            .label(format!("{} device", kind.label()))
            .size(pedal_w, pedal_h)
            .padding(if compact { 8.0 } else { 14.0 })
            .gap(if compact { 3.0 } else { 8.0 })
            .fill(colors.enclosure)
            .gradient(colors.light(), colors.dark())
            .radius(if compact { 14.0 } else { 20.0 })
            .border(1.4, colors.edge)
            .shadow(7.0, 22.0, Color::BLACK.alpha(0.48))
            .clip_rounded(if compact { 14.0 } else { 20.0 })
            .child(header)
            .child(content)
            .child(footer)
            .child(screw(7.0, 7.0, colors))
            .child(screw(pedal_w - 15.0, 7.0, colors))
            .child(screw(7.0, pedal_h - 15.0, colors))
            .child(screw(pedal_w - 15.0, pedal_h - 15.0, colors));

        panel.child(pedal.absolute(pedal_x, pedal_y))
    }
}

fn display(desc: ParamDesc, v: f32) -> String {
    if let Some(choice) = desc.choices.get(v as usize) {
        return choice.replace('_', " ");
    }
    match desc.unit {
        ParamUnit::Db => format!("{v:+.1} dB"),
        ParamUnit::Hz if v >= 1000. => format!("{:.2} kHz", v / 1000.),
        ParamUnit::Hz => format!("{v:.2} Hz"),
        ParamUnit::Ms => format!("{v:.2} ms"),
        ParamUnit::Percent => format!("{v:.1}%"),
        ParamUnit::Ratio => format!("{v:.2}:1"),
        ParamUnit::Pan if v == 0. => "Center".into(),
        ParamUnit::Pan => format!("{:.0}% {}", v.abs() * 100., if v < 0. { "L" } else { "R" }),
        ParamUnit::None => format!("{v:.3}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    #[test]
    fn track_and_master_edits_and_live_drag_history() -> anyhow::Result<()> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let score = crate::score::Score::load(&path, true)?;
        let mut rt = Runtime::new(
            Studio::new(score),
            |s, _: &mut Cx<Studio>| view(s, 1100., 430.),
            (1100., 430.),
            Env::new(true, 1.),
        );
        rt.click("fx-next-track");
        rt.click("fx-add-filter");
        let before = rt.state.song.doc().clone();
        assert_eq!(before.tracks()[1].devices().len(), 1);
        let (x, y) = rt.find("fx-param-freq_hz").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30., y);
        rt.frame(0.016);
        assert!(!Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.cancel_pointer();
        rt.frame(0.016);
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        assert!(!rt.state.song.ctl.undo_stack().in_gesture());
        rt.pointer_down(x, y);
        rt.pointer_move(x + 30., y);
        rt.pointer_up(x + 30., y);
        rt.frame(0.016);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), 2);
        rt.click("fx-add-gain_pan");
        rt.click("fx-up");
        rt.click("fx-bypass");
        let first = &rt.state.song.doc().tracks()[1].devices()[0];
        assert_eq!(first.kind(), &DeviceKind::Builtin(BuiltinKind::GainPan));
        assert!(!first.enabled());
        rt.click("fx-master");
        rt.click("fx-add-limiter");
        rt.click("fx-track");
        rt.click("fx-remove");
        assert_eq!(rt.state.song.doc().master().devices().len(), 1);
        assert_eq!(rt.state.song.doc().tracks()[1].devices().len(), 1);
        Ok(())
    }
}
