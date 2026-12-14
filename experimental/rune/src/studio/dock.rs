//! Compact Arrange tools. The controller owns all mix and insert changes.
use super::{Page, Palette, Studio, Style};
use rizz_core::{BuiltinKind, DeviceKind, TrackId, edit::DeviceTarget};
use rizzdaw_rune::{
    controls::{Control, Input, Parameter},
    design::Direction,
};
use rune::{El, el};

#[derive(Clone, Copy, PartialEq)]
enum Modal {
    Help,
    Styles,
    Diagnostics,
}

#[derive(Default)]
pub struct State {
    open: bool,
    devices: bool,
    master: bool,
    slot: usize,
    modal: Option<Modal>,
}

impl State {
    pub fn open(&self) -> bool {
        self.open
    }
    pub fn modal(&self) -> bool {
        self.modal.is_some()
    }
    pub fn close_modal(&mut self) {
        self.modal = None;
    }
}

pub fn toggle(s: &mut Studio) {
    s.dock.open = s.page != Page::Arrange || !s.dock.open;
    s.switch(Page::Arrange);
}

pub fn help(s: &mut Studio) {
    s.dock.modal = Some(Modal::Help);
}
pub fn styles(s: &mut Studio) {
    s.dock.modal = Some(Modal::Styles);
}
pub fn diagnostics(s: &mut Studio) {
    if s.dock.modal == Some(Modal::Diagnostics) {
        s.dock.close_modal();
    } else {
        refresh(s);
        s.dock.modal = Some(Modal::Diagnostics);
    }
}

fn refresh(s: &mut Studio) {
    if !s.lost {
        s.frame = Some(s.song.ctl.telemetry());
    }
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let devices = s.dock.devices;
    let mut panel = el()
        .key("bottom-dock")
        .size(w, h)
        .fill(p.panel)
        .child(
            p.control("dock-mixer", "Mixer", 88., !devices, |s| {
                s.dock.devices = false
            })
            .absolute(12. * u, 8. * u),
        )
        .child(
            p.control("dock-devices", "Devices", 88., devices, |s| {
                s.dock.devices = true
            })
            .absolute(106. * u, 8. * u),
        )
        .child(
            p.control("dock-expand", "Full view", 90., false, move |s| {
                s.switch(if devices { Page::Devices } else { Page::Mixer })
            })
            .absolute(w - 180. * u, 8. * u),
        )
        .child(
            p.control("dock-close", "Close", 72., false, toggle)
                .absolute(w - 84. * u, 8. * u),
        );
    let tracks = s.song.doc().tracks();
    if let Some(track) = tracks.get(s.track) {
        for (key, label, x, dest) in [
            ("dock-prev", "‹", 216., s.track.checked_sub(1)),
            ("dock-next", "›", 254., Some(s.track + 1)),
        ] {
            if let Some(i) = dest.filter(|&i| i < tracks.len()) {
                panel = panel.child(
                    p.control(key, label, 32., false, move |s| {
                        s.select_track(i);
                        s.dock.master = false;
                        s.dock.slot = 0;
                        s.switch(Page::Arrange);
                    })
                    .label(format!("Select track {}", i + 1))
                    .absolute(x * u, 8. * u),
                );
            }
        }
        let name: String = track.name().chars().take(32).collect();
        panel = panel.child(
            p.label(format!("{:02}   {name}", s.track + 1), 14., 650., p.accent)
                .absolute(300. * u, 13. * u),
        );
    }
    if devices {
        rack(panel, s, p, w / u)
    } else {
        mixer(panel, s, p, w / u)
    }
}

