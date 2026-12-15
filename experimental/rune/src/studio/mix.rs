//! Studio's mixing console. The document controller owns persistent edits;
//! this module owns gesture state, exact-entry drafts and meter ballistics.
use super::{Studio, Style};
use rizz_core::edit::{EditCommand, TrackMix};
use rizz_core::{Db, Track, TrackId};
use rizz_engine::mix::{Role, v2};
use rizzdaw_rune::{
    controller::{Telemetry, routing::map_fields},
    controls::{Control, EntryError, Input, Meter, Parameter},
    design::{CAPTION, Direction, HAIRLINE, LABEL, NUMBER, SECTION, Tokens},
};
use rune::{Color, El, Key, LineCap, Shape, TextEdit, TextStyle, Tx, canvas, el, row, text};
use std::{cell::RefCell, collections::HashMap, time::Instant};

const MICRO: TextStyle = TextStyle::new(9.0, 600.0).mono().lh(11.0);
const SMALL_NUMBER: TextStyle = TextStyle::new(11.0, 600.0).mono().lh(14.0);
const HEADER_H: f32 = 52.0;
const PAN_Y: f32 = 55.0;
const PAN_H: f32 = 44.0;
const BUTTON_Y: f32 = 103.0;
const BUTTON_H: f32 = 24.0;
const FADER_TOP: f32 = 137.0;
const BOTTOM_H: f32 = 68.0;
const _: () = assert!(BUTTON_H >= 24.0);

#[derive(Default)]
pub struct State {
    controls: RefCell<HashMap<Target, Control>>,
    meters: RefCell<Meters>,
    entry: Option<Entry>,
}

struct Entry {
    target: Target,
    edit: TextEdit,
    error: Option<EntryError>,
}

#[derive(Default)]
struct Meters {
    last: Option<(i64, Instant)>,
    buses: HashMap<Option<TrackId>, Meter>,
}

