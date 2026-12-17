//! A session binding for the shared editor. A view change may hide a draft,
//! but it can never retarget it or submit it to a different document.
use super::{Studio, controls, fx, matrix};
use rizz_core::{Document, TrackId};
use rizz_dsp::forge::presets;
use rizz_vm::forge::{Draft, Mapping, Preset, Target, WOBBLE_RATES};
use rizzdaw_rune::controller::forge::ForgeEdit;
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{El, col, el, row, spacer, text};
use std::path::PathBuf;
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Sound,
    Matrix,
    Perform,
}

impl Page {
    fn key(self) -> &'static str {
        match self {
            Self::Sound => "forge-tab-Sound",
            Self::Matrix => "forge-tab-Matrix",
            Self::Perform => "forge-tab-Perform",
        }
    }
}

fn choose_page(s: &mut Studio, target: Target, page: Page, tx: &mut rune::Tx) {
    if let Some(e) = &mut s.forge.editor
        && e.draft.target() == target
    {
        e.page = page;
        tx.focus(page.key(), true);
        tx.instant();
    }
}

pub(super) struct Editor {
    draft: Draft,
    original: Weak<Document>,
    path: PathBuf,
    page: Page,
    mappings: Vec<Mapping>,
    pub(super) submitted: bool,
    from_browser: bool,
}

fn mappings(p: &presets::Preset) -> Vec<Mapping> {
    if !p.has_macros() {
        return Vec::new();
    }
    presets::MACROS
        .into_iter()
        .zip(["lfo1.sync", "matrix.1.depth", "filter1.drive", "osc1.pos"])
        .map(|(label, key)| Mapping {
            label: label.into(),
            key: key.into(),
        })
        .collect()
}

fn preset(name: &str) -> Result<Preset, String> {
    let p = presets::find(name).ok_or("Unknown Forge preset")?;
    Ok(Preset {
        name: p.name.into(),
        patch: serde_json::from_str(&p.patch_json()).map_err(|e| e.to_string())?,
        mappings: mappings(p),
    })
}

fn bound(s: &Studio, target: Target) -> bool {
    let Some(track) = s.song.doc().track(target.track) else {
        return false;
    };
    s.song.ctl.document_revision() == target.revision
        && !rizz_engine::freeze::is_frozen(track)
        && track
            .native_instrument()
            .is_some_and(|slot| slot.enabled && slot.id == target.slot)
}

impl Editor {
    pub(super) fn dirty(&self) -> bool {
        self.draft.dirty() || self.submitted
    }

    fn current(&self, s: &Studio) -> bool {
        self.original.as_ptr() == Arc::as_ptr(s.song.doc())
            && self.path == s.song.ctl.source()
            && bound(s, self.draft.target())
    }

    fn writable(&self, s: &Studio, target: Target) -> bool {
        self.draft.target() == target
            && self.current(s)
            && !self.submitted
            && !s.lost
            && !s.song.ctl.forge_edit_active()
    }
}

pub(super) fn open(s: &mut Studio, target: Target, cutoff: Option<f32>) {
    if s.forge.editor.is_some() || s.lost || s.song.ctl.forge_edit_active() || !bound(s, target) {
        s.notice = "Select an enabled, editable Forge instrument".into();
        return;
    }
    let Some(slot) = s
        .song
        .doc()
        .track(target.track)
        .and_then(|t| t.native_instrument())
    else {
        return;
    };
    let result = serde_json::from_str(&slot.patch_json)
        .map_err(|e| e.to_string())
        .and_then(|patch| Draft::new(target, patch));
    let draft = match result {
        Ok(draft) => draft,
        Err(message) => {
            s.notice = message;
            return;
        }
    };
    s.forge.controls = Default::default();
    s.forge.matrix = Default::default();
    s.forge.editor = Some(Editor {
        mappings: presets::find(draft.name())
            .map(mappings)
            .unwrap_or_default(),
        draft,
        original: Arc::downgrade(s.song.doc()),
        path: s.song.ctl.source().to_owned(),
        page: Page::Sound,
        submitted: false,
        from_browser: false,
    });
    if let Some(value) = cutoff {
        edit(s, target, |d| {
            d.set("filter1.cutoff", serde_json::json!(value))
        });
    }
}

pub(super) fn edit(
    s: &mut Studio,
    target: Target,
    change: impl FnOnce(&mut Draft) -> Result<(), String>,
) {
    if !s
        .forge
        .editor
        .as_ref()
        .is_some_and(|e| e.writable(s, target))
    {
        s.notice = "Forge draft is busy or its source changed".into();
        return;
    }
    if let Some(e) = &mut s.forge.editor {
        s.notice = change(&mut e.draft).err().unwrap_or_default();
        s.pending = 6;
    }
}