fn mixer(mut panel: El, s: &Studio, p: &Palette, width: f32) -> El {
    let u = p.scale;
    let doc = s.song.doc();
    let tracks = doc.tracks();
    let count = (((width - 18.) / 176.).floor() as usize)
        .saturating_sub(1)
        .max(1);
    let start = (s.track / count) * count;
    let stride = (width - 18.) / (count + 1) as f32;
    for (i, t) in tracks.iter().enumerate().skip(start).take(count) {
        let id = t.id();
        let name: String = t.name().chars().take(12).collect();
        let mute = t.mute();
        let solo = t.solo();
        let strip = el()
            .size(170. * u, 151. * u)
            .fill(p.bg)
            .child(
                p.control(
                    &format!("dock-select-{i}"),
                    &format!("{:02}  {name}", i + 1),
                    158.,
                    i == s.track,
                    move |s| {
                        s.select_track(i);
                        s.dock.master = false;
                        s.dock.slot = 0;
                        s.switch(Page::Arrange);
                    },
                )
                .absolute(6. * u, 6. * u),
            )
            .child(
                stepper(p, Some(id), Parameter::Volume, t.volume_db().get())
                    .absolute(6. * u, 43. * u),
            )
            .child(stepper(p, Some(id), Parameter::Pan, t.pan()).absolute(6. * u, 80. * u))
            .child(
                p.control(&format!("dock-mute-{i}"), "Mute", 76., mute, move |s| {
                    s.run(|c| c.set_mute(id, !mute))
                })
                .checked(mute)
                .absolute(6. * u, 117. * u),
            )
            .child(
                p.control(&format!("dock-solo-{i}"), "Solo", 76., solo, move |s| {
                    s.run(|c| c.set_solo(id, !solo))
                })
                .checked(solo)
                .absolute(88. * u, 117. * u),
            );
        panel = panel.child(strip.absolute((12. + (i - start) as f32 * stride) * u, 44. * u));
    }
    let master = el()
        .size(170. * u, 151. * u)
        .fill(p.bg)
        .child(
            p.label("MASTER", 13., 700., p.accent)
                .absolute(10. * u, 12. * u),
        )
        .child(
            stepper(p, None, Parameter::Volume, doc.master().volume_db().get())
                .absolute(6. * u, 43. * u),
        )
        .child(
            p.label("Click value to reset", 12., 500., p.dim)
                .absolute(10. * u, 85. * u),
        )
        .child(
            p.control("dock-master-chain", "Master devices", 158., false, |s| {
                s.dock.master = true;
                s.dock.devices = true;
                s.dock.slot = 0;
            })
            .absolute(6. * u, 117. * u),
        );
    panel.child(master.absolute((12. + count as f32 * stride) * u, 44. * u))
}

fn stepper(p: &Palette, id: Option<TrackId>, param: Parameter, value: f32) -> El {
    let u = p.scale;
    let name = if param == Parameter::Pan {
        "Pan"
    } else {
        "Level"
    };
    let mut row = el().size(158. * u, 28. * u);
    let readout = Control::new(param, value).readout();
    for (key, label, x, width, input) in [
        ("decrease", "−", 0., 30., Input::Step(-1)),
        ("reset", readout.as_str(), 34., 90., Input::Reset),
        ("increase", "+", 128., 30., Input::Step(1)),
    ] {
        row = row.child(
            p.control(
                &format!("dock-{id:?}-{name}-{key}"),
                label,
                width,
                false,
                move |s| {
                    let mut control = Control::new(param, value);
                    control.input(input, |_| {});
                    let v = control.value();
                    s.run(|c| match id {
                        Some(id) if param == Parameter::Pan => c.set_pan(id, v),
                        Some(id) => c.set_volume(id, v),
                        None => c.set_master_volume(v),
                    });
                },
            )
            .label(format!("{key} {name}, {readout}"))
            .absolute(x * u, 0.),
        );
    }
    row
}

