//! Studio insert rack. Only interaction state lives here; the chain, parameter
//! values and bypass state are always read from the current history snapshot.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use rizz_core::edit::DeviceTarget;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document};
use rizzdaw_rune::design::{CAPTION, Direction, LABEL, NUMBER, SECTION, Tokens};
use rune::{Color, El, LineCap, Phase, Shape, canvas, col, el, row, spacer, text};

use super::{Studio, art::Style, board};

#[derive(Default)]
pub struct State {
    master: bool,
    pub(super) device: Option<DeviceId>,
    band: usize,
    drag_start: Option<Arc<Document>>,
    /// Insertion gap a board drag hovers over, in pre-drop chain indices.
    pub(super) insertion: Option<usize>,
    /// Device currently dragged on the pedalboard (dimmed at its old seat).
    pub(super) dragging: Option<DeviceId>,
    /// Horizontal scroll offset of the pedalboard strip, mirrored from the
    /// viewport so drop targeting can map pointer x into content space.
    pub(super) board_scroll: Rc<Cell<f32>>,
    /// Node the board should scroll into view once it is measured. Set when
    /// the selection changes; cleared when the reveal request fires.
    pub(super) reveal: Option<DeviceId>,
}

impl State {
    pub(super) fn select(&mut self, device: Option<DeviceId>) {
        self.device = device;
        self.reveal = device;
        self.band = 0;
    }

    /// Fresh state for another chain. The board's scroll mirror survives:
    /// the strip viewport is a retained element whose scroll offset persists
    /// across rebuilds, so dropping the mirror would desync drop targeting.
    fn switch_chain(&mut self, master: bool) {
        let scroll = self.board_scroll.clone();
        *self = State {
            master,
            board_scroll: scroll,
            ..Default::default()
        };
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
                s.fx.switch_chain(false)
            })
            .absolute(14., 12.),
        )
        .child(
            button(t, "fx-master", "Master", 80., master, true, |s| {
                s.fx.switch_chain(true)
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
                    s.fx.switch_chain(false);
                }
            })
            .absolute(x, 12.),
        );
    }
    let hint = if locked {
        "Frozen track   /   read only"
    } else {
        "Drag pedals to reorder   ·   drag vertically for control   ·   Shift fine   ·   double-click resets"
    };
    let height = h - 66.;
    let panel = panel.child(
        text(hint)
            .font(CAPTION)
            .color(if locked { t.warning } else { t.secondary })
            .absolute((w - LIBRARY).max(382.), 20.),
    );
    // The pedalboard replaces the chain list. On the tall Devices page it is a
    // full-width strip across the top with the inspector dominant beneath it;
    // in the compact bottom slot it is a full-height left column so the pedal
    // inspector keeps every point of vertical space it has today.
    if h < 620.0 {
        let board_w = ((w - LIBRARY - 52.) * 0.30).clamp(230., 330.);
        panel
            .child(board::view(s, t, target, slots, locked, board_w, height).absolute(14., 54.))
            .child(
                rack.inspector(s, (w - board_w - LIBRARY - 52.).max(1.), height)
                    .absolute(board_w + 26., 54.),
            )
            .child(rack.library(height).absolute(w - LIBRARY - 14., 54.))
    } else {
        let strip = (height * 0.24).clamp(122., 168.);
        let below_y = 54. + strip + 10.;
        let below_h = (h - below_y - 12.).max(1.);
        panel
            .child(board::view(s, t, target, slots, locked, w - 28., strip).absolute(14., 54.))
            .child(
                rack.inspector(s, (w - LIBRARY - 42.).max(1.), below_h)
                    .absolute(14., below_y),
            )
            .child(rack.library(below_h).absolute(w - LIBRARY - 14., below_y))
    }
}