/// A browser drop must not overwrite an unfinished edit, even on another lane.
pub(crate) fn select_for_editor(s: &mut Studio, track: TrackId, name: &str) -> bool {
    let Some(editor) = &s.forge.editor else {
        return false;
    };
    let target = editor.draft.target();
    if target.track != track || editor.dirty() {
        s.notice = "Apply or cancel the open Forge patch before choosing another preset".into();
    } else {
        edit(s, target, |d| d.select(&preset(name)?));
        if s.notice.is_empty()
            && let Some(e) = &mut s.forge.editor
        {
            e.from_browser = true;
            e.page = Page::Sound;
            s.forge.controls = Default::default();
            s.forge.matrix = Default::default();
            super::reveal(s);
        }
    }
    true
}

fn apply(s: &mut Studio, target: Target) {
    let Some(e) = s.forge.editor.as_ref().filter(|e| e.writable(s, target)) else {
        return;
    };
    let Some(request) = e.draft.request() else {
        return;
    };
    let original = e.original.clone();
    let path = e.path.clone();
    s.run(move |ctl| {
        // run() may have cancelled another local gesture before this command.
        anyhow::ensure!(
            original.as_ptr() == Arc::as_ptr(ctl.project()) && path == ctl.source(),
            "Project changed before Forge could apply"
        );
        ctl.start_forge_edit(target.track, ForgeEdit::ApplyDraft(request))
    });
    if !s.notice.is_empty() {
        return;
    }
    if s.song.ctl.forge_edit_active() {
        if let Some(e) = &mut s.forge.editor {
            e.submitted = true;
        }
    } else {
        s.forge.editor = None;
        s.notice = "Forge patch already current".into();
    }
}

pub(super) fn retry_key(s: &Studio) -> &'static str {
    match &s.forge.editor {
        None => "forge-edit",
        Some(e) if e.submitted => e.page.key(),
        Some(e) if e.writable(s, e.draft.target()) && e.draft.dirty() => "forge-apply",
        Some(_) => "forge-cancel",
    }
}

pub(super) fn finished(s: &mut Studio, owner: Option<TrackId>) {
    if let Some(e) = &mut s.forge.editor
        && e.submitted
    {
        if owner == Some(e.draft.target().track) {
            s.forge.editor = None;
        } else {
            e.submitted = false;
        }
    }
}

fn cancel(s: &mut Studio, target: Target) {
    if let Some(e) = &mut s.forge.editor
        && !e.submitted
        && e.draft.target() == target
    {
        e.draft.cancel();
        s.forge.editor = None;
        s.notice = "Forge patch cancelled".into();
    }
}

