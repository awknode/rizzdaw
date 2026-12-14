use super::{Controller, Palette, Score, Studio};
use rizzdaw_rune::controller::save::SaveTarget;
use rune::{CloseResponse, El, FileDialogOptions, QuitResponse, Tx, el};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Arrange,
    Mixer,
    Devices,
    Edit,
    Notes,
    Drums,
    Browser,
    Routing,
    Sampler,
    Output,
    Automation,
    Bounce,
    Comp,
    Stretch,
    Relink,
    Record,
    Plugins,
    Tracks,
    Settings,
    Ideas,
}
pub enum Transition {
    Open(PathBuf),
    New(PathBuf),
    Close,
    Quit,
}

impl Studio {
    pub fn save_current(&mut self, tx: &mut Tx) {
        if let Some(target) = &mut self.target {
            self.notice = match target.save(&mut self.song.ctl) {
                Ok(()) => "Saved project".into(),
                Err(e) => format!("Save failed: {e:#} · use Save as"),
            };
        } else {
            save_dialog(self, tx, false);
        }
    }
    pub fn freeze_track(&mut self) {
        if let Some(id) = self.song.doc().tracks().get(self.track).map(|t| t.id()) {
            self.run(|c| c.freeze_track(id));
        }
    }
    pub fn thaw_track(&mut self) {
        if let Some(id) = self.song.doc().tracks().get(self.track).map(|t| t.id()) {
            self.run(|c| c.thaw_track(id));
        }
    }
    pub fn import(&mut self, path: &std::path::Path) {
        let Some(track) = self.song.doc().tracks().get(self.track).map(|t| t.id()) else {
            self.notice = "Add a track before import".into();
            return;
        };
        let tick = self.position;
        let mut placed = None;
        self.run(|ctl| {
            placed = Some(ctl.import_audio(path, track, tick)?);
            Ok(())
        });
        if let Some(id) = placed
            && let Some(index) = self.song.doc().tracks()[self.track]
                .clips()
                .iter()
                .position(|c| c.id() == id)
        {
            self.select_clip(self.track, index);
            self.switch(Page::Arrange);
            self.notice = format!(
                "Imported {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            );
        }
    }
    pub fn switch(&mut self, page: Page) {
        if self.automation.active() && page != Page::Automation {
            self.notice = "Finish or discard the automation pass first".into();
            return;
        }
        self.page = page;
        self.pending = self.pending.max(1);
        if page == Page::Arrange || page == Page::Edit {
            self.first = self
                .first
                .min(self.track)
                .max((self.track + 1).saturating_sub(self.visible_rows.get()));
        }
    }
    fn dirty(&self) -> bool {
        self.song.ctl.undo_stack().is_dirty() || self.song.ctl.plugin_changes_pending()
    }
    pub fn request(&mut self, action: Transition, tx: &mut Tx) {
        if self.take_pending() {
            return;
        }
        if self.output.busy() {
            self.notice = "Wait for WAV export to finish".into();
            return;
        }
        if self.dirty() {
            self.prompt = Some(action);
        } else {
            self.proceed(action, tx)
        }
    }
    fn take_pending(&mut self) -> bool {
        if self.song.ctl.plugin_editor_open() {
            self.notice = "Close native plugin editors first".into();
            return true;
        }
        if self.automation.active() {
            self.notice = "Finish or discard the automation pass first".into();
            return true;
        }
        if !self.record.active() {
            return false;
        }
        self.switch(Page::Record);
        self.notice = "Commit or cancel the current take first".into();
        true
    }
    fn proceed(&mut self, action: Transition, tx: &mut Tx) {
        if self.take_pending() {
            return;
        }
        let created = matches!(action, Transition::New(_));
        let path = match action {
            Transition::Open(path) => path,
            Transition::New(path) => match Controller::create(&path) {
                Ok(path) => path,
                Err(e) => {
                    self.notice = format!("New: {e:#}");
                    return;
                }
            },
            Transition::Close => {
                self.allow_close = true;
                tx.close_window();
                return;
            }
            Transition::Quit => {
                self.allow_close = true;
                tx.quit();
                return;
            }
        };
        match Score::load(&path, self.null) {
            Ok(song) => {
                let style = self.style;
                let (reduced, hide) = (self.settings.reduced, self.settings.hide_overview);
                *self = Studio::new(song);
                self.settings.reduced = reduced;
                self.settings.hide_overview = hide;
                if created {
                    self.target = SaveTarget::adopt(&self.song.ctl).ok();
                }
                self.style = style;
                tx.focus("arrangement", false);
                tx.instant();
            }
            Err(e) => {
                if !super::relink::offer(self, &path) {
                    self.notice = format!("Open: {e:#}")
                }
            }
        }
    }
}

pub fn close_request(s: &mut Studio, _: &mut Tx) -> CloseResponse {
    if s.take_pending() || s.output.busy() {
        return CloseResponse::Defer;
    }
    if s.dirty() && !s.allow_close {
        s.prompt = Some(Transition::Close);
        CloseResponse::Defer
    } else {
        CloseResponse::Close
    }
}
pub fn quit_request(s: &mut Studio, _: &mut Tx) -> QuitResponse {
    if s.take_pending() || s.output.busy() {
        return QuitResponse::Defer;
    }
    if s.dirty() && !s.allow_close {
        s.prompt = Some(Transition::Quit);
        QuitResponse::Defer
    } else {
        QuitResponse::Quit
    }
}
pub fn open(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let session_id = s.session_id;
    let opts = FileDialogOptions {
        title: "Open project".into(),
        ..Default::default()
    }
    .filter("RizzDAW project", &["rizz", "json"]);
    tx.open_file(opts, move |s: &mut Studio, answer, tx| match answer {
        _ if session_id != s.session_id || s.prompt.is_some() => {}
        Ok(Some(path)) => s.request(Transition::Open(path), tx),
        Ok(None) => {}
        Err(e) => s.notice = format!("Open: {e}"),
    });
}
pub fn import_dialog(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let session_id = s.session_id;
    let opts = FileDialogOptions {
        title: "Import audio at playhead".into(),
        ..Default::default()
    }
    .filter("WAV, FLAC or MP3", &["wav", "flac", "mp3"]);
    tx.open_file(opts, move |s: &mut Studio, answer, _| match answer {
        _ if session_id != s.session_id || s.prompt.is_some() => {}
        Ok(Some(path)) => s.import(&path),
        Ok(None) => {}
        Err(e) => s.notice = format!("Import: {e}"),
    });
}
pub fn save_dialog(s: &mut Studio, tx: &mut Tx, new: bool) {
    super::link::before_chooser(s);
    let options = FileDialogOptions {
        title: if new {
            "New project"
        } else {
            "Save as a new sibling"
        }
        .into(),
        directory: s.song.ctl.source().parent().map(PathBuf::from),
        file_name: Some(if new {
            "Untitled.rizz".into()
        } else {
            "Studio mix.rizz".into()
        }),
        ..Default::default()
    }
    .filter("RizzDAW project", &["rizz"]);
    let session_id = s.session_id;
    tx.save_file(options, move |s: &mut Studio, answer, tx| {
        if session_id != s.session_id || s.prompt.is_some() {
            return;
        }
        match answer {
            Ok(Some(mut path)) => {
                if path.extension().is_none() {
                    path.set_extension("rizz");
                }
                if new {
                    s.request(Transition::New(path), tx);
                    return;
                }
                s.notice = match s.song.ctl.save_as_verified(&path) {
                    Ok(target) => {
                        s.target = target;
                        format!("Saved {}", path.display())
                    }
                    Err(e) => format!("Save: {e:#}"),
                };
            }
            Ok(None) => {}
            Err(e) => s.notice = format!("Save: {e}"),
        }
    });
}

pub fn toolbar(s: &Studio, p: &Palette, w: f32) -> El {
    let u = p.scale;
    let mut bar = el().size(w, 36. * u).fill(p.bg);
    let mut tabs = el()
        .key("workspaces")
        .role("tablist")
        .label("Workspace")
        .size(666. * u, 36. * u);
    let pages = [
        ("arrange", "Arrange", Page::Arrange),
        ("mixer", "Mixer", Page::Mixer),
        ("devices", "Devices", Page::Devices),
        ("edit", "Edit", Page::Edit),
        ("notes", "MIDI", Page::Notes),
        ("drums", "Drums", Page::Drums),
        ("browser", "Browser", Page::Browser),
        ("export", "Export", Page::Output),
        ("routing", "Mix Map", Page::Routing),
        ("sampler", "Sampler", Page::Sampler),
        ("automation", "Auto", Page::Automation),
        ("stretch", "Stretch", Page::Stretch),
        ("bounce", "Bounce", Page::Bounce),
        ("comp", "Comp", Page::Comp),
        ("relink", "Relink", Page::Relink),
        ("record", "Record", Page::Record),
        ("plugins", "Plugins", Page::Plugins),
        ("tracks", "Tracks", Page::Tracks),
        ("settings", "Setup", Page::Settings),
        ("ideas", "Ideas", Page::Ideas),
    ];
    let tools = pages[10..].iter().any(|p| p.2 == s.page);
    let start = if tools { 10 } else { 0 };
    tabs = tabs.child(
        p.control(
            "tab-bank",
            if tools { "‹ Studio" } else { "Tools ›" },
            60.,
            false,
            move |s| {
                s.switch(if tools {
                    Page::Arrange
                } else {
                    Page::Automation
                })
            },
        )
        .role("tab")
        .focusable(false)
        .absolute(606. * u, 4. * u),
    );
    for (i, (key, title, tab)) in pages.into_iter().enumerate().skip(start).take(10) {
        // In the unified window the mixer, devices and browser live in zones:
        // their tabs steer the zone (and still zoom to the full page on a
        // second activation) rather than replacing the arrangement outright.
        let active = match tab {
            Page::Mixer => {
                (s.page == Page::Arrange
                    && s.layout.bottom_open
                    && s.layout.bottom_tab == super::layout::BottomTab::Mixer)
                    || s.page == Page::Mixer
            }
            Page::Devices => {
                (s.page == Page::Arrange
                    && s.layout.bottom_open
                    && s.layout.bottom_tab == super::layout::BottomTab::Devices)
                    || s.page == Page::Devices
            }
            Page::Browser => {
                (s.page == Page::Arrange && s.layout.browser_open) || s.page == Page::Browser
            }
            _ => tab == s.page,
        };
        let action = move |s: &mut Studio| match tab {
            Page::Mixer => super::bottom::select(s, super::layout::BottomTab::Mixer),
            Page::Devices => super::bottom::select(s, super::layout::BottomTab::Devices),
            Page::Browser => s.toggle_browser(),
            _ => s.switch(tab),
        };
        tabs = tabs.child(
            p.control(key, title, 56., active, action)
                .role("tab")
                .focusable(tab == s.page)
                .focus_selected(tab == s.page)
                .on_key(move |s: &mut Studio, event, tx| {
                    let n = pages.len();
                    let index = match event.key {
                        rune::Key::Left => (i + n - 1) % n,
                        rune::Key::Right => (i + 1) % n,
                        rune::Key::Home => 0,
                        rune::Key::End => n - 1,
                        _ => return false,
                    };
                    let (key, _, tab) = pages[index];
                    s.switch(tab);
                    tx.focus(key, true);
                    tx.instant();
                    true
                })
                .absolute((6. + 60. * (i - start) as f32) * u, 4. * u),
        );
    }
    bar = bar.child(tabs.absolute(0., 0.));
    for (i, (key, name)) in [
        ("new-project", "New"),
        ("open-project", "Open"),
        ("save-as", "Save as"),
    ]
    .into_iter()
    .enumerate()
    {
        bar = bar.child(
            p.control(key, name, 55., false, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| match i {
                    1 => open(s, tx),
                    _ => save_dialog(s, tx, i == 0),
                })
                .absolute((677. + 59. * i as f32) * u, 4. * u),
        );
    }
    bar = bar.child(
        p.control("import", "Import", 55., false, |_| {})
            .on_press(|s: &mut Studio, tx: &mut Tx| import_dialog(s, tx))
            .absolute(854. * u, 4. * u),
    );
    if s.dirty() {
        bar = bar.child(
            p.label(
                if w > 990. * u + 163. * u {
                    "Edited"
                } else {
                    "●"
                },
                11.,
                650.,
                p.accent,
            )
            .absolute(918. * u, 10. * u),
        );
    }
    bar.child(super::edit::transport(s, p).absolute(w - 163. * u, 4. * u))
}

pub fn page(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    match s.page {
        Page::Ideas => super::ideas::view(s, p, w, h),
        Page::Settings => super::settings::view(s, p, w, h),
        Page::Tracks => super::tracks::view(s, p, w, h),
        Page::Plugins => super::plugins::view(s, p, w, h),
        Page::Record => super::record::view(s, p, w, h).key("record-panel"),
        Page::Automation => super::automation::view(s, p, w, h),
        Page::Stretch => super::stretch::view(s, p, w, h),
        Page::Bounce => super::bounce::view(s, p, w, h),
        Page::Comp => super::comp::view(s, p, w, h).key("comp-panel"),
        Page::Relink => super::relink::view(s, p, w, h),
        Page::Mixer => super::mix::view(s, w, h),
        Page::Browser => super::browser::view(s, p, w, h),
        Page::Routing => super::routing::view(s, p, w, h),
        Page::Sampler => super::sampler::view(s, p, w, h),
        Page::Notes => super::notes::view(s, p, w, h),
        Page::Drums => super::drums::view(s, p, w, h),
        Page::Devices => super::fx::view(s, w, h),
        Page::Output => super::output::view(s, p, w, h),
        Page::Arrange | Page::Edit => p.arrangement(s, w, h),
    }
}

pub fn confirmation(p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let dialog = el()
        .key("unsaved")
        .role("dialog")
        .label("Unsaved changes")
        .modal(true, |s: &mut Studio| s.prompt = None)
        .size(425. * u, 145. * u)
        .fill(p.panel)
        .radius(8. * u)
        .border(1., p.dim)
        .child(
            p.label("Discard unsaved changes?", 19., 700., p.accent)
                .absolute(22. * u, 18. * u),
        )
        .child(
            p.label(
                "Cancel to keep editing or use Save as first.",
                13.,
                500.,
                p.dim,
            )
            .absolute(22. * u, 52. * u),
        )
        .child(
            p.control("cancel-discard", "Cancel", 96., true, |s| s.prompt = None)
                .autofocus()
                .absolute(194. * u, 96. * u),
        )
        .child(
            p.control("discard", "Discard", 96., false, |_| {})
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(action) = s.prompt.take() {
                        s.proceed(action, tx);
                    }
                })
                .absolute(302. * u, 96. * u),
        );
    el().absolute(0., 0.)
        .size(w, h)
        .center()
        .fill(p.bg.alpha(0.72))
        .child(dialog)
}