impl Meters {
    fn update(&mut self, frame: Option<&Telemetry>) {
        let Some(f) = frame.filter(|f| !f.device_lost && !f.status.fault_reset) else {
            *self = Self::default();
            return;
        };
        if !f.status.playing {
            // The controller retains last measurements after stop. Clear the
            // moving bars but keep clip latches until explicitly acknowledged.
            if self.last.take().is_some() {
                for meter in self.buses.values_mut() {
                    meter.update([0.; 2], [0.; 2], 10.);
                }
            }
            return;
        }
        let sample = f.status.position_samples;
        if self.last.is_some_and(|(pos, _)| pos == sample) {
            return; // e.g. a latch clear redrew the same playback frame
        }
        let now = Instant::now();
        let dt = self
            .last
            .replace((sample, now))
            .map_or(0., |(_, at)| (now - at).as_secs_f32());
        for (id, m) in f
            .tracks
            .iter()
            .map(|(&id, m)| (Some(id), m))
            .chain(f.master.iter().map(|m| (None, m)))
        {
            self.buses
                .entry(id)
                .or_default()
                .update([m.peak_l, m.peak_r], [m.rms_l, m.rms_r], dt);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Target {
    Pan(TrackId),
    Volume(Option<TrackId>),
}

impl Target {
    fn parameter(self) -> Parameter {
        match self {
            Self::Pan(_) => Parameter::Pan,
            Self::Volume(_) => Parameter::Volume,
        }
    }

    fn key(self) -> String {
        match self {
            Self::Pan(id) => format!("pan-{id}"),
            Self::Volume(Some(id)) => format!("volume-{id}"),
            Self::Volume(None) => "volume-master".into(),
        }
    }

    fn value(self, s: &Studio) -> Option<f32> {
        let doc = s.song.doc();
        Some(match self {
            Self::Pan(id) => doc.track(id)?.pan(),
            Self::Volume(Some(id)) => doc.track(id)?.volume_db().get(),
            Self::Volume(None) => doc.master().volume_db().get(),
        })
    }

    fn command(self, value: f32) -> Option<EditCommand> {
        Some(match self {
            Self::Pan(track) => EditCommand::SetTrackMix {
                track,
                mix: TrackMix::Pan(value),
            },
            Self::Volume(Some(track)) => EditCommand::SetTrackMix {
                track,
                mix: TrackMix::Volume(Db::new(value)?),
            },
            Self::Volume(None) => EditCommand::SetMasterVolume {
                volume_db: Db::new(value)?,
            },
        })
    }

    fn preview(self, s: &mut Studio, value: f32) {
        let Some(command) = self.command(value) else {
            return;
        };
        match s.song.ctl.preview_mix(&command) {
            Ok(true) => s.pending = s.pending.max(2),
            Ok(false) => {}
            Err(e) => s.notice = e.to_string(),
        }
    }

    fn commit(self, s: &mut Studio, value: f32) {
        s.run(|c| match self {
            Self::Pan(id) => c.set_pan(id, value),
            Self::Volume(Some(id)) => c.set_volume(id, value),
            Self::Volume(None) => c.set_master_volume(value),
        });
    }
}

fn input_control(s: &Studio, target: Target) -> Control {
    let current = target
        .value(s)
        .unwrap_or_else(|| target.parameter().reset_value());
    s.mix
        .controls
        .borrow()
        .get(&target)
        .cloned()
        .filter(|control| control.active())
        .unwrap_or_else(|| Control::new(target.parameter(), current))
}

fn display_control(s: &Studio, target: Target, current: f32) -> Control {
    if let Some(control) = s
        .mix
        .controls
        .borrow()
        .get(&target)
        .cloned()
        .filter(|control| control.active())
    {
        return control;
    }
    let control = Control::new(target.parameter(), current);
    s.mix.controls.borrow_mut().insert(target, control.clone());
    control
}

fn open_entry(s: &mut Studio, target: Target, seed: String, tx: &mut Tx) {
    s.mix.entry = Some(Entry {
        target,
        edit: TextEdit::new(seed),
        error: None,
    });
    let key = entry_key(target);
    tx.focus(key.clone(), false);
    tx.select_all_text(key);
}

fn handle_change(
    s: &mut Studio,
    target: Target,
    change: rizzdaw_rune::controls::Change,
    tx: &mut Tx,
) {
    use rizzdaw_rune::controls::Change;
    match change {
        Change::Preview(value) | Change::Restore(value) => target.preview(s, value),
        Change::Commit { after, .. } => target.commit(s, after),
        Change::Edit(seed) => open_entry(s, target, seed, tx),
    }
}

fn dispatch_input(s: &mut Studio, target: Target, input: Input, tx: &mut Tx) {
    // The console contract uses double-click as reset on both faders and pan.
    // Exact fader entry remains available from Enter or the numeric readout.
    let input = if target.parameter() == Parameter::Volume && matches!(input, Input::DoubleClick) {
        Input::Reset
    } else {
        input
    };
    let existing = s.mix.controls.borrow().get(&target).cloned();
    if matches!(input, Input::Poll(_)) && !existing.as_ref().is_some_and(Control::active) {
        return;
    }
    let mut control = existing
        .filter(|control| control.active())
        .unwrap_or_else(|| input_control(s, target));
    let mut changes = Vec::new();
    control.input(input, |change| changes.push(change));
    s.mix.controls.borrow_mut().insert(target, control);
    for change in changes {
        handle_change(s, target, change, tx);
    }
}

/// Roll back transient fast-parameter previews before an external document edit
/// such as undo. Committing gestures have already cleared their active source,
/// so this is a no-op for the edit they are in the middle of publishing.
pub fn cancel_gestures(s: &mut Studio) {
    let active: Vec<_> = s
        .mix
        .controls
        .borrow()
        .iter()
        .filter_map(|(&target, control)| control.active().then_some(target))
        .collect();
    for target in active {
        let Some(mut control) = s.mix.controls.borrow().get(&target).cloned() else {
            continue;
        };
        let mut restores = Vec::new();
        control.input(Input::Cancel, |change| {
            if let rizzdaw_rune::controls::Change::Restore(value) = change {
                restores.push(value);
            }
        });
        s.mix.controls.borrow_mut().insert(target, control);
        for value in restores {
            target.preview(s, value);
        }
    }
}

/// Finish idle wheel bursts. Rune wakes this poll from the control adapter.
pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let now = tx.clock();
    let active: Vec<_> = s
        .mix
        .controls
        .borrow()
        .iter()
        .filter_map(|(&target, control)| control.active().then_some(target))
        .collect();
    let had_active = !active.is_empty();
    for target in active {
        dispatch_input(s, target, Input::Poll(now), tx);
    }
    had_active
}

fn entry_key(target: Target) -> String {
    format!("mix-entry-{}", target.key())
}

fn submit_entry(s: &mut Studio, target: Target, tx: &mut Tx) {
    let Some(entry) = s.mix.entry.take() else {
        return;
    };
    if entry.target != target {
        s.mix.entry = Some(entry);
        return;
    }
    let mut control = input_control(s, target);
    let mut changes = Vec::new();
    let result = control.submit(&entry.edit.text, |change| changes.push(change));
    s.mix.controls.borrow_mut().insert(target, control);
    match result {
        Ok(()) => {
            for change in changes {
                handle_change(s, target, change, tx);
            }
            tx.focus(format!("mix-{}", target.key()), false);
        }
        Err(error) => {
            s.notice = match error {
                EntryError::Invalid => "Enter a number with an optional unit".into(),
                EntryError::OutsideRange => "Value is outside the control range".into(),
                EntryError::Busy => "Finish the active adjustment first".into(),
            };
            s.mix.entry = Some(Entry {
                error: Some(error),
                ..entry
            });
            tx.focus(entry_key(target), false);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WidthMode {
    Narrow,
    Standard,
    Expanded,
}

impl WidthMode {
    fn strip_width(self) -> f32 {
        match self {
            Self::Narrow => 104.0,
            Self::Standard => 128.0,
            Self::Expanded => 156.0,
        }
    }

    fn meter_labels(self) -> &'static [f32] {
        match self {
            Self::Narrow => &[0.0, -24.0],
            Self::Standard => &[6.0, 0.0, -12.0, -24.0, -48.0],
            Self::Expanded => &[6.0, 0.0, -12.0, -24.0, -48.0, -60.0],
        }
    }

    fn fader_labels(self) -> &'static [(f32, &'static str)] {
        match self {
            Self::Narrow => &[
                (6.0, "+6"),
                (0.0, "0"),
                (-24.0, "-24"),
                (f32::NEG_INFINITY, "-∞"),
            ],
            Self::Standard => &[
                (6.0, "+6"),
                (0.0, "0"),
                (-6.0, "-6"),
                (-12.0, "-12"),
                (-24.0, "-24"),
                (-48.0, "-48"),
                (f32::NEG_INFINITY, "-∞"),
            ],
            Self::Expanded => &[
                (6.0, "+6"),
                (0.0, "0"),
                (-6.0, "-6"),
                (-12.0, "-12"),
                (-24.0, "-24"),
                (-36.0, "-36"),
                (-48.0, "-48"),
                (-60.0, "-60"),
                (f32::NEG_INFINITY, "-∞"),
            ],
        }
    }
}

fn width_mode(view_width: f32) -> WidthMode {
    if view_width < 1180.0 {
        WidthMode::Narrow
    } else if view_width < 1700.0 {
        WidthMode::Standard
    } else {
        WidthMode::Expanded
    }
}

fn strip_width(mode: WidthMode, view_width: f32, count: usize, inset: f32) -> f32 {
    let base = mode.strip_width();
    if mode != WidthMode::Expanded {
        return base;
    }
    // In the expanded mode, distribute otherwise empty console surface across
    // the mounted strips. The pinned master is capped at 200 points; widening
    // the channels themselves is more useful than adding empty master chrome.
    // Many-channel projects remain at the dense expanded floor and scroll
    // instead of shrinking below legible geometry.
    let fill = (view_width - 200.0 - 12.0 - 2.0 * inset) / count.max(1) as f32;
    fill.clamp(base, 184.0)
}

#[derive(Clone, Copy, Debug)]
struct Geometry {
    width: f32,
    fader_top: f32,
    fader_bottom: f32,
    fader_x: f32,
    cap_w: f32,
    cap_h: f32,
    meter_x: f32,
    meter_w: f32,
    meter_gap: f32,
    meter_label_x: f32,
    button_w: f32,
    button_x: f32,
    button_gap: f32,
}

impl Geometry {
    fn new(width: f32, height: f32, master: bool) -> Self {
        let narrow = width < 120.0;
        let expanded = width >= 145.0;
        let cap_w = if narrow {
            30.0
        } else if expanded {
            38.0
        } else {
            34.0
        } + if master { 4.0 } else { 0.0 };
        let cap_h = if master { 21.0 } else { 19.0 };
        let fader_x = (width * 0.43).clamp(43.0, width - 61.0);
        let meter_x = fader_x + cap_w / 2.0 + 11.0;
        let meter_w = if narrow {
            6.0
        } else if expanded || master {
            8.0
        } else {
            7.0
        };
        let meter_gap = if master { 4.0 } else { 2.0 };
        let meter_label_x = meter_x + meter_w * 2.0 + meter_gap + 4.0;
        let button_w = if narrow { 26.0 } else { 29.0 };
        let button_gap = 5.0;
        let button_x = (width - (button_w * 2.0 + button_gap)) / 2.0;
        let fader_bottom = (height - BOTTOM_H).max(FADER_TOP + 88.0);
        Self {
            width,
            fader_top: FADER_TOP,
            fader_bottom,
            fader_x,
            cap_w,
            cap_h,
            meter_x,
            meter_w,
            meter_gap,
            meter_label_x,
            button_w,
            button_x,
            button_gap,
        }
    }

    fn travel(self) -> f32 {
        (self.fader_bottom - self.fader_top).max(1.0)
    }

    fn meter_pair_w(self) -> f32 {
        self.meter_w * 2.0 + self.meter_gap
    }

    fn name_width(self) -> f32 {
        (self.width - 24.0).max(24.0)
    }
}

fn fader_position(db: f32) -> f32 {
    Control::new(Parameter::Volume, db).position()
}

fn fader_y(db: f32, top: f32, travel: f32) -> f32 {
    top + (1.0 - fader_position(db)) * travel
}

fn meter_fraction(db: f32) -> f32 {
    ((db.clamp(-60.0, 6.0) + 60.0) / 66.0).clamp(0.0, 1.0)
}

fn meter_y(db: f32, top: f32, height: f32) -> f32 {
    top + (1.0 - meter_fraction(db)) * height
}

fn arc(cx: f32, cy: f32, radius: f32, from: f32, to: f32) -> Vec<[f32; 2]> {
    (0..=28)
        .map(|i| {
            let v = from + (to - from) * i as f32 / 28.0;
            let a = v * std::f32::consts::PI * 0.75;
            [cx + a.sin() * radius, cy - a.cos() * radius]
        })
        .collect()
}

fn pan_point(value: f32, cx: f32, cy: f32, radius: f32) -> [f32; 2] {
    let a = value * std::f32::consts::PI * 0.75;
    [cx + a.sin() * radius, cy - a.cos() * radius]
}

fn paint_pan(mut shape: Shape, pan: f32, width: f32, t: Tokens) -> Shape {
    let cx = if width < 120.0 { 27.0 } else { 32.0 };
    let cy = PAN_Y + PAN_H * 0.5 + 1.0;
    let radius = 15.0;
    shape = shape.stroke(arc(cx, cy, radius, -1.0, 1.0), 2.4, t.stroke);
    shape = shape.line(
        pan_point(0.0, cx, cy, radius + 3.0),
        pan_point(0.0, cx, cy, radius - 2.0),
        1.6,
        LineCap::Round,
        t.text.alpha(0.72),
    );
    for side in [-1.0, 1.0] {
        shape = shape.line(
            pan_point(side, cx, cy, radius + 2.0),
            pan_point(side, cx, cy, radius - 1.0),
            1.2,
            LineCap::Round,
            t.secondary.alpha(0.65),
        );
    }
    if pan != 0.0 {
        shape = shape.stroke(arc(cx, cy, radius, 0.0, pan), 3.0, t.accent);
    }
    shape = shape.line(
        pan_point(pan, cx, cy, 5.0),
        pan_point(pan, cx, cy, 13.0),
        2.8,
        LineCap::Round,
        t.text,
    );
    shape.rect([cx - 1.5, cy - 1.5, 3.0, 3.0], t.secondary)
}

fn paint_button(
    mut shape: Shape,
    rect: [f32; 4],
    active: bool,
    color: Color,
    mute: bool,
    t: Tokens,
) -> Shape {
    let [x, y, w, h] = rect;
    shape = shape.rounded_rect(
        rect,
        3.0,
        if active {
            color
        } else {
            t.secondary.alpha(0.44)
        },
    );
    shape = shape.rounded_rect(
        [x + 1.0, y + 1.0, w - 2.0, h - 2.0],
        2.0,
        if active {
            color.mix(t.background, 0.08)
        } else {
            t.raised.mix(t.text, 0.035)
        },
    );
    if active {
        if mute {
            shape = shape.line(
                [x + 6.0, y + h - 5.0],
                [x + w - 6.0, y + 5.0],
                1.5,
                LineCap::Round,
                t.background.alpha(0.85),
            );
        } else {
            shape = shape.rect([x + w / 2.0 - 2.0, y + h - 5.0, 4.0, 2.0], t.background);
        }
    } else {
        shape = shape.rect([x + 5.0, y + h - 4.0, w - 10.0, 1.0], t.stroke.alpha(0.5));
    }
    shape
}

fn paint_fader(mut shape: Shape, g: Geometry, value: f32, color: Color, t: Tokens) -> Shape {
    let top = g.fader_top;
    let bottom = g.fader_bottom;
    let travel = g.travel();
    let x = g.fader_x;
    shape = shape.rounded_rect([x - 3.5, top, 7.0, travel], 3.5, t.background);
    shape = shape.rect([x - 0.5, top + 2.0, 1.0, travel - 4.0], t.stroke.alpha(0.7));
    for db in [
        -60.0, -48.0, -36.0, -24.0, -18.0, -12.0, -6.0, -3.0, 0.0, 6.0,
    ] {
        let y = fader_y(db, top, travel);
        let major = matches!(db, -60.0 | -24.0 | -12.0 | -6.0 | 0.0 | 6.0);
        let len = if major { 10.0 } else { 6.0 };
        shape = shape.line(
            [x - len - 8.0, y],
            [x - 8.0, y],
            if db == 0.0 { 2.0 } else { 1.0 },
            LineCap::Butt,
            if db == 0.0 { t.accent } else { t.stroke },
        );
    }
    let unity = fader_y(0.0, top, travel);
    shape = shape.line(
        [x - g.cap_w / 2.0 - 4.0, unity],
        [x + g.cap_w / 2.0 + 4.0, unity],
        1.5,
        LineCap::Butt,
        t.accent.alpha(0.72),
    );
    let y = fader_y(value, top, travel);
    shape = shape.line(
        [x, y + g.cap_h * 0.35],
        [x, bottom - 2.0],
        1.2,
        LineCap::Round,
        color.alpha(0.22),
    );
    let cap_x = x - g.cap_w / 2.0;
    let cap_y = y - g.cap_h / 2.0;
    shape = shape.rounded_rect(
        [cap_x + 1.0, cap_y + 2.0, g.cap_w, g.cap_h],
        4.0,
        Color::BLACK.alpha(0.32),
    );
    shape = shape.rounded_rect([cap_x, cap_y, g.cap_w, g.cap_h], 4.0, t.stroke);
    shape = shape.rounded_rect(
        [cap_x + 1.0, cap_y + 1.0, g.cap_w - 2.0, g.cap_h - 2.0],
        3.0,
        t.text,
    );
    shape = shape.rect([cap_x + 5.0, y - 1.0, g.cap_w - 10.0, 2.0], t.background);
    shape = shape.rect(
        [x - 2.0, cap_y + 3.0, 4.0, g.cap_h - 6.0],
        color.alpha(0.72),
    );
    shape
}

fn paint_meter_level(
    mut shape: Shape,
    g: Geometry,
    side: usize,
    db: f32,
    alpha: f32,
    inset: f32,
    t: Tokens,
) -> Shape {
    let x = g.meter_x + side as f32 * (g.meter_w + g.meter_gap);
    let width = g.meter_w;
    let top = g.fader_top;
    let height = g.travel();
    let bottom = top + height;
    for (lo, hi, color) in [
        (-60.0, -12.0, t.ok),
        (-12.0, 0.0, t.warning),
        (0.0, 6.0, t.danger),
    ] {
        if db <= lo {
            continue;
        }
        let y_top = meter_y(db.min(hi), top, height);
        let y_bottom = if lo <= -60.0 {
            bottom
        } else {
            meter_y(lo, top, height)
        };
        if y_bottom > y_top {
            shape = shape.rect(
                [
                    x + inset,
                    y_top,
                    (width - inset * 2.0).max(0.5),
                    y_bottom - y_top,
                ],
                color.alpha(alpha),
            );
        }
    }
    shape
}

fn paint_meter(mut shape: Shape, g: Geometry, meter: Meter, master: bool, t: Tokens) -> Shape {
    let top = g.fader_top;
    let height = g.travel();
    let bottom = top + height;
    let pair_w = g.meter_pair_w();
    let x0 = g.meter_x;
    shape = shape.rounded_rect(
        [x0 - 2.0, top - 7.0, pair_w + 4.0, height + 9.0],
        3.0,
        t.stroke.alpha(0.48),
    );
    shape = shape.rect(
        [x0 - 1.0, top - 6.0, pair_w + 2.0, height + 7.0],
        t.background,
    );
    for (lo, hi, color) in [
        (-60.0, -12.0, t.ok),
        (-12.0, 0.0, t.warning),
        (0.0, 6.0, t.danger),
    ] {
        let y0 = meter_y(hi, top, height);
        let y1 = if lo <= -60.0 {
            bottom
        } else {
            meter_y(lo, top, height)
        };
        shape = shape.rect(
            [x0 - 1.0, y0, pair_w + 2.0, y1 - y0],
            color.alpha(if master { 0.038 } else { 0.026 }),
        );
    }
    for db in [6.0, 0.0, -6.0, -12.0, -24.0, -36.0, -48.0, -60.0] {
        let y = meter_y(db, top, height);
        shape = shape.line(
            [x0 - 1.0, y],
            [x0 + pair_w + 1.0, y],
            if db == 0.0 { 1.2 } else { 0.7 },
            LineCap::Butt,
            if db == 0.0 {
                t.warning.alpha(0.7)
            } else {
                t.stroke.alpha(0.58)
            },
        );
    }
    for side in 0..2 {
        let x = x0 + side as f32 * (g.meter_w + g.meter_gap);
        shape = paint_meter_level(shape, g, side, meter.peak_db[side], 0.27, 0.0, t);
        shape = paint_meter_level(shape, g, side, meter.rms_db[side], 0.88, 1.0, t);
        if meter.hold_db[side] > -60.0 {
            let y = meter_y(meter.hold_db[side], top, height);
            shape = shape.rect([x - 0.5, y - 0.7, g.meter_w + 1.0, 1.4], t.text);
        }
    }
    let clip_color = if meter.clipped {
        t.danger
    } else {
        t.stroke.alpha(0.55)
    };
    shape = shape.rounded_rect([x0 - 1.0, top - 6.0, pair_w + 2.0, 4.0], 1.5, clip_color);
    if meter.clipped {
        shape = shape.line(
            [x0 + 2.0, top - 5.2],
            [x0 + pair_w - 2.0, top - 2.9],
            1.0,
            LineCap::Butt,
            t.background,
        );
    }
    if master || g.width >= 120.0 {
        for side in 0..2 {
            let x = x0 + side as f32 * (g.meter_w + g.meter_gap);
            shape = shape.rounded_rect(
                [x - 1.0, bottom - 14.0, g.meter_w + 2.0, 11.0],
                2.0,
                t.background.alpha(0.86),
            );
        }
    }
    shape
}

#[allow(clippy::too_many_arguments)]
fn paint_strip(
    width: f32,
    height: f32,
    g: Geometry,
    color: Color,
    selected: bool,
    pan: Option<f32>,
    mute_solo: Option<(bool, bool)>,
    volume: f32,
    meter: Meter,
    master: bool,
    t: Tokens,
) -> Shape {
    let base = if master {
        t.panel.mix(t.raised, 0.34)
    } else {
        t.panel.mix(t.background, 0.16)
    };
    let mut shape = Shape::with_capacity(96).rect([0.0, 0.0, width, height], base);
    if selected {
        shape = shape.rect([0.0, 0.0, width, height], t.accent.alpha(0.045));
    }
    shape = shape.rect(
        [0.0, 0.0, width, 3.0],
        color.alpha(if selected { 1.0 } else { 0.82 }),
    );
    shape = shape.rect([width - 1.0, 0.0, 1.0, height], t.stroke.alpha(0.58));
    shape = shape.rect([0.0, HEADER_H, width, 1.0], t.stroke.alpha(0.36));
    shape = shape.rect(
        [0.0, BUTTON_Y + BUTTON_H + 5.0, width, 1.0],
        t.stroke.alpha(0.24),
    );
    shape = shape.rect(
        [0.0, height - BOTTOM_H + 2.0, width, 1.0],
        t.stroke.alpha(0.28),
    );
    if selected {
        shape = shape.rect([0.0, 3.0, 2.0, height - 3.0], t.accent.alpha(0.72));
        shape = shape.fill([[4.0, 30.0], [4.0, 39.0], [10.0, 34.5]], t.accent);
    }
    if let Some(pan) = pan {
        shape = paint_pan(shape, pan, width, t);
    }
    if let Some((mute, solo)) = mute_solo {
        shape = paint_button(
            shape,
            [g.button_x, BUTTON_Y, g.button_w, BUTTON_H],
            mute,
            t.danger,
            true,
            t,
        );
        shape = paint_button(
            shape,
            [
                g.button_x + g.button_w + g.button_gap,
                BUTTON_Y,
                g.button_w,
                BUTTON_H,
            ],
            solo,
            t.warning,
            false,
            t,
        );
    }
    shape = paint_fader(shape, g, volume, color, t);
    paint_meter(shape, g, meter, master, t)
}

fn scale_overlay(g: Geometry, mode: WidthMode, height: f32, master: bool, t: Tokens) -> El {
    let travel = g.travel();
    let mut overlay = el().absolute(0.0, 0.0).size(g.width, height).a11y_hidden();
    for (db, label) in mode.fader_labels() {
        let y = fader_y(*db, g.fader_top, travel);
        overlay = overlay.child(
            text(*label)
                .font(MICRO)
                .color(if *db == 0.0 { t.accent } else { t.secondary })
                .absolute(4.0, y - 5.5),
        );
    }
    if mode != WidthMode::Narrow || master {
        for db in mode.meter_labels() {
            let y = meter_y(*db, g.fader_top, travel);
            overlay = overlay.child(
                text(format!("{db:+.0}"))
                    .font(MICRO)
                    .color(if *db == 0.0 {
                        t.warning
                    } else {
                        t.secondary.alpha(0.82)
                    })
                    .absolute(g.meter_label_x, y - 5.0),
            );
        }
        for (side, label) in ["L", "R"].iter().enumerate() {
            let x = g.meter_x + side as f32 * (g.meter_w + g.meter_gap) + g.meter_w * 0.5 - 2.0;
            overlay = overlay.child(
                text(*label)
                    .font(MICRO)
                    .color(t.text.alpha(0.58))
                    .absolute(x, g.fader_bottom - 13.0),
            );
        }
    }
    overlay
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChannelKind {
    Track,
    Instrument,
    Group,
    Echo,
    Room,
    Master,
}

impl ChannelKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Track => "TRK",
            Self::Instrument => "INST",
            Self::Group => "GROUP",
            Self::Echo => "ECHO",
            Self::Room => "ROOM",
            Self::Master => "MASTER",
        }
    }
}

