use super::{Controller, Palette, Score, Studio, Style};
use rizzdaw_rune::design::{Accent, Direction, tooltip, tooltip_keys};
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

pub fn style_for_direction(direction: Direction) -> Style {
    match direction {
        Direction::Precision => Style::Precision,
        Direction::Instrument => Style::Instrument,
        Direction::Technical => Style::Minimal,
    }
}

pub fn direction_for_style(style: Style) -> Direction {
    match style {
        Style::Precision => Direction::Precision,
        Style::Instrument => Direction::Instrument,
        Style::Minimal => Direction::Technical,
    }
}

impl Studio {
    pub fn direction(&self) -> Direction {
        direction_for_style(self.style)
    }

    /// Apply a visual direction and remember it as an app preference. Style
    /// is user chrome, not project data, so it lives in layout.json and must
    /// survive opening or creating a project.
    pub fn set_style(&mut self, style: Style) {
        if self.style == style {
            return;
        }
        self.style = style;
        self.layout.theme = direction_for_style(style);
        self.layout.mark();
    }

    /// Apply an accent override process-wide and remember it. Floating shared
    /// windows construct their own palettes, but every palette reads the same
    /// token override on its next frame.
    pub fn set_accent(&mut self, accent: Option<Accent>) {
        if self.layout.accent == accent {
            return;
        }
        self.layout.accent = accent;
        rizzdaw_rune::design::set_accent_override(accent);
        self.layout.mark();
    }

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
        if self.page != page {
            self.automation.cancel_range();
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
        // Both request and proceed (including confirmed Discard) check here,
        // as do native close/quit callbacks before honoring allow_close.
        if crate::forge::pending(self) {
            self.allow_close = false;
            self.prompt = None;
            crate::forge::reveal(self);
            self.notice = if self.song.ctl.forge_edit_active() {
                "Wait for the Forge print to finish"
            } else {
                "Apply or cancel the Forge draft first"
            }
            .into();
            return true;
        }
        if self.song.ctl.plugin_editor_open() {
            self.notice = "Close native plugin editors first".into();
            return true;
        }
        if self.automation.active() {
            self.notice = "Finish or discard the automation pass first".into();
            return true;
        }
        if self.midiin.active() {
            self.switch(Page::Record);
            self.notice = "Stop or discard the MIDI take first".into();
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
                let accent = self.layout.accent;
                let (reduced, hide) = (self.settings.reduced, self.settings.hide_overview);
                // App-level preferences live in memory and flush debounced; a
                // session reset reloads layout.json from disk, so carry the
                // live copies across or recent-project memory and startup
                // choices would silently revert to the last flush.
                let recents = std::mem::take(&mut self.layout.recents);
                let (tour_done, startup, default_template) = (
                    self.layout.tour_done,
                    self.layout.startup,
                    self.layout.default_template.clone(),
                );
                let pending_template = self.pending_template.take();
                let relocating = self.relocating.take();
                *self = Studio::new(song);
                self.layout.recents = recents;
                self.layout.tour_done = tour_done;
                self.layout.startup = startup;
                self.layout.default_template = default_template;
                self.pending_template = pending_template;
                self.settings.reduced = reduced;
                self.settings.hide_overview = hide;
                // The constructor adopts the verified save target at every
                // entry point; nothing further is needed here.
                // Theme/accent are application preferences, not part of the
                // project being opened; keep the user's current choices across
                // the session reset even if layout.json has not flushed yet.
                self.set_style(style);
                self.set_accent(accent);
                // Chosen projects enter recent-project memory; the demo boot
                // never passes through here, and recovery artifacts are
                // filtered by the store itself.
                self.layout.recents.record(&path);
                // A relocation open resolves the stale entry it started from:
                // the moved project must not haunt the list as permanently
                // missing alongside its new location.
                if let Some(stale) = relocating
                    && stale != path
                {
                    self.layout.recents.remove(&stale);
                }
                self.layout.mark();
                crate::apply_pending_template(self);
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
        // Teardown is the last chance to persist recents and layout state;
        // the debounced poll save may be inside its throttle window.
        let dir = s.paths.local.clone();
        s.layout.flush(&dir);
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
        let dir = s.paths.local.clone();
        s.layout.flush(&dir);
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
            "Save project as"
        }
        .into(),
        directory: s.song.ctl.source().parent().map(PathBuf::from),
        file_name: Some(if new {
            "Untitled.rizz".into()
        } else {
            // Save As suggests the current name, not an unrelated stock name —
            // the musician renames from their own starting point.
            let stem = s
                .song
                .ctl
                .source()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_end_matches(".rizz")
                .to_string();
            if stem.is_empty() {
                "Untitled.rizz".into()
            } else {
                format!("{stem}.rizz")
            }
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
                        // A Save As makes the new path the musician's project:
                        // it belongs in recent-project memory like any open.
                        s.layout.recents.record(&path);
                        s.layout.mark();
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

/// Save As in service of a pending close/open/quit transition. The musician
/// clicked Save in the dirty-close dialog: completing the dialog must save,
/// clear the dirty state and continue the pending transition — or, if they
/// cancel, return them to the still-open decision dialog. This is the one
/// flow where a file dialog legitimately lives alongside `s.prompt`.
fn save_as_for_transition(s: &mut Studio, tx: &mut Tx) {
    super::link::before_chooser(s);
    let stem = s
        .song
        .ctl
        .source()
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .trim_end_matches(".rizz")
        .to_string();
    let options = FileDialogOptions {
        title: "Save project as".into(),
        directory: s.song.ctl.source().parent().map(PathBuf::from),
        file_name: Some(if stem.is_empty() {
            "Untitled.rizz".into()
        } else {
            format!("{stem}.rizz")
        }),
        ..Default::default()
    }
    .filter("RizzDAW project", &["rizz"]);
    let session_id = s.session_id;
    tx.save_file(options, move |s: &mut Studio, answer, tx| {
        if session_id != s.session_id {
            return;
        }
        match answer {
            Ok(Some(mut path)) => {
                if path.extension().is_none() {
                    path.set_extension("rizz");
                }
                match s.song.ctl.save_as_verified(&path) {
                    Ok(target) => {
                        s.target = target;
                        s.layout.recents.record(&path);
                        s.layout.mark();
                        s.notice = format!("Saved {}", path.display());
                        // The save completed: continue the close/open/quit the
                        // musician already confirmed. If anything is still
                        // dirty the prompt stays and they decide again.
                        if !s.dirty()
                            && let Some(action) = s.prompt.take()
                        {
                            s.proceed(action, tx);
                        }
                    }
                    Err(e) => {
                        // Saving failed — the decision dialog is still up and
                        // explains itself through the notice.
                        s.notice = format!("Save failed: {e:#} — your work is still here");
                    }
                }
            }
            // Cancelling the dialog is not discarding: the dirty-close
            // decision is still open and the project is untouched.
            Ok(None) => {}
            Err(e) => s.notice = format!("Save: {e}"),
        }
    });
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

/// The dirty-close dialog's Save choice: save, then continue the pending
/// transition. In-place targets save synchronously and continue; projects
/// without a save target yet — never-saved or interchange format — need the
/// save-then-continue dialog, whose callback expects this pending prompt.
pub(crate) fn save_and_continue(s: &mut Studio, tx: &mut Tx) {
    if s.target.is_some() {
        s.save_current(tx);
        if !s.dirty()
            && let Some(action) = s.prompt.take()
        {
            s.proceed(action, tx);
        }
    } else {
        save_as_for_transition(s, tx);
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
            p.label("Save changes before closing?", 19., 700., p.accent)
                .absolute(22. * u, 18. * u),
        )
        .child(
            p.label(
                "Your work will be lost if you close without saving.",
                13.,
                500.,
                p.dim,
            )
            .absolute(22. * u, 52. * u),
        )
        .child(
            tooltip(
                p.control("save-and-continue", "Save", 96., true, |_| {})
                    .on_press(save_and_continue),
                "Save the project and continue",
            )
            .autofocus()
            .absolute(86. * u, 96. * u),
        )
        .child(
            tooltip(
                p.control("discard", "Don't save", 96., false, |_| {})
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        if let Some(action) = s.prompt.take() {
                            s.proceed(action, tx);
                        }
                    }),
                "Close without saving — changes will be lost",
            )
            .absolute(194. * u, 96. * u),
        )
        .child(
            tooltip_keys(
                p.control("cancel-discard", "Cancel", 96., true, |s| s.prompt = None),
                "Keep editing this project",
                ["Esc"],
            )
            .absolute(302. * u, 96. * u),
        );
    el().absolute(0., 0.)
        .size(w, h)
        .center()
        .fill(p.bg.alpha(0.72))
        .child(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("rune-appearance-transition-{}", std::process::id()))
    }

    fn isolated_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("rune-save-adopt-{name}-{}", std::process::id()))
    }

