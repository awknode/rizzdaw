//! Studio command search. Keep text focus in the field while browsing results.
use super::{Page, Palette, Studio, session};
use rune::{El, Key, TextEdit, TextStyle, Tx, el, text_input};

#[derive(Default)]
pub struct State {
    open: bool,
    query: TextEdit,
    selected: usize,
    wheel: f32,
}

pub fn open(s: &mut Studio) {
    if s.prompt.is_none() {
        s.menus.close();
        s.commands = State {
            open: true,
            ..Default::default()
        };
    }
}

impl State {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    fn results(&self) -> Vec<usize> {
        let query = self.query.text.to_ascii_lowercase();
        COMMANDS
            .iter()
            .enumerate()
            .filter_map(|(i, &(name, keys, _))| {
                let text = format!("{name} {keys}").to_ascii_lowercase();
                query
                    .split_whitespace()
                    .all(|word| text.contains(word))
                    .then_some(i)
            })
            .collect()
    }

    fn step(&mut self, delta: isize) {
        let last = self.results().len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }
}

#[derive(Clone, Copy)]
enum Action {
    Show(Page),
    Edit(&'static str),
    Run(fn(&mut Studio, &mut Tx)),
}
use Action::{Edit, Run, Show};

const COMMANDS: &[(&str, &str, Action)] = &[
    ("Play / stop", "Space", Run(|s, _| s.play_stop())),
    ("Play / pause", "Shift+Space", Run(|s, _| s.toggle())),
    ("Return to start", "Home", Run(|s, _| s.seek(0))),
    ("Undo", "Ctrl+Z", Run(|s, _| s.run(|c| c.undo().map(drop)))),
    (
        "Redo",
        "Ctrl+Y / Ctrl+Shift+Z",
        Run(|s, _| s.run(|c| c.redo().map(drop))),
    ),
    ("Save project", "Ctrl+S", Run(|s, tx| s.save_current(tx))),
    ("Collect project and media…", "", Run(super::collect::start)),
    (
        "Save as…",
        "Ctrl+Shift+S",
        Run(|s, tx| session::save_dialog(s, tx, false)),
    ),
    (
        "New project…",
        "Ctrl+N",
        Run(|s, tx| session::save_dialog(s, tx, true)),
    ),
    ("Open project…", "Ctrl+O", Run(session::open)),
    (
        "Import audio WAV / FLAC / MP3…",
        "Ctrl+I",
        Run(session::import_dialog),
    ),
    ("Export WAV / output", "Ctrl+8", Show(Page::Output)),
    ("Arrange", "Ctrl+1", Show(Page::Arrange)),
    ("Mixer", "Ctrl+2", Show(Page::Mixer)),
    ("Devices / effects", "Ctrl+3", Show(Page::Devices)),
    ("Edit clips", "Ctrl+4", Show(Page::Edit)),
    (
        "Edit selected clip",
        "Ctrl+E",
        Run(|s, _| s.edit_selected()),
    ),
    (
        "MIDI notes / piano roll",
        "Ctrl+5 / Alt+1",
        Show(Page::Notes),
    ),
    (
        "Drums / step sequencer",
        "Ctrl+6 / Alt+2",
        Show(Page::Drums),
    ),
    ("Toggle browser", "Ctrl+7", Run(Studio::toggle_browser)),
    (
        "Toggle follow playhead",
        "",
        Run(|s, _| {
            s.follow = !s.follow;
            s.notice = if s.follow {
                "Playhead follow on"
            } else {
                "Playhead follow off"
            }
            .into();
        }),
    ),
    ("Routing", "", Show(Page::Routing)),
    ("Sampler", "", Show(Page::Sampler)),
    (
        "Crossfade selected overlap",
        "",
        Run(|s, _| super::comp::crossfade(s)),
    ),
    (
        "Toggle automatic crossfades",
        "",
        Run(|s, _| super::comp::toggle_auto(s)),
    ),
    ("Import MIDI file", "", Run(super::notes::import)),
    ("Export MIDI file", "", Run(super::notes::export)),
    (
        "Toggle bottom panel",
        "Tab",
        Run(|s, _| super::bottom::toggle(s)),
    ),
    (
        "Help / keyboard shortcuts",
        "",
        Run(|s, _| super::dock::help(s)),
    ),
    ("Style gallery", "", Run(|s, _| super::dock::styles(s))),
    (
        "Developer diagnostics overlay",
        "F12",
        Run(|s, _| super::dock::diagnostics(s)),
    ),
    (
        "Agent Link / local pairing",
        "",
        Run(|s, _| super::link::show(s)),
    ),
    (
        "Disconnect Agent Link",
        "Ctrl+Alt+D",
        Run(|s, _| super::link::disconnect(s)),
    ),
    ("Ideas / recipe preview", "Alt+6", Show(Page::Ideas)),
    ("Settings / audio output / About", "", Show(Page::Settings)),
    (
        "Toggle reduced motion",
        "",
        Run(|s, _| super::settings::motion(s)),
    ),
    (
        "Toggle song overview",
        "",
        Run(|s, _| super::settings::overview(s)),
    ),
    ("Tracks / rename / color / lock", "", Show(Page::Tracks)),
    ("Record audio / takes", "Alt+4", Show(Page::Record)),
    (
        "Consolidate selected clips",
        "Ctrl+J",
        Run(|s, _| super::bounce::consolidate(s)),
    ),
    ("Plugins / scan CLAP and VST3", "", Show(Page::Plugins)),
    ("Automation / effect lanes", "", Show(Page::Automation)),
    ("Stretch / pitch / reverse", "", Show(Page::Stretch)),
    ("Bounce / consolidate / print", "", Show(Page::Bounce)),
    ("Comp takes / crossfade", "", Show(Page::Comp)),
    ("Relink missing media", "", Show(Page::Relink)),
    ("Add audio track", "", Edit("track-add")),
    ("Move track up", "", Edit("track-up")),
    ("Move track down", "", Edit("track-down")),
    ("Freeze track", "", Run(|s, _| s.freeze_track())),
    ("Thaw / unfreeze track", "", Run(|s, _| s.thaw_track())),
    ("Copy clip", "Ctrl+C", Edit("copy")),
    ("Cut clip", "Ctrl+X", Edit("cut")),
    ("Paste clip at playhead", "Ctrl+V", Edit("paste")),
    ("Select all clips", "Ctrl+A", Edit("select-all")),
    ("Duplicate clip", "Ctrl+D", Edit("duplicate")),
    ("Delete clip", "Delete", Edit("delete")),
    ("Split clip at playhead", "S", Edit("split")),
    ("Toggle loop", "L", Edit("loop")),
    ("Loop selected clip", "", Edit("loop-clip")),
    ("Loop 1 bar", "", Edit("loop-1")),
    ("Loop 2 bars", "", Edit("loop-2")),
    ("Loop 4 bars", "", Edit("loop-4")),
    ("Loop 8 bars", "", Edit("loop-8")),
    ("Increase tempo (BPM)", "", Edit("tempo-up")),
    ("Decrease tempo (BPM)", "", Edit("tempo-down")),
    ("Cycle edit grid step", "", Edit("step")),
    ("Move clip left", "", Edit("left")),
    ("Move clip right", "", Edit("right")),
    ("Trim clip start earlier", "", Edit("start-earlier")),
    ("Trim clip start later", "", Edit("start-later")),
    ("Trim clip end earlier", "", Edit("end-earlier")),
    ("Trim clip end later", "", Edit("end-later")),
    ("Extend clip fade in", "", Edit("fade-in")),
    ("Extend clip fade out", "", Edit("fade-out")),
    ("Reset clip fades", "", Edit("reset-fades")),
    ("Toggle clip fade curve", "", Edit("curve")),
    (
        "Toggle clip editor panel",
        "I",
        Run(|s, _| super::bottom::select_keep_editor(s)),
    ),
    (
        "Zoom in",
        "Ctrl++",
        Run(|s, _| {
            s.switch(Page::Arrange);
            s.zoom_at(true, None);
        }),
    ),
    (
        "Zoom out",
        "Ctrl+-",
        Run(|s, _| {
            s.switch(Page::Arrange);
            s.zoom_at(false, None);
        }),
    ),
    (
        "Reset zoom / fit song",
        "Ctrl+0",
        Run(|s, _| {
            s.switch(Page::Arrange);
            s.zoom = 1;
            s.left = 0.;
        }),
    ),
];

fn execute(s: &mut Studio, tx: &mut Tx, id: usize) {
    if !s.commands.is_open() || s.prompt.is_some() {
        return;
    }
    s.commands.close();
    tx.instant();
    match COMMANDS[id].2 {
        Show(page) => s.switch(page),
        Edit(action) => {
            if !matches!(s.page, Page::Arrange | Page::Edit) || action == "step" {
                s.switch(Page::Edit);
            }
            s.apply_action(action);
        }
        Run(f) => f(s, tx),
    }
}

const ROWS: usize = 10;

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let state = &s.commands;
    let results = state.results();
    let field = text_input(&state.query, TextStyle::new(16. * u, 500.))
        .key("command-search")
        .label("Search commands and shortcuts")
        .single_line()
        .autofocus()
        .max_len(100)
        .size(528. * u, 42. * u)
        .padding(10. * u)
        .fill(p.bg)
        .border(1., p.accent)
        .radius(5. * u)
        .color(p.accent)
        .caret_color(p.accent)
        .placeholder("Search by command or shortcut…", p.dim)
        .on_edit(|s: &mut Studio| &mut s.commands.query)
        .on_input_change(|s: &mut Studio, tx| {
            s.commands.selected = 0;
            s.commands.wheel = 0.;
            tx.instant();
        })
        .on_input_key(|s: &mut Studio, event, tx| {
            let delta = match event.key {
                Key::Up => -1,
                Key::Down => 1,
                Key::PageUp => -(ROWS as isize),
                Key::PageDown => ROWS as isize,
                _ => return false,
            };
            s.commands.step(delta);
            tx.instant();
            true
        })
        .on_submit(|s: &mut Studio, tx| {
            if let Some(&id) = s.commands.results().get(s.commands.selected) {
                execute(s, tx, id);
            }
        });