fn channel_kind(s: &Studio, track: &Track) -> ChannelKind {
    match v2::Patch::read(track)
        .map(|patch| map_fields(&patch).role)
        .unwrap_or(Role::Track)
    {
        Role::Group => ChannelKind::Group,
        Role::Echo => ChannelKind::Echo,
        Role::Room => ChannelKind::Room,
        Role::Track => {
            let embedded = track.clips().iter().any(|clip| {
                clip.passthrough().as_json().is_some_and(|raw| {
                    raw.contains("\"org.rizzdaw.pattern\"") || raw.contains("\"org.rizzdaw.rack\"")
                })
            });
            if embedded || s.song.ctl.has_external_instrument(track) {
                ChannelKind::Instrument
            } else {
                ChannelKind::Track
            }
        }
    }
}

fn switch_button(
    track: TrackId,
    name: &str,
    label: &'static str,
    active: bool,
    rect: [f32; 4],
    t: Tokens,
) -> El {
    let key_label = label.to_ascii_lowercase();
    let text_color = if active { t.background } else { t.text };
    let face = el()
        .key(format!("mix-{key_label}-{track}"))
        .role("button")
        .label(format!("{label} {name}"))
        .checked(active)
        .size(rect[2], rect[3])
        .center()
        .radius(3.0)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.text.alpha(0.055))
        .focus_ring(2.0, 1.0, t.text)
        .help(format!(
            "{label} {name}. Currently {}. Press to toggle.",
            if active { "on" } else { "off" }
        ))
        .child(
            text(if label == "Mute" { "M" } else { "S" })
                .font(LABEL)
                .color(text_color),
        );
    t.interactive(face)
        .press_on_return()
        .on_press(move |s: &mut Studio| {
            s.run(|c| {
                if label == "Mute" {
                    c.set_mute(track, !active)
                } else {
                    c.set_solo(track, !active)
                }
            })
        })
}

