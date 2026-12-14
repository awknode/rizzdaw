//! Studio's channel bank. Only transient gestures and meter ballistics live here.
use super::{Studio, Style};
use rizz_core::{Track, TrackId};
use rizzdaw_rune::{
    controller::Telemetry,
    controls::{Control, Input, Meter, Parameter},
    design::{CAPTION, Direction, HAIRLINE, LABEL, NUMBER, SECTION, Tokens},
};
use rune::{Color, El, LineCap, Phase, Shape, Tx, canvas, el, row, text};
use std::{cell::RefCell, collections::HashMap, time::Instant};

#[derive(Default)]
pub struct State {
    drag: Option<(Target, Control)>,
    meters: RefCell<Meters>,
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

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Pan(TrackId),
    Volume(Option<TrackId>),
}

impl Target {
    fn control(self, s: &Studio) -> Option<Control> {
        let doc = s.song.doc();
        Some(match self {
            Self::Pan(id) => Control::new(Parameter::Pan, doc.track(id)?.pan()),
            Self::Volume(id) => Control::new(
                Parameter::Volume,
                match id {
                    Some(id) => doc.track(id)?.volume_db().get(),
                    None => doc.master().volume_db().get(),
                },
            ),
        })
    }

    // Paint from the already resolved track rather than scanning the document
    // twice per strip on every meter update.
    fn display<'a>(self, s: &'a Studio, current: &'a Control) -> &'a Control {
        match &s.mix.drag {
            Some((target, c)) if *target == self => c,
            _ => current,
        }
    }

    fn apply(self, s: &mut Studio, v: f32) {
        s.run(|c| match self {
            Self::Pan(id) => c.set_pan(id, v),
            Self::Volume(Some(id)) => c.set_volume(id, v),
            Self::Volume(None) => c.set_master_volume(v),
        });
    }

    fn adjust(self, s: &mut Studio, input: Input) {
        if s.mix.drag.is_none()
            && let Some(mut c) = self.control(s)
        {
            c.input(input, |_| {});
            self.apply(s, c.value());
        }
    }

    fn bind(self, face: El, key: String, label: String, control: &Control, t: Tokens) -> El {
        let (now, lo, hi) = control.accessible_range();
        face.key(key)
            .role("slider")
            .label(label)
            .range_value(now, lo, hi)
            .range_step(if matches!(self, Self::Pan(_)) {
                0.01
            } else {
                0.5
            })
            .a11y_value(control.readout())
            .help(
                "Drag vertically. Shift for fine adjustment. Double-click or Ctrl-click to reset.",
            )
            .focusable(true)
            .focus_ring(2., 1., t.text)
            .radius(t.control_radius)
            .border(HAIRLINE, t.panel)
            .hover_border(t.accent)
            .instant_changes()
            .on_step(move |s: &mut Studio, n, _| self.adjust(s, Input::Step(n)))
            .on_step_limit(move |s: &mut Studio, upper, _| self.adjust(s, Input::Limit(upper)))
            .on_set_value(move |s: &mut Studio, v, _| self.adjust(s, Input::Set(v)))
            .on_key_preview(move |s: &mut Studio, e, _| {
                use rune::Key;
                if e.mods.cmd || e.mods.alt || e.mods.ctrl || e.mods.logo {
                    return false;
                }
                let steps = match e.key {
                    Key::Home => {
                        self.adjust(s, Input::Reset);
                        return true;
                    }
                    Key::Up | Key::Right => 1,
                    Key::Down | Key::Left => -1,
                    Key::PageUp => 10,
                    Key::PageDown => -10,
                    _ => return false,
                };
                self.adjust(
                    s,
                    Input::Key {
                        steps,
                        fine: e.mods.shift,
                    },
                );
                true
            })
            .control_click_presses()
            .touch_drag_axis(false)
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                if d.cancelled() {
                    s.mix.drag = None;
                    return;
                }
                if d.phase == Phase::Down {
                    s.mix.drag = self.control(s).map(|mut c| {
                        let mods = d.press_mods();
                        let input = if mods.ctrl || mods.cmd || d.clicks == 2 {
                            Input::Reset
                        } else {
                            Input::Down { travel: d.h - 24. }
                        };
                        c.input(input, |_| {});
                        (self, c)
                    });
                    return;
                }
                let Some((target, c)) = &mut s.mix.drag else {
                    return;
                };
                if *target != self {
                    return;
                }
                let released = d.phase == Phase::Up;
                c.input(
                    Input::Drag {
                        dy: d.dy,
                        fine: tx.mods().shift,
                        released,
                    },
                    |_| {},
                );
                if released {
                    // One edit on release. Cancellation never pushes a compensating
                    // edit, so the user's existing redo branch survives.
                    let v = c.value();
                    s.mix.drag = None;
                    self.apply(s, v);
                }
            })
    }
}

