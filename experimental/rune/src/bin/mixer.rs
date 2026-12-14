//! Standalone Rune mixer. All project edits and audio access go through Controller.
#![forbid(unsafe_code)]

use std::{collections::HashMap, env, path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use rizz_core::{PPQ, Track, TrackId, engine_api::MeterFrame, time::TICKS_PER_BAR};
use rizzdaw_rune::{
    controller::{Controller, Telemetry},
    design::{CAPTION, CONTROL_H, Direction, HAIRLINE, LABEL, NUMBER, SECTION, TITLE, Tokens},
};
use rune::{AppSpec, Color, Cx, El, Key, KeyEvent, Phase, ScrollSpec, Tx, col, el, row, text};

const SIZE: (f32, f32) = (1200.0, 768.0);
const MIN_DB: f32 = -60.0;
const MAX_DB: f32 = 6.0;

fn main() -> Result<()> {
    let path = env::var_os("RIZZ_PROJECT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../examples/night-market/Night Market.rizz.json")
        });
    let null = env::var("RIZZ_AUDIO").as_deref() != Ok("1");
    let ctl = Controller::open(&path, null)
        .with_context(|| format!("Cannot open {} for mixing", path.display()))?;
    for warning in ctl.warnings() {
        eprintln!("{warning}");
    }
    AppSpec {
        min_size: Some((920.0, 440.0)),
        poll: Some(poll),
        on_key: Some(shortcut),
        ..AppSpec::without_init("RizzDAW · Mixer", SIZE, view)
    }
    .with_state(Mixer::new(ctl))
    .run();
    Ok(())
}

struct Mixer {
    ctl: Controller,
    frame: Telemetry,
    meters: HashMap<Option<TrackId>, Meter>,
    last_poll: Option<f64>,
    message: Option<(String, bool)>,
}

impl Mixer {
    fn new(mut ctl: Controller) -> Self {
        Self {
            frame: ctl.telemetry(),
            ctl,
            meters: HashMap::new(),
            last_poll: None,
            message: None,
        }
    }

    fn report(&mut self, result: Result<()>) {
        self.message = result.err().map(|err| (format!("{err:#}"), true));
    }

    fn transport(&mut self) {
        let result = if self.frame.status.playing {
            self.ctl.stop()
        } else {
            self.ctl.play()
        };
        self.report(result);
    }

    fn history(&mut self, redo: bool) {
        if self.ctl.undo_stack().in_gesture() {
            return;
        }
        let result = if redo {
            self.ctl.redo()
        } else {
            self.ctl.undo()
        };
        self.report(result.map(|_| ()));
    }

    fn save_copy(&mut self) {
        self.message = Some(match self.ctl.save_copy() {
            Ok(path) => (format!("Saved {}", path.display()), false),
            Err(err) => (format!("Save failed: {err:#}"), true),
        });
    }
}

fn shortcut(s: &mut Mixer, event: &KeyEvent, _: &mut Tx) -> bool {
    match &event.key {
        Key::Text(k) if k == " " && !event.mods.cmd => s.transport(),
        Key::Command('z') => s.history(event.mods.shift),
        Key::Command('y') => s.history(true),
        _ => return false,
    }
    true
}

fn poll(s: &mut Mixer, now: f64, tx: &mut Tx) -> bool {
    // Rune can poll again at the same frame time after input.
    if s.last_poll == Some(now) {
        return false;
    }
    let dt = (now - s.last_poll.replace(now).unwrap_or(now)).max(0.0) as f32;
    s.frame = s.ctl.telemetry();
    let active = s.frame.status.playing && !s.frame.device_lost && !s.frame.status.fault_reset;
    let decay = 10.0_f32.powf(-dt); // 20 dB/s, in linear amplitude
    let mut moving = active;
    for (id, frame) in s
        .frame
        .tracks
        .iter()
        .map(|(&id, m)| (Some(id), m))
        .chain(s.frame.master.iter().map(|m| (None, m)))
    {
        let meter = s.meters.entry(id).or_default();
        meter.update(active.then_some(frame), decay);
        moving |= meter.peak.iter().any(|&p| p > 0.001);
    }
    tx.wake_after(if moving {
        Duration::ZERO
    } else {
        Duration::from_millis(150)
    });
    true
}

#[derive(Clone, Copy, Default)]
struct Meter {
    peak: [f32; 2],
    rms: [f32; 2],
    held: f32,
}

impl Meter {
    fn update(&mut self, frame: Option<&MeterFrame>, decay: f32) {
        // Controller retains the last frame even after stop. Decay towards silence then.
        let input = frame.map_or([0.0; 2], |m| [m.peak_l, m.peak_r]);
        self.rms = frame.map_or([0.0; 2], |m| [m.rms_l, m.rms_r]);
        for (peak, new) in self.peak.iter_mut().zip(input) {
            *peak = (*peak * decay).max(new);
            self.held = self.held.max(new);
        }
    }
}