#[derive(Clone, Copy)]
pub(super) struct PedalColors {
    pub(super) enclosure: Color,
    pub(super) edge: Color,
    pub(super) accent: Color,
    pub(super) ink: Color,
    pub(super) metal: Color,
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

pub(super) fn pedal_colors(kind: BuiltinKind) -> PedalColors {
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

pub(super) fn light(c: Color, amount: f32) -> Color {
    c.mix(Color::WHITE, amount)
}

pub(super) fn dark(c: Color, amount: f32) -> Color {
    c.mix(Color::BLACK, amount)
}

fn find_desc(params: &'static [ParamDesc], key: &str) -> ParamDesc {
    params
        .iter()
        .copied()
        .find(|desc| desc.key == key)
        .unwrap_or(params[0])
}

fn knob_sizes(compact: bool) -> (f32, f32, f32) {
    if compact {
        (58.0, 43.0, 35.0)
    } else {
        (76.0, 54.0, 42.0)
    }
}

fn control_width(label: &str, readout: &str, minimum: f32) -> f32 {
    let chars = label.chars().count().max(readout.chars().count()) as f32;
    (chars * 7.0 + 12.0).max(minimum)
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
    let boolean = desc.choices.len() == 2
        && desc.choices.first() == Some(&"off")
        && desc.choices.get(1) == Some(&"on");
    let mut control = control
        .key(format!("fx-param-{key}"))
        .role(if boolean { "switch" } else { "slider" })
        .label(desc.name)
        .a11y_value(readout);
    control = if boolean {
        control.checked(value >= 0.5)
    } else {
        control.range_value(value.into(), desc.min.into(), desc.max.into())
    };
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

/// Compact frequency-position map for the eight EQ bands. It is deliberately
/// a control map rather than a fake frequency-response estimate: enabled band
/// positions, centre frequencies and gain polarity are exact; unselected bands
/// stay recessed.
fn eq_graph(
    slot: &DeviceSlot,
    params: &'static [ParamDesc],
    selected: usize,
    colors: PedalColors,
    compact: bool,
) -> El {
    let width = if compact { 360.0 } else { 500.0 };
    let height = if compact { 54.0 } else { 82.0 };
    let centre_y = height * 0.52;
    let mut shape = Shape::new()
        .line(
            [8.0, centre_y],
            [width - 8.0, centre_y],
            1.0,
            LineCap::Butt,
            colors.ink.alpha(0.16),
        )
        .line(
            [8.0, centre_y - height * 0.25],
            [width - 8.0, centre_y - height * 0.25],
            0.7,
            LineCap::Butt,
            colors.ink.alpha(0.055),
        )
        .line(
            [8.0, centre_y + height * 0.25],
            [width - 8.0, centre_y + height * 0.25],
            0.7,
            LineCap::Butt,
            colors.ink.alpha(0.055),
        );
    for band in 0..8 {
        let base = band * 6;
        let enabled = params[base].clamp(
            slot.params()
                .get(params[base].key)
                .unwrap_or(params[base].default),
        ) >= 0.5;
        let freq = params[base + 2];
        let gain = params[base + 3];
        let hz = freq.clamp(slot.params().get(freq.key).unwrap_or(freq.default));
        let db = gain.clamp(slot.params().get(gain.key).unwrap_or(gain.default));
        let x = 10.0 + freq.normalize(hz) * (width - 20.0);
        let y = centre_y - (db / 18.0).clamp(-1.0, 1.0) * (height * 0.32);
        let active = band == selected;
        let color = if !enabled {
            colors.ink.alpha(0.16)
        } else if active {
            colors.accent
        } else {
            colors.ink.alpha(0.48)
        };
        shape = shape
            .segment(
                [x, centre_y],
                [x, y],
                if active { 2.2 } else { 1.2 },
                LineCap::Round,
                color,
            )
            .segment(
                [x - if active { 4.0 } else { 2.6 }, y],
                [x + if active { 4.0 } else { 2.6 }, y],
                if active { 5.2 } else { 3.8 },
                LineCap::Round,
                color,
            );
    }
    el().size(width, height)
        .radius(8.0)
        .fill(Color::BLACK.alpha(0.14))
        .border(1.0, Color::WHITE.alpha(0.05))
        .child(canvas(shape).size(width, height).absolute(0.0, 0.0))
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
            let mut add = button(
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
            .label(format!(
                "Add {}  ·  click appends, drag onto the board inserts",
                kind.label()
            ));
            // Click appends at the end; dragging the same tile onto the board
            // inserts at the gap under the pointer.
            if !self.locked {
                add = add.drag_payload(board::LibraryDrag { kind });
            }
            library = library
                .child(add.absolute(12. + (i % 2) as f32 * 134., 45. + (i / 2) as f32 * 38.));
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
            .w(control_width(label, &readout, size + 34.0))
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
            .w(control_width(label, if on { "On" } else { "Off" }, 54.0))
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

    fn control_row(&self, controls: Vec<El>, compact: bool) -> El {
        let mut out = row()
            .flex_wrap()
            .justify_center()
            .center_y()
            .gap(if compact { 5.0 } else { 9.0 });
        for control in controls {
            out = out.child(control);
        }
        out
    }

    fn centered_sections(&self, sections: Vec<El>, compact: bool) -> El {
        let mut out = col()
            .items_center()
            .justify_center()
            .gap(if compact { 5.0 } else { 11.0 });
        for section in sections {
            out = out.child(section);
        }
        out
    }

    fn band_selector(
        &self,
        prefix: &str,
        labels: &[&str],
        selected: usize,
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let mut out = row().center_y().gap(if compact { 3.0 } else { 5.0 });
        for (i, label) in labels.iter().enumerate() {
            let active = i == selected;
            let width = if compact { 30.0 } else { 42.0 };
            let face = el()
                .key(format!("{prefix}-{i}"))
                .role("button")
                .label(format!("Select {label} band"))
                .checked(active)
                .size(width, if compact { 23.0 } else { 27.0 })
                .center()
                .radius(7.0)
                .fill(if active {
                    colors.accent
                } else {
                    Color::BLACK.alpha(0.22)
                })
                .border(1.0, if active { colors.ink } else { colors.edge })
                .child(text((*label).to_owned()).font(CAPTION).color(if active {
                    Color::BLACK.alpha(0.82)
                } else {
                    colors.ink
                }))
                .focusable(true)
                .focus_ring(2., 1., colors.ink)
                .hover_border(colors.ink)
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                    s.fx.band = i;
                    tx.instant();
                });
            out = out.child(face);
        }
        out
    }

    /// Utility pedal: two large performance knobs with the phase and mono
    /// utilities moved to a small hardware-toggle row.
    fn gain_pan_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, _, _) = knob_sizes(compact);
        let gain = self.knob(s, slot, find_desc(params, "gain_db"), "Gain", hero, colors);
        let pan = self.knob(s, slot, find_desc(params, "pan"), "Pan", hero, colors);
        let toggles = vec![
            self.toggle(
                s,
                slot,
                find_desc(params, "phase_invert_l"),
                "Inv L",
                colors,
            ),
            self.toggle(
                s,
                slot,
                find_desc(params, "phase_invert_r"),
                "Inv R",
                colors,
            ),
            self.toggle(s, slot, find_desc(params, "mono"), "Mono", colors),
        ];
        if compact {
            let mut controls = vec![gain, pan];
            controls.extend(toggles);
            self.control_row(controls, compact)
        } else {
            self.centered_sections(
                vec![
                    self.control_row(vec![gain, pan], compact),
                    self.control_row(toggles, compact),
                ],
                compact,
            )
        }
    }