fn entry_field(
    s: &Studio,
    target: Target,
    width: f32,
    height: f32,
    label: String,
    t: Tokens,
) -> Option<El> {
    let entry = s
        .mix
        .entry
        .as_ref()
        .filter(|entry| entry.target == target)?;
    let key = entry_key(target);
    let error = entry.error.is_some();
    let field = rune::text_input(&entry.edit, SMALL_NUMBER)
        .key(key)
        .label(label)
        .single_line()
        .size(width, height)
        .padding(4.0)
        .color(t.text)
        .fill(t.background)
        .radius(3.0)
        .border(1.0, if error { t.danger } else { t.accent })
        .focus_ring(2.0, 1.0, if error { t.danger } else { t.text })
        .help(if error {
            "Invalid or out-of-range value. Correct it, or press Escape to cancel."
        } else {
            "Type a value and press Enter. Examples: -6.5 dB, C, 25L, 25R, -inf."
        })
        .on_edit(|s: &mut Studio| {
            &mut s
                .mix
                .entry
                .as_mut()
                .expect("mixer entry field exists only while editing")
                .edit
        })
        .on_submit(move |s: &mut Studio, tx: &mut Tx| submit_entry(s, target, tx))
        .on_focus_change(move |s: &mut Studio, focused, _| {
            if !focused
                && s.mix
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.target == target)
            {
                s.mix.entry = None;
            }
        })
        .on_key_preview(move |s: &mut Studio, event, tx: &mut Tx| {
            if event.key == Key::Escape {
                if s.mix
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.target == target)
                {
                    s.mix.entry = None;
                    tx.focus(format!("mix-{}", target.key()), false);
                }
                true
            } else {
                false
            }
        });
    Some(field)
}