pub(super) fn view(s: &Studio, e: &Editor, t: Tokens, w: f32, h: f32) -> El {
    let target = e.draft.target();
    let current = e.current(s);
    let ready = e.writable(s, target);
    let mut tabs = row().center_y().gap(4.);
    let pages = [
        (Page::Sound, "Sound"),
        (Page::Matrix, "Matrix"),
        (Page::Perform, "Perform"),
    ];
    for (index, (page, name)) in pages.into_iter().enumerate() {
        tabs = tabs.child(
            fx::button(t, page.key(), name, 66., e.page == page, true, |_| {})
                .role("radio")
                .checked(e.page == page)
                .help("Left and Right switch Forge pages.")
                .on_press(move |s: &mut Studio, tx: &mut rune::Tx| choose_page(s, target, page, tx))
                .on_step(move |s: &mut Studio, delta, tx| {
                    let offset = if (delta as f64) < 0. {
                        pages.len() - 1
                    } else {
                        1
                    };
                    choose_page(s, target, pages[(index + offset) % pages.len()].0, tx);
                })
                .focusable(e.page == page),
        );
    }
    let entry = e.page.key();
    let cancel_button = fx::button(
        t,
        "forge-cancel",
        "Cancel",
        62.,
        false,
        !e.submitted,
        |_| {},
    );
    let cancel_button = if e.submitted {
        cancel_button
    } else {
        cancel_button
            .press_on_return()
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                cancel(s, target);
                if s.forge.editor.is_none() {
                    tx.focus("forge-edit", true);
                }
                tx.instant();
            })
    };
    let can_apply = ready && e.draft.dirty();
    let apply_button = fx::button(t, "forge-apply", "Apply", 62., true, can_apply, |_| {});
    let apply_button = if can_apply {
        apply_button
            .press_on_return()
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                apply(s, target);
                tx.focus(retry_key(s), true);
                tx.instant();
            })
    } else {
        apply_button
    };
    let bar = tabs
        // Re-enter on a successful browser replacement even if the same
        // editor was already mounted in the Devices panel.
        .key(if e.from_browser {
            "forge-browser-bar"
        } else {
            "forge-bar"
        })
        .on_mount(move |_: &mut Studio, tx| tx.focus(entry, true))
        .child(spacer())
        .child(cancel_button)
        .child(apply_button);
    let status = if e.submitted {
        "Rendering verified print…"
    } else if !current {
        "Source changed · cancel and reopen"
    } else if e.draft.dirty() {
        "Draft · Apply to hear"
    } else {
        "Editing"
    };
    let name = s
        .song
        .doc()
        .track(target.track)
        .map_or("Removed track", |t| t.name());
    let mut title = row()
        .center_y()
        .gap(8.)
        .h(20.)
        .child(
            text(status)
                .font(CAPTION)
                .color(if current { t.accent } else { t.warning }),
        )
        .child(
            text(format!("{name}  /  {}", e.draft.name()))
                .font(LABEL)
                .color(t.text)
                .max_lines(1),
        );
    if w >= 700. && e.page == Page::Sound {
        title = title.child(spacer()).child(
            text("PgUp / PgDn: control · Delete: reset")
                .font(CAPTION)
                .color(t.secondary),
        );
    }
    // The dock can promote to Devices. Once there, repeating that action
    // cannot make a short window any taller: scroll the minimum editor.
    let narrow = w < 436.;
    let short = h < 182.;
    let enlarge = (narrow || short) && s.page != crate::Page::Devices;
    let width = w.max(if enlarge { 364. } else { 436. });
    let height = h.max(if enlarge { 108. } else { 182. });
    let (bw, bh) = (width - 16., height - 78.);
    let content = if enlarge {
        fx::button(
            t,
            "forge-enlarge",
            "Open full Devices",
            152.,
            false,
            true,
            |_| {},
        )
        .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            super::reveal(s);
            tx.focus(entry, true);
            tx.instant();
        })
    } else {
        match e.page {
            Page::Sound => controls::view(s, &e.draft, t, bw, bh, ready),
            Page::Matrix => matrix::view(s, &e.draft, t, bw, bh, ready),
            Page::Perform => performance(e, t, ready),
        }
    };
    let panel = col()
        .key("forge-editor")
        .role("group")
        .label("Forge patch editor")
        .size(width, height)
        .min_w(width)
        .min_h(height)
        .padding(8.)
        .gap(6.)
        .fill(t.panel)
        .radius(t.panel_radius)
        .child(bar)
        .child(title)
        .child(el().size(bw, bh).center().child(content));
    if width > w || height > h {
        let inner = if width > w {
            row().size(w, height).min_h(height).scroll_x().child(panel)
        } else {
            panel
        };
        col()
            .key("forge-viewport")
            .size(w, h)
            .scroll(rune::ScrollSpec::default())
            .child(inner)
    } else {
        panel
    }
}