    let mut dialog = el()
        .key("command-palette")
        .role("dialog")
        .label("Commands and shortcuts")
        .modal(true, |s: &mut Studio| s.commands.close())
        .size(560. * u, 484. * u)
        .fill(p.panel)
        .radius(8. * u)
        .border(1., p.dim)
        .on_wheel(move |s: &mut Studio, ev, tx| {
            if !ev.cancelled {
                s.commands.wheel -= ev.ticks.unwrap_or(ev.dy / (34. * u));
                let steps = s.commands.wheel.trunc() as isize;
                s.commands.wheel -= steps as f32;
                s.commands.step(steps);
                tx.instant();
            }
            true
        })
        .child(
            p.label("Commands & shortcuts", 17., 700., p.accent)
                .absolute(16. * u, 14. * u),
        )
        .child(
            p.label("Ctrl+K", 13., 600., p.dim)
                .absolute(485. * u, 17. * u),
        )
        .child(field.absolute(16. * u, 46. * u));

    let first = state
        .selected
        .saturating_sub(ROWS / 2)
        .min(results.len().saturating_sub(ROWS));
    for (row, &id) in results.iter().skip(first).take(ROWS).enumerate() {
        let (name, keys, _) = COMMANDS[id];
        let selected = first + row == state.selected;
        let ink = if selected { p.bg } else { p.dim };
        let item = el()
            .key(format!("command-{id}"))
            .role("button")
            .label(format!("{name} {keys}"))
            .size(528. * u, 32. * u)
            .radius(4. * u)
            .fill(if selected { p.accent } else { p.panel })
            .hover_fill(if selected { p.accent } else { p.bg })
            .on_press(move |s: &mut Studio, tx: &mut Tx| execute(s, tx, id))
            .child(p.label(name, 14., 600., ink).absolute(10. * u, 6. * u))
            .child(p.label(keys, 12., 550., ink).absolute(358. * u, 8. * u));
        dialog = dialog.child(item.absolute(16. * u, (98. + 34. * row as f32) * u));
    }
    if results.is_empty() {
        dialog = dialog.child(
            p.label("No matching commands", 14., 500., p.dim)
                .absolute(26. * u, 112. * u),
        );
    }
    let hint = format!(
        "{} / {}     ↑ ↓  Select     Enter  Run     Esc  Close",
        (state.selected + 1).min(results.len()),
        results.len()
    );
    dialog = dialog.child(p.label(hint, 12., 550., p.dim).absolute(18. * u, 451. * u));
    el().absolute(0., 0.)
        .size(w, h)
        .center()
        .fill(p.bg.alpha(0.72))
        .child(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, KeyEvent, Runtime};