fn rack(mut panel: El, s: &Studio, p: &Palette, width: f32) -> El {
    let u = p.scale;
    let doc = s.song.doc();
    let track = doc.tracks().get(s.track);
    let (target, slots, locked) = match track.filter(|_| !s.dock.master) {
        Some(t) => (
            DeviceTarget::Track(t.id()),
            t.devices(),
            rizz_engine::freeze::is_frozen(t),
        ),
        None => (DeviceTarget::Master, doc.master().devices(), false),
    };
    let master = target == DeviceTarget::Master;
    let i = s.dock.slot.min(slots.len().saturating_sub(1));
    panel = panel
        .child(
            p.control("dock-track", "Track", 94., !master, |s| {
                s.dock.master = false;
                s.dock.slot = 0;
            })
            .disabled(track.is_none())
            .absolute(12. * u, 50. * u),
        )
        .child(
            p.control("dock-master", "Master", 94., master, |s| {
                s.dock.master = true;
                s.dock.slot = 0;
            })
            .absolute(112. * u, 50. * u),
        );
    if let Some(slot) = slots.get(i) {
        let id = slot.id();
        let enabled = slot.enabled();
        let name = match slot.kind() {
            DeviceKind::Builtin(kind) => kind.label(),
            DeviceKind::Clap { .. } => "External",
        };
        panel = panel
            .child(
                p.label(
                    format!("{} / {}   {name}", i + 1, slots.len()),
                    14.,
                    650.,
                    p.accent,
                )
                .absolute(14. * u, 93. * u),
            )
            .child(
                p.control("dock-before", "‹", 32., false, move |s| {
                    s.dock.slot = i.saturating_sub(1)
                })
                .disabled(i == 0)
                .absolute(216. * u, 50. * u),
            )
            .child(
                p.control("dock-after", "›", 32., false, move |s| {
                    s.dock.slot = i + 1
                })
                .disabled(i + 1 >= slots.len())
                .absolute(254. * u, 50. * u),
            );
        if matches!(slot.kind(), DeviceKind::Builtin(_)) && !locked {
            panel = panel
                .child(
                    p.control(
                        "dock-bypass",
                        if enabled { "Bypass" } else { "Bypassed" },
                        112.,
                        !enabled,
                        move |s| s.run(|c| c.set_builtin_enabled(target, id, !enabled)),
                    )
                    .absolute(12. * u, 129. * u),
                )
                .child(
                    p.control("dock-remove", "Remove", 100., false, move |s| {
                        s.run(|c| c.remove_builtin(target, id))
                    })
                    .absolute(130. * u, 129. * u),
                );
        } else {
            panel = panel.child(
                p.label("Read only", 12., 500., p.dim)
                    .absolute(14. * u, 134. * u),
            );
        }
    } else {
        panel = panel.child(
            p.label("No inserts", 14., 600., p.dim)
                .absolute(14. * u, 94. * u),
        );
    }
    if locked {
        return panel.child(
            p.label(
                "Frozen track   /   Thaw to edit the chain",
                14.,
                600.,
                p.dim,
            )
            .absolute(330. * u, 90. * u),
        );
    }
    let index = slots.len();
    let stride = (width - 320.) / 4.;
    for (n, kind) in BuiltinKind::ALL.into_iter().enumerate() {
        panel = panel.child(
            p.control(
                &format!("dock-add-{n}"),
                &format!("+  {}", kind.label()),
                stride - 6.,
                false,
                move |s| {
                    s.run(|c| c.insert_builtin(target, index, kind).map(drop));
                    s.dock.slot = index;
                },
            )
            .absolute(
                (310. + (n % 4) as f32 * stride) * u,
                (50. + (n / 4) as f32 * 37.) * u,
            ),
        );
    }
    panel
}

pub fn overlay(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let Some(mode) = s.dock.modal else {
        return el();
    };
    let u = p.scale;
    let title = match mode {
        Modal::Help => "Keyboard shortcuts",
        Modal::Styles => "Style gallery",
        Modal::Diagnostics => "Developer overlay   /   Engine telemetry",
    };
    let dialog = el()
        .key("dock-dialog")
        .role("dialog")
        .label(title)
        .modal(true, |s: &mut Studio| s.dock.close_modal())
        .size(880. * u, 476. * u)
        .fill(p.panel)
        .radius(8. * u)
        .border(1., p.dim)
        .child(
            p.label(title, 20., 700., p.accent)
                .absolute(24. * u, 19. * u),
        )
        .child(
            p.control("dock-dismiss", "Close   Esc", 104., false, |s| {
                s.dock.close_modal()
            })
            .absolute(752. * u, 18. * u),
        );
    let dialog = match mode {
        Modal::Help => shortcuts(dialog, p),
        Modal::Styles => gallery(dialog, s, p),
        Modal::Diagnostics => telemetry(dialog, s, p),
    };
    el().absolute(0., 0.)
        .size(w, h)
        .center()
        .fill(p.bg.alpha(0.72))
        .child(dialog)
}