fn value_control(
    s: &Studio,
    target: Target,
    control: &Control,
    rect: [f32; 4],
    label: String,
    compact: bool,
    t: Tokens,
) -> El {
    if let Some(field) = entry_field(s, target, rect[2], rect[3], label.clone(), t) {
        return field.absolute(rect[0], rect[1]);
    }
    let readout = control.readout();
    let face = el()
        .key(format!("mix-readout-{}", target.key()))
        .role("button")
        .label(format!("Edit {label}: {readout}"))
        .size(rect[2], rect[3])
        .center()
        .radius(3.0)
        .fill(t.background.alpha(0.34))
        .border(HAIRLINE, t.stroke.alpha(0.6))
        .hover_border(t.text)
        .focus_ring(2.0, 1.0, t.text)
        .help("Type an exact value. Enter accepts it; Escape cancels.")
        .child(
            text(readout)
                .font(if compact { SMALL_NUMBER } else { NUMBER })
                .color(t.text),
        );
    t.interactive(face)
        .press_on_return()
        .on_press(move |s: &mut Studio, tx: &mut Tx| dispatch_input(s, target, Input::Enter, tx))
        .absolute(rect[0], rect[1])
}

fn strip(
    s: &Studio,
    channel: Option<(usize, &Track)>,
    width: f32,
    h: f32,
    mode: WidthMode,
    t: Tokens,
) -> El {
    let id = channel.map(|(_, track)| track.id());
    let key = id.map_or_else(|| "master".to_owned(), |id| id.to_string());
    let name = channel.map_or("Master", |(_, track)| track.name());
    let selected = channel.is_some_and(|(i, _)| s.track == i);
    let color = channel.map_or(t.accent, |(_, track)| {
        let rgb = track.color();
        Color::srgb_u8(rgb.r, rgb.g, rgb.b)
    });
    let kind = channel.map_or(ChannelKind::Master, |(_, track)| channel_kind(s, track));
    let master = channel.is_none();
    let g = Geometry::new(width, h, master);
    let meter = s
        .mix
        .meters
        .borrow()
        .buses
        .get(&id)
        .copied()
        .unwrap_or_default();
    let volume_target = Target::Volume(id);
    let volume_db = channel.map_or_else(
        || s.song.doc().master().volume_db(),
        |(_, track)| track.volume_db(),
    );
    let volume = display_control(s, volume_target, volume_db.get());
    let pan_control = channel.map(|(_, track)| {
        let target = Target::Pan(track.id());
        (target, display_control(s, target, track.pan()), track)
    });
    let shape = paint_strip(
        width,
        h,
        g,
        color,
        selected,
        pan_control.as_ref().map(|(_, control, _)| control.value()),
        channel.map(|(_, track)| (track.mute(), track.solo())),
        volume.value(),
        meter,
        master,
        t,
    );
    let mut body = el()
        .key(format!("mix-strip-{key}"))
        .role("group")
        .label(if master {
            "Master output bus".to_owned()
        } else {
            format!("{name}, {} channel", kind.tag())
        })
        .size(width, h)
        .min_w(width)
        .child(canvas(shape).size(width, h).a11y_hidden())
        .child(scale_overlay(g, mode, h, master, t));

    if let Some((i, track)) = channel {
        let track_id = track.id();
        let full_name = track.name().to_owned();
        let header = el()
            .key(format!("mix-select-{key}"))
            .role("button")
            .label(format!("Select {full_name}"))
            .checked(selected)
            .size(width, HEADER_H)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.text.alpha(0.035))
            .focus_ring(2.0, 1.0, t.text)
            .help(format!(
                "{full_name}\n{} channel. Selects this channel in Arrange.",
                kind.tag()
            ));
        body = body
            .child(
                text(format!("{:02}", i + 1))
                    .font(MICRO)
                    .color(t.secondary)
                    .absolute(12.0, 12.0)
                    .a11y_hidden(),
            )
            .child(
                text(kind.tag())
                    .font(MICRO)
                    .color(if kind == ChannelKind::Instrument {
                        t.accent
                    } else {
                        t.secondary
                    })
                    .w(48.0)
                    .truncate_fade()
                    .absolute(width - 54.0, 12.0)
                    .a11y_hidden(),
            )
            .child(
                text(full_name.clone())
                    .font(LABEL)
                    .w(g.name_width())
                    .truncate_fade()
                    .help_when_truncated(full_name.clone())
                    .color(if selected { t.accent } else { t.text })
                    .absolute(12.0, 29.0),
            )
            .child(
                t.interactive(header)
                    .press_on_return()
                    .on_press(move |s: &mut Studio| {
                        if let Some(index) = s
                            .song
                            .doc()
                            .tracks()
                            .iter()
                            .position(|track| track.id() == track_id)
                        {
                            s.select_track(index);
                        }
                    })
                    .absolute(0.0, 0.0),
            )
            .child(
                switch_button(
                    track_id,
                    full_name.as_str(),
                    "Mute",
                    track.mute(),
                    [g.button_x, BUTTON_Y, g.button_w, BUTTON_H],
                    t,
                )
                .absolute(g.button_x, BUTTON_Y),
            )
            .child(
                switch_button(
                    track_id,
                    full_name.as_str(),
                    "Solo",
                    track.solo(),
                    [
                        g.button_x + g.button_w + g.button_gap,
                        BUTTON_Y,
                        g.button_w,
                        BUTTON_H,
                    ],
                    t,
                )
                .absolute(g.button_x + g.button_w + g.button_gap, BUTTON_Y),
            );
    } else {
        let clips = s.frame.as_ref().map_or(0, |f| f.status.master_clip_count);
        let detail = if s.lost {
            "OFFLINE"
        } else if s.null {
            "NULL AUDIO"
        } else {
            "DEVICE"
        };
        body = body
            .child(
                text("MASTER")
                    .font(SECTION)
                    .color(t.accent)
                    .absolute(13.0, 13.0),
            )
            .child(
                text(format!("STEREO BUS  /  {detail}"))
                    .font(MICRO)
                    .color(t.secondary)
                    .absolute(13.0, 35.0)
                    .a11y_hidden(),
            )
            .child(
                text("Output bus")
                    .font(CAPTION)
                    .color(t.secondary)
                    .absolute(13.0, PAN_Y + 5.0)
                    .a11y_hidden(),
            )
            .child(
                text("CLIPPED SAMPLES")
                    .font(MICRO)
                    .color(if clips > 0 { t.danger } else { t.secondary })
                    .absolute(13.0, BUTTON_Y + 4.0),
            )
            .child(
                text(clips.to_string())
                    .font(SMALL_NUMBER)
                    .color(if clips > 0 { t.danger } else { t.text })
                    .absolute(width - 34.0, BUTTON_Y + 3.0),
            );
    }

    if let Some((target, pan, track)) = pan_control {
        let pan_face = el()
            .size(if width < 120.0 { 40.0 } else { 48.0 }, PAN_H)
            .fill(Color::TRANSPARENT)
            .hover_fill(t.text.alpha(0.025))
            .focus_ring(2.0, 1.0, t.text)
            .help(
                "Drag vertically. Shift for fine adjustment. Focused wheel steps. Double-click or Ctrl-click to centre.",
            );
        body = body.child(
            rizzdaw_rune::bind_rune_control!(
                pan_face,
                &pan,
                format!("mix-pan-{}", track.id()),
                format!("{} pan", track.name()),
                Studio,
                move |s: &mut Studio, input: Input, tx: &mut Tx| {
                    dispatch_input(s, target, input, tx)
                }
            )
            .absolute(5.0, PAN_Y),
        );
        let readout_x = if width < 120.0 { 49.0 } else { 57.0 };
        body = body.child(value_control(
            s,
            target,
            &pan,
            [readout_x, PAN_Y + 10.0, width - readout_x - 9.0, 24.0],
            format!("{} pan", track.name()),
            width < 135.0,
            t,
        ));
    }

    let travel = g.travel();
    let volume_face = el()
        .size(g.cap_w + 8.0, travel)
        .fill(Color::TRANSPARENT)
        .hover_fill(t.text.alpha(0.018))
        .focus_ring(2.0, 1.0, t.text)
        .help("Drag vertically. Shift for fine adjustment. Focused wheel steps. Double-click or Ctrl-click resets to unity.");
    body = body.child(
        rizzdaw_rune::bind_rune_control!(
            volume_face,
            &volume,
            format!("mix-volume-{key}"),
            format!("{name} volume"),
            Studio,
            move |s: &mut Studio, input: Input, tx: &mut Tx| {
                dispatch_input(s, volume_target, input, tx)
            }
        )
        .absolute(g.fader_x - (g.cap_w + 8.0) / 2.0, g.fader_top),
    );

    let readout_w = (width - 18.0).max(54.0);
    body = body.child(value_control(
        s,
        volume_target,
        &volume,
        [9.0, h - 60.0, readout_w, 25.0],
        format!("{name} volume"),
        width < 135.0,
        t,
    ));

    let peak = meter.hold_db[0].max(meter.hold_db[1]);
    let value = if meter.clipped {
        "CLIP".to_owned()
    } else if peak > -60.0 {
        format!("{peak:+.1}")
    } else {
        "—".to_owned()
    };
    let clear_label = if meter.clipped || peak > -60.0 {
        format!("Clear {name} peak hold and clip indicator: {value} dBFS")
    } else {
        format!("Clear {name} peak hold and clip indicator: no peak held")
    };
    let clear = el()
        .key(format!("mix-peak-{key}"))
        .role("button")
        .label(clear_label)
        .size(width - 18.0, 22.0)
        .center()
        .radius(3.0)
        .border(
            HAIRLINE,
            if meter.clipped {
                t.danger
            } else {
                t.stroke.alpha(0.58)
            },
        )
        .fill(t.background.alpha(0.24))
        .hover_fill(t.text.alpha(0.04))
        .focus_ring(2.0, 1.0, t.text)
        .help("Clear the peak-hold markers and acknowledge the clip indicator.")
        .child(
            row()
                .center()
                .gap(4.0)
                .child(text("PK").font(MICRO).color(t.secondary))
                .child(text(value).font(SMALL_NUMBER).color(if meter.clipped {
                    t.danger
                } else {
                    t.text
                })),
        );
    body.child(
        t.interactive(clear)
            .press_on_return()
            .on_press(move |s: &mut Studio| {
                s.mix.meters.get_mut().buses.remove(&id);
            })
            .absolute(9.0, h - 31.0),
    )
}