fn meter_view(s: &Mixer, id: Option<TrackId>, name: &str, width: f32, t: Tokens) -> El {
    let meter = s.meters.get(&id).copied().unwrap_or_default();
    let bars = col().gap(4.0).children((0..2).map(|i| {
        let length = |v: f32| width * ((20.0 * v.log10() - MIN_DB) / -MIN_DB).clamp(0.0, 1.0);
        let color = if meter.peak[i] >= 1.0 {
            t.danger
        } else if meter.peak[i] >= std::f32::consts::FRAC_1_SQRT_2 {
            t.warning
        } else {
            t.ok
        };
        el().size(width, 7.0)
            .radius(2.0)
            .fill(t.background)
            .child(
                el().absolute(0.0, 0.0)
                    .size(length(meter.peak[i]), 7.0)
                    .fill(color.alpha(0.46)),
            )
            .child(
                el().absolute(0.0, 0.0)
                    .size(length(meter.rms[i]), 7.0)
                    .fill(color),
            )
    }));
    let readout = if meter.held > 0.0 {
        format!("{:.1}", 20.0 * meter.held.log10())
    } else {
        "—".into()
    };
    let ink = if meter.held >= 1.0 {
        t.danger
    } else {
        t.secondary
    };
    let key = id.map_or_else(|| "master".to_owned(), |track| track.to_string());
    let clear = t.interactive(
        el().key(format!("peak-{key}"))
            .role("button")
            .label(format!("Clear {name} held peak: {readout} dBFS"))
            .size(68.0, CONTROL_H)
            .center()
            .fill(t.background)
            .radius(t.control_radius)
            .border(
                HAIRLINE,
                if meter.held >= 1.0 {
                    t.danger
                } else {
                    t.stroke
                },
            )
            .child(text(readout).font(NUMBER).color(ink))
            .on_press(move |s: &mut Mixer| s.meters.entry(id).or_default().held = 0.0),
    );
    row().gap(12.0).center_y().child(bars).child(clear)
}

#[derive(Clone, Copy)]
enum Param {
    Volume,
    Pan,
}

impl Param {
    fn value(self, track: &Track) -> f32 {
        match self {
            Self::Volume => track.volume_db().get(),
            Self::Pan => track.pan(),
        }
    }

    fn set(self, s: &mut Mixer, id: TrackId, value: f32) {
        if s.ctl
            .project()
            .track(id)
            .is_some_and(|track| self.value(track) == value)
        {
            return;
        }
        let result = match self {
            Self::Volume => s.ctl.set_volume(id, value),
            Self::Pan => s.ctl.set_pan(id, value),
        };
        s.report(result);
    }

    fn slider(self, track: &Track, width: f32, color: Color, t: Tokens) -> El {
        let id = track.id();
        let value = self.value(track);
        let (label, lo, hi, step, readout) = match self {
            Self::Volume => ("volume", MIN_DB, MAX_DB, 0.5, format!("{value:+.1} dB")),
            Self::Pan => (
                "pan",
                -1.0,
                1.0,
                0.01,
                match value {
                    0.0 => "C".into(),
                    v => format!("{} {:.0}", if v < 0.0 { "L" } else { "R" }, v.abs() * 100.0),
                },
            ),
        };
        let rail = width - 20.0;
        let x = |v: f32| 10.0 + rail * (v.clamp(lo, hi) - lo) / (hi - lo);
        let start = x(match self {
            Self::Volume => lo,
            Self::Pan => 0.0,
        });
        let thumb = x(value);
        let slider = t.interactive(
            el().key(format!("{label}-{id}"))
                .role("slider")
                .label(format!("{} {label}", track.name()))
                .a11y_value(readout.clone())
                .range_value(value.clamp(lo, hi) as f64, lo as f64, hi as f64)
                .range_step(step as f64)
                .size(width, CONTROL_H)
                .fill(t.raised)
                .radius(t.control_radius)
                .border(HAIRLINE, t.raised)
                .child(
                    el().absolute(10.0, 14.0)
                        .size(rail, 4.0)
                        .radius(2.0)
                        .fill(t.stroke),
                )
                .child(
                    el().absolute(start.min(thumb), 14.0)
                        .size((start - thumb).abs(), 4.0)
                        .fill(color),
                )
                .child(
                    el().absolute(x(0.0), 9.0)
                        .size(HAIRLINE, 14.0)
                        .fill(t.secondary),
                )
                .child(
                    el().absolute(thumb - 4.0, 7.0)
                        .size(8.0, 18.0)
                        .radius(3.0)
                        .fill(t.text),
                )
                .on_step(move |s: &mut Mixer, delta, _| {
                    if let Some(track) = s.ctl.project().track(id) {
                        let next = self.value(track).max(lo) + step * delta as f32;
                        self.set(s, id, next.clamp(lo, hi));
                    }
                })
                .on_set_value(move |s: &mut Mixer, v, _| self.set(s, id, (v as f32).clamp(lo, hi)))
                .control_click_presses()
                .on_drag(move |s: &mut Mixer, d, _| {
                    if d.phase == Phase::Down {
                        d.data = value;
                        s.ctl.begin_gesture(format!("Track {label}"));
                    }
                    let next = if d.cancelled() {
                        d.data
                    } else if d.press_mods().ctrl || d.clicks == 2 {
                        0.0
                    } else {
                        let pos = ((d.x - 10.0) / (d.w - 20.0).max(1.0)).clamp(0.0, 1.0);
                        (((lo + pos * (hi - lo)) / step).round() * step).clamp(lo, hi)
                    };
                    self.set(s, id, next);
                    if d.phase == Phase::Up {
                        s.ctl.end_gesture();
                    }
                }),
        );
        row().center_y().gap(8.0).child(slider).child(
            text(readout)
                .w(match self {
                    Self::Volume => 76.0,
                    Self::Pan => 44.0,
                })
                .font(NUMBER)
                .color(t.text),
        )
    }
}