fn shortcuts(mut dialog: El, p: &Palette) -> El {
    let u = p.scale;
    let rows = [
        ("Ctrl+K", "Search commands"),
        ("Ctrl+N / O", "New / open project"),
        ("Ctrl+S / Ctrl+Shift+S", "Save / save as"),
        ("Ctrl+I", "Import audio"),
        ("Space / Shift+Space", "Play / stop or pause"),
        ("Arrows / Enter", "Select / seek"),
        ("L / S", "Loop / split at playhead"),
        ("Ctrl+Z / Y", "Undo / redo"),
        ("Ctrl+C / X / V", "Copy / cut / paste"),
        ("Ctrl+A / D", "Select all / duplicate"),
        ("Ctrl+J", "Consolidate clips"),
        ("Delete", "Delete selection"),
        ("Ctrl+1 / 2 / 3", "Arrange / mixer / devices"),
        ("Ctrl+4 / Ctrl+E", "Edit / open selected source"),
        ("Ctrl+5 / 6", "Notes / drums"),
        ("Ctrl+7 / 8 / 9", "Browser / output / routing"),
        ("Alt+1 / 2 / 3", "Notes / drums / sampler"),
        ("Alt+4 / 5 / 6", "Record / routing / ideas"),
        ("Ctrl++ / Ctrl+−", "Zoom in / out"),
        ("Ctrl+0", "Fit song"),
        ("I", "Inspector"),
        ("Tab", "Bottom dock"),
        ("F12", "Developer overlay"),
        ("Esc", "Dismiss / return to Arrange"),
    ];
    for (i, (keys, action)) in rows.into_iter().enumerate() {
        let x = 24. + 426. * (i / 12) as f32;
        let y = 65. + 30. * (i % 12) as f32;
        dialog = dialog.child(
            el().size(406. * u, 28. * u)
                .fill(p.bg)
                .absolute(x * u, y * u)
                .child(p.label(keys, 13., 650., p.accent).absolute(10. * u, 5. * u))
                .child(p.label(action, 13., 550., p.dim).absolute(176. * u, 5. * u)),
        );
    }
    dialog.child(
        p.label(
            "Arrange shortcuts apply outside text fields. Use Ctrl+K to find additional actions.",
            12.,
            500.,
            p.dim,
        )
        .absolute(24. * u, 437. * u),
    )
}

fn gallery(mut dialog: El, s: &Studio, p: &Palette) -> El {
    let u = p.scale;
    for (i, (direction, style)) in Direction::ALL
        .into_iter()
        .zip([Style::Precision, Style::Instrument, Style::Minimal])
        .enumerate()
    {
        let t = direction.tokens();
        let selected = style == s.style;
        let mut card = el()
            .size(268. * u, 346. * u)
            .fill(t.background)
            .radius(t.panel_radius * u)
            .border(1., if selected { t.accent } else { t.stroke })
            .child(
                p.label(direction.name(), 17., 700., t.text)
                    .absolute(16. * u, 18. * u),
            )
            .child(
                p.label("001.1     /     120.0 BPM", 13., 600., t.secondary)
                    .absolute(16. * u, 48. * u),
            );
        for (j, color) in t.tracks.into_iter().enumerate() {
            card = card.child(
                el().size(236. * u, 29. * u)
                    .fill(t.raised)
                    .absolute(16. * u, (89. + j as f32 * 35.) * u)
                    .child(
                        el().size((155. - j as f32 * 32.) * u, 25. * u)
                            .fill(color)
                            .radius(t.control_radius * u)
                            .absolute((2. + j as f32 * 46.) * u, 2. * u),
                    ),
            );
        }
        for (j, (name, color)) in [("Ready", t.ok), ("Solo", t.warning), ("Mute", t.danger)]
            .into_iter()
            .enumerate()
        {
            card = card.child(
                el().size(74. * u, 30. * u)
                    .center()
                    .fill(t.panel)
                    .radius(t.control_radius * u)
                    .child(p.label(name, 13., 650., color))
                    .absolute((16. + 81. * j as f32) * u, 216. * u),
            );
        }
        let apply = t
            .interactive(
                el().key(format!("dock-style-{i}"))
                    .role("button")
                    .label(format!("Use {}", direction.name()))
                    .checked(selected)
                    .size(236. * u, 40. * u)
                    .center()
                    .radius(t.control_radius * u)
                    .fill(t.accent)
                    .child(p.label(
                        if selected {
                            "Current style"
                        } else {
                            "Apply style"
                        },
                        14.,
                        650.,
                        t.background,
                    )),
            )
            .on_press(move |s: &mut Studio| s.style = style);
        dialog = dialog.child(
            card.child(apply.absolute(16. * u, 288. * u))
                .absolute((24. + 282. * i as f32) * u, 66. * u),
        );
    }
    dialog.child(
        p.label(
            "Choose a style to apply it immediately to this session.",
            13.,
            500.,
            p.dim,
        )
        .absolute(24. * u, 435. * u),
    )
}