    /// Recents-sensitive tests cannot use the temp dir or the adopt/studio
    /// prefixes: both are filtered out of recent-project history by design.
    fn recents_scratch(name: &str) -> PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("recents-scratch-{name}-{}", std::process::id()))
    }

    fn transition_view(_: &Studio, _: &mut Cx<Studio>) -> El {
        let open_for_button = root().join("open-target.rizz");
        let new_for_button = root().join("new-target.rizz");
        el().size(200., 80.)
            .child(el().key("test-open-project").size(80., 30.).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    s.proceed(Transition::Open(open_for_button.clone()), tx);
                },
            ))
            .child(
                el().key("test-new-project")
                    .size(80., 30.)
                    .absolute(0., 40.)
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.proceed(Transition::New(new_for_button.clone()), tx);
                    }),
            )
    }

    /// The adoption test needs its own button paths: sharing the appearance
    /// test's `root()` targets made the outcome depend on parallel scheduling.
    fn adoption_view(_: &Studio, _: &mut Cx<Studio>) -> El {
        let open_for_button = isolated_root("in-place").join("open-target.rizz");
        el().size(200., 40.)
            .child(el().key("test-adopt-open").size(80., 30.).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    s.proceed(Transition::Open(open_for_button.clone()), tx);
                },
            ))
    }

    fn json_view(_: &Studio, _: &mut Cx<Studio>) -> El {
        let json = isolated_root("interchange").join("interchange.rizz.json");
        el().size(200., 80.)
            .child(el().key("test-open-json").size(80., 30.).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    s.proceed(Transition::Open(json.clone()), tx);
                },
            ))
    }

    /// Opening and creating projects replace the whole Studio state. Theme
    /// and accent are app preferences, so they must be carried across that
    /// replacement rather than reverting to layout defaults.
    #[test]
    fn appearance_survives_project_open_and_new() -> anyhow::Result<()> {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let root = root();
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let open_path = root.join("open-target.rizz");
        Controller::create(&open_path)?;

        let mut studio = Studio::new(Score::load(&source, true)?);
        studio.set_style(Style::Instrument);
        studio.set_accent(Some(Accent::Rose));
        let mut rt = Runtime::new(studio, transition_view, (200., 80.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("test-open-project");
        rt.frame(0.016);
        assert!(matches!(rt.state.style, Style::Instrument));
        assert_eq!(rt.state.layout.theme, Direction::Instrument);
        assert_eq!(rt.state.layout.accent, Some(Accent::Rose));

        rt.click("test-new-project");
        rt.frame(0.016);
        assert!(matches!(rt.state.style, Style::Instrument));
        assert_eq!(rt.state.layout.theme, Direction::Instrument);
        assert_eq!(rt.state.layout.accent, Some(Accent::Rose));
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    /// A musician opening a native project expects Ctrl+S to save in place.
    /// Opening must adopt the verified save target, and the in-place save
    /// must succeed through the pinned backup-and-replace machinery.
    #[test]
    fn open_adopts_save_target_and_saves_in_place() -> anyhow::Result<()> {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let root = isolated_root("in-place");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let open_path = root.join("open-target.rizz");
        Controller::create(&open_path)?;

        let studio = Studio::new(Score::load(&source, true)?);
        let mut rt = Runtime::new(studio, adoption_view, (200., 40.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("test-adopt-open");
        rt.frame(0.016);
        assert!(
            rt.state.target.is_some(),
            "opening a native .rizz must adopt the save target"
        );
        // The session must be editing exactly the file that was selected —
        // not an alias, a canonicalized sibling or a recovery artifact.
        assert_eq!(
            rt.state.song.ctl.source(),
            std::path::absolute(&open_path)?,
            "the opened source must be the selected file"
        );
        // A real document edit, saved in place, must survive a reopen.
        let track = rt.state.song.ctl.project().tracks()[0].id();
        rt.state
            .run(|c| c.rename_track(track, "Adopted In Place").map(|_| ()));
        let target = rt.state.target.as_mut().expect("adopted target");
        target
            .save(&mut rt.state.song.ctl)
            .expect("in-place save through the adopted target");
        let reopened = Controller::open_preserving(&open_path, true)?;
        assert_eq!(
            reopened.project().tracks()[0].name(),
            "Adopted In Place",
            "the in-place save must persist the edit into the original file"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    /// Interchange input cannot be overwritten in the native format, so it
    /// must not be adopted: Ctrl+S keeps the explicit Save As flow there.
    #[test]
    fn interchange_open_is_not_adopted() -> anyhow::Result<()> {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let root = isolated_root("interchange");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let json_path = root.join("interchange.rizz.json");
        std::fs::copy(&source, &json_path)?;

        let studio = Studio::new(Score::load(&source, true)?);
        let mut rt = Runtime::new(studio, json_view, (200., 80.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("test-open-json");
        rt.frame(0.016);
        assert!(
            rt.state.target.is_none(),
            "interchange .rizz.json input must not adopt a save target"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    /// Dirty-close Save on an interchange project: the save-as-for-transition
    /// dialog must complete the save, clear dirty and continue the pending close.
    /// Regression for the silent-drop deadlock Windows QA confirmed at `0d6af6dc`
    /// (7825142334): the generic save dialog correctly ignores results while a
    /// prompt is pending, so reusing it here discarded the save entirely. The
    /// harness button invokes the same `save_and_continue` the dialog wires.
    fn dirty_close_view(_: &Studio, _: &mut Cx<Studio>) -> El {
        el().size(200., 40.)
            .child(el().key("test-save-continue").size(80., 30.).on_press(
                |s: &mut Studio, tx: &mut Tx| {
                    save_and_continue(s, tx);
                },
            ))
    }

    #[test]
    fn dirty_close_save_as_completes_and_continues() -> anyhow::Result<()> {
        let root = recents_scratch("dirty-close");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;

        // Work on a private copy of the interchange demo: the verified save
        // publishes a sibling of the source by design (relative media references
        // must survive), so the target lives beside the copied project.
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let example = manifest.join("../../examples/afterglow");
        for entry in std::fs::read_dir(&example)? {
            let entry = entry?;
            if entry.path().is_file() {
                std::fs::copy(entry.path(), root.join(entry.file_name()))?;
            }
        }
        let source = root.join("Afterglow-Mix.rizz.json");
        let target = root.join("Afterglow Mine.rizz");

        let studio = Studio::new(Score::load(&source, true)?);
        // The interchange demo has no in-place save target — exactly the path
        // that deadlocked.
        assert!(studio.target.is_none());
        let mut rt = Runtime::new(studio, dirty_close_view, (200., 40.), Env::new(true, 1.));
        rt.frame(0.);
        // Dirty the project, then the close prompt arrives — same state the real
        // close_request path produces.
        let track = rt.state.song.doc().tracks()[0].id();
        rt.state.run(|c| c.rename_track(track, "Mine").map(drop));
        rt.state.prompt = Some(Transition::Close);
        rt.frame(0.016);

        // The musician clicks Save: the save-as-for-transition dialog opens, and
        // the native dialog resolves with a real target.
        rt.click("test-save-continue");
        rt.frame(0.016);
        rt.resolve_file_dialog(Some(target.clone())).unwrap();
        rt.frame(0.016);
        rt.frame(0.1);

        assert!(
            target.is_file(),
            "the save actually wrote the project file — notice: {}",
            rt.state.notice
        );
        assert!(
            target.metadata()?.len() > 0,
            "the file is not zero bytes — notice: {}",
            rt.state.notice
        );
        assert!(
            rt.state.prompt.is_none(),
            "the pending close continued after the save"
        );
        assert!(
            rt.state.allow_close,
            "the close transition proceeded rather than deadlocking"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    /// Relocating a missing recent-project entry replaces the stale row rather
    /// than duplicating alongside it (7825142334 item 5). The harness button
    /// plays the musician's file-dialog choice; what is verified is the
    /// replacement logic inside the open transition itself.
    fn relocation_view(_: &Studio, _: &mut Cx<Studio>) -> El {
        let target = recents_scratch("relocation").join("relocated-copy.rizz");
        el().size(200., 40.)
            .child(el().key("test-relocate").size(80., 30.).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    s.proceed(Transition::Open(target.clone()), tx);
                },
            ))
    }

    #[test]
    fn relocation_replaces_stale_recent_entry() -> anyhow::Result<()> {
        let root = recents_scratch("relocation");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let relocated = root.join("relocated-copy.rizz");
        {
            let _ctl = Controller::create(&relocated)?;
        }
        let missing = root.join("missing-original.rizz");

        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut studio = Studio::new(Score::load(&source, true)?);
        studio.layout.recents.record(&missing);
        // The musician clicked the missing row on the welcome screen, which set
        // the relocation marker before the open dialog appeared.
        studio.relocating = Some(missing.clone());
        let mut rt = Runtime::new(studio, relocation_view, (200., 40.), Env::new(true, 1.));
        rt.frame(0.);
        rt.click("test-relocate");
        rt.frame(0.016);
        rt.frame(0.1);

        let entries = &rt.state.layout.recents.entries;
        assert!(
            entries.iter().any(|e| e.path == relocated),
            "the relocated project is recorded: {entries:?}"
        );
        assert!(
            !entries.iter().any(|e| e.path == missing),
            "the stale missing entry is gone, not duplicated: {entries:?}"
        );
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
    /// Production key flow for a chord no control handles: the capture hook
    /// runs first, the unconsumed key travels the focused tree, and whatever
    /// nothing claims reaches AppSpec::on_key. Studio controls bail on
    /// cmd/ctrl chords by contract, so the tree never claims Ctrl+Q and this
    /// replication is faithful.
    fn quit_chord(rt: &mut Runtime<Studio>) {
        let ev = rune::KeyEvent::from(rune::Key::Command('q'));
        rt.update(|s, tx| {
            crate::studio_key_capture(s, &ev, tx);
        });
        rt.key(ev.clone());
        rt.update(|s, tx| {
            crate::studio_key(s, &ev, tx);
        });
        rt.key_up(ev);
        rt.frame(0.016);
    }

    fn afterglow_rt() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut rt = Runtime::new(
            Studio::new(Score::load(&path, true)?),
            crate::view,
            (1280., 720.),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        Ok(rt)
    }

    #[test]
    fn ctrl_q_clean_quits_dirty_prompts_and_cancel_preserves_work() -> anyhow::Result<()> {
        // Clean project: Ctrl+Q proceeds straight to quit.
        let mut rt = afterglow_rt()?;
        assert!(
            !rt.state.song.ctl.undo_stack().is_dirty(),
            "a freshly loaded project is clean"
        );
        quit_chord(&mut rt);
        assert!(
            rt.state.allow_close,
            "clean Ctrl+Q proceeds to quit — notice: {}",
            rt.state.notice
        );
        assert!(rt.state.prompt.is_none(), "no prompt on a clean project");
        drop(rt);

        // Dirty project: Ctrl+Q opens the decision dialog instead of quitting,
        // and Cancel preserves the unsaved work untouched.
        let mut rt = afterglow_rt()?;
        let track = rt.state.song.doc().tracks()[0].id();
        rt.state.run(|c| c.rename_track(track, "Mine").map(drop));
        rt.frame(0.016);
        assert!(rt.state.song.ctl.undo_stack().is_dirty());
        quit_chord(&mut rt);
        assert!(
            matches!(rt.state.prompt, Some(Transition::Quit)),
            "dirty Ctrl+Q prompts rather than quitting"
        );
        assert!(
            !rt.state.allow_close,
            "the quit must not proceed while the decision is open"
        );
        assert_eq!(
            rt.state.song.doc().tracks()[0].name(),
            "Mine",
            "the unsaved edit survives the prompt"
        );
        rt.click("cancel-discard");
        rt.frame(0.016);
        assert!(rt.state.prompt.is_none(), "Cancel closes the dialog");
        assert!(
            rt.state.song.ctl.undo_stack().is_dirty(),
            "Cancel preserves the dirty state — no work lost"
        );
        assert_eq!(rt.state.song.doc().tracks()[0].name(), "Mine");
        assert!(!rt.state.allow_close);

        // Asking again and choosing Don't save does proceed — the musician
        // explicitly accepted the loss.
        quit_chord(&mut rt);
        assert!(matches!(rt.state.prompt, Some(Transition::Quit)));
        rt.click("discard");
        rt.frame(0.016);
        assert!(rt.state.allow_close, "confirmed discard continues the quit");
        Ok(())
    }

    #[test]
    fn ctrl_q_reaches_quit_with_ordinary_focus_seated() -> anyhow::Result<()> {
        let mut rt = afterglow_rt()?;
        // The arrangement canvas is the most common ordinary focus in the
        // app and it owns key handlers of its own — arrows move clips — so
        // it is the meaningful proof that ordinary focus does not swallow
        // the quit chord.
        rt.update(|_, tx| tx.focus("arrangement", false));
        rt.frame(0.016);
        quit_chord(&mut rt);
        assert!(
            rt.state.allow_close,
            "Ctrl+Q reaches the quit path with arrangement focus — notice: {}",
            rt.state.notice
        );

        // Modifier pollution must not quit: Ctrl+Alt+Q is not the chord.
        let mut rt = afterglow_rt()?;
        let ev = rune::KeyEvent {
            key: rune::Key::Command('q'),
            mods: rune::Mods {
                alt: true,
                ..Default::default()
            },
        };
        rt.update(|s, tx| {
            crate::studio_key(s, &ev, tx);
        });
        rt.frame(0.016);
        assert!(
            !rt.state.allow_close && rt.state.prompt.is_none(),
            "Ctrl+Alt+Q must not quit"
        );
        Ok(())
    }
}