fn button(
    t: Tokens,
    title: &'static str,
    enabled: bool,
    primary: bool,
    action: impl Fn(&mut Mixer) + 'static,
) -> El {
    let bg = if primary { t.accent } else { t.raised };
    let ink = if primary {
        t.background
    } else if enabled {
        t.text
    } else {
        t.secondary
    };
    let b = el()
        .key(title)
        .role("button")
        .label(title)
        .px(16.0)
        .h(CONTROL_H)
        .center()
        .fill(bg)
        .radius(t.control_radius)
        .border(HAIRLINE, bg)
        .child(text(title).font(LABEL).color(ink));
    if enabled {
        t.interactive(b.on_press(move |s: &mut Mixer| action(s)))
    } else {
        b.disabled(true).opacity(0.55)
    }
}

fn header(s: &Mixer, t: Tokens) -> El {
    let doc = s.ctl.project();
    let history = s.ctl.undo_stack();
    let ticks = s.frame.position_ticks.max(0);
    let position = format!(
        "{:03}.{}.{:03}",
        ticks / TICKS_PER_BAR + 1,
        ticks % TICKS_PER_BAR / PPQ + 1,
        ticks % PPQ
    );
    let playing = s.frame.status.playing;
    row()
        .w_full()
        .h(60.0)
        .center_y()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(format!("MIXER   /   {} TRACKS", doc.tracks().len()))
                        .font(CAPTION)
                        .color(t.accent),
                )
                .child(
                    text(doc.meta().title.clone())
                        .w_full()
                        .truncate()
                        .font(TITLE)
                        .color(t.text),
                ),
        )
        .child(
            text(format!("{:.1} BPM", doc.tempo().get()))
                .font(NUMBER)
                .color(t.secondary),
        )
        .child(
            text(position)
                .key("position")
                .font(NUMBER)
                .color(if playing { t.accent } else { t.text }),
        )
        .child(button(
            t,
            if playing { "Stop" } else { "Play" },
            true,
            true,
            Mixer::transport,
        ))
        .child(button(t, "Undo", history.can_undo(), false, |s| {
            s.history(false)
        }))
        .child(button(t, "Redo", history.can_redo(), false, |s| {
            s.history(true)
        }))
        .child(button(
            t,
            "Save copy",
            history.is_dirty(),
            false,
            Mixer::save_copy,
        ))
}

fn footer(s: &Mixer, t: Tokens) -> El {
    let status = s.frame.status;
    let (output, ink) = if status.fault_reset || s.frame.device_lost {
        ("Audio unavailable · reopen", t.danger)
    } else if s.frame.null_audio {
        ("Null audio device", t.warning)
    } else {
        ("Hardware output", t.ok)
    };
    let (message, color) = if let Some((msg, error)) = &s.message {
        (msg.as_str(), if *error { t.danger } else { t.ok })
    } else if !s.ctl.warnings().is_empty() {
        ("Project warnings · see console", t.warning)
    } else {
        ("Ctrl+click to reset  ·  Click peak to clear", t.secondary)
    };
    let load = status.callback_load_pct_avg;
    let load_ink = if load > 90.0 {
        t.danger
    } else if load > 70.0 {
        t.warning
    } else {
        t.secondary
    };
    row()
        .w_full()
        .h(24.0)
        .center_y()
        .gap(16.0)
        .child(text(output).font(LABEL).color(ink))
        .child(
            text(format!(
                "{} Hz / {} frames",
                status.sample_rate, status.block_size
            ))
            .font(NUMBER)
            .color(t.secondary),
        )
        .child(text(format!("CPU {load:.1}%")).font(NUMBER).color(load_ink))
        .child(
            text(format!("{} xruns", status.xrun_count))
                .font(NUMBER)
                .color(if status.xrun_count > 0 {
                    t.warning
                } else {
                    t.secondary
                }),
        )
        .child(
            text(message.to_owned())
                .grow(1.0)
                .truncate()
                .font(CAPTION)
                .color(color),
        )
}