fn telemetry(mut dialog: El, s: &Studio, p: &Palette) -> El {
    let u = p.scale;
    let Some(frame) = s.frame.as_ref().filter(|_| !s.lost) else {
        return dialog.child(
            p.label(
                "Audio unavailable   /   Open Settings to retry",
                16.,
                600.,
                p.dim,
            )
            .absolute(24. * u, 90. * u),
        );
    };
    let a = frame.status;
    let driver = if frame.device_lost || a.fault_reset {
        "Offline"
    } else if frame.null_audio {
        "Null audio"
    } else {
        "Device"
    };
    let rows = [
        ("Driver", driver.to_owned()),
        ("Sample rate", format!("{} Hz", a.sample_rate)),
        ("Block size", format!("{} frames", a.block_size)),
        (
            "Transport",
            if a.playing { "Playing" } else { "Stopped" }.to_owned(),
        ),
        ("Position", format!("{} samples", a.position_samples)),
        ("Musical time", format!("{} ticks", frame.position_ticks)),
        (
            "Callback load · average",
            format!("{:.2}%", a.callback_load_pct_avg),
        ),
        (
            "Callback load · peak",
            format!("{:.2}%", a.callback_load_pct_max_recent),
        ),
        ("Xruns", a.xrun_count.to_string()),
        ("Missed plans", a.missed_plan_count.to_string()),
        ("Clipped samples", a.master_clip_count.to_string()),
        ("Offline inserts", s.song.ctl.offline_inserts().to_string()),
    ];
    for (i, (name, value)) in rows.into_iter().enumerate() {
        dialog = dialog.child(
            el().size(406. * u, 48. * u)
                .fill(p.bg)
                .absolute(
                    (24. + 426. * (i / 6) as f32) * u,
                    (70. + 55. * (i % 6) as f32) * u,
                )
                .child(p.label(name, 14., 550., p.dim).absolute(12. * u, 14. * u))
                .child(
                    p.label(value, 14., 650., p.accent)
                        .absolute(212. * u, 14. * u),
                ),
        );
    }
    dialog
        .child(
            p.label("Latest engine snapshot", 13., 500., p.dim)
                .absolute(24. * u, 425. * u),
        )
        .child(
            p.control("dock-refresh", "Refresh", 104., false, refresh)
                .absolute(752. * u, 420. * u),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn studio() -> anyhow::Result<Studio> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow.rizz.json");
        Ok(Studio::new(crate::Score::load(&path, true)?))
    }

    #[test]
    fn dock_edits_selected_track_and_preserves_undo() -> anyhow::Result<()> {
        let mut s = studio()?;
        toggle(&mut s);
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| view(s, &Palette::new(s.style, 1100., 620., 1.), 1100., 205.),
            (1100., 205.),
            Env::new(true, 1.),
        );
        let muted = rt.state.song.doc().tracks()[1].mute();
        rt.click("dock-select-1");
        rt.click("dock-mute-1");
        assert_ne!(rt.state.song.doc().tracks()[1].mute(), muted);
        rt.click("dock-devices");
        rt.click("dock-add-1");
        rt.click("dock-bypass");
        assert!(!rt.state.song.doc().tracks()[1].devices()[0].enabled());
        rt.state.run(|c| c.undo().map(drop));
        assert!(rt.state.song.doc().tracks()[1].devices()[0].enabled());
        rt.click("dock-close");
        assert!(!rt.state.dock.open());
        Ok(())
    }

    #[test]
    fn modals_do_not_edit_the_session() -> anyhow::Result<()> {
        let mut s = studio()?;
        let before = s.song.doc().clone();
        styles(&mut s);
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| {
                overlay(s, &Palette::new(s.style, 1100., 620., 1.), 1100., 620.)
            },
            (1100., 620.),
            Env::new(true, 1.),
        );
        rt.click("dock-style-2");
        assert!(rt.state.style == Style::Minimal);
        rt.click("dock-dismiss");
        assert!(!rt.state.dock.modal());
        diagnostics(&mut rt.state);
        assert!(rt.state.frame.as_ref().is_some_and(|f| f.null_audio));
        diagnostics(&mut rt.state);
        assert!(!rt.state.dock.modal());
        assert!(std::sync::Arc::ptr_eq(&before, rt.state.song.doc()));
        Ok(())
    }
}
