//! Studio insert rack. Only interaction state lives here; the chain, parameter
//! values and bypass state are always read from the current history snapshot.

use std::sync::Arc;

use rizz_core::edit::DeviceTarget;
use rizz_core::params::{ParamDesc, ParamUnit};
use rizz_core::{BuiltinKind, DeviceId, DeviceKind, DeviceSlot, Document};
use rizzdaw_rune::design::{CAPTION, Direction, LABEL, NUMBER, SECTION, Tokens};
use rune::{El, Phase, el, text};

use super::{Studio, art::Style};

#[derive(Default)]
pub struct State {
    master: bool,
    device: Option<DeviceId>,
    page: usize,
    drag_start: Option<Arc<Document>>,
}

impl State {
    fn select(&mut self, device: Option<DeviceId>) {
        self.device = device;
        self.page = 0;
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
        "Drag to adjust   ·   Shift for fine control"
    };
    let height = h - 66.;
    panel
        .child(
            text(hint)
                .font(CAPTION)
                .color(if locked { t.warning } else { t.secondary })
                .absolute(w - LIBRARY, 20.),
        )
        .child(rack.chain(height).absolute(14., 54.))
        .child(
            rack.inspector(s, w - CHAIN - LIBRARY - 52., height)
                .absolute(CHAIN + 26., 54.),
        )
        .child(rack.library(height).absolute(w - LIBRARY - 14., 54.))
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

    fn inspector(&self, s: &Studio, w: f32, h: f32) -> El {
        let t = self.t;
        let mut panel = el().size(w, h).fill(t.panel).radius(t.panel_radius);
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
        panel = panel
            .child(
                text(kind.label())
                    .font(SECTION)
                    .color(if bypass { t.warning } else { t.text })
                    .absolute(15., 17.),
            )
            .child(
                button(
                    t,
                    "fx-bypass",
                    if bypass { "Bypassed" } else { "Bypass" },
                    90.,
                    bypass,
                    movable,
                    move |s| s.run(|c| c.set_builtin_enabled(target, device, bypass)),
                )
                .absolute(w - 312., 12.),
            )
            .child(
                button(t, "fx-remove", "Remove", 80., false, movable, move |s| {
                    s.run(|c| c.remove_builtin(target, device))
                })
                .absolute(w - 12. - 80., 12.),
            );
        for (key, name, x, dest) in [
            ("fx-up", "Up", w - 216., i.checked_sub(1)),
            ("fx-down", "Down", w - 157., Some(i + 1)),
        ] {
            let dest = dest.filter(|n| *n < self.slots.len());
            panel = panel.child(
                button(
                    t,
                    key,
                    name,
                    53.,
                    false,
                    movable && dest.is_some(),
                    move |s| {
                        if let Some(index) = dest {
                            s.fx.device = Some(device);
                            s.run(|c| c.move_builtin(target, device, index));
                        }
                    },
                )
                .absolute(x, 12.),
            );
        }
        let params = rizz_dsp::builtin_params(*kind);
        let rows = ((h - 108.) / 36.).floor().max(1.) as usize;
        let pages = params.len().div_ceil(rows);
        let page = if s.fx.device == Some(device) {
            s.fx.page.min(pages.saturating_sub(1))
        } else {
            0
        };
        let raw = s.song.ctl.extensions().params.get(&device);
        for (n, desc) in params.iter().skip(page * rows).take(rows).enumerate() {
            let unknown = raw.is_some_and(|v| v.contains_key(desc.key));
            panel = panel.child(
                self.parameter(slot, *desc, unknown, w - 28.)
                    .absolute(14., 56. + n as f32 * 36.),
            );
        }
        let caption = if pages > 1 {
            format!("Parameters    /    {} of {pages}", page + 1)
        } else {
            format!("{} parameters", params.len())
        };
        panel = panel.child(
            text(caption)
                .font(CAPTION)
                .color(t.secondary)
                .absolute(15., h - 35.),
        );
        if pages > 1 {
            for (key, name, x, p) in [
                (
                    "fx-params-prev",
                    "‹ Previous",
                    w - 190.,
                    page.checked_sub(1),
                ),
                ("fx-params-next", "Next ›", w - 98., Some(page + 1)),
            ] {
                let p = p.filter(|p| *p < pages);
                panel = panel.child(
                    button(t, key, name, 86., false, p.is_some(), move |s| {
                        s.fx.device = Some(device);
                        s.fx.page = p.unwrap_or(0);
                    })
                    .absolute(x, h - 43.),
                );
            }
        }
        panel
    }