fn move_selection(s: &mut Studio, index: usize, tx: &mut Tx) {
    let Some(track) = s.song.doc().tracks().get(index) else {
        return;
    };
    let key = format!("mix-strip-{}", track.id());
    s.select_track(index);
    tx.scroll_into_view(key);
    tx.instant();
}

fn bank_key(s: &mut Studio, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    if event.mods.cmd || event.mods.alt || event.mods.ctrl || event.mods.logo {
        return false;
    }
    let len = s.song.doc().tracks().len();
    if len == 0 {
        return false;
    }
    if let Key::Text(text) = &event.key {
        let mute = text.eq_ignore_ascii_case("m");
        let solo = text.eq_ignore_ascii_case("s");
        if mute || solo {
            let Some(track) = s.song.doc().tracks().get(s.track) else {
                return false;
            };
            let id = track.id();
            let value = if mute { !track.mute() } else { !track.solo() };
            s.run(|c| {
                if mute {
                    c.set_mute(id, value)
                } else {
                    c.set_solo(id, value)
                }
            });
            return true;
        }
    }
    let index = match event.key {
        Key::Left => s.track.saturating_sub(1),
        Key::Right => (s.track + 1).min(len - 1),
        Key::Home => 0,
        Key::End => len - 1,
        Key::PageUp => s.track.saturating_sub(8),
        Key::PageDown => (s.track + 8).min(len - 1),
        _ => return false,
    };
    if index != s.track {
        move_selection(s, index, tx);
    }
    true
}

