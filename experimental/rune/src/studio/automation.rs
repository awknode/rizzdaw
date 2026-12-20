//! Effect envelope editor. Graph drags and recorded passes stay local until commit.
use super::{Page, Palette, Studio};
use rizz_core::edit::DeviceTarget;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::{DeviceId, DeviceKind, Document, PPQ, TrackId};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::mix::{Point as MixPoint, v2};
use rizzdaw_rune::controller::routing::MixAutomationLane;
use rune::{El, Phase, Tx, canvas, el};
use std::sync::Arc;

#[path = "automation/range.rs"]
pub(super) mod range;

#[derive(Default)]
pub struct State {
    range: Option<range::Editor>,
    master: bool,
    pub(super) rack: bool,
    mixer: bool,
    selected: Option<Control>,
    tick: Option<i64>,
    start: i64,
    zoom: u32,
    drag: Option<Drag>,
    pass: Option<Pass>,
    pub(super) macro_lanes: super::macro_lanes::State,
}

impl State {
    pub(super) fn cancel_range(&mut self) {
        self.range = None;
    }

    pub(super) fn dismiss_range(&mut self) -> bool {
        let open = self.range.is_some();
        self.range = None;
        open
    }

    pub fn active(&self) -> bool {
        self.pass.is_some() || self.macro_lanes.active()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Touch,
    Latch,
    Write,
}

struct Pass {
    doc: Arc<Document>,
    control: EffectControl,
    mode: Mode,
    written: Lane,
    value: f64,
    touching: bool,
    played: bool,
    failure: Option<String>,
}

impl Pass {
    // Return true at a transport boundary. Never write the rewound stop
    // position or the first tick of the next loop into this pass.
    fn advance(&mut self, playing: bool, tick: i64) -> Result<bool, String> {
        if !playing {
            return Ok(self.played);
        }
        self.played = true;
        let points = &mut self.written.points;
        if points.last().is_some_and(|p| p.tick > tick) {
            return Ok(true);
        }
        if !self.touching && self.mode != Mode::Write && points.is_empty() {
            return Ok(false);
        }
        if !self.touching && self.mode == Mode::Touch {
            return Ok(true);
        }
        // A flat hold needs just its endpoints. Don't collapse a hold when
        // replacing its final tick with a new slider value.
        if let [.., a, b] = points.as_slice()
            && a.value == self.value
            && b.value == self.value
            && tick > b.tick
        {
            points.pop();
        }
        self.written.put(Point {
            tick,
            value: self.value,
            shape: Shape::Linear,
        })?;
        Ok(false)
    }
}

pub fn cancel(s: &mut Studio) {
    if let Some(pass) = s.automation.pass.take() {
        s.song.ctl.monitor_automation(&pass.written, None);
    }
    super::macro_lanes::cancel(s);
}

fn finish(s: &mut Studio) {
    let Some(mut pass) = s.automation.pass.take() else {
        return;
    };
    s.song.ctl.monitor_automation(&pass.written, None);
    if !pass.written.points.is_empty() {
        s.run(|ctl| ctl.record_automation(&pass.doc, pass.control.target, &pass.written));
        if !s.notice.is_empty() {
            pass.failure = Some(s.notice.clone());
            pass.touching = false;
            s.automation.pass = Some(pass);
        }
    }
}

pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    let mut changed = false;
    if s.automation.pass.is_some() {
        changed |= poll_effect(s, tx);
    }
    changed | super::macro_lanes::poll(s, tx)
}

fn poll_effect(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(pass) = &mut s.automation.pass else {
        return false;
    };
    // Only Retry may resubmit a failed draft. In particular a still-running
    // transport must neither extend it nor renew its monitor lease.
    if pass.failure.is_some() {
        return false;
    }
    if s.page != Page::Automation
        || s.lost
        || !Arc::ptr_eq(&pass.doc, s.song.doc())
        || s.automation.selected != Some(Control::Effect(pass.control))
        || matches!(pass.control.target, DeviceTarget::Track(id) if s.song.doc().tracks().get(s.track).is_none_or(|t| t.id() != id))
    {
        cancel(s);
        if !s.lost {
            s.notice = "Automation pass cancelled · project or selection changed".into();
        }
        return true;
    }
    match pass.advance(s.playing, s.position.max(0)) {
        Err(e) => {
            s.song.ctl.monitor_automation(&pass.written, None);
            pass.touching = false;
            pass.failure = Some(format!("{e} · Retry saves only the captured points"));
        }
        Ok(true) => finish(s),
        Ok(false) => {
            if pass.written.points.is_empty() {
                return false;
            }
            s.song
                .ctl
                .monitor_automation(&pass.written, Some(pass.value));
            tx.instant();
        }
    }
    true
}

struct Drag {
    doc: Arc<Document>,
    control: Control,
    old: Option<Point>,
    point: Point,
    origin: [f32; 2],
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct EffectControl {
    target: DeviceTarget,
    device: DeviceId,
    desc: &'static ParamDesc,
}

#[derive(Clone, Copy, PartialEq)]
struct MixerControl {
    track: TrackId,
    lane: MixAutomationLane,
}

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Effect(EffectControl),
    Mixer(MixerControl),
}

impl Control {
    fn commit(self, s: &mut Studio, old: Option<Point>, new: Option<Point>) {
        if s.automation.active() {
            return;
        }
        match self {
            Self::Effect(control) => s.run(|c| {
                c.edit_automation(control.target, control.device, control.desc.key, old, new)
            }),
            Self::Mixer(control) => {
                let convert = |point: Point| MixPoint {
                    tick: point.tick,
                    value: point.value as f32,
                };
                s.run(|c| {
                    c.edit_mix_automation(
                        control.track,
                        control.lane,
                        old.map(convert),
                        new.map(convert),
                    )
                });
            }
        }
        if s.notice.is_empty() {
            s.automation.selected = Some(self);
            s.automation.tick = new.map(|p| p.tick);
        }
    }

    fn points(self, s: &Studio) -> Result<Vec<Point>, String> {
        match self {
            Self::Effect(control) => s
                .song
                .ctl
                .automation_lane(control.target, control.device, control.desc.key)
                .map(|lane| lane.points)
                .map_err(|e| e.to_string()),
            Self::Mixer(control) => {
                let Some(track) = s
                    .song
                    .doc()
                    .tracks()
                    .iter()
                    .find(|track| track.id() == control.track)
                else {
                    return Err("Track is missing".into());
                };
                let patch = v2::Patch::read(track).map_err(|e| e.to_string())?;
                let points = match control.lane {
                    MixAutomationLane::Volume => patch.volume,
                    MixAutomationLane::Pan => patch.pan,
                    MixAutomationLane::Filter => patch.cutoff,
                };
                Ok(points
                    .into_iter()
                    .map(|p| Point {
                        tick: p.tick,
                        value: f64::from(p.value),
                        shape: Shape::Linear,
                    })
                    .collect())
            }
        }
    }

    fn effect(self) -> Option<EffectControl> {
        match self {
            Self::Effect(control) => Some(control),
            Self::Mixer(_) => None,
        }
    }

    fn supports_shapes(self) -> bool {
        matches!(self, Self::Effect(_))
    }

    fn normalize(self, value: f64) -> f32 {
        match self {
            Self::Effect(control) => control.desc.normalize(value as f32),
            Self::Mixer(control) => control.lane.normalize(value as f32),
        }
    }

    fn denormalize(self, normalized: f32) -> f64 {
        match self {
            Self::Effect(control) => f64::from(control.desc.denormalize(normalized)),
            Self::Mixer(control) => f64::from(control.lane.denormalize(normalized)),
        }
    }

    fn value(self, v: f64) -> String {
        let unit = match self {
            Self::Effect(control) => match control.desc.unit {
                ParamUnit::Db => " dB",
                ParamUnit::Hz => " Hz",
                ParamUnit::Ratio => ":1",
                ParamUnit::Ms => " ms",
                ParamUnit::Percent => "%",
                ParamUnit::Pan | ParamUnit::None => "",
            },
            Self::Mixer(control) => match control.lane {
                MixAutomationLane::Volume => " dB",
                MixAutomationLane::Pan => "",
                MixAutomationLane::Filter => " Hz",
            },
        };
        format!("{v:.2}{unit}")
    }
}