fn view(s: &Mixer, cx: &mut Cx<Mixer>) -> El {
    let t = Direction::Precision.tokens();
    let doc = s.ctl.project();
    // Reserve the channel name, readouts and gutters before sizing the rails.
    let available = (cx.window_width() - 500.0).max(420.0);
    let volume = available * 0.38;
    let pan = available * 0.22;
    let meter = available * 0.40;
    let line = || row().w_full().px(16.0).center_y().gap(16.0);
    let heading = |label: &'static str| text(label).font(CAPTION).color(t.secondary);
    let columns = line()
        .h(20.0)
        .child(heading("Channel").grow(1.0))
        .child(heading("Volume   /   −60 to +6 dB").w(volume + 84.0))
        .child(heading("Pan   /   L – R").w(pan + 52.0))
        .child(heading("Stereo   /   RMS + peak").w(meter - 4.0))
        .child(heading("Hold dBFS").w(68.0));
    let mut list = col()
        .key("channels")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(4.0);
    if doc.tracks().is_empty() {
        list = list.child(
            text("This project has no tracks.")
                .font(SECTION)
                .color(t.secondary),
        );
    }
    for (i, track) in doc.tracks().iter().enumerate() {
        let rgb = track.color();
        let color = Color::srgb(u32::from_be_bytes([0, rgb.r, rgb.g, rgb.b]));
        let state = match (track.mute(), track.solo()) {
            (true, true) => "Muted · Solo",
            (true, false) => "Muted",
            (false, true) => "Solo",
            _ => "",
        };
        let channel = row()
            .grow(1.0)
            .min_w(0.0)
            .gap(10.0)
            .center_y()
            .child(el().size(4.0, 30.0).radius(2.0).fill(color))
            .child(
                text(format!("{:02}", i + 1))
                    .font(NUMBER)
                    .color(t.secondary),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(
                        text(track.name().to_owned())
                            .w_full()
                            .truncate()
                            .font(LABEL)
                            .color(t.text),
                    )
                    .children(
                        (!state.is_empty()).then(|| text(state).font(CAPTION).color(t.warning)),
                    ),
            );
        list = list.child(
            line()
                .key(format!("track-{}", track.id()))
                .h(52.0)
                .min_h(52.0)
                .fill(t.panel)
                .radius(t.panel_radius)
                .child(channel)
                .child(Param::Volume.slider(track, volume, color, t))
                .child(Param::Pan.slider(track, pan, color, t))
                .child(meter_view(s, Some(track.id()), track.name(), meter, t)),
        );
    }
    let clips = s.frame.status.master_clip_count;
    let master = line()
        .key("master")
        .h(62.0)
        .fill(t.raised)
        .radius(t.panel_radius)
        .child(text("Master").grow(1.0).font(SECTION).color(t.accent))
        .child(
            text(format!("{:+.1} dB", doc.master().volume_db().get()))
                .font(NUMBER)
                .color(t.text),
        )
        .child(
            text(format!("{clips} clipped samples"))
                .font(NUMBER)
                .color(if clips > 0 { t.danger } else { t.secondary }),
        )
        .child(meter_view(s, None, "master", meter, t));
    col()
        .w_full()
        .h_full()
        .padding(t.inset)
        .gap(12.0)
        .fill(t.background)
        .child(header(s, t))
        .child(columns)
        .child(list)
        .child(master)
        .child(footer(s, t))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn drag_on_real_track_is_one_undoable_mix_edit() -> Result<()> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        let ctl = Controller::open(path, true)?;
        let before = ctl.project().clone();
        let track = &before.tracks()[0];
        let mut rt = Runtime::new(Mixer::new(ctl), view, SIZE, Env::new(true, 1.0));
        rt.frame(0.0);
        let (x, y) = rt
            .find(&format!("pan-{}", track.id()))
            .expect("first pan slider");
        rt.pointer_down(x, y);
        rt.pointer_move(x - 30.0, y);
        rt.frame(0.016);
        rt.pointer_move(x + 120.0, y);
        rt.pointer_up(x + 120.0, y);
        rt.frame(0.016);
        assert_eq!(rt.state.ctl.project().tracks()[0].pan(), 1.0);
        assert!(rt.state.ctl.undo()?);
        assert!(std::sync::Arc::ptr_eq(rt.state.ctl.project(), &before));
        Ok(())
    }
}