fn pan(s: &Studio, track: &Track, w: f32, t: Tokens) -> El {
    let id = track.id();
    let target = Target::Pan(id);
    let current = Control::new(Parameter::Pan, track.pan());
    let c = target.display(s, &current);
    let point = |v: f32, r: f32| {
        let a = v * std::f32::consts::PI * 0.75;
        [19. + a.sin() * r, 19. - a.cos() * r]
    };
    let arc = |a: f32, b: f32| {
        (0..=24)
            .map(|i| point(a + (b - a) * i as f32 / 24., 15.))
            .collect::<Vec<_>>()
    };
    let mut dial = Shape::new().stroke(arc(-1., 1.), 3., t.stroke);
    if c.value() != 0. {
        dial = dial.stroke(arc(0., c.value()), 3., t.accent);
    }
    let dial = dial.line(
        point(c.value(), 4.),
        point(c.value(), 12.),
        3.,
        LineCap::Round,
        t.text,
    );
    let face = row()
        .size(w, 44.)
        .center()
        .gap(6.)
        .child(canvas(dial).size(38., 38.))
        .child(text(c.readout()).font(NUMBER).color(t.text));
    target.bind(
        face,
        format!("mix-pan-{id}"),
        format!("{} pan", track.name()),
        c,
        t,
    )
}

fn level_y(db: f32, height: f32) -> f32 {
    12. + (1. - Control::new(Parameter::Volume, db.min(6.)).position()) * (height - 24.)
}

fn fader(c: &Control, w: f32, h: f32, t: Tokens) -> El {
    let x = w - 21.;
    let y = level_y(c.value(), h);
    let mut rail = el()
        .size(w, h)
        .child(
            el().absolute(x - 3., 12.)
                .size(6., h - 24.)
                .radius(3.)
                .fill(t.background),
        )
        .child(
            el().absolute(x - 1., y)
                .size(2., h - 12. - y)
                .fill(t.accent),
        );
    for db in [6, 0, -6, -12, -24, -48] {
        let y = level_y(db as f32, h);
        let ink = if db == 0 { t.accent } else { t.secondary };
        rail = rail
            .child(
                text(db.to_string())
                    .font(CAPTION)
                    .color(ink)
                    .absolute(x - 48., y - 8.),
            )
            .child(el().absolute(x - 25., y).size(14., 1.).fill(if db == 0 {
                ink
            } else {
                t.stroke
            }));
    }
    rail.child(
        el().absolute(x - 15., y - 10.)
            .size(30., 20.)
            .radius(4.)
            .fill(t.text)
            .center()
            .child(el().size(24., 2.).fill(t.background)),
    )
}

fn bars(m: Meter, h: f32, t: Tokens) -> El {
    let mut bars = el().size(20., h);
    let bottom = level_y(-60., h);
    for side in 0..2 {
        let x = side as f32 * 11.;
        let peak = m.peak_db[side];
        let color = if peak >= 0. {
            t.danger
        } else if peak >= -3. {
            t.warning
        } else {
            t.ok
        };
        let bar = |db: f32, color| {
            let y = level_y(db, h);
            el().absolute(x, y)
                .size(9., (bottom - y).max(0.))
                .fill(color)
        };
        bars = bars
            .child(bar(6., t.background))
            .child(bar(peak, color.alpha(0.48)))
            .child(bar(m.rms_db[side], color));
        if m.hold_db[side] > -60. {
            bars = bars.child(
                el().absolute(x, level_y(m.hold_db[side], h))
                    .size(9., 2.)
                    .fill(t.text),
            );
        }
    }
    bars.instant_changes()
}