pub(super) fn surface_buttons(s: &Studio, p: &Palette) -> Vec<El> {
    let state = &s.automation;
    let track_exists = s.song.doc().tracks().get(s.track).is_some();
    let mut out = Vec::new();
    for (key, title, width, x, surface) in [
        ("auto-track", "Track FX", 54., 24., 0),
        ("auto-master", "Master FX", 62., 82., 1),
        ("auto-rack", "Rack", 42., 148., 2),
        ("auto-mixer", "Mixer", 48., 194., 3),
    ] {
        let selected = match surface {
            0 => !state.master && !state.rack && !state.mixer,
            1 => state.master && !state.rack && !state.mixer,
            2 => state.rack,
            _ => state.mixer && !state.rack,
        };
        out.push(
            p.control(key, title, width, selected, move |s| match surface {
                0 | 1 | 3 => {
                    let lanes = std::mem::take(&mut s.automation.macro_lanes);
                    s.automation = State {
                        master: surface == 1,
                        rack: false,
                        mixer: surface == 3,
                        macro_lanes: lanes,
                        ..Default::default()
                    };
                }
                _ => {
                    s.automation.rack = true;
                    s.automation.mixer = false;
                    s.automation.range = None;
                    s.automation.selected = None;
                    s.automation.tick = None;
                    s.automation.drag = None;
                }
            })
            .disabled(state.active() || surface != 1 && !track_exists)
            .absolute(x * p.scale, 24. * p.scale),
        );
    }
    out
}

#[derive(Clone)]
struct Curve {
    points: Vec<Point>,
    log_interpolation: bool,
}

impl Curve {
    fn at(&self, tick: i64) -> Option<f64> {
        if !self.log_interpolation {
            return rizz_engine::automation::evaluate(&self.points, tick);
        }
        if self.points.is_empty() {
            return None;
        }
        let before = self.points.iter().rfind(|p| p.tick <= tick);
        let after = self.points.iter().find(|p| p.tick >= tick);
        match (before, after) {
            (Some(a), Some(b)) if a.tick != b.tick => {
                let f = (tick - a.tick) as f64 / (b.tick - a.tick) as f64;
                Some(a.value * (b.value / a.value).powf(f))
            }
            (Some(a), _) => Some(a.value),
            (None, Some(b)) => Some(b.value),
            (None, None) => None,
        }
    }

    fn put(&mut self, point: Point) {
        match self.points.binary_search_by_key(&point.tick, |p| p.tick) {
            Ok(i) => self.points[i] = point,
            Err(i) => self.points.insert(i, point),
        }
    }
}