    fn parameter(&self, slot: &DeviceSlot, desc: ParamDesc, unknown: bool, w: f32) -> El {
        let t = self.t;
        let target = self.target;
        let device = slot.id();
        let key = desc.key;
        let row = el()
            .size(w, 30.)
            .child(text(desc.name).font(LABEL).color(t.text).absolute(0., 7.));
        if unknown {
            return row.child(
                text("Unknown saved value   /   read only")
                    .font(CAPTION)
                    .color(t.warning)
                    .absolute(142., 7.),
            );
        }
        let value = desc.clamp(slot.params().get(key).unwrap_or(desc.default));
        let readout = display(desc, value);
        let width = w - 320.;
        let travel = width - 12.;
        let x = desc.normalize(value) * travel;
        let accent = if self.locked { t.secondary } else { t.accent };
        let mut slider = el()
            .key(format!("fx-param-{key}"))
            .size(width, 30.)
            .role("slider")
            .label(desc.name)
            .a11y_value(readout.clone())
            .range_value(value.into(), desc.min.into(), desc.max.into())
            .radius(t.control_radius)
            .fill(t.raised)
            .child(el().size(travel, 3.).fill(t.stroke).absolute(6., 13.5))
            .child(el().size(x, 3.).fill(accent).absolute(6., 13.5))
            .child(
                el().size(8., 16.)
                    .radius(3.)
                    .fill(accent)
                    .absolute(x + 2., 7.),
            );
        let set =
            move |s: &mut Studio, v: f32| s.run(|c| c.set_builtin_param(target, device, key, v));
        if !self.locked {
            slider = slider
                .focusable(true)
                .focus_ring(2., 1., t.text)
                .hover_fill(t.stroke)
                .on_step(move |s: &mut Studio, delta, _| {
                    let step = delta as f32;
                    let next = if desc.is_discrete() {
                        desc.clamp(value + step)
                    } else {
                        desc.denormalize(desc.normalize(value) + step / 100.)
                    };
                    set(s, next);
                })
                .on_step_limit(move |s: &mut Studio, end, _| {
                    set(s, if end { desc.max } else { desc.min })
                })
                .on_set_value(move |s: &mut Studio, v, _| {
                    if v.is_finite() {
                        set(s, desc.clamp(v as f32));
                    }
                })
                .on_drag(move |s: &mut Studio, d, tx| {
                    tx.instant();
                    if d.phase == Phase::Down {
                        d.data = value;
                        s.fx.drag_start = Some(s.song.doc().clone());
                        s.song.ctl.begin_gesture(format!("Adjust {}", desc.name));
                    }
                    if d.cancelled() {
                        if let Some(start) = s.fx.drag_start.take() {
                            s.run(|c| c.cancel_builtin_drag(&start, device, key));
                        }
                    } else if d.press_mods().shift {
                        let next = if d.dx == 0. {
                            d.data
                        } else {
                            desc.denormalize(desc.normalize(d.data) + d.dx / (travel * 10.))
                        };
                        set(s, next);
                    } else {
                        set(s, desc.denormalize((d.x - 6.) / travel));
                    }
                    if d.phase == Phase::Up {
                        s.fx.drag_start = None;
                        s.song.ctl.end_gesture();
                    }
                });
        }
        row.child(slider.disabled(self.locked).absolute(142., 0.))
            .child(
                text(readout)
                    .font(NUMBER)
                    .color(accent)
                    .absolute(w - 166., 7.),
            )
            .child(
                button(
                    t,
                    format!("fx-reset-{key}"),
                    "Reset",
                    56.,
                    false,
                    !self.locked,
                    move |s| set(s, desc.default),
                )
                .label(format!("Reset {}", desc.name))
                .absolute(w - 56., 0.),
            )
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