    /// Filter pedal: frequency owns the centre, with mode/slope as small
    /// stepped controls and resonance/gain as the supporting pair.
    fn filter_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let mode = self.knob(s, slot, find_desc(params, "mode"), "Mode", small, colors);
        let freq = self.knob(s, slot, find_desc(params, "freq_hz"), "Freq", hero, colors);
        let q = self.knob(
            s,
            slot,
            find_desc(params, "q"),
            "Resonance",
            standard,
            colors,
        );
        let gain = self.knob(
            s,
            slot,
            find_desc(params, "gain_db"),
            "Gain",
            standard,
            colors,
        );
        let slope = self.knob(s, slot, find_desc(params, "slope"), "Slope", small, colors);
        if compact {
            self.control_row(vec![mode, freq, q, gain, slope], compact)
        } else {
            self.centered_sections(
                vec![
                    self.control_row(vec![mode, slope], compact),
                    freq,
                    self.control_row(vec![q, gain], compact),
                ],
                compact,
            )
        }
    }

    /// Limiter pedal: the two safety controls are large and balanced, release
    /// is the smaller timing control underneath.
    fn limiter_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, _) = knob_sizes(compact);
        let drive = self.knob(
            s,
            slot,
            find_desc(params, "drive_db"),
            "Drive",
            hero,
            colors,
        );
        let ceiling = self.knob(
            s,
            slot,
            find_desc(params, "ceiling_db"),
            "Ceiling",
            hero,
            colors,
        );
        let release = self.knob(
            s,
            slot,
            find_desc(params, "release_ms"),
            "Release",
            standard,
            colors,
        );
        if compact {
            self.control_row(vec![drive, ceiling, release], compact)
        } else {
            self.centered_sections(
                vec![self.control_row(vec![drive, ceiling], compact), release],
                compact,
            )
        }
    }

    /// Stereo utility pedal: width dominates, balance and mono-bass are the
    /// correction pair beneath it.
    fn imager_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, _) = knob_sizes(compact);
        let width = self.knob(s, slot, find_desc(params, "width"), "Width", hero, colors);
        let balance = self.knob(
            s,
            slot,
            find_desc(params, "balance"),
            "Balance",
            standard,
            colors,
        );
        let mono = self.knob(
            s,
            slot,
            find_desc(params, "mono_bass_hz"),
            "Mono bass",
            standard,
            colors,
        );
        if compact {
            self.control_row(vec![width, balance, mono], compact)
        } else {
            self.centered_sections(
                vec![width, self.control_row(vec![balance, mono], compact)],
                compact,
            )
        }
    }

    /// Studio compressor: the signal-flow controls form one continuous row,
    /// while detector and knee are the smaller shaping controls below.
    fn compressor_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let detector = self.knob(
            s,
            slot,
            find_desc(params, "detector"),
            "Detector",
            small,
            colors,
        );
        let threshold = self.knob(
            s,
            slot,
            find_desc(params, "threshold_db"),
            "Threshold",
            hero,
            colors,
        );
        let ratio = self.knob(
            s,
            slot,
            find_desc(params, "ratio"),
            "Ratio",
            standard,
            colors,
        );
        let knee = self.knob(s, slot, find_desc(params, "knee_db"), "Knee", small, colors);
        let attack = self.knob(
            s,
            slot,
            find_desc(params, "attack_ms"),
            "Attack",
            standard,
            colors,
        );
        let release = self.knob(
            s,
            slot,
            find_desc(params, "release_ms"),
            "Release",
            standard,
            colors,
        );
        let makeup = self.knob(
            s,
            slot,
            find_desc(params, "makeup_db"),
            "Makeup",
            standard,
            colors,
        );
        let mix = self.knob(s, slot, find_desc(params, "mix"), "Mix", small, colors);
        if compact {
            self.control_row(
                vec![
                    threshold, ratio, attack, release, makeup, mix, knee, detector,
                ],
                compact,
            )
        } else {
            self.centered_sections(
                vec![
                    self.control_row(
                        vec![threshold, ratio, attack, release, makeup, mix],
                        compact,
                    ),
                    self.control_row(vec![detector, knee], compact),
                ],
                compact,
            )
        }
    }

    /// Gate pedal: threshold is the hero; the time controls form a clear
    /// left-to-right envelope row and the safety controls sit underneath.
    fn gate_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let threshold = self.knob(
            s,
            slot,
            find_desc(params, "threshold_db"),
            "Threshold",
            hero,
            colors,
        );
        let attack = self.knob(
            s,
            slot,
            find_desc(params, "attack_ms"),
            "Attack",
            standard,
            colors,
        );
        let hold = self.knob(
            s,
            slot,
            find_desc(params, "hold_ms"),
            "Hold",
            standard,
            colors,
        );
        let release = self.knob(
            s,
            slot,
            find_desc(params, "release_ms"),
            "Release",
            standard,
            colors,
        );
        let range = self.knob(
            s,
            slot,
            find_desc(params, "range_db"),
            "Range",
            standard,
            colors,
        );
        let hysteresis = self.knob(
            s,
            slot,
            find_desc(params, "hysteresis_db"),
            "Hysteresis",
            small,
            colors,
        );
        if compact {
            self.control_row(
                vec![threshold, attack, hold, release, range, hysteresis],
                compact,
            )
        } else {
            self.centered_sections(
                vec![
                    threshold,
                    self.control_row(vec![attack, hold, release], compact),
                    self.control_row(vec![range, hysteresis], compact),
                ],
                compact,
            )
        }
    }

    /// De-esser pedal: frequency and threshold are the two large targeting
    /// controls; listen is a hardware switch rather than another knob.
    fn deesser_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let freq = self.knob(
            s,
            slot,
            find_desc(params, "freq_hz"),
            "Frequency",
            hero,
            colors,
        );
        let threshold = self.knob(
            s,
            slot,
            find_desc(params, "threshold_db"),
            "Threshold",
            hero,
            colors,
        );
        let range = self.knob(
            s,
            slot,
            find_desc(params, "range_db"),
            "Range",
            standard,
            colors,
        );
        let attack = self.knob(
            s,
            slot,
            find_desc(params, "attack_ms"),
            "Attack",
            small,
            colors,
        );
        let release = self.knob(
            s,
            slot,
            find_desc(params, "release_ms"),
            "Release",
            small,
            colors,
        );
        let listen = self.toggle(s, slot, find_desc(params, "listen"), "Listen", colors);
        if compact {
            self.control_row(
                vec![freq, threshold, range, attack, release, listen],
                compact,
            )
        } else {
            self.centered_sections(
                vec![
                    self.control_row(vec![freq, threshold], compact),
                    range,
                    self.control_row(vec![attack, release, listen], compact),
                ],
                compact,
            )
        }
    }

    /// Delay pedal: sync controls form the top rank; time, feedback and mix
    /// are the performance row; colour/filter controls sit at the bottom.
    fn delay_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let sync = self.toggle(s, slot, find_desc(params, "sync"), "Sync", colors);
        let division = self.knob(
            s,
            slot,
            find_desc(params, "division"),
            "Division",
            small,
            colors,
        );
        let time = self.knob(s, slot, find_desc(params, "time_ms"), "Time", hero, colors);
        let feedback = self.knob(
            s,
            slot,
            find_desc(params, "feedback"),
            "Feedback",
            hero,
            colors,
        );
        let ping = self.toggle(s, slot, find_desc(params, "ping_pong"), "Ping pong", colors);
        let filter = self.knob(
            s,
            slot,
            find_desc(params, "filter_hz"),
            "Low pass",
            standard,
            colors,
        );
        let mix = self.knob(s, slot, find_desc(params, "mix"), "Mix", standard, colors);
        let tempo = self.knob(s, slot, find_desc(params, "bpm"), "Tempo", small, colors);
        if compact {
            self.control_row(
                vec![sync, division, time, feedback, mix, ping, filter, tempo],
                compact,
            )
        } else {
            self.centered_sections(
                vec![
                    self.control_row(vec![sync, division, tempo], compact),
                    self.control_row(vec![time, feedback, mix], compact),
                    self.control_row(vec![ping, filter], compact),
                ],
                compact,
            )
        }
    }

    /// Reverb pedal: decay dominates, size is its partner, and the remaining
    /// spatial controls form a balanced lower row.
    fn reverb_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let mode = self.knob(s, slot, find_desc(params, "mode"), "Mode", small, colors);
        let predelay = self.knob(
            s,
            slot,
            find_desc(params, "predelay_ms"),
            "Pre-delay",
            small,
            colors,
        );
        let decay = self.knob(
            s,
            slot,
            find_desc(params, "decay_ms"),
            "Decay",
            hero,
            colors,
        );
        let size = self.knob(s, slot, find_desc(params, "size"), "Size", standard, colors);
        let damping = self.knob(
            s,
            slot,
            find_desc(params, "damping"),
            "Damping",
            standard,
            colors,
        );
        let width = self.knob(
            s,
            slot,
            find_desc(params, "width"),
            "Width",
            standard,
            colors,
        );
        let mix = self.knob(s, slot, find_desc(params, "mix"), "Mix", standard, colors);
        if compact {
            self.control_row(
                vec![mode, predelay, decay, size, damping, width, mix],
                compact,
            )
        } else {
            self.centered_sections(
                vec![
                    self.control_row(vec![mode, predelay], compact),
                    self.control_row(vec![decay, size], compact),
                    self.control_row(vec![damping, width, mix], compact),
                ],
                compact,
            )
        }
    }

    /// Modulation pedals all make rate and depth the twin heroes, then arrange
    /// their family-specific colour controls in distinct lower ranks.
    fn modulation_layout(
        &self,
        kind: BuiltinKind,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, standard, small) = knob_sizes(compact);
        let rate = self.knob(s, slot, find_desc(params, "rate_hz"), "Rate", hero, colors);
        let depth = self.knob(s, slot, find_desc(params, "depth"), "Depth", hero, colors);
        let delay = self.knob(
            s,
            slot,
            find_desc(params, "delay_ms"),
            "Delay",
            small,
            colors,
        );
        let feedback = self.knob(
            s,
            slot,
            find_desc(params, "feedback"),
            "Feedback",
            standard,
            colors,
        );
        let stereo = self.knob(
            s,
            slot,
            find_desc(params, "stereo"),
            "Stereo",
            small,
            colors,
        );
        let mix = self.knob(s, slot, find_desc(params, "mix"), "Mix", standard, colors);
        if compact {
            let mut controls = vec![rate, depth];
            if kind == BuiltinKind::Phaser {
                controls.push(self.knob(
                    s,
                    slot,
                    find_desc(params, "center_hz"),
                    "Center",
                    standard,
                    colors,
                ));
            } else {
                controls.push(delay);
            }
            controls.extend([feedback, stereo, mix]);
            return self.control_row(controls, compact);
        }
        match kind {
            BuiltinKind::Chorus => self.centered_sections(
                vec![
                    self.control_row(vec![rate, depth], compact),
                    self.control_row(vec![delay, feedback, stereo], compact),
                    mix,
                ],
                compact,
            ),
            BuiltinKind::Flanger => self.centered_sections(
                vec![
                    self.control_row(vec![rate, depth, feedback], compact),
                    self.control_row(vec![delay, stereo, mix], compact),
                ],
                compact,
            ),
            _ => {
                let center = self.knob(
                    s,
                    slot,
                    find_desc(params, "center_hz"),
                    "Center",
                    standard,
                    colors,
                );
                self.centered_sections(
                    vec![
                        self.control_row(vec![rate, depth], compact),
                        self.control_row(vec![center, feedback], compact),
                        self.control_row(vec![stereo, mix], compact),
                    ],
                    compact,
                )
            }
        }
    }

    /// Eight-band EQ: a numbered band selector chooses one band at a time,
    /// keeping the pedal usable in both the compact strip and the tall page.
    /// Frequency, gain and Q are the three large controls for that band.
    fn equalizer_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (hero, _, small) = knob_sizes(compact);
        let selected = s.fx.band.min(7);
        let base = selected * 6;
        let enabled = self.toggle(s, slot, params[base], "On", colors);
        let mode = self.knob(s, slot, params[base + 1], "Type", small, colors);
        let freq = self.knob(s, slot, params[base + 2], "Freq", hero, colors);
        let gain = self.knob(s, slot, params[base + 3], "Gain", hero, colors);
        let q = self.knob(s, slot, params[base + 4], "Q", hero, colors);
        let solo = self.toggle(s, slot, params[base + 5], "Solo", colors);
        let selector = self.band_selector(
            "fx-eq-band",
            &["1", "2", "3", "4", "5", "6", "7", "8"],
            selected,
            colors,
            compact,
        );
        let controls = self.control_row(vec![enabled, mode, freq, gain, q, solo], compact);
        if compact {
            self.centered_sections(vec![selector, controls], compact)
        } else {
            self.centered_sections(
                vec![
                    eq_graph(slot, params, selected, colors, compact),
                    selector,
                    controls,
                ],
                compact,
            )
        }
    }

    /// Three-band compressor: crossovers stay visible at all times while the
    /// low/mid/high selector focuses the seven controls of one band.
    fn multiband_layout(
        &self,
        s: &Studio,
        slot: &DeviceSlot,
        params: &'static [ParamDesc],
        colors: PedalColors,
        compact: bool,
    ) -> El {
        let (_, standard, small) = knob_sizes(compact);
        let low_x = self.knob(
            s,
            slot,
            find_desc(params, "low_hz"),
            if compact { "Low X" } else { "Low X-over" },
            standard,
            colors,
        );
        let high_x = self.knob(
            s,
            slot,
            find_desc(params, "high_hz"),
            if compact { "High X" } else { "High X-over" },
            standard,
            colors,
        );
        let selected = s.fx.band.min(2);
        let base = 2 + selected * 7;
        let threshold = self.knob(s, slot, params[base], "Threshold", standard, colors);
        let ratio = self.knob(s, slot, params[base + 1], "Ratio", standard, colors);
        let attack = self.knob(s, slot, params[base + 2], "Attack", standard, colors);
        let release = self.knob(s, slot, params[base + 3], "Release", standard, colors);
        let makeup = self.knob(s, slot, params[base + 4], "Makeup", small, colors);
        let solo = self.toggle(s, slot, params[base + 5], "Solo", colors);
        let bypass = self.toggle(s, slot, params[base + 6], "Bypass", colors);
        let selector = self.band_selector(
            "fx-mb-band",
            &["LOW", "MID", "HIGH"],
            selected,
            colors,
            compact,
        );
        if compact {
            // The bottom strip has enough horizontal room for one dense signal-flow
            // row but not for two tall rows. Keep crossover, band selection and
            // the focused dynamics controls on the same line so labels never run
            // into the footswitch strip.
            self.control_row(
                vec![
                    low_x, high_x, selector, threshold, ratio, attack, release, makeup, solo,
                    bypass,
                ],
                compact,
            )
        } else {
            let band_controls = self.control_row(
                vec![threshold, ratio, attack, release, makeup, solo, bypass],
                compact,
            );
            self.centered_sections(
                vec![
                    self.control_row(vec![low_x, high_x], compact),
                    selector,
                    band_controls,
                ],
                compact,
            )
        }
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
            BuiltinKind::GainPan => self.gain_pan_layout(s, slot, params, colors, compact),
            BuiltinKind::Filter => self.filter_layout(s, slot, params, colors, compact),
            BuiltinKind::Saturation | BuiltinKind::Distortion => {
                self.saturation_layout(s, slot, params, colors, compact)
            }
            BuiltinKind::Compressor => self.compressor_layout(s, slot, params, colors, compact),
            BuiltinKind::Reverb => self.reverb_layout(s, slot, params, colors, compact),
            BuiltinKind::Delay => self.delay_layout(s, slot, params, colors, compact),
            BuiltinKind::Chorus | BuiltinKind::Flanger | BuiltinKind::Phaser => {
                self.modulation_layout(kind, s, slot, params, colors, compact)
            }
            BuiltinKind::Gate => self.gate_layout(s, slot, params, colors, compact),
            BuiltinKind::DeEsser => self.deesser_layout(s, slot, params, colors, compact),
            BuiltinKind::Equalizer => self.equalizer_layout(s, slot, params, colors, compact),
            BuiltinKind::Multiband => self.multiband_layout(s, slot, params, colors, compact),
            BuiltinKind::Limiter => self.limiter_layout(s, slot, params, colors, compact),
            BuiltinKind::Imager => self.imager_layout(s, slot, params, colors, compact),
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
        let compact = h < 620.0;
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
                BuiltinKind::GainPan
                | BuiltinKind::Filter
                | BuiltinKind::Saturation
                | BuiltinKind::Distortion
                | BuiltinKind::Chorus
                | BuiltinKind::Flanger
                | BuiltinKind::Phaser
                | BuiltinKind::Gate
                | BuiltinKind::DeEsser
                | BuiltinKind::Limiter
                | BuiltinKind::Imager => 560.0,
                BuiltinKind::Delay | BuiltinKind::Reverb => 700.0,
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
    use rune::{Cx, Env, Key, KeyEvent, Mods, PhysicalInput, Runtime};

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
    fn large_test_view(s: &Studio, _: &mut Cx<Studio>) -> El {
        view(s, 1100., 760.)
    }

    fn test_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let score = crate::score::Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(score),
            large_test_view,
            (1100., 760.),
            Env::new(true, 1.),
        ))
    }

    fn value(rt: &Runtime<Studio>, key: &str) -> f32 {
        let slot = &rt.state.song.doc().tracks()[1].devices()[0];
        let DeviceKind::Builtin(kind) = slot.kind() else {
            panic!("test device should be built in")
        };
        let desc = rizz_dsp::builtin_params(*kind)
            .iter()
            .copied()
            .find(|d| d.key == key)
            .unwrap();
        slot.params().get(key).unwrap_or(desc.default)
    }

    fn key_press(rt: &mut Runtime<Studio>, key: Key, shift: bool) {
        let ev = KeyEvent {
            key,
            mods: Mods {
                shift,
                ..Mods::default()
            },
        };
        rt.key(ev.clone());
        rt.key_up(ev);
        rt.frame(0.016);
    }

    fn double_press(rt: &mut Runtime<Studio>, x: f32, y: f32) {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    }

    #[test]
    fn knob_drag_direction_fine_shift_double_click_and_keyboard() -> anyhow::Result<()> {
        let mut rt = test_runtime()?;
        rt.click("fx-next-track");
        rt.click("fx-add-saturation");
        let desc = rizz_dsp::builtin_params(BuiltinKind::Saturation)
            .iter()
            .copied()
            .find(|d| d.key == "drive_db")
            .unwrap();
        let (x, y) = rt.find("fx-param-drive_db").unwrap();
        let default = desc.default;
        assert!((value(&rt, "drive_db") - default).abs() < 0.001);

        // Upward travel increases the value, matching the knob's pointer direction.
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 44.);
        rt.frame(0.016);
        rt.pointer_up(x, y - 44.);
        rt.frame(0.016);
        let coarse_delta = value(&rt, "drive_db") - default;
        assert!(coarse_delta > 0.2, "coarse delta {coarse_delta}");

        // A double press restores the descriptor default as one explicit edit.
        double_press(&mut rt, x, y);
        assert!((value(&rt, "drive_db") - default).abs() < 0.001);

        // The same physical travel with Shift held is the fine adjustment.
        rt.physical_input(PhysicalInput::Modifiers(Mods {
            shift: true,
            ..Mods::default()
        }));
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 44.);
        rt.frame(0.016);
        rt.pointer_up(x, y - 44.);
        rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
        rt.frame(0.016);
        let fine_delta = value(&rt, "drive_db") - default;
        assert!(fine_delta > 0.01, "fine delta {fine_delta}");
        assert!(
            fine_delta < coarse_delta * 0.2,
            "fine {fine_delta} coarse {coarse_delta}"
        );

        // Reset again, then verify focused keyboard stepping uses the shared
        // slider accessibility path.
        double_press(&mut rt, x, y);
        rt.focus_by_role("slider", "Drive");
        let before = value(&rt, "drive_db");
        key_press(&mut rt, Key::Right, false);
        assert!(value(&rt, "drive_db") > before);
        key_press(&mut rt, Key::Left, false);
        assert!((value(&rt, "drive_db") - before).abs() < 0.001);

        // One upward wheel tick over the knob is one coarse step upward.
        rt.wheel_xy(x, y, 0.0, -40.0);
        rt.frame(0.016);
        assert!(value(&rt, "drive_db") > before);

        // Boolean parameters expose a switch role but keep the same arrow-key
        // editing path as the continuous controls.
        rt.click("fx-remove");
        rt.click("fx-add-gain_pan");
        rt.focus_by_role("switch", "Invert L");
        assert!(value(&rt, "phase_invert_l") < 0.5);
        key_press(&mut rt, Key::Right, false);
        assert!(value(&rt, "phase_invert_l") >= 0.5);
        Ok(())
    }

    #[test]
    fn eq_and_multiband_band_selectors_swap_focused_controls() -> anyhow::Result<()> {
        let mut rt = test_runtime()?;
        rt.click("fx-next-track");
        rt.click("fx-add-equalizer");
        assert!(rt.find("fx-param-band1_freq_hz").is_some());
        rt.click("fx-eq-band-2");
        assert!(rt.find("fx-param-band1_freq_hz").is_none());
        assert!(rt.find("fx-param-band3_freq_hz").is_some());

        rt.click("fx-remove");
        rt.click("fx-add-multiband");
        assert!(rt.find("fx-param-low_threshold_db").is_some());
        rt.click("fx-mb-band-2");
        assert!(rt.find("fx-param-low_threshold_db").is_none());
        assert!(rt.find("fx-param-high_threshold_db").is_some());
        Ok(())
    }
}