fn mix_value_at(lane: MixAutomationLane, points: &[MixPoint], tick: i64) -> Option<f32> {
    if points.is_empty() {
        return None;
    }
    let before = points.iter().rfind(|p| p.tick <= tick);
    let after = points.iter().find(|p| p.tick >= tick);
    match (before, after) {
        (Some(a), Some(b)) if a.tick != b.tick => {
            let span = (b.tick - a.tick) as f32;
            let f = (tick - a.tick) as f32 / span;
            Some(match lane {
                MixAutomationLane::Filter => a.value * (b.value / a.value).powf(f),
                _ => a.value + (b.value - a.value) * f,
            })
        }
        (Some(a), _) => Some(a.value),
        (None, Some(b)) => Some(b.value),
        (None, None) => None,
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    if let Some(editor) = &s.automation.range {
        return editor.view(s, p, w, h);
    }
    if s.automation.rack {
        return super::macro_lanes::view(s, p, w, h);
    }
    let u = p.scale;
    let doc = s.song.doc();
    let state = &s.automation;
    // Keep recovery reachable even when the original device is unavailable.
    if let Some(pass) = &state.pass
        && let Some(error) = &pass.failure
    {
        return el()
            .key("automation-panel")
            .size(w, h)
            .fill(p.bg)
            .child(
                p.label(
                    format!(
                        "Pass stopped · {} points retained",
                        pass.written.points.len()
                    ),
                    16.,
                    700.,
                    p.accent,
                )
                .absolute(24. * u, 24. * u),
            )
            .child(p.label(error, 14., 550., p.dim).absolute(24. * u, 60. * u))
            .child(
                p.control("auto-retry", "Retry", 100., false, finish)
                    .disabled(s.lost)
                    .absolute(24. * u, 100. * u),
            )
            .child(
                p.control("auto-discard", "Discard pass", 120., false, cancel)
                    .absolute(136. * u, 100. * u),
            );
    }
    let track = doc.tracks().get(s.track);
    let (target, slots, name) = match track.filter(|_| state.mixer || !state.master) {
        Some(t) => (DeviceTarget::Track(t.id()), t.devices(), t.name()),
        None => (
            DeviceTarget::Master,
            doc.master().devices(),
            "Master output",
        ),
    };
    let name = if state.mixer {
        track.map_or("Mixer", |track| track.name())
    } else {
        name
    };
    let mut panel = el()
        .key("automation-panel")
        .size(w, h)
        .fill(p.bg)
        .child(
            el().size(254. * u, h - 24. * u)
                .fill(p.panel)
                .radius(7. * u)
                .absolute(12. * u, 12. * u),
        )
        .child(
            p.label(
                name.chars().take(24).collect::<String>(),
                15.,
                700.,
                p.accent,
            )
            .absolute(24. * u, 65. * u),
        );
    for button in surface_buttons(s, p) {
        panel = panel.child(button);
    }
    for (key, title, x, i) in [
        ("auto-prev-track", "‹ Track", 24., s.track.checked_sub(1)),
        ("auto-next-track", "Track ›", 142., Some(s.track + 1)),
    ] {
        let dest = i.filter(|&i| i < doc.tracks().len());
        panel = panel.child(
            p.control(key, title, 112., false, move |s| {
                if let Some(i) = dest.filter(|&i| i < s.song.doc().tracks().len()) {
                    s.select_track(i);
                    s.automation = State::default();
                }
            })
            .disabled(state.active() || dest.is_none())
            .absolute(x * u, h - 52. * u),
        );
    }
    let mut active = Vec::new();
    for t in doc.tracks() {
        if let Ok(data) = Lanes::read(t) {
            for lane in data.lanes {
                if let Parameter::Builtin { key, .. } = lane.parameter {
                    active.push((lane.device, key));
                }
            }
        }
    }
    let mut choices: Vec<(Control, String, bool, f64)> = Vec::new();
    if state.mixer {
        let Some(track) = track else {
            return panel.child(
                p.label(
                    "Add or select a track to edit mixer automation.",
                    15.,
                    600.,
                    p.dim,
                )
                .absolute(300. * u, 42. * u),
            );
        };
        let patch = match v2::Patch::read(track) {
            Ok(patch) => patch,
            Err(e) => {
                return panel.child(p.label(&e, 14., 600., p.dim).absolute(288. * u, 75. * u));
            }
        };
        for (lane, title, points, fallback) in [
            (MixAutomationLane::Volume, "Volume", &patch.volume, 0.),
            (MixAutomationLane::Pan, "Pan", &patch.pan, 0.),
            (
                MixAutomationLane::Filter,
                "Filter cutoff",
                &patch.cutoff,
                1000.,
            ),
        ] {
            let base = mix_value_at(lane, points, s.position.max(0)).unwrap_or(fallback);
            let marked = !points.is_empty();
            choices.push((
                Control::Mixer(MixerControl {
                    track: track.id(),
                    lane,
                }),
                format!(
                    "{}{}  ·  {} pts",
                    if marked { "• " } else { "" },
                    title,
                    points.len()
                ),
                marked,
                f64::from(base),
            ));
        }
    } else {
        for (i, slot) in slots.iter().enumerate() {
            let DeviceKind::Builtin(kind) = slot.kind() else {
                continue;
            };
            for desc in rizz_dsp::builtin_params(*kind)
                .iter()
                .filter(|d| !d.is_discrete() && d.key != "bpm")
            {
                let control = Control::Effect(EffectControl {
                    target,
                    device: slot.id(),
                    desc,
                });
                let marked = active
                    .iter()
                    .any(|(id, key)| *id == slot.id() && key == desc.key);
                let title = format!(
                    "{}{:02}  {} / {}",
                    if marked { "• " } else { "" },
                    i + 1,
                    kind.label(),
                    desc.name
                );
                choices.push((
                    control,
                    title,
                    marked,
                    f64::from(slot.params().get(desc.key).unwrap_or(desc.default)),
                ));
            }
        }
    }
    if choices.is_empty() {
        return panel.child(
            p.label(
                "Add a built-in effect in the FX rack to automate this channel.",
                15.,
                600.,
                p.dim,
            )
            .absolute(300. * u, 42. * u),
        );
    }
    let index = choices
        .iter()
        .position(|c| Some(c.0) == state.selected)
        .or_else(|| choices.iter().position(|c| c.2))
        .unwrap_or(0);
    let rows = ((h / u - 200.) / 34.).floor().max(1.) as usize;
    let offset = index / rows * rows;
    for (i, (control, title, _, _)) in choices.iter().enumerate().skip(offset).take(rows) {
        let control = *control;
        panel = panel.child(
            p.control(
                &format!("auto-param-{i}"),
                &title.chars().take(30).collect::<String>(),
                230.,
                index == i,
                move |s| {
                    s.automation.selected = Some(control);
                    s.automation.tick = None;
                    s.automation.drag = None;
                },
            )
            .disabled(state.active())
            .absolute(24. * u, (100. + (i - offset) as f32 * 34.) * u),
        );
    }
    if choices.len() > rows {
        for (key, title, x, i) in [
            ("auto-prev", "‹ Previous", 24., offset.checked_sub(rows)),
            ("auto-next", "Next ›", 142., Some(offset + rows)),
        ] {
            let next = i.and_then(|i| choices.get(i)).map(|c| c.0);
            panel = panel.child(
                p.control(key, title, 112., false, move |s| {
                    s.automation.selected = next;
                    s.automation.tick = None;
                    s.automation.drag = None;
                })
                .disabled(state.active() || next.is_none())
                .absolute(x * u, h - 92. * u),
            );
        }
    }
    let (control, title, _, base) = &choices[index];
    let c = *control;
    panel = panel.child(
        p.label(title, 16., 700., p.accent)
            .absolute(288. * u, 25. * u),
    );
    let mut lane = Curve {
        points: match c.points(s) {
            Ok(points) => points,
            Err(e) => {
                return panel.child(p.label(e, 14., 600., p.dim).absolute(288. * u, 75. * u));
            }
        },
        log_interpolation: matches!(
            c,
            Control::Mixer(MixerControl {
                lane: MixAutomationLane::Filter,
                ..
            })
        ),
    };
    let has_lane = !lane.points.is_empty();
    let span = (16 * PPQ) >> state.zoom;
    let start = state.start.min(i64::MAX - span);
    let graph = Graph {
        control: c,
        start,
        span,
        w: w - 400. * u,
        h: h - 254. * u,
        pad: 10. * u,
    };
    let drag = state
        .drag
        .as_ref()
        .filter(|d| d.control == c && Arc::ptr_eq(&d.doc, doc));
    let mut tick = state.tick;
    if let Some(d) = drag {
        lane.points.retain(|x| Some(*x) != d.old);
        lane.put(d.point);
        tick = Some(d.point.tick);
    }
    let selected = lane.points.iter().find(|p| Some(p.tick) == tick).copied();
    let hint = selected.map_or_else(
        || {
            format!(
                "{} points   ·   Click to add, drag to move",
                lane.points.len()
            )
        },
        |pt| format!("Tick {}    /    {}", pt.tick, c.value(pt.value)),
    );
    let hint = match &state.pass {
        Some(pass) if !pass.written.points.is_empty() => format!(
            "Recording  ·  {}  ·  tick {}",
            c.value(pass.value),
            s.position
        ),
        Some(_) if !s.playing => "Armed  ·  Start playback".into(),
        Some(_) => "Armed  ·  Drag Write value".into(),
        None => hint,
    };
    panel = panel.child(
        p.label(hint, 13., 600., p.dim)
            .absolute(w - 330. * u, 27. * u),
    );
    for (key, label, x, next) in [
        (
            "auto-back",
            "‹ Range",
            288.,
            start.saturating_sub(span).max(0),
        ),
        ("auto-forward", "Range ›", 384., start.saturating_add(span)),
    ] {
        panel = panel.child(
            p.control(key, label, 90., false, move |s| s.automation.start = next)
                .absolute(x * u, 62. * u),
        );
    }
    panel = panel.child(
        p.control("auto-locate", "At playhead", 110., false, |s| {
            s.automation.start = s.position.max(0) / PPQ * PPQ
        })
        .absolute(480. * u, 62. * u),
    );
    for (key, label, x, zoom) in [
        ("auto-out", "−", 596., state.zoom.saturating_sub(1)),
        ("auto-in", "+", 642., (state.zoom + 1).min(4)),
    ] {
        panel = panel.child(
            p.control(key, label, 40., false, move |s| s.automation.zoom = zoom)
                .absolute(x * u, 62. * u),
        );
    }
    if let Some(effect) = c.effect() {
        panel = panel.child(range::button(
            s,
            p,
            range::Owner::Fx(effect),
            selected,
            start,
            span,
            w,
        ));
    }
    let base = *base;
    panel = panel.child(
        p.control(
            "auto-capture",
            if has_lane {
                "+ At playhead"
            } else {
                "Create lane"
            },
            130.,
            false,
            move |s| {
                let tick = s.position.max(0);
                s.automation.start = tick / PPQ * PPQ;
                c.commit(
                    s,
                    None,
                    Some(Point {
                        tick,
                        value: base,
                        shape: Shape::Linear,
                    }),
                );
            },
        )
        .disabled(state.active())
        .absolute(w - 154. * u, 62. * u),
    );
    for i in 0..=4 {
        let y = graph.pad + (graph.h - 2. * graph.pad) * i as f32 / 4.;
        let value = c.denormalize(1. - i as f32 / 4.);
        panel = panel.child(
            p.label(c.value(value), 11., 550., p.dim)
                .absolute(284. * u, 120. * u + y),
        );
    }
    for i in 0..8 {
        let beat = (start + span * i / 8) as f64 / PPQ as f64 + 1.;
        panel = panel.child(p.label(format!("{beat:.2}"), 11., 550., p.dim).absolute(
            370. * u + graph.pad + (graph.w - 2. * graph.pad) * i as f32 / 8.,
            103. * u,
        ));
    }
    if let Some(pass) = &state.pass
        && let (Some(a), Some(b)) = (pass.written.points.first(), pass.written.points.last())
    {
        lane.points
            .retain(|pt| pt.tick < a.tick || pt.tick > b.tick);
        for pt in &pass.written.points {
            lane.put(*pt);
        }
    }
    panel = panel.child(
        graph
            .draw(p, lane, selected, base)
            .disabled(state.active())
            .absolute(370. * u, 126. * u),
    );
    let y = h - 104. * u;
    if let Some(effect) = c.effect() {
        panel = panel.child(
            p.control("auto-read", "Read", 72., !state.active(), finish)
                .absolute(288. * u, y),
        );
        for (key, label, x, mode) in [
            ("auto-touch", "Touch", 366., Mode::Touch),
            ("auto-latch", "Latch", 444., Mode::Latch),
            ("auto-write", "Write", 522., Mode::Write),
        ] {
            let snapshot = doc.clone();
            panel = panel.child(
                p.control(
                    key,
                    label,
                    72.,
                    state.pass.as_ref().is_some_and(|a| a.mode == mode),
                    move |s| {
                        if s.lost || s.automation.active() || !Arc::ptr_eq(&snapshot, s.song.doc())
                        {
                            return;
                        }
                        let Ok(mut written) = s.song.ctl.automation_lane(
                            effect.target,
                            effect.device,
                            effect.desc.key,
                        ) else {
                            return;
                        };
                        let Some(value) = written.at(s.position.max(0)) else {
                            return;
                        };
                        written.points.clear();
                        s.automation.selected = Some(c);
                        s.automation.tick = None;
                        s.automation.drag = None;
                        s.automation.pass = Some(Pass {
                            doc: snapshot.clone(),
                            control: effect,
                            mode,
                            written,
                            value,
                            touching: false,
                            played: false,
                            failure: None,
                        });
                        s.notice.clear();
                    },
                )
                .disabled(!has_lane || s.lost || state.active())
                .absolute(x * u, y),
            );
        }
        if let Some(pass) = &state.pass {
            let width = (w - 630. * u).max(80. * u);
            let fill = effect.desc.normalize(pass.value as f32) * width;
            return panel
                .child(
                    p.control("auto-discard", "Discard pass", 120., false, cancel)
                        .absolute(288. * u, h - 60. * u),
                )
                .child(
                    p.label("Read or stop to finish", 13., 550., p.dim)
                        .absolute(420. * u, h - 54. * u),
                )
                .child(
                    el().key("auto-value")
                        .size(width, 32. * u)
                        .fill(p.panel)
                        .radius(5. * u)
                        .child(
                            el().size(fill, 32. * u)
                                .fill(p.accent.alpha(0.35))
                                .absolute(0., 0.),
                        )
                        .child(
                            p.label(
                                format!("Write value   {}", c.value(pass.value)),
                                13.,
                                600.,
                                p.accent,
                            )
                            .absolute(8. * u, 7. * u),
                        )
                        .absolute(606. * u, y)
                        .on_drag(move |s: &mut Studio, d, tx| {
                            tx.instant();
                            if s.automation
                                .pass
                                .as_ref()
                                .is_some_and(|pass| pass.failure.is_some())
                            {
                                return;
                            }
                            if d.cancelled() {
                                cancel(s);
                                return;
                            }
                            let Some(pass) = &mut s.automation.pass else {
                                return;
                            };
                            if pass.control != effect || (d.phase != Phase::Down && !pass.touching)
                            {
                                return;
                            }
                            pass.value =
                                effect.desc.denormalize((d.x / width).clamp(0., 1.)).into();
                            pass.touching = true;
                            poll(s, tx);
                            if d.phase == Phase::Up
                                && let Some(pass) = &mut s.automation.pass
                                && pass.failure.is_none()
                            {
                                pass.touching = false;
                                if pass.mode == Mode::Touch && !pass.written.points.is_empty() {
                                    finish(s);
                                }
                            }
                        }),
                );
        }
    }
    panel = panel.child(
        p.label(
            if c.effect().is_some() {
                if has_lane {
                    "Arm a mode to record"
                } else {
                    "Create a point to arm"
                }
            } else {
                "Mixer automation is graphical; recording is effect-only"
            },
            13.,
            550.,
            p.dim,
        )
        .absolute(606. * u, y + 6. * u),
    );
    if let Some(pt) = selected {
        if c.supports_shapes() {
            for (key, label, x, shape) in [
                ("auto-step", "Step", 288., Shape::Step),
                ("auto-linear", "Linear", 376., Shape::Linear),
                ("auto-curve", "Curved", 464., Shape::Curved),
            ] {
                panel = panel.child(
                    p.control(key, label, 82., pt.shape == shape, move |s| {
                        c.commit(s, Some(pt), Some(Point { shape, ..pt }))
                    })
                    .absolute(x * u, h - 60. * u),
                );
            }
        } else {
            panel = panel.child(
                p.label("Linear mixer ramps", 13., 600., p.dim)
                    .absolute(288. * u, h - 54. * u),
            );
        }
        panel = panel.child(
            p.control("auto-delete", "Delete point", 110., false, move |s| {
                c.commit(s, Some(pt), None)
            })
            .absolute(w - 140. * u, h - 60. * u),
        );
        for (key, label, x, delta) in [
            ("auto-earlier", "−1 tick", 558., -1_i64),
            ("auto-later", "+1 tick", 640., 1),
        ] {
            let tick = pt.tick.saturating_add(delta).max(0);
            panel = panel.child(
                p.control(key, label, 76., false, move |s| {
                    c.commit(s, Some(pt), Some(Point { tick, ..pt }))
                })
                .absolute(x * u, h - 60. * u),
            );
        }
    } else {
        panel=panel.child(p.label("Select a point to edit its outgoing curve or delete it.   •   Marks an automated parameter.",13.,550.,p.dim).absolute(288.*u,h-54.*u));
    }
    panel
}

#[derive(Clone, Copy)]
struct Graph {
    control: Control,
    start: i64,
    span: i64,
    w: f32,
    h: f32,
    pad: f32,
}

impl Graph {
    fn xy(self, tick: i64, value: f64) -> [f32; 2] {
        [
            self.pad + (tick - self.start) as f32 / self.span as f32 * (self.w - 2. * self.pad),
            self.pad + (1. - self.control.normalize(value)) * (self.h - 2. * self.pad),
        ]
    }

    fn point(self, x: f32, y: f32, shape: Shape) -> Point {
        let frac = ((x - self.pad) / (self.w - 2. * self.pad)).clamp(0., 1.);
        Point {
            tick: self.start + (frac * self.span as f32).round() as i64,
            value: self
                .control
                .denormalize(1. - (y - self.pad) / (self.h - 2. * self.pad)),
            shape,
        }
    }

    fn draw(self, p: &Palette, lane: Curve, selected: Option<Point>, base: f64) -> El {
        let u = p.scale;
        let mut art = rune::Shape::new();
        for i in 0..=16 {
            let x = self.pad + (self.w - 2. * self.pad) * i as f32 / 16.;
            art = art.rect(
                [x, self.pad, 1., self.h - 2. * self.pad],
                p.dim.alpha(if i % 4 == 0 { 0.36 } else { 0.13 }),
            );
        }
        for i in 0..=4 {
            let y = self.pad + (self.h - 2. * self.pad) * i as f32 / 4.;
            art = art.rect([self.pad, y, self.w - 2. * self.pad, 1.], p.dim.alpha(0.24));
        }
        let path: Vec<_> = (0..=512)
            .map(|i| {
                let tick = self.start + self.span * i / 512;
                self.xy(tick, lane.at(tick).unwrap_or(base))
            })
            .collect();
        art = art.stroke(
            path,
            2. * u,
            if lane.points.is_empty() {
                p.dim
            } else {
                p.accent
            },
        );
        for pt in &lane.points {
            if !(self.start..=self.start + self.span).contains(&pt.tick) {
                continue;
            }
            let [x, y] = self.xy(pt.tick, pt.value);
            let r = if Some(*pt) == selected {
                8. * u
            } else {
                5. * u
            };
            art = art
                .rounded_rect([x - r, y - r, r * 2., r * 2.], r, p.accent)
                .rounded_rect([x - 2. * u, y - 2. * u, 4. * u, 4. * u], 2. * u, p.bg);
        }
        el().key("automation-graph")
            .size(self.w, self.h)
            .radius(6. * u)
            .fill(p.panel)
            .child(canvas(art.view_box(self.w, self.h)).size(self.w, self.h))
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                if s.automation.active() {
                    return;
                }
                if d.cancelled() {
                    s.automation.drag = None;
                    return;
                }
                if d.phase == Phase::Down {
                    let old = lane
                        .points
                        .iter()
                        .filter(|p| (self.start..=self.start + self.span).contains(&p.tick))
                        .filter_map(|p| {
                            let [x, y] = self.xy(p.tick, p.value);
                            let dist = (x - d.x).hypot(y - d.y);
                            (dist <= self.pad).then_some((dist, *p))
                        })
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, pt)| pt);
                    s.automation.drag = Some(Drag {
                        doc: s.song.doc().clone(),
                        control: self.control,
                        old,
                        point: old.unwrap_or_else(|| self.point(d.x, d.y, Shape::Linear)),
                        origin: [d.x, d.y],
                    });
                }
                let Some(mut drag) = s.automation.drag.take() else {
                    return;
                };
                if drag.control != self.control || !Arc::ptr_eq(&drag.doc, s.song.doc()) {
                    return;
                }
                let dx = d.x - drag.origin[0];
                let dy = d.y - drag.origin[1];
                drag.point = if let Some(pt) = drag.old {
                    let [x, y] = self.xy(pt.tick, pt.value);
                    let mut moved = self.point(x + dx, y + dy, pt.shape);
                    if dx.abs() < 2. * u {
                        moved.tick = pt.tick;
                    }
                    if dy.abs() < 2. * u {
                        moved.value = pt.value;
                    }
                    moved
                } else {
                    self.point(d.x, d.y, Shape::Linear)
                };
                if d.phase == Phase::Up {
                    if drag.old == Some(drag.point) {
                        s.automation.selected = Some(self.control);
                        s.automation.tick = Some(drag.point.tick);
                    } else {
                        self.control.commit(s, drag.old, Some(drag.point));
                    }
                } else {
                    s.automation.drag = Some(drag);
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{BuiltinKind, ProjectId, ProjectMeta};

    fn armed(mode: Mode) -> Pass {
        let device = DeviceId::new();
        let kind = BuiltinKind::Filter;
        let desc = rizz_core::params::find_param(rizz_dsp::builtin_params(kind), "freq_hz")
            .unwrap()
            .1;
        Pass {
            doc: Document::new(ProjectMeta::new(
                ProjectId::new(),
                "Test",
                "2026-01-01T00:00:00Z",
                "1",
            ))
            .into(),
            control: EffectControl {
                target: DeviceTarget::Master,
                device,
                desc,
            },
            mode,
            written: Lane {
                device,
                parameter: Parameter::Builtin {
                    kind,
                    key: desc.key.into(),
                },
                points: vec![],
            },
            value: 500.,
            touching: false,
            played: false,
            failure: None,
        }
    }

    fn element_rect(rt: &rune::Runtime<Studio>, key: &str) -> [f32; 4] {
        rt.elements()
            .iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is mounted"))
            .rect
    }

    fn graph_rect(rt: &rune::Runtime<Studio>) -> [f32; 4] {
        element_rect(rt, "automation-graph")
    }

    fn graph_pos(rect: [f32; 4], x_fraction: f32, normalized_value: f32) -> (f32, f32) {
        let pad = 10.;
        (
            rect[0] + pad + x_fraction * (rect[2] - 2. * pad),
            rect[1] + pad + (1. - normalized_value) * (rect[3] - 2. * pad),
        )
    }

    fn click_pos(rt: &mut rune::Runtime<Studio>, pos: (f32, f32)) {
        rt.pointer_down(pos.0, pos.1);
        rt.pointer_up(pos.0, pos.1);
        rt.frame(0.016);
    }

    fn settle_forge_print(rt: &mut rune::Runtime<Studio>) {
        for _ in 0..5_000 {
            rt.frame(0.016);
            if !rt.state.song.ctl.forge_edit_active() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!rt.state.song.ctl.forge_edit_active());
        assert!(
            rt.state.notice.contains("verified print ready"),
            "Forge print failed: {}",
            rt.state.notice
        );
        rt.state.notice.clear();
        rt.frame(0.016);
    }

    fn drag_pos(rt: &mut rune::Runtime<Studio>, from: (f32, f32), to: (f32, f32)) {
        rt.pointer_down(from.0, from.1);
        rt.pointer_move((from.0 + to.0) * 0.5, (from.1 + to.1) * 0.5);
        rt.frame(0.016);
        rt.pointer_move(to.0, to.1);
        rt.frame(0.016);
        rt.pointer_up(to.0, to.1);
        rt.frame(0.016);
    }

    fn mix_points(rt: &rune::Runtime<Studio>, lane: usize) -> Vec<rizz_engine::mix::Point> {
        let track = rt.state.song.doc().tracks()[0].as_ref();
        let patch = rizz_engine::mix::v2::Patch::read(track).unwrap();
        match lane {
            0 => patch.volume,
            1 => patch.pan,
            2 => patch.cutoff,
            _ => unreachable!(),
        }
    }

    #[test]
    fn filter_lane_interpolation_is_logarithmic_in_time() {
        let curve = Curve {
            points: vec![
                Point {
                    tick: 0,
                    value: 100.,
                    shape: Shape::Linear,
                },
                Point {
                    tick: 100,
                    value: 10_000.,
                    shape: Shape::Linear,
                },
            ],
            log_interpolation: true,
        };
        assert!((curve.at(50).unwrap() - 1000.).abs() < 1e-9);
        let mix_midpoint = mix_value_at(
            MixAutomationLane::Filter,
            &[
                MixPoint {
                    tick: 0,
                    value: 100.,
                },
                MixPoint {
                    tick: 100,
                    value: 10_000.,
                },
            ],
            50,
        );
        assert!((mix_midpoint.unwrap() - 1000.).abs() < 1e-4);
    }

    #[test]
    fn graphical_mixer_lanes_create_move_delete_undo_and_reopen() -> anyhow::Result<()> {
        use crate::{Controller, Score};
        use rune::{Env, Runtime};
        let folder = std::env::temp_dir().join(format!("mix-points-{}", ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let file = Controller::create(&folder.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        rt.state.notice.clear();
        rt.click("auto-mixer");
        rt.frame(0.016);
        let mut expected = Vec::new();
        for lane in 0..3 {
            rt.click(&format!("auto-param-{lane}"));
            rt.frame(0.016);
            assert!(rt.state.notice.is_empty(), "{}", rt.state.notice);
            let rect = graph_rect(&rt);
            let create = graph_pos(rect, 0.25 + lane as f32 * 0.05, 0.50);
            click_pos(&mut rt, create);
            assert!(rt.state.notice.is_empty(), "create: {}", rt.state.notice);
            let created = mix_points(&rt, lane);
            assert_eq!(created.len(), 1, "lane {lane} creates one point");
            let undo_before_move = rt.state.song.ctl.undo_stack().undo_len();

            let target = graph_pos(rect, 0.55 + lane as f32 * 0.04, 0.72);
            drag_pos(&mut rt, create, target);
            assert!(rt.state.notice.is_empty(), "move: {}", rt.state.notice);
            let moved = mix_points(&rt, lane);
            assert_eq!(moved.len(), 1, "lane {lane} move replaces the point");
            assert_ne!(created[0], moved[0], "lane {lane} move changes the point");
            assert!(moved[0].tick > created[0].tick);
            assert_eq!(
                rt.state.song.ctl.undo_stack().undo_len(),
                undo_before_move + 1,
                "one completed graphical move is one undo entry"
            );

            click_pos(&mut rt, target);
            rt.click("auto-delete");
            rt.frame(0.016);
            assert!(mix_points(&rt, lane).is_empty(), "lane {lane} deletes");
            assert!(rt.state.song.ctl.undo()?);
            assert_eq!(mix_points(&rt, lane), moved, "undo restores lane {lane}");
            expected.push(moved);
        }
        let copy = rt.state.song.ctl.save_copy()?;
        let reopened = Controller::open(copy, true)?;
        let patch = rizz_engine::mix::v2::Patch::read(reopened.project().tracks()[0].as_ref())
            .map_err(anyhow::Error::msg)?;
        assert_eq!(patch.volume, expected[0]);
        assert_eq!(patch.pan, expected[1]);
        assert_eq!(patch.cutoff, expected[2]);
        drop(rt);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    fn effect_points(
        rt: &rune::Runtime<Studio>,
        target: DeviceTarget,
        device: DeviceId,
        key: &str,
    ) -> Vec<Point> {
        rt.state
            .song
            .ctl
            .automation_lane(target, device, key)
            .unwrap()
            .points
    }

    #[test]
    fn graphical_effect_volume_pan_filter_curves_move_delete_undo_and_reopen() -> anyhow::Result<()>
    {
        use crate::{Controller, Score};
        use rune::{Env, Runtime};
        let folder = std::env::temp_dir().join(format!("effect-points-{}", ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let file = Controller::create(&folder.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        let target = DeviceTarget::Track(studio.song.doc().tracks()[0].id());
        let gain = studio
            .song
            .ctl
            .insert_builtin(target, 0, BuiltinKind::GainPan)?;
        let filter = studio
            .song
            .ctl
            .insert_builtin(target, 1, BuiltinKind::Filter)?;
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        rt.state.notice.clear();
        let mut expected = Vec::new();
        for (lane, choice, key, device) in [
            (0, 0, "gain_db", gain),
            (1, 1, "pan", gain),
            (2, 2, "freq_hz", filter),
        ] {
            rt.click(&format!("auto-param-{choice}"));
            rt.frame(0.016);
            let rect = graph_rect(&rt);
            let create = graph_pos(rect, 0.22 + lane as f32 * 0.04, 0.48);
            click_pos(&mut rt, create);
            let created = effect_points(&rt, target, device, key);
            assert_eq!(created.len(), 1, "{key} creates one point");

            rt.click("auto-curve");
            rt.frame(0.016);
            let curved = effect_points(&rt, target, device, key);
            assert_eq!(curved[0].shape, Shape::Curved, "{key} curve commits");

            let target_pos = graph_pos(rect, 0.56 + lane as f32 * 0.04, 0.70);
            let undo_before_move = rt.state.song.ctl.undo_stack().undo_len();
            drag_pos(&mut rt, create, target_pos);
            let moved = effect_points(&rt, target, device, key);
            assert_eq!(moved.len(), 1, "{key} move replaces the point");
            assert_eq!(moved[0].shape, Shape::Curved, "{key} move keeps the curve");
            assert_ne!(curved, moved, "{key} move changes the point");
            assert_eq!(
                rt.state.song.ctl.undo_stack().undo_len(),
                undo_before_move + 1,
                "{key} graphical move is one undo entry"
            );
            assert!(rt.state.song.ctl.undo()?);
            assert_eq!(effect_points(&rt, target, device, key), curved);
            assert!(rt.state.song.ctl.redo()?);
            assert_eq!(effect_points(&rt, target, device, key), moved);

            click_pos(&mut rt, target_pos);
            rt.click("auto-delete");
            rt.frame(0.016);
            assert!(
                effect_points(&rt, target, device, key).is_empty(),
                "{key} deletes"
            );
            assert!(rt.state.song.ctl.undo()?);
            assert_eq!(
                effect_points(&rt, target, device, key),
                moved,
                "undo restores {key}"
            );
            expected.push((device, key, moved));
        }
        let copy = rt.state.song.ctl.save_copy()?;
        let reopened = Controller::open(copy, true)?;
        for (device, key, points) in expected {
            assert_eq!(
                reopened.automation_lane(target, device, key)?.points,
                points,
                "{key} survives reopen"
            );
        }
        drop(rt);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    fn key(rt: &mut rune::Runtime<Studio>, key: rune::Key) {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    #[test]
    fn graphical_multi_point_selection_jitter_crossing_and_collision() -> anyhow::Result<()> {
        // WI-POINT-43 verification density: every other graphical test uses a
        // one-point lane. Real lanes hold many points, so this pins the
        // interaction semantics that only exist in a crowd — nearest-hit
        // selection, mouse-jitter noise suppression, neighbour crossing and
        // exact-tick collision — each through the pointer, on Windows.
        use crate::{Controller, Score};
        use rune::{Env, Runtime};
        let folder = std::env::temp_dir().join(format!("multi-points-{}", ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let file = Controller::create(&folder.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        rt.state.notice.clear();
        rt.click("auto-mixer");
        rt.frame(0.016);
        rt.click("auto-param-0");
        rt.frame(0.016);
        let rect = graph_rect(&rt);

        // Three volume points, spatially separated in both axes.
        let pos_a = graph_pos(rect, 0.20, 0.30);
        let pos_b = graph_pos(rect, 0.50, 0.55);
        let pos_c = graph_pos(rect, 0.80, 0.80);
        for pos in [pos_a, pos_b, pos_c] {
            click_pos(&mut rt, pos);
        }
        let created = mix_points(&rt, 0);
        assert_eq!(created.len(), 3, "three clicks create three points");
        assert!(created[0].tick < created[1].tick && created[1].tick < created[2].tick);
        let (a, b, c) = (created[0], created[1], created[2]);

        // Nearest-hit selection: a click closer to B than to any other point
        // selects B even though it is not pixel-exact on the point.
        let near_b = graph_pos(rect, 0.508, 0.565);
        click_pos(&mut rt, near_b);
        assert_eq!(
            rt.state.automation.tick,
            Some(b.tick),
            "nearest hit selects B, not a neighbour or a new point"
        );
        assert_eq!(
            mix_points(&rt, 0).len(),
            3,
            "a click inside an existing point's slop never creates"
        );

        // Mouse-jitter routing: a sub-threshold wobble on press-release is a
        // click-select, never a phantom move commit — noisy high-DPI Windows
        // mice must not spam the undo stack.
        let undo_before_jitter = rt.state.song.ctl.undo_stack().undo_len();
        drag_pos(&mut rt, pos_b, (pos_b.0 + 1.0, pos_b.1 - 1.0));
        assert_eq!(
            mix_points(&rt, 0),
            vec![a, b, c],
            "sub-threshold jitter leaves the lane untouched"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_jitter,
            "jitter is not an undo entry"
        );

        // Crossing: dragging A past C keeps the lane sorted and coherent as a
        // single undoable move.
        let undo_before_cross = rt.state.song.ctl.undo_stack().undo_len();
        let beyond_c = graph_pos(rect, 0.92, 0.30);
        drag_pos(&mut rt, pos_a, beyond_c);
        let crossed = mix_points(&rt, 0);
        assert_eq!(
            crossed.len(),
            3,
            "crossing never duplicates or drops points"
        );
        assert_eq!(crossed[0], b, "B keeps its identity and place");
        assert_eq!(crossed[1], c, "C keeps its identity and place");
        assert!(
            crossed[2].tick > c.tick,
            "the dragged point now follows C in sorted order"
        );
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_cross + 1,
            "a crossing move is one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(
            mix_points(&rt, 0),
            vec![a, b, c],
            "undo restores the crossing"
        );

        // Collision: landing exactly on a neighbour's tick replaces it rather
        // than stacking two points at one instant — pinned as the lane's
        // documented merge semantics, and exactly one undo entry.
        let undo_before_collide = rt.state.song.ctl.undo_stack().undo_len();
        drag_pos(&mut rt, pos_b, pos_c);
        let collided = mix_points(&rt, 0);
        assert_eq!(
            collided.len(),
            2,
            "an exact-tick landing replaces the occupant: {collided:?}"
        );
        assert_eq!(collided[0], a, "A is untouched by the collision");
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_collide + 1,
            "a collision move is one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(
            mix_points(&rt, 0),
            vec![a, b, c],
            "undo restores both the mover and the replaced point"
        );

        drop(rt);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    fn focused_key(rt: &rune::Runtime<Studio>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn replace_focused_text(rt: &mut rune::Runtime<Studio>, text: &str) {
        key(rt, rune::Key::Command('a'));
        rt.paste(text);
        rt.frame(0.016);
    }

    fn replace_field(rt: &mut rune::Runtime<Studio>, index: usize, text: &str) {
        let key = format!("range-field-{index}");
        rt.click(&key);
        assert_eq!(focused_key(rt).as_deref(), Some(key.as_str()));
        replace_focused_text(rt, text);
        assert_eq!(focused_key(rt).as_deref(), Some(key.as_str()));
    }

    #[test]
    fn graphical_range_fields_keyboard_clipboard_bounds_and_track_change() -> anyhow::Result<()> {
        use crate::{Controller, Score};
        use rune::{Env, Runtime};
        let folder = std::env::temp_dir().join(format!("range-points-{}", ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let file = Controller::create(&folder.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        let target = DeviceTarget::Track(studio.song.doc().tracks()[0].id());
        let gain = studio
            .song
            .ctl
            .insert_builtin(target, 0, BuiltinKind::GainPan)?;
        for (tick, value) in [(0, -6.), (240, 0.), (480, 6.)] {
            studio.song.ctl.edit_automation(
                target,
                gain,
                "gain_db",
                None,
                Some(Point {
                    tick,
                    value,
                    shape: Shape::Linear,
                }),
            )?;
        }
        studio.song.ctl.add_track("Second")?;
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        rt.state.notice.clear();
        let before = effect_points(&rt, target, gain, "gain_db");
        assert_eq!(before.len(), 3);

        rt.click("auto-range");
        assert_eq!(focused_key(&rt).as_deref(), Some("range-field-0"));
        for expected in ["range-field-1", "range-field-2", "range-field-3"] {
            key(&mut rt, rune::Key::Tab);
            assert_eq!(focused_key(&rt).as_deref(), Some(expected));
        }

        replace_field(&mut rt, 0, "0");
        replace_field(&mut rt, 1, "480");
        replace_field(&mut rt, 3, "25");
        let undo_before_value = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("range-value");
        assert!(
            rt.state.automation.range.is_some(),
            "an out-of-bounds value keeps the editor open for correction"
        );
        assert_eq!(focused_key(&rt).as_deref(), Some("range-field-3"));
        assert_eq!(effect_points(&rt, target, gain, "gain_db"), before);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_value,
            "a rejected value does not write history"
        );

        replace_field(&mut rt, 3, "24");
        rt.click("range-value");
        assert!(rt.state.automation.range.is_none());
        assert_eq!(focused_key(&rt).as_deref(), Some("auto-range"));
        let valued = effect_points(&rt, target, gain, "gain_db");
        assert_eq!(valued[0].value, 24.);
        assert_eq!(valued[1].value, 24.);
        assert_eq!(valued[2].value, 6.);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_value + 1,
            "setting a range value is one undoable edit"
        );

        rt.click("auto-range");
        replace_field(&mut rt, 0, "960");
        replace_field(&mut rt, 1, "0");
        let unchanged = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("range-duplicate");
        assert!(
            rt.state.automation.range.is_some(),
            "an out-of-order range keeps the editor open for correction"
        );
        assert_eq!(focused_key(&rt).as_deref(), Some("range-field-1"));
        assert_eq!(effect_points(&rt, target, gain, "gain_db"), valued);
        assert_eq!(rt.state.song.ctl.undo_stack().undo_len(), unchanged);

        replace_field(&mut rt, 0, "0");
        replace_field(&mut rt, 1, "480");
        replace_field(&mut rt, 2, "1440");
        key(&mut rt, rune::Key::Tab);
        assert_eq!(focused_key(&rt).as_deref(), Some("range-field-3"));
        key(&mut rt, rune::Key::Tab);
        assert_eq!(focused_key(&rt).as_deref(), Some("range-copy"));
        key(&mut rt, rune::Key::Enter);
        assert!(
            rt.state.automation.range.is_some(),
            "copy keeps the range editor open"
        );
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("range-copy"),
            "copying to the lane clipboard must not drop keyboard focus"
        );
        key(&mut rt, rune::Key::Tab);
        key(&mut rt, rune::Key::Tab);
        assert_eq!(focused_key(&rt).as_deref(), Some("range-paste"));
        key(&mut rt, rune::Key::Enter);
        assert!(rt.state.automation.range.is_none());
        assert_eq!(focused_key(&rt).as_deref(), Some("auto-range"));
        let pasted = effect_points(&rt, target, gain, "gain_db");
        assert_eq!(
            pasted.iter().map(|p| p.tick).collect::<Vec<_>>(),
            [0, 240, 480, 1440, 1680]
        );
        assert_eq!(pasted[3].value, 24.);
        assert_eq!(pasted[4].value, 24.);
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(effect_points(&rt, target, gain, "gain_db"), valued);

        rt.click("auto-range");
        assert!(rt.state.automation.range.is_some());
        key(&mut rt, rune::Key::Escape);
        assert!(rt.state.automation.range.is_none());
        assert_eq!(focused_key(&rt).as_deref(), Some("auto-range"));

        rt.click("auto-range");
        assert!(rt.state.automation.range.is_some());
        rt.state.select_track(1);
        rt.frame(0.016);
        assert!(
            rt.state.automation.range.is_none(),
            "changing tracks closes a range edit owned by the previous track"
        );
        drop(rt);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn graphical_forge_macro_points_curve_move_delete_undo_and_reopen() -> anyhow::Result<()> {
        use crate::{Controller, Score};
        use rizzdaw_rune::controller::forge::ForgeEditPoll;
        use rune::{Env, Runtime};
        use std::time::Duration;
        let folder = std::env::temp_dir().join(format!("forge-points-{}", ProjectId::new()));
        std::fs::create_dir(&folder)?;
        let file = Controller::create(&folder.join("Song.rizz"))?;
        let mut studio = Studio::new(Score::load(&file, true)?);
        let track = studio.song.doc().tracks()[0].id();
        let midi = folder.join("note.mid");
        std::fs::write(
            &midi,
            b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0",
        )?;
        studio.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut studio, rizz_dsp::forge::presets::ALL[0].name, 0);
        let mut applied = None;
        for _ in 0..5_000 {
            match studio.song.ctl.poll_forge_edit() {
                ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
                ForgeEditPoll::None => anyhow::bail!("missing Forge print"),
                ForgeEditPoll::Finished(result) => {
                    applied = Some(result.map(|done| done.track).map_err(anyhow::Error::msg)?);
                    break;
                }
            }
        }
        anyhow::ensure!(applied == Some(track), "Forge print timed out");
        studio.switch(Page::Automation);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.poll = Some(crate::poll);
        rt.frame(0.);
        rt.state.notice.clear();
        rt.click("auto-rack");
        rt.frame(0.016);
        rt.click("macro-lane-1");
        rt.frame(0.016);
        let rect = element_rect(&rt, "macro-lane-graph");
        let create = graph_pos(rect, 0.25, 0.45);
        click_pos(&mut rt, create);
        settle_forge_print(&mut rt);
        let lane = |rt: &rune::Runtime<Studio>| {
            rt.state.song.ctl.rack_macro_lane(track, 1).unwrap().points
        };
        let created = lane(&rt);
        assert_eq!(created.len(), 1, "Forge macro graph creates one point");

        rt.click("macro-curve");
        rt.frame(0.016);
        settle_forge_print(&mut rt);
        let curved = lane(&rt);
        assert_eq!(curved[0].shape, Shape::Curved);

        let target_pos = graph_pos(rect, 0.58, 0.72);
        let undo_before_move = rt.state.song.ctl.undo_stack().undo_len();
        drag_pos(&mut rt, create, target_pos);
        settle_forge_print(&mut rt);
        let moved = lane(&rt);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].shape, Shape::Curved);
        assert_ne!(curved, moved);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_move + 1,
            "one completed Forge macro move is one undo entry"
        );
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(lane(&rt), curved);
        assert!(rt.state.song.ctl.redo()?);
        assert_eq!(lane(&rt), moved);

        click_pos(&mut rt, target_pos);
        rt.click("macro-delete");
        rt.frame(0.016);
        settle_forge_print(&mut rt);
        assert!(lane(&rt).is_empty());
        assert!(rt.state.song.ctl.undo()?);
        assert_eq!(lane(&rt), moved);

        let undo_before_range = rt.state.song.ctl.undo_stack().undo_len();
        rt.click("auto-range");
        let first = moved[0].tick;
        replace_field(&mut rt, 0, &first.to_string());
        replace_field(&mut rt, 1, &(first + 1).to_string());
        replace_field(&mut rt, 2, &(first + 960).to_string());
        rt.click("range-copy");
        assert!(rt.state.automation.range.is_some());
        rt.click("range-paste");
        assert!(rt.state.automation.range.is_none());
        settle_forge_print(&mut rt);
        let duplicated = lane(&rt);
        assert_eq!(
            duplicated.len(),
            2,
            "range paste duplicates the Forge point"
        );
        assert_eq!(duplicated[0], moved[0]);
        assert_eq!(duplicated[1].tick, first + 960);
        assert_eq!(duplicated[1].value, moved[0].value);
        assert_eq!(duplicated[1].shape, moved[0].shape);
        assert_eq!(
            rt.state.song.ctl.undo_stack().undo_len(),
            undo_before_range + 1,
            "the verified Forge range reprint is one undo entry"
        );
        let copy = rt.state.song.ctl.save_copy()?;
        let reopened = Controller::open(copy, true)?;
        assert_eq!(
            reopened.rack_macro_lane(track, 1)?.points,
            duplicated,
            "Forge macro lane survives reopen"
        );
        drop(rt);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn ctrl_q_during_active_pass_defers_until_the_pass_ends() -> anyhow::Result<()> {
        use crate::{Controller, Score};
        use rune::{Env, Runtime};
        let path = std::env::temp_dir().join(format!("pass-quit-{}.rizz", ProjectId::new()));
        let file = Controller::create(&path)?;
        let studio = Studio::new(Score::load(&file, true)?);
        let mut rt = Runtime::new(studio, crate::view, (1280., 720.), Env::new(true, 1.));
        rt.frame(0.);
        let target = DeviceTarget::Master;
        let id = rt
            .state
            .song
            .ctl
            .insert_builtin(target, 0, BuiltinKind::Filter)?;
        rt.state.song.ctl.edit_automation(
            target,
            id,
            "freq_hz",
            None,
            Some(Point {
                tick: 0,
                value: 500.,
                shape: Shape::Linear,
            }),
        )?;
        // An active write pass carrying recorded points.
        let mut draft = armed(Mode::Write);
        draft.control.device = id;
        draft.written.device = id;
        draft.written.points = vec![Point {
            tick: 120,
            value: 600.,
            shape: Shape::Linear,
        }];
        rt.state.automation.pass = Some(draft);
        rt.frame(0.016);
        assert!(rt.state.automation.active());

        // Ctrl+Q while the pass is live: no quit, no prompt, the recorded
        // points are untouched and the notice says what to do first.
        let ev = rune::KeyEvent::from(rune::Key::Command('q'));
        rt.key(ev.clone());
        rt.update(|s, tx| {
            crate::studio_key(s, &ev, tx);
        });
        rt.key_up(ev);
        rt.frame(0.016);
        assert!(
            rt.state.automation.active(),
            "the pass survives the quit chord"
        );
        assert!(
            rt.state.prompt.is_none(),
            "no decision dialog while the pass is live"
        );
        assert!(!rt.state.allow_close, "the quit must not proceed");
        assert!(
            rt.state.notice.contains("automation pass"),
            "the notice names the blocker: {}",
            rt.state.notice
        );
        assert_eq!(
            rt.state.automation.pass.as_ref().unwrap().written.at(120),
            Some(600.),
            "recorded pass data is preserved"
        );

        // Discarding the pass lifts the guard: the same chord now reaches the
        // dirty-project decision dialog — the edit_automation history push
        // above keeps the project dirty, so work is still protected.
        cancel(&mut rt.state);
        rt.frame(0.016);
        assert!(!rt.state.automation.active());
        let ev = rune::KeyEvent::from(rune::Key::Command('q'));
        rt.key(ev.clone());
        rt.update(|s, tx| {
            crate::studio_key(s, &ev, tx);
        });
        rt.key_up(ev);
        rt.frame(0.016);
        assert!(
            matches!(rt.state.prompt, Some(crate::session::Transition::Quit)),
            "with the pass gone the chord reaches the quit prompt — notice: {}",
            rt.state.notice
        );
        drop(rt);
        std::fs::remove_file(file)?;
        Ok(())
    }

    #[test]
    fn failed_commit_can_be_retried_or_explicitly_discarded() -> anyhow::Result<()> {
        use crate::{Controller, Score};
        use rizz_engine::automation::MAX_POINTS;
        let path = std::env::temp_dir().join(format!("pass-{}.rizz", ProjectId::new()));
        let file = Controller::create(&path)?;
        let mut s = Studio::new(Score::load(&file, true)?);
        let target = DeviceTarget::Master;
        let id = s.song.ctl.insert_builtin(target, 0, BuiltinKind::Filter)?;
        let pt = Point {
            tick: 0,
            value: 500.,
            shape: Shape::Linear,
        };
        s.song
            .ctl
            .edit_automation(target, id, "freq_hz", None, Some(pt))?;
        let original = s.song.doc().clone();
        let mut draft = armed(Mode::Write);
        draft.doc = original.clone();
        draft.control.device = id;
        draft.written.device = id;
        draft.written.points = vec![Point {
            tick: 120,
            value: 600.,
            ..pt
        }];
        s.automation.pass = Some(draft);
        // A concurrent gesture temporarily prevents a history push.
        s.song.ctl.begin_gesture("busy");
        finish(&mut s);
        let held = s.automation.pass.as_ref().unwrap();
        assert!(held.failure.is_some());
        assert_eq!(held.written.at(120), Some(600.));
        assert!(Arc::ptr_eq(&original, s.song.doc()));
        s.song.ctl.end_gesture();
        finish(&mut s);
        assert!(!s.automation.active());
        assert_eq!(
            s.song.ctl.automation_lane(target, id, "freq_hz")?.at(120),
            Some(600.)
        );
        assert!(s.song.ctl.undo()?);
        assert!(Arc::ptr_eq(&original, s.song.doc()));

        let mut draft = armed(Mode::Write);
        draft.doc = original.clone();
        draft.control.device = id;
        draft.written.device = id;
        draft.written.points = (1..=MAX_POINTS)
            .map(|i| Point {
                tick: i as i64,
                ..pt
            })
            .collect();
        s.automation.pass = Some(draft);
        finish(&mut s);
        let held = s.automation.pass.as_ref().unwrap();
        assert!(
            held.failure
                .as_ref()
                .is_some_and(|e| e.contains("Lane full"))
        );
        assert_eq!(held.written.points.len(), MAX_POINTS);
        cancel(&mut s);
        assert!(!s.automation.active());
        assert!(Arc::ptr_eq(&original, s.song.doc()));
        drop(s);
        std::fs::remove_file(file)?;
        Ok(())
    }

    #[test]
    fn touch_ends_on_release_latch_holds_until_stop() -> Result<(), String> {
        for mode in [Mode::Touch, Mode::Latch] {
            let mut p = armed(mode);
            assert!(!p.advance(true, 10)?);
            assert!(p.written.points.is_empty());
            p.touching = true;
            assert!(!p.advance(true, 20)?);
            p.value = 600.;
            assert!(!p.advance(true, 20)?);
            p.touching = false;
            assert_eq!(p.advance(true, 30)?, mode == Mode::Touch);
            assert!(p.advance(false, 0)?);
            assert_eq!(
                p.written.points.len(),
                if mode == Mode::Latch { 2 } else { 1 }
            );
            assert_eq!(p.written.points[0].value, 600.);
            assert_eq!(p.written.points[0].tick, 20);
        }
        Ok(())
    }

    #[test]
    fn write_starts_on_play_and_stops_before_wrap() -> Result<(), String> {
        let mut p = armed(Mode::Write);
        assert!(!p.advance(false, 0)?);
        for tick in [240, 480, 720, 960] {
            assert!(!p.advance(true, tick)?);
        }
        assert!(p.advance(true, 120)?);
        assert_eq!(
            p.written.points.iter().map(|p| p.tick).collect::<Vec<_>>(),
            [240, 960]
        );
        Ok(())
    }
}