fn switches(track: &Track, w: f32, t: Tokens) -> El {
    let id = track.id();
    let button = |label: &str, active: bool, color: Color| {
        let face = el()
            .key(format!("mix-{}-{id}", label.to_ascii_lowercase()))
            .size((w - 6.) / 2., 30.)
            .center()
            .role("button")
            .checked(active)
            .label(format!("{label} {}", track.name()))
            .radius(t.control_radius)
            .fill(if active { color } else { t.raised })
            .border(HAIRLINE, if active { color } else { t.stroke })
            .child(text(label.to_owned()).font(LABEL).color(if active {
                t.background
            } else {
                t.text
            }));
        t.interactive(face).press_on_return()
    };
    let (mute, solo) = (track.mute(), track.solo());
    row()
        .gap(6.)
        .child(
            button("Mute", mute, t.danger)
                .on_press(move |s: &mut Studio| s.run(|c| c.set_mute(id, !mute))),
        )
        .child(
            button("Solo", solo, t.warning)
                .on_press(move |s: &mut Studio| s.run(|c| c.set_solo(id, !solo))),
        )
}

fn strip(s: &Studio, channel: Option<(usize, &Track)>, w: f32, h: f32, t: Tokens) -> El {
    let id = channel.map(|(_, track)| track.id());
    let key = id.map_or_else(|| "master".to_owned(), |id| id.to_string());
    let name = channel.map_or("Master", |(_, track)| track.name());
    let selected = channel.is_some_and(|(i, _)| s.track == i);
    let color = channel.map_or(t.accent, |(_, track)| {
        let rgb = track.color();
        Color::srgb_u8(rgb.r, rgb.g, rgb.b)
    });
    let inner = w - 18.;
    let mut body = el()
        .key(format!("mix-strip-{key}"))
        .role("group")
        .label(name.to_owned())
        .size(w, h)
        .min_w(w)
        .fill(t.panel)
        .radius(t.panel_radius)
        .border(HAIRLINE, if selected { t.accent } else { t.stroke })
        .child(
            el().absolute(10., 3.)
                .size(w - 20., 3.)
                .radius(1.5)
                .fill(color),
        );
    if let Some((i, track)) = channel {
        let header = row()
            .key(format!("mix-select-{key}"))
            .role("button")
            .label(format!("Select {name}"))
            .checked(selected)
            .size(inner, 32.)
            .center_y()
            .px(4.)
            .gap(6.)
            .radius(t.control_radius)
            .border(HAIRLINE, t.panel)
            .hover_fill(t.raised)
            .child(
                text(format!("{:02}", i + 1))
                    .font(NUMBER)
                    .color(t.secondary),
            )
            .child(
                text(name.to_owned())
                    .font(LABEL)
                    .w(inner - 36.)
                    .truncate_fade()
                    .color(if selected { t.accent } else { t.text }),
            );
        body = body
            .child(
                t.interactive(header)
                    .press_on_return()
                    .on_press(move |s: &mut Studio| s.select_track(i))
                    .absolute(9., 10.),
            )
            .child(switches(track, inner, t).absolute(9., 48.))
            .child(pan(s, track, inner, t).absolute(9., 84.));
    } else {
        let clips = s.frame.as_ref().map_or(0, |f| f.status.master_clip_count);
        let detail = if s.lost {
            "Offline"
        } else if s.null {
            "Null audio"
        } else {
            "Device"
        };
        body = body
            .child(
                text("Master")
                    .font(SECTION)
                    .color(t.accent)
                    .absolute(15., 16.),
            )
            .child(
                text(format!("Stereo  /  {detail}"))
                    .font(CAPTION)
                    .color(t.text)
                    .absolute(15., 54.),
            )
            .child(
                text("Clipped samples")
                    .font(CAPTION)
                    .color(t.secondary)
                    .absolute(15., 86.),
            )
            .child(
                text(clips.to_string())
                    .font(NUMBER)
                    .color(if clips > 0 { t.danger } else { t.text })
                    .absolute(15., 106.),
            );
    }
    let target = Target::Volume(id);
    let db = channel.map_or_else(
        || s.song.doc().master().volume_db(),
        |(_, track)| track.volume_db(),
    );
    let current = Control::new(Parameter::Volume, db.get());
    let c = target.display(s, &current);
    let travel = h - 211.;
    let rail = target.bind(
        fader(c, inner - 28., travel, t),
        format!("mix-volume-{key}"),
        format!("{name} volume"),
        c,
        t,
    );
    let meter = s
        .mix
        .meters
        .borrow()
        .buses
        .get(&id)
        .copied()
        .unwrap_or_default();
    let peak = meter.hold_db[0].max(meter.hold_db[1]);
    let value = if meter.clipped {
        "CLIP".to_owned()
    } else if peak > -60. {
        format!("{peak:+.1}")
    } else {
        "—".to_owned()
    };
    let clear = el()
        .key(format!("mix-peak-{key}"))
        .role("button")
        .label(format!("Clear {name} peak: {value} dBFS"))
        .size(inner, 28.)
        .center()
        .radius(t.control_radius)
        .border(HAIRLINE, if meter.clipped { t.danger } else { t.stroke })
        .fill(t.background)
        .child(
            text(format!("PK  {value}"))
                .font(NUMBER)
                .color(if meter.clipped { t.danger } else { t.secondary }),
        );
    body.child(rail.absolute(9., 136.))
        .child(bars(meter, travel, t).absolute(w - 31., 136.))
        .child(
            el().absolute(9., h - 68.)
                .size(inner, 22.)
                .center()
                .child(text(c.readout()).font(NUMBER).color(t.text)),
        )
        .child(
            t.interactive(clear)
                .press_on_return()
                .on_press(move |s: &mut Studio| {
                    s.mix.meters.get_mut().buses.remove(&id);
                })
                .absolute(9., h - 38.),
        )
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
    let master_w = 168.;
    let bank_w = w - master_w - 2. * t.inset - 12.;
    let strip_h = h - 56. - t.inset;
    let width = ((bank_w + 8.) / tracks.len().max(1) as f32 - 8.).clamp(130., 192.);
    let mut bank = row().gap(8.).h(strip_h);
    for (i, track) in tracks.iter().enumerate() {
        bank = bank.child(strip(s, Some((i, track)), width, strip_h, t));
    }
    let hint = "Drag up or down   ·   Shift for fine control   ·   Double-click to reset   ·   Shift + wheel to scroll";
    let mut panel = el()
        .key("mix-panel")
        .role("group")
        .label("Mixer")
        .size(w, h)
        .fill(t.background)
        .child(
            text(format!("Mixer   /   {} tracks", tracks.len()))
                .font(SECTION)
                .color(t.text)
                .absolute(t.inset, 17.),
        )
        .child(
            text(hint)
                .font(CAPTION)
                .color(t.secondary)
                .absolute(t.inset + 198., 20.),
        )
        .child(
            row()
                .key("mix-bank")
                .size(bank_w, strip_h)
                .scroll_x()
                .child(bank)
                .absolute(t.inset, 56.),
        )
        .child(strip(s, None, master_w, strip_h, t).absolute(w - t.inset - master_w, 56.));
    for (dir, key, label) in [(-1, "mix-prev", "Previous"), (1, "mix-next", "Next")] {
        let button = el()
            .key(key)
            .role("button")
            .label(format!("{label} track"))
            .size(80., 30.)
            .radius(t.control_radius)
            .border(HAIRLINE, t.stroke)
            .fill(t.raised)
            .center()
            .child(text(label).font(LABEL).color(t.text));
        let i = s.track.saturating_add_signed(dir);
        let button = if i < tracks.len() && i != s.track {
            t.interactive(button)
                .press_on_return()
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.select_track(i);
                    tx.scroll_into_view(format!("mix-strip-{}", s.song.doc().tracks()[i].id()));
                })
        } else {
            button.disabled(true)
        };
        panel =
            panel.child(button.absolute(w - t.inset - if dir < 0 { master_w } else { 80. }, 13.));
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::engine_api::{MeterFrame, MeterTarget};
    use rune::{Env, Key, KeyEvent, Runtime};
    use std::{path::Path, sync::Arc};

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
        assert!(rt.state.mix.drag.is_some());
        rt.key(KeyEvent::from(Key::Escape));
        rt.pointer_up(x, y - 24.);
        rt.frame(0.016);
        assert!(rt.state.mix.drag.is_none());
        assert!(Arc::ptr_eq(rt.state.song.doc(), &before));
        assert!(rt.state.song.ctl.redo()?);
        Ok(())
    }
}