pub fn view(s: &Studio, w: f32, h: f32) -> El {
    let t = match s.style {
        Style::Precision => Direction::Precision,
        Style::Instrument => Direction::Instrument,
        Style::Minimal => Direction::Technical,
    }
    .tokens();
    s.mix
        .meters
        .borrow_mut()
        .update(s.frame.as_ref().filter(|_| !s.lost));
    let tracks = s.song.doc().tracks();
    let mode = width_mode(w);
    let strip_w = strip_width(mode, w, tracks.len(), t.inset);
    let master_w = master_width(strip_w, mode);
    let gutter = 12.0;
    let bank_w = (w - master_w - gutter - 2.0 * t.inset).max(160.0);
    let strip_h = (h - 56.0 - t.inset).max(220.0);
    let selected_key = tracks
        .get(s.track)
        .map(|track| format!("mix-strip-{}", track.id()));
    let strips = row()
        .key("mix-strips")
        .h_full()
        .virtual_overscan(1.0, 0.5)
        .virtual_cols(
            tracks.len(),
            strip_w,
            |s: &Studio, i| format!("mix-strip-{}", s.song.doc().tracks()[i].id()).into(),
            move |s: &Studio, i| {
                let track = &s.song.doc().tracks()[i];
                strip(s, Some((i, track)), strip_w, strip_h, mode, t)
            },
        )
        .reveal_selected(true)
        .virtual_selected_row(selected_key.as_deref());
    let bank = row()
        .key("mix-bank")
        .role("group")
        .label("Channel strips. Left and Right select channels; wheel scrolls horizontally.")
        .size(bank_w, strip_h)
        .scroll_x()
        .scroll_x_wheel(true)
        .scroll_edge_fade(18.0)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.accent)
        .on_key(move |s: &mut Studio, event, tx| bank_key(s, event, tx))
        .child(strips);
    let hint = "M mute · S solo · ←/→ channel · drag · Shift fine · double-click reset · click a value to type";
    el().key("mix-panel")
        .role("group")
        .label("Mixer")
        .size(w, h)
        .fill(t.background)
        .child(
            text(format!("Mixer   /   {} channels", tracks.len()))
                .font(SECTION)
                .color(t.text)
                .absolute(t.inset, 17.0),
        )
        .child(
            text(hint)
                .font(CAPTION)
                .color(t.secondary)
                .absolute(t.inset + 210.0, 20.0),
        )
        .child(
            el().absolute(t.inset, 56.0)
                .size((bank_w + gutter + master_w).min(w - 2.0 * t.inset), strip_h)
                .fill(t.panel)
                .a11y_hidden(),
        )
        .child(bank.absolute(t.inset, 56.0))
        .child(
            el().absolute(t.inset + bank_w + 2.0, 56.0)
                .size(1.0, strip_h)
                .fill(t.stroke)
                .a11y_hidden(),
        )
        .child(strip(s, None, master_w, strip_h, mode, t).absolute(t.inset + bank_w + gutter, 56.0))
}