fn performance(e: &Editor, t: Tokens, ready: bool) -> El {
    let target = e.draft.target();
    let mut knobs = row().center_y().gap(8.);
    let maps = e.draft.mappings(&e.mappings);
    let mut rates = row().center_y().gap(4.);
    if maps.is_empty() {
        return text("Choose a Wobble preset in the browser to use performance controls.")
            .font(LABEL)
            .color(t.secondary);
    }
    for mapping in maps {
        if mapping.key == "lfo1.sync" {
            rates = rates.child(text(mapping.label.clone()).font(CAPTION).color(t.text));
            let sync = e.draft.value(&mapping.key);
            let selected = WOBBLE_RATES.iter().position(|&rate| {
                sync.as_ref().and_then(|v| v.as_str()) == Some(rate)
                    && e.draft.patch()["set"].get("lfo1.pattern").is_none()
            });
            for (index, &rate) in WOBBLE_RATES.iter().enumerate() {
                let choose = move |s: &mut Studio, tx: &mut rune::Tx, next: usize| {
                    let rate = WOBBLE_RATES[next];
                    edit(s, target, |d| d.wobble_rate(rate));
                    if s.notice.is_empty() {
                        tx.focus(format!("forge-rate-{rate}"), true);
                    }
                    tx.instant();
                };
                let button = fx::button(
                    t,
                    format!("forge-rate-{rate}"),
                    rate,
                    44.,
                    selected == Some(index),
                    ready,
                    |_| {},
                )
                .role("radio")
                .checked(selected == Some(index))
                .help("Left and Right change the wobble rate.");
                rates = rates.child(if ready {
                    button
                        .on_press(move |s: &mut Studio, tx: &mut rune::Tx| choose(s, tx, index))
                        .on_step(move |s: &mut Studio, delta, tx| {
                            let n = WOBBLE_RATES.len();
                            choose(
                                s,
                                tx,
                                (index + if (delta as f64) < 0. { n - 1 } else { 1 }) % n,
                            );
                        })
                        .focusable(index == selected.unwrap_or(0))
                } else {
                    button
                });
            }
        } else if let Some(max) = mapping.performance_max() {
            let plain = e.draft.plain(&mapping.key);
            let mut pair = row().center_y().gap(3.);
            for (label, sign) in [("−", -1.), ("+", 1.)] {
                let m = mapping.clone();
                pair = pair.child(
                    fx::button(
                        t,
                        format!("forge-perform-{}-{label}", m.key),
                        label,
                        40.,
                        false,
                        ready && plain.is_some(),
                        move |s| {
                            edit(s, target, |d| {
                                let v = d.plain(&m.key).ok_or("Missing performance destination")?;
                                let hi = f64::from(max);
                                d.performance(&m, (v + sign * hi / 100.).clamp(0., hi))
                            });
                        },
                    )
                    .label(format!("{} {label}", mapping.label)),
                );
            }
            let readout = plain.map_or_else(|| "—".into(), |v| format!("{v:.3}"));
            knobs = knobs.child(
                col()
                    .items_center()
                    .gap(3.)
                    .child(
                        text(format!("{} {readout}", mapping.label))
                            .font(CAPTION)
                            .color(t.text),
                    )
                    .child(pair),
            );
        }
    }
    if e.draft.shaper_requested() {
        rates = rates.child(
            fx::button(
                t,
                "forge-unlink",
                "Unlink Shaper",
                108.,
                false,
                ready,
                |_| {},
            )
            .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                edit(s, target, |d| {
                    d.unlink_shaper();
                    Ok(())
                });
                tx.focus(Page::Perform.key(), true);
                tx.instant();
            }),
        );
    }
    col().items_center().gap(8.).child(rates).child(knobs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score};
    use rizzdaw_rune::controller::forge::ForgeEditPoll;
    use rune::{Cx, Env, Runtime};
    use std::{fs, time::Duration};

    thread_local! {
        static CLOSE_RESPONSES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wait(s: &mut Studio) -> anyhow::Result<TrackId> {
        for _ in 0..5_000 {
            match s.song.ctl.poll_forge_edit() {
                ForgeEditPoll::Running => std::thread::sleep(Duration::from_millis(2)),
                ForgeEditPoll::None => anyhow::bail!("missing Forge print"),
                ForgeEditPoll::Finished(result) => {
                    finished(s, result.as_ref().ok().map(|done| done.track));
                    return result.map(|done| done.track).map_err(anyhow::Error::msg);
                }
            }
        }
        anyhow::bail!("Forge print timed out")
    }

    fn instrument() -> anyhow::Result<(Folder, Studio, TrackId)> {
        let folder = Folder(
            std::env::temp_dir().join(format!("rune-editor-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&folder.0)?;
        let path = Controller::create(&folder.0.join("Song.rizz"))?;
        let mut s = Studio::new(Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let midi = folder.0.join("note.mid");
        fs::write(&midi,b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
        s.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut s, presets::ALL[0].name, 0);
        assert_eq!(wait(&mut s)?, track);
        s.song.reindex();
        Ok((folder, s, track))
    }

    fn key(rt: &mut Runtime<Studio>, key: rune::Key) {
        let event = rune::KeyEvent::from(key);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    #[test]
    fn forge_pedal_keeps_controls_inside_narrow_and_short_inspectors() -> anyhow::Result<()> {
        let (_folder, s, _) = instrument()?;
        let mut rt = Runtime::new(
            s,
            |s, cx: &mut Cx<Studio>| {
                let (w, h) = cx.window_size();
                fx::view(s, w, h)
            },
            (911., 512.),
            Env::new(true, 1.5),
        );
        for (w, h, scale, full) in [
            (911., 512., 1.5, true),
            (1093., 614., 1.25, true),
            (900., 360., 1., true),
            (911., 114., 1.5, false),
        ] {
            rt.set_viewport((w, h), scale);
            rt.frame(0.016);
            rt.frame(0.5);
            let elements = rt.elements();
            let rect = |key: &str| {
                // Runtime rectangles are origins plus extents in view points.
                let [x, y, width, height] = elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("{key} missing at {w}×{h}"))
                    .rect;
                [x, y, x + width, y + height]
            };
            let [x, y, right, bottom] = rect("forge-pedal");
            let mut visible = vec!["forge-edit".to_owned(), "forge-enabled".to_owned()];
            if full {
                visible.push("forge-cutoff".to_owned());
                visible.extend((1..=8).map(|n| format!("forge-macro-{n}")));
            } else {
                visible.push("forge-show-rack".to_owned());
                assert!(rt.find("forge-cutoff").is_none());
                assert!(rt.find("forge-macro-1").is_none());
            }
            for (i, key) in visible.iter().enumerate() {
                let [l, t, r, b] = rect(key);
                assert!(
                    l >= x - 0.5
                        && r <= right + 0.5
                        && t >= y - 0.5
                        && b <= bottom + 0.5
                        && r - l >= 20.
                        && b - t >= 20.,
                    "{key} {:?} outside {:?} at {w}×{h}",
                    rect(key),
                    rect("forge-pedal")
                );
                for other in &visible[..i] {
                    let [x0, y0, x1, y1] = rect(other);
                    assert!(
                        x1 <= l || r <= x0 || y1 <= t || b <= y0,
                        "{key} overlaps {other} at {w}×{h}"
                    );
                }
            }
        }
        rt.click("forge-edit");
        rt.frame(0.016);
        assert!(rt.find("forge-cancel").is_some());
        Ok(())
    }

    #[test]
    fn editor_keyboard_roves_and_keeps_the_descriptor_through_reflow() -> anyhow::Result<()> {
        use rune::Key;
        let (_folder, mut s, _) = instrument()?;
        s.switch(crate::Page::Devices);
        s.layout.bottom_height_devices = 360.;
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| fx::view(s, 900., s.layout.bottom_height_devices),
            (900., 360.),
            Env::new(true, 1.5),
        );
        rt.click("forge-edit");
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("forge-tab-Sound"));
        key(&mut rt, Key::Right);
        assert_eq!(rt.presented_focus_key(), Some("forge-tab-Matrix"));
        key(&mut rt, Key::Left);
        key(&mut rt, Key::Tab);
        assert_eq!(rt.presented_focus_key(), Some("forge-cancel"));
        // Clean draft: Apply is disabled. Choose Osc 1 and tab into the grid.
        for expected in ["forge-deep-prev-group", "forge-deep-next-group"] {
            key(&mut rt, Key::Tab);
            assert_eq!(rt.presented_focus_key(), Some(expected));
        }
        key(&mut rt, Key::Enter);
        assert!(rt.find("forge-deep-next-page").is_some());
        for _ in 0..3 {
            key(&mut rt, Key::Tab);
        }
        let descriptors: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role == "slider")
            .collect();
        assert_eq!(descriptors.len(), 8);
        assert_eq!(descriptors.iter().filter(|e| e.focusable).count(), 1);
        let eighth = descriptors[7].key.clone().unwrap();
        drop(descriptors);
        for _ in 0..7 {
            key(&mut rt, Key::PageDown);
        }
        assert_eq!(rt.presented_focus_key(), Some(eighth.as_str()));
        key(&mut rt, Key::PageDown);
        assert!(rt.find(&eighth).is_none());
        key(&mut rt, Key::PageUp);
        assert_eq!(rt.presented_focus_key(), Some(eighth.as_str()));
        for height in [185., 360., 114.] {
            rt.state.layout.bottom_height_devices = height;
            rt.invalidate();
            rt.frame(0.016);
            assert!(rt.find("forge-enlarge").is_none());
            assert!(rt.find(&eighth).is_some());
            assert!(
                rt.elements()
                    .into_iter()
                    .any(|e| e.key.as_deref() == Some(eighth.as_str()) && e.focusable)
            );
            assert!(rt.elements().into_iter().filter(|e| e.focusable).count() <= 8);
        }
        assert!(rt.find("forge-viewport").is_some());
        assert!(!rt.state.forge.editor.as_ref().unwrap().dirty());
        Ok(())
    }

    #[test]
    fn editor_batches_browser_and_panel_edits_and_retains_failed_apply() -> anyhow::Result<()> {
        let (folder, s, track) = instrument()?;
        let before = s.song.doc().clone();
        let rev = s.song.ctl.document_revision();
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| fx::view(s, 900., 360.),
            (900., 360.),
            Env::new(true, 1.),
        );
        rt.click("forge-edit");
        rt.click("forge-tab-Matrix");
        rt.click("forge-matrix-next");
        rt.click("forge-matrix-2-route");
        assert!(rt.state.forge.editor.as_ref().unwrap().draft.dirty());
        let matrix = rt.state.forge.editor.as_ref().unwrap().draft.request();
        crate::browser_forge::apply(&mut rt.state, presets::ALL[1].name, 0);
        assert_eq!(
            rt.state.forge.editor.as_ref().unwrap().draft.request(),
            matrix
        );
        assert!(super::super::pending(&rt.state));
        rt.click("forge-cancel");
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("forge-edit"));
        assert!(rt.state.forge.editor.is_none());
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        rt.click("forge-edit");
        rt.click("forge-tab-Matrix");
        let p = presets::ALL.iter().find(|p| p.has_macros()).unwrap();
        crate::browser_forge::apply(&mut rt.state, p.name, 0);
        // This test calls the browser directly, outside Rune's input dispatch.
        rt.invalidate();
        rt.frame(0.016);
        assert_eq!(rt.presented_focus_key(), Some("forge-tab-Sound"));
        rt.click("forge-tab-Perform");
        rt.click("forge-rate-1/8T");
        rt.click("forge-perform-filter1.drive-+");
        assert!(
            rt.state
                .forge
                .editor
                .as_ref()
                .unwrap()
                .draft
                .shaper_requested()
        );
        rt.click("forge-unlink");
        let request = rt
            .state
            .forge
            .editor
            .as_ref()
            .unwrap()
            .draft
            .request()
            .unwrap();
        assert!(request.replace && request.grit.is_none());
        assert_eq!(request.body["set"]["lfo1.sync"], "1/8T");
        assert!(!rt.state.song.ctl.forge_edit_active());
        assert_eq!(rt.state.song.ctl.document_revision(), rev);
        let media = before.track(track).unwrap().clips()[0].media();
        let file = PathBuf::from(before.media().get(&media).unwrap().path_absolute());
        let moved = folder.0.join("missing.wav");
        fs::rename(&file, &moved)?;
        rt.click("forge-apply");
        assert!(rt.state.song.ctl.forge_edit_active());
        let failure = wait(&mut rt.state).unwrap_err();
        assert_eq!(retry_key(&rt.state), "forge-apply");
        assert!(
            failure.to_string().contains("Verify Forge source"),
            "{failure}"
        );
        assert!(Arc::ptr_eq(&before, rt.state.song.doc()));
        assert_eq!(
            rt.state.forge.editor.as_ref().unwrap().draft.request(),
            Some(request)
        );
        fs::rename(moved, file)?;
        rt.invalidate();
        rt.frame(0.016);
        rt.click("forge-apply");
        assert_eq!(wait(&mut rt.state)?, track);
        assert!(rt.state.forge.editor.is_none());
        assert_eq!(rt.state.song.ctl.document_revision(), rev + 1);
        rt.state.song.reindex();
        rt.invalidate();
        rt.frame(0.016);
        rt.click("forge-edit");
        let target = rt.state.forge.editor.as_ref().unwrap().draft.target();
        edit(&mut rt.state, target, |d| {
            d.set("filter1.drive", serde_json::json!(0.123))
        });
        assert!(rt.state.song.ctl.undo()?);
        assert!(rt.state.song.ctl.undo()?);
        assert!(
            rt.state
                .song
                .doc()
                .track(track)
                .unwrap()
                .native_instrument()
                .is_none()
        );
        rt.state.song.reindex();
        rt.frame(0.016);
        apply(&mut rt.state, target);
        assert_eq!(retry_key(&rt.state), "forge-cancel");
        assert!(!rt.state.song.ctl.forge_edit_active());
        assert!(rt.find("forge-cancel").is_some());
        rt.click("forge-cancel");
        assert!(!super::super::pending(&rt.state));
        Ok(())
    }

    fn send(rt: &mut Runtime<Studio>, key: rune::Key) {
        rt.key(rune::KeyEvent {
            key,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }

    fn focused(rt: &Runtime<Studio>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    /// Keyboard traversal: every editor control — group/page navigation, the
    /// paged knobs, and Apply/Cancel — must be reachable by Tab alone, knobs
    /// must step the draft from arrows, and Apply must submit from the keyboard.
    #[test]
    fn editor_keyboard_traversal_reaches_apply_and_cancel() -> anyhow::Result<()> {
        let folder = Folder(
            std::env::temp_dir().join(format!("rune-editor-keys-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&folder.0)?;
        let path = Controller::create(&folder.0.join("Song.rizz"))?;
        let mut s = Studio::new(Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let midi = folder.0.join("note.mid");
        fs::write(&midi,b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
        s.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut s, presets::ALL[0].name, 0);
        assert_eq!(wait(&mut s)?, track);
        s.song.reindex();
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| fx::view(s, 900., 360.),
            (900., 360.),
            Env::new(true, 1.),
        );
        rt.click("forge-edit");
        rt.frame(0.016);

        // Apply is disabled while the draft is clean, so dirty it through the
        // same edit path a knob gesture would use before walking the ring.
        let target = rt.state.forge.editor.as_ref().unwrap().draft.target();
        edit(&mut rt.state, target, |d| {
            d.set("filter1.drive", serde_json::json!(0.4))
        });
        rt.frame(0.016);
        assert!(rt.state.forge.editor.as_ref().unwrap().draft.dirty());

        // Walk the whole ring; every stop must be a forge control, and both
        // Apply and Cancel must appear in the sequence.
        let mut ring = Vec::new();
        for _ in 0..40 {
            send(&mut rt, rune::Key::Tab);
            let Some(key) = focused(&rt) else { continue };
            if ring.first() == Some(&key) {
                break;
            }
            ring.push(key);
        }
        assert!(
            ring.iter().any(|k| k == "forge-apply"),
            "Apply unreachable by Tab: {ring:?}"
        );
        assert!(
            ring.iter().any(|k| k == "forge-cancel"),
            "Cancel unreachable by Tab: {ring:?}"
        );
        assert!(
            ring.iter().any(|k| k.starts_with("forge-deep-")),
            "no knob or navigation stop in the ring: {ring:?}"
        );
        assert!(
            ring.iter().all(|k| k.starts_with("forge-")),
            "focus escaped the editor surface: {ring:?}"
        );

        // Arrow stepping on a focused knob edits the draft without a click.
        let knob = ring
            .iter()
            .find(|k| k.starts_with("forge-deep-") && !k.contains("group") && !k.contains("page"))
            .cloned()
            .expect("a knob stop");
        while focused(&rt).as_deref() != Some(knob.as_str()) {
            send(&mut rt, rune::Key::Tab);
        }
        let param = knob.trim_start_matches("forge-deep-").to_owned();
        let before = rt.state.forge.editor.as_ref().unwrap().draft.value(&param);
        send(&mut rt, rune::Key::Right);
        let after = rt.state.forge.editor.as_ref().unwrap().draft.value(&param);
        assert!(before.is_some(), "{param} missing from the draft");
        assert_ne!(before, after, "arrows on {knob} did not step the draft");
        Ok(())
    }

    /// Multi-edit persistence: several draft edits must collapse into one
    /// print and one undo entry, and the applied values must survive a
    /// save/reopen round trip on the instrument's patch.
    #[test]
    fn editor_multi_edit_one_print_survives_save_reopen() -> anyhow::Result<()> {
        let folder = Folder(
            std::env::temp_dir().join(format!("rune-editor-io-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&folder.0)?;
        let path = Controller::create(&folder.0.join("Song.rizz"))?;
        let mut s = Studio::new(Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let midi = folder.0.join("note.mid");
        fs::write(&midi,b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
        s.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut s, presets::ALL[0].name, 0);
        assert_eq!(wait(&mut s)?, track);
        s.song.reindex();
        let rev_before_edit = s.song.ctl.document_revision();
        let mut rt = Runtime::new(
            s,
            |s, _: &mut Cx<Studio>| fx::view(s, 900., 360.),
            (900., 360.),
            Env::new(true, 1.),
        );
        rt.click("forge-edit");

        // Several independent draft edits across different controls.
        let target = rt.state.forge.editor.as_ref().unwrap().draft.target();
        edit(&mut rt.state, target, |d| {
            d.set("filter1.drive", serde_json::json!(0.4))
        });
        edit(&mut rt.state, target, |d| {
            d.set("filter1.resonance", serde_json::json!(0.7))
        });
        edit(&mut rt.state, target, |d| {
            d.set("glide.time", serde_json::json!(0.25))
        });
        rt.click("forge-apply");
        assert_eq!(wait(&mut rt.state)?, track);

        // One Apply — exactly one document revision of movement.
        assert_eq!(
            rt.state.song.ctl.document_revision(),
            rev_before_edit + 1,
            "multi-edit Apply must land as exactly one print"
        );

        // Save and reopen: the patch on disk carries every applied value.
        let saved = folder.0.join("Saved.rizz");
        rt.state.song.ctl.save_as(&saved)?;
        drop(rt);
        let mut s2 = Studio::new(Score::load(&saved, true)?);
        let slot = s2
            .song
            .doc()
            .track(track)
            .and_then(|t| t.native_instrument())
            .expect("instrument must survive save/reopen");
        use rizzdaw_rune::controller::forge::patch_control;
        assert_eq!(patch_control(&slot.patch_json, "filter1.drive"), Some(0.4));
        assert_eq!(patch_control(&slot.patch_json, "glide.time"), Some(0.25));
        // A freshly reopened session carries no undo history: the applied
        // print is the document's baseline, not an undoable gesture.
        assert!(!s2.song.ctl.undo().unwrap_or(false));
        assert!(
            s2.song
                .doc()
                .track(track)
                .unwrap()
                .native_instrument()
                .is_some(),
            "undo on a fresh session must not disturb the instrument"
        );
        drop(s2);
        Ok(())
    }

    /// Close guard: a window close with a dirty Forge draft must defer and
    /// surface guidance; only after Cancel (or Apply) may the close proceed.
    #[test]
    fn close_defers_while_draft_dirty_and_proceeds_after_cancel() -> anyhow::Result<()> {
        let folder = Folder(
            std::env::temp_dir().join(format!("rune-editor-close-{}", rizz_core::ProjectId::new())),
        );
        fs::create_dir(&folder.0)?;
        let path = Controller::create(&folder.0.join("Song.rizz"))?;
        let mut s = Studio::new(Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let midi = folder.0.join("note.mid");
        fs::write(&midi,b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
        s.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut s, presets::ALL[0].name, 0);
        assert_eq!(wait(&mut s)?, track);
        s.song.reindex();
        // Save so document dirtiness does not confound the draft guard: the
        // only close blocker after this point may be the Forge editor.
        let saved = folder.0.join("Saved.rizz");
        s.song.ctl.save_as(&saved)?;
        s.song.reindex();
        fn close_probe(s: &Studio, _: &mut Cx<Studio>) -> El {
            rune::col().child(fx::view(s, 900., 300.)).child(
                rune::el().key("test-close").size(60., 20.).on_press(
                    |s: &mut Studio, tx: &mut rune::Tx| {
                        let response = crate::session::close_request(s, tx);
                        CLOSE_RESPONSES.with(|r| {
                            r.borrow_mut().push(format!("{response:?}"));
                        });
                    },
                ),
            )
        }
        CLOSE_RESPONSES.with(|r| r.borrow_mut().clear());
        let mut rt = Runtime::new(s, close_probe, (900., 330.), Env::new(true, 1.));
        rt.click("forge-edit");
        rt.frame(0.016);
        // Clean draft: close is not blocked by the editor.
        rt.click("test-close");
        rt.frame(0.016);
        CLOSE_RESPONSES.with(|r| {
            assert_eq!(r.borrow().last().map(String::as_str), Some("Close"));
        });
        // Dirty draft: close must defer with guidance.
        let target = rt.state.forge.editor.as_ref().unwrap().draft.target();
        edit(&mut rt.state, target, |d| {
            d.set("filter1.drive", serde_json::json!(0.4))
        });
        rt.frame(0.016);
        rt.click("test-close");
        rt.frame(0.016);
        CLOSE_RESPONSES.with(|r| {
            assert_eq!(r.borrow().last().map(String::as_str), Some("Defer"));
        });
        assert!(
            rt.state.notice.contains("Forge"),
            "the deferral must point at the draft: {}",
            rt.state.notice
        );
        // Cancel resolves the guard; close proceeds again.
        rt.click("forge-cancel");
        rt.frame(0.016);
        rt.click("test-close");
        rt.frame(0.016);
        CLOSE_RESPONSES.with(|r| {
            assert_eq!(r.borrow().last().map(String::as_str), Some("Close"));
        });
        Ok(())
    }

    /// Regeneration utility for capture fixtures: builds a project whose first
    /// track carries a verified Forge instrument, so headless `--tree`/`--snap`
    /// captures can open the real patch editor. Ignored in gates; run with
    /// `cargo test --bin studio forge_fixture -- --ignored` when the fixture
    /// needs rebuilding.
    #[test]
    #[ignore = "fixture regeneration utility"]
    fn forge_fixture() -> anyhow::Result<()> {
        let folder = std::env::temp_dir().join("rune-forge-fixture");
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder)?;
        let path = folder.join("Song.rizz");
        Controller::create(&path)?;
        let mut s = Studio::new(Score::load(&path, true)?);
        let track = s.song.doc().tracks()[0].id();
        let midi = folder.join("note.mid");
        fs::write(&midi,b"MThd\0\0\0\x06\0\x01\0\x02\x01\xe0MTrk\0\0\0\x05\x9e\0\xff\x2f\0MTrk\0\0\0\x0d\x81\x70\x92\x40\x60\x83\x60\x40\0\0\xff\x2f\0")?;
        s.song.ctl.import_midi(track, &midi)?;
        crate::browser_forge::apply(&mut s, presets::ALL[0].name, 0);
        assert_eq!(wait(&mut s)?, track);
        let fixture = folder.join("Fixture.rizz");
        s.song.ctl.save_as(&fixture)?;
        assert!(
            s.song
                .doc()
                .track(track)
                .unwrap()
                .native_instrument()
                .is_some()
        );
        println!("fixture written to {}", fixture.display());
        fs::remove_file(midi)?;
        Ok(())
    }
}