    #[test]
    fn tools_bank_and_palette_share_the_session() -> anyhow::Result<()> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut rt = Runtime::new(
            Studio::new(crate::Score::load(&path, true)?),
            crate::view,
            (1100., 620.),
            Env::new(true, 1.),
        );
        let original = rt.state.song.doc().clone();
        rt.frame(0.);
        // The tool pages moved from the tools bank into the View menu.
        for (key, page) in [
            ("automation", Page::Automation),
            ("stretch", Page::Stretch),
            ("comp", Page::Comp),
            ("menu-bounce-page", Page::Bounce),
            ("plugins", Page::Plugins),
            ("tracks", Page::Tracks),
            ("record", Page::Record),
            ("menu-relink-page", Page::Relink),
            ("settings", Page::Settings),
            ("ideas", Page::Ideas),
        ] {
            rt.click("menu-view");
            rt.click(key);
            rt.frame(0.016);
            assert!(rt.state.page == page, "{key}");
        }
        rt.click("ideas-chip-0");
        rt.frame(0.016);
        rt.click("ideas-choice-2");
        rt.frame(0.016);
        assert!(std::sync::Arc::ptr_eq(&original, rt.state.song.doc()));
        rt.click("ideas-apply");
        rt.frame(0.016);
        assert!(
            rt.state.song.ctl.undo_stack().is_dirty(),
            "{}",
            rt.state.notice
        );
        rt.click("menu-view");
        rt.click("arrange");
        rt.frame(0.016);
        rt.click("Undo");
        rt.frame(0.016);
        assert!(rt.state.page == Page::Arrange);
        assert_eq!(rt.state.song.doc(), &original);
        Ok(())
    }

    #[test]
    fn text_focus_keeps_window_shortcuts_out_of_browser_and_palette() -> anyhow::Result<()> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut s = Studio::new(crate::Score::load(&path, true)?);
        s.layout.browser_open = true;
        s.layout.float_browser = false;
        let mut rt = rune::AppSpec {
            on_key: Some(crate::studio_key),
            ..rune::AppSpec::without_init("Studio", (1920., 1080.), crate::view)
        }
        .with_state(s)
        .on_key_capture(crate::studio_key_capture)
        .modifier_keys()
        .headless_runtime((1920., 1080.), Env::new(true, 1.));
        rt.frame(0.);
        rt.settle_all();
        rt.click("browser-search");
        let initial_loop = rt.state.song.doc().loop_enabled();
        let selected = rt.state.edit.group.clone();
        // Probe both entry points directly: Runtime::key alone may let Rune's
        // field consume the event before it reaches the window fallback.
        let check = |rt: &mut Runtime<Studio>| {
            rt.update(|s, tx| {
                assert!(tx.text_focused());
                for key in [
                    Key::Text("l".into()),
                    Key::Command('a'),
                    Key::Text(" ".into()),
                    Key::Delete,
                ] {
                    let event = KeyEvent::from(key);
                    assert!(!crate::studio_key_capture(s, &event, tx));
                    assert!(!crate::studio_key(s, &event, tx));
                }
            });
        };
        check(&mut rt);
        for c in "loop".chars() {
            let ev = KeyEvent::from(Key::Text(c.to_string()));
            rt.key(ev.clone());
            rt.key_up(ev);
        }
        let select_all = KeyEvent {
            key: Key::Command('a'),
            mods: rune::Mods {
                ctrl: true,
                cmd: true,
                ..Default::default()
            },
        };
        rt.key(select_all.clone());
        rt.key_up(select_all);
        for c in "lead".chars() {
            let ev = KeyEvent::from(Key::Text(c.to_string()));
            rt.key(ev.clone());
            rt.key_up(ev);
        }
        rt.frame(0.016);
        assert_eq!(crate::browser::search_text(&rt.state), "lead");
        rt.update(|_, tx| tx.focus("arrangement", true));
        rt.frame(0.016);
        let open_palette = KeyEvent::from(Key::Command('k'));
        rt.key(open_palette.clone());
        rt.key_up(open_palette);
        for c in "lead one".chars() {
            let event = KeyEvent::from(Key::Text(c.to_string()));
            rt.key(event.clone());
            rt.key_up(event);
            rt.frame(0.016);
        }
        check(&mut rt);
        assert_eq!(rt.state.commands.query.text, "lead one");
        assert_eq!(rt.state.song.doc().loop_enabled(), initial_loop);
        assert_eq!(rt.state.edit.group, selected);
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(0.016);
        rt.update(|_, tx| tx.focus("arrangement", true));
        rt.frame(0.016);
        rt.update(|s, tx| {
            assert!(!tx.text_focused());
            assert!(crate::studio_key(s, &KeyEvent::from(Key::Command('a')), tx));
        });
        assert!(!rt.state.edit.group.is_empty());
        Ok(())
    }

    #[test]
    fn search_submits_by_shortcut_and_clicks_filtered_results() -> anyhow::Result<()> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut rt = Runtime::new(
            Studio::new(crate::Score::load(&path, true)?),
            crate::view,
            (1280., 720.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        let key = |rt: &mut Runtime<Studio>, k: Key| {
            let event = KeyEvent::from(k);
            rt.key(event.clone());
            rt.key_up(event);
            rt.frame(0.016);
        };
        rt.update(|s, _| open(s));
        rt.frame(0.016);
        key(&mut rt, Key::Text("ctrl+2".into()));
        key(&mut rt, Key::Enter);
        assert!(rt.state.page == Page::Mixer && !rt.state.commands.is_open());

        rt.update(|s, _| open(s));
        rt.frame(0.016);
        key(&mut rt, Key::Text("audio track".into()));
        let count = rt.state.song.doc().tracks().len();
        let id = rt.state.commands.results()[0];
        rt.click(&format!("command-{id}"));
        assert_eq!(rt.state.song.doc().tracks().len(), count + 1);
        assert!(!rt.state.commands.is_open());
        Ok(())
    }
}