fn master_width(strip_w: f32, mode: WidthMode) -> f32 {
    let extra = if mode == WidthMode::Narrow {
        34.0
    } else {
        44.0
    };
    // Wide projects benefit from adaptive channels, but the output bus only
    // needs enough extra room for its status text. Cap its growth instead of
    // turning the pinned strip into a decorative side panel.
    strip_w.min(156.0) + extra
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::engine_api::{MeterFrame, MeterTarget};
    use rune::{Env, GesturePhase, Key, KeyEvent, Runtime, WheelEvent};
    use std::{path::Path, sync::Arc};

    fn test_view(s: &Studio, _: &mut rune::Cx<Studio>) -> El {
        view(s, 1100.0, 430.0)
    }

    fn studio_runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = super::super::score::Score::load(&path, true)?;
        Ok(Runtime::new(
            Studio::new(song),
            test_view,
            (1100.0, 430.0),
            Env::new(true, 1.),
        ))
    }

    fn key(rt: &mut Runtime<Studio>, key: Key) {
        let event = KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    #[test]
    fn acknowledgements_ignore_repeat_frames_and_stop_silences_bars() {
        let mut meters = Meters::default();
        let mut f = Telemetry::default();
        f.status.playing = true;
        f.master = Some(MeterFrame {
            target: MeterTarget::Master,
            peak_l: 1.,
            peak_r: 0.5,
            rms_l: 0.2,
            rms_r: 0.1,
        });
        meters.update(Some(&f));
        assert!(meters.buses[&None].clipped);
        meters.buses.remove(&None);
        meters.update(Some(&f));
        assert!(meters.buses.is_empty());
        f.status.position_samples += 2400;
        meters.update(Some(&f));
        f.status.playing = false;
        meters.update(Some(&f));
        let m = meters.buses[&None];
        assert!(m.clipped);
        assert_eq!(m.peak_db, [-60.; 2]);
        assert_eq!(m.rms_db, [-60.; 2]);
    }

    #[test]
    fn fader_and_meter_maps_have_correct_endpoints_and_detents() {
        assert_eq!(fader_position(6.0), 1.0);
        assert_eq!(fader_position(f32::NEG_INFINITY), 0.0);
        assert_eq!(fader_y(6.0, 100.0, 200.0), 100.0);
        assert_eq!(fader_y(f32::NEG_INFINITY, 100.0, 200.0), 300.0);
        let unity = fader_position(0.0);
        assert!(
            unity > 0.8 && unity < 0.9,
            "unity keeps fine travel: {unity}"
        );
        assert!(fader_position(-24.0) < fader_position(-12.0));
        assert_eq!(meter_y(6.0, 10.0, 330.0), 10.0);
        assert_eq!(meter_y(-60.0, 10.0, 330.0), 340.0);
        assert!((meter_y(0.0, 10.0, 330.0) - (10.0 + 330.0 / 11.0)).abs() < 0.001);
    }

    #[test]
    fn width_modes_and_geometry_keep_hit_targets_and_text_budgets() {
        assert_eq!(width_mode(1100.0), WidthMode::Narrow);
        assert_eq!(width_mode(1440.0), WidthMode::Standard);
        assert_eq!(width_mode(1920.0), WidthMode::Expanded);
        for width in [104.0, 128.0, 156.0, 200.0] {
            let g = Geometry::new(width, 620.0, false);
            assert!(g.button_w >= 24.0);
            assert!(g.meter_label_x < width + 8.0);
            assert!(g.name_width() >= 24.0);
            assert!(g.travel() > 300.0);
            assert!(g.fader_x > 30.0 && g.fader_x < width - 35.0);
        }
        assert!(WidthMode::Narrow.fader_labels().len() < WidthMode::Expanded.fader_labels().len());
        assert_eq!(strip_width(WidthMode::Narrow, 1100.0, 9, 16.0), 104.0);
        assert_eq!(strip_width(WidthMode::Standard, 1440.0, 9, 16.0), 128.0);
        let expanded = strip_width(WidthMode::Expanded, 1920.0, 9, 16.0);
        assert!(expanded > 175.0 && expanded <= 184.0);
        assert_eq!(strip_width(WidthMode::Expanded, 1920.0, 128, 16.0), 156.0);
        assert_eq!(master_width(104.0, WidthMode::Narrow), 138.0);
        assert_eq!(master_width(128.0, WidthMode::Standard), 172.0);
        assert_eq!(master_width(184.0, WidthMode::Expanded), 200.0);
    }

    #[test]
    fn exact_entry_validates_then_commits_one_edit() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        let id = rt.state.song.doc().tracks()[1].id();
        let before = rt.state.song.doc().tracks()[1].volume_db().get();
        rt.frame(0.0);
        rt.click(&format!("mix-readout-volume-{id}"));
        rt.frame(0.016);
        assert!(rt.state.mix.entry.as_ref().is_some_and(|entry| {
            entry.target == Target::Volume(Some(id)) && entry.error.is_none()
        }));

        rt.paste("loud");
        rt.frame(0.016);
        key(&mut rt, Key::Enter);
        assert_eq!(rt.state.song.doc().tracks()[1].volume_db().get(), before);
        assert!(
            rt.state
                .mix
                .entry
                .as_ref()
                .is_some_and(|entry| { entry.error == Some(EntryError::Invalid) })
        );

        key(&mut rt, Key::Command('a'));
        rt.paste("-3.5 dB");
        rt.frame(0.016);
        key(&mut rt, Key::Enter);
        assert!(rt.state.mix.entry.is_none());
        assert_eq!(rt.state.song.doc().tracks()[1].volume_db().get(), -3.5);
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(rt.state.song.doc().tracks()[1].volume_db().get(), before);
        assert!(!rt.state.song.ctl.undo()?);
        Ok(())
    }

    #[test]
    fn exact_entry_escape_discards_the_draft_without_an_edit() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        let id = rt.state.song.doc().tracks()[1].id();
        let before = rt.state.song.doc().clone();
        rt.frame(0.0);
        rt.click(&format!("mix-readout-volume-{id}"));
        rt.frame(0.016);
        rt.paste("-20 dB");
        rt.frame(0.016);
        key(&mut rt, Key::Escape);
        assert!(rt.state.mix.entry.is_none());
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
        Ok(())
    }

    #[test]
    fn strip_keys_navigate_only_when_controls_do_not_claim_them() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        let first = rt.state.song.doc().tracks()[0].id();
        rt.frame(0.0);
        rt.click(&format!("mix-select-{first}"));
        key(&mut rt, Key::Right);
        assert_eq!(rt.state.track, 1);
        key(&mut rt, Key::Text("m".into()));
        assert!(rt.state.song.doc().tracks()[1].mute());
        key(&mut rt, Key::Text("S".into()));
        assert!(rt.state.song.doc().tracks()[1].solo());

        let volume_before = rt.state.song.doc().master().volume_db().get();
        rt.click("mix-volume-master");
        key(&mut rt, Key::Up);
        assert!(rt.state.song.doc().master().volume_db().get() > volume_before);
        key(&mut rt, Key::Right);
        assert_eq!(
            rt.state.track, 1,
            "a focused fader owns Right as a value adjustment"
        );
        Ok(())
    }

    #[test]
    fn focused_fader_wheel_gestures_preview_then_commit_once() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let before_doc = rt.state.song.doc().clone();
        let before = before_doc.master().volume_db().get();
        rt.click("mix-volume-master");
        let (x, y) = rt.find("mix-volume-master").unwrap();
        rt.wheel_xy(x, y, 0.0, -40.0);
        rt.frame(0.016);
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before_doc));
        rt.wheel_event(
            WheelEvent::new(0.0, 0.0)
                .at(x, y)
                .phase(GesturePhase::Ended),
        );
        rt.frame(0.016);
        assert!(rt.state.song.doc().master().volume_db().get() > before);
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(rt.state.song.doc().master().volume_db().get(), before);
        Ok(())
    }

    #[test]
    fn undo_cancels_active_preview_without_committing_late() -> anyhow::Result<()> {
        let mut rt = studio_runtime()?;
        rt.frame(0.0);
        let id = rt.state.song.doc().tracks()[0].id();
        rt.click(&format!("mix-mute-{id}"));
        assert!(rt.state.song.doc().tracks()[0].mute());
        let volume_before = rt.state.song.doc().master().volume_db().get();
        let (x, y) = rt.find("mix-volume-master").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 32.0);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().master().volume_db().get(),
            volume_before
        );

        rt.state.run(|c| c.undo().map(|_| ()));
        assert!(!rt.state.song.doc().tracks()[0].mute());
        rt.pointer_up(x, y + 32.0);
        rt.frame(0.016);
        assert_eq!(
            rt.state.song.doc().master().volume_db().get(),
            volume_before
        );
        assert!(
            rt.state.song.ctl.redo()?,
            "the cancelled gesture must not clear the redo branch"
        );
        Ok(())
    }

    #[test]
    fn studio_mixer_commits_once_and_cancel_preserves_redo() -> anyhow::Result<()> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let song = super::super::score::Score::load(&path, true)?;
        let id = song.doc().tracks()[1].id();
        let mut rt = Runtime::new(
            Studio::new(song),
            |s, _| view(s, 1100., 430.),
            (1100., 430.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        rt.click(&format!("mix-select-{id}"));
        assert_eq!(rt.state.track, 1);
        rt.click(&format!("mix-mute-{id}"));
        rt.click(&format!("mix-solo-{id}"));
        let before = rt.state.song.doc().clone();
        assert!(before.tracks()[1].mute() && before.tracks()[1].solo());
        let (x, y) = rt.find("mix-volume-master").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x, y + 40.);
        rt.frame(0.016);
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
        rt.pointer_up(x, y + 60.);
        rt.frame(0.016);
        assert!(rt.state.song.doc().master().volume_db().get() < 0.);
        assert!(rt.state.song.ctl.undo()?);
        let (x, y) = rt.find(&format!("mix-pan-{id}")).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 24.);
        rt.frame(0.016);
        assert!(
            rt.state
                .mix
                .controls
                .borrow()
                .get(&Target::Pan(id))
                .is_some_and(Control::active)
        );
        rt.key(KeyEvent::from(Key::Escape));
        rt.pointer_up(x, y - 24.);
        rt.frame(0.016);
        assert!(
            !rt.state
                .mix
                .controls
                .borrow()
                .get(&Target::Pan(id))
                .is_some_and(Control::active)
        );
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
        assert!(rt.state.song.ctl.redo()?);
        Ok(())
    }
}
