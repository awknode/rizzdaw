//! Factory preset picker for the playable surface: search, preview and
//! explicit row activation over the shared `PresetBrowser` machine.
//!
//! The browser owns canonical query, cursor-wrap and preview semantics; this
//! module owns host text-field focus, key routing, drawing and hit testing —
//! exactly the split the shared contract specifies. Previews are ordinary
//! draft edits through the same writability gate as every other control, so
//! a stale session rejects them like any wrong-slot write, the audition
//! worker hears them exactly like knob edits, and session Cancel restores
//! the document regardless of how many rows were previewed.
//!
//! Keyboard contract (IF-SEARCH-06 final pin): Enter with no cursor row is
//! inert — it neither previews nor replaces the sound. Arrow-key preview is
//! focus-scoped: the handlers exist only on picker elements, so arrows after
//! focus leaves the picker cannot overwrite edits. Focus moves to the cursor
//! row only when the cursor actually changes, never per frame, so reverse
//! Tab is not trapped. Escape egresses back to the surface chrome.

use super::super::{Studio, fx};
use super::dock;
use rizz_vm::forge::browser::{
    FACTORY_BROWSER_ROW_HEIGHT, FACTORY_BROWSER_SPACING, PresetBrowseKey, PresetBrowser,
    factory_browser_frame, factory_browser_view, factory_session_status,
};
use rizz_vm::forge::{Preset, Target};
use rizzdaw_rune::design::{CAPTION, LABEL, Tokens};
use rune::{Color, El, TextEdit, col, row, spacer, text, text_input};

/// Picker overlay state for one playable session. The factory library is
/// expanded once at open; the shared machine owns query and cursor.
pub(crate) struct Picker {
    pub(crate) browser: PresetBrowser,
    pub(crate) library: Vec<Preset>,
    pub(crate) search: TextEdit,
    /// Arms the focus-loss cancel only after the overlay has actually held
    /// focus once: at mount time focus is still wherever it was, and an
    /// unarmed loss transition would close the picker in the same frame it
    /// opened.
    pub(crate) had_focus: bool,
}

impl Picker {
    pub(crate) fn open() -> Self {
        let library = rizz_dsp::forge::presets::ALL
            .iter()
            .filter_map(|factory| Preset::from_factory(factory).ok())
            .collect();
        Self {
            browser: PresetBrowser::new(),
            library,
            search: TextEdit::default(),
            had_focus: false,
        }
    }
}

fn writable(s: &Studio, target: Target) -> bool {
    s.forge
        .editor
        .as_ref()
        .is_some_and(|e| e.writable(s, target))
}

/// Backstop query sync: `on_input_change` carries typed edits into the
/// shared machine on the event path, and this once-per-frame mirror covers
/// anything the event path misses (programmatic field resets, IME oddities).
/// It is a no-op whenever the two already agree.
pub(crate) fn maintain(s: &mut Studio) {
    let Some(picker) = s.forge.picker.as_mut() else {
        return;
    };
    let typed = picker.search.text.clone();
    if typed != picker.browser.query() {
        picker.browser.set_query(typed);
    }
}

/// One arrow-key preview step through the shared machine, gated exactly
/// like every other draft edit. On success focus follows the cursor row —
/// the only moment focus synchronization happens, so reverse Tab out of the
/// list is never pulled back.
fn preview_step(s: &mut Studio, target: Target, delta: isize, tx: &mut rune::Tx) {
    if delta == 0 {
        return;
    }
    if !writable(s, target) {
        s.notice = "Forge draft is busy or its source changed".into();
        return;
    }
    let forge = &mut s.forge;
    let (Some(picker), Some(e)) = (forge.picker.as_mut(), forge.editor.as_mut()) else {
        return;
    };
    let key = if delta > 0 {
        PresetBrowseKey::Next
    } else {
        PresetBrowseKey::Previous
    };
    match picker
        .browser
        .preview_key(&mut e.draft, &picker.library, key)
    {
        Ok(Some(_)) => {
            s.notice = String::new();
            s.pending = 6;
            if let Some(cursor) = picker.browser.cursor() {
                tx.focus(format!("forge-picker-row-{cursor}"), false);
            }
        }
        Ok(None) => {}
        Err(error) => {
            s.notice = error;
        }
    }
}

/// Row activation shared by pointer and keyboard: validated against the
/// live filtered list so a stale row can never select a different preset.
/// Successful activation clears the query inside the shared machine and
/// closes the picker even when the query was already empty.
fn activate_row(
    s: &mut Studio,
    target: Target,
    match_index: usize,
    expected: &str,
    tx: &mut rune::Tx,
) {
    if !writable(s, target) {
        s.notice = "Forge draft is busy or its source changed".into();
        return;
    }
    let forge = &mut s.forge;
    let (Some(picker), Some(e)) = (forge.picker.as_mut(), forge.editor.as_mut()) else {
        return;
    };
    match picker
        .browser
        .choose_match_named(&mut e.draft, &picker.library, match_index, expected)
    {
        Ok(_) => {
            s.notice = String::new();
            s.pending = 6;
            close_picker(s, tx);
        }
        Err(error) => {
            s.notice = error;
        }
    }
}

/// Enter in the search field activates the cursor row only. With no cursor
/// row the key is inert by contract: no preview, no replacement, no close.
fn activate_cursor(s: &mut Studio, target: Target, tx: &mut rune::Tx) {
    let Some(picker) = s.forge.picker.as_ref() else {
        return;
    };
    let Some(cursor) = picker.browser.cursor() else {
        return;
    };
    let matches = picker.browser.matching_indices(&picker.library);
    let Some(preset_index) = matches.get(cursor).copied() else {
        return;
    };
    let name = picker.library[preset_index].name.clone();
    activate_row(s, target, cursor, &name, tx);
}

pub(crate) fn close_picker(s: &mut Studio, tx: &mut rune::Tx) {
    s.forge.picker = None;
    // Escape egress and successful activation both return focus to the
    // surface chrome rather than dropping it into the void.
    dock::focus(s, tx, "forge-play-browse");
    tx.instant();
}

/// Key handling shared by every picker element: arrows preview within
/// browser focus, Escape egresses. Anything else falls through to the
/// element's own behavior (text editing, Tab focus chains), so Ctrl/Alt
/// chords and plain typing reach the search field untouched.
fn picker_key(s: &mut Studio, target: Target, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
        return false;
    }
    match ev.key {
        rune::Key::Up => preview_step(s, target, -1, tx),
        rune::Key::Down => preview_step(s, target, 1, tx),
        rune::Key::Escape => close_picker(s, tx),
        _ => return false,
    };
    true
}

/// Render the picker overlay for the playable surface. Rows and groups
/// follow the canonical filtered order, hierarchy, status and focus order
/// from the shared presentation contract; layout itself is host-owned
/// natural flow inside the same chrome structure.
pub(crate) fn view(s: &Studio, target: Target, t: Tokens, w: f32, h: f32) -> El {
    let (Some(picker), Some(e)) = (s.forge.picker.as_ref(), s.forge.editor.as_ref()) else {
        return col().size(w, h);
    };
    let width = w.max(240.);
    let height = h.max(120.);
    let frame = factory_browser_frame(width, height).expect("clamped browser frame");
    let browser_view = factory_browser_view(&picker.browser, &picker.library, &e.draft, frame);
    let ready = e.writable(s, target);

    let search = text_input(&picker.search, rune::TextStyle::new(11.5, 500.))
        .key("forge-picker-search")
        .on_mount(|_: &mut Studio, tx| {
            // Opening the picker lands the musician in the search field,
            // the production idiom for an element born this frame.
            tx.focus("forge-picker-search", false);
        })
        .label(browser_view.search_label.clone())
        .help(browser_view.search_help.clone())
        .single_line()
        .size((width - 78.).max(120.), 24.)
        .padding(4.)
        .color(t.text)
        .fill(t.background)
        .radius(4.)
        .focus_ring(1.5, 1., t.accent)
        .on_edit(move |s: &mut Studio| {
            if let Some(picker) = s.forge.picker.as_mut() {
                &mut picker.search
            } else {
                unreachable!("picker open while editing")
            }
        })
        .on_input_change(|s: &mut Studio, tx| {
            // The shared machine drops the keyboard cursor on any real
            // query edit, which is exactly what keeps post-typing Enter
            // inert by contract.
            if let Some(picker) = s.forge.picker.as_mut() {
                let typed = picker.search.text.clone();
                picker.browser.set_query(typed);
            }
            tx.instant();
        })
        .on_input_key(move |s: &mut Studio, ev, tx| {
            if ev.key == rune::Key::Escape {
                close_picker(s, tx);
                return true;
            }
            if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo {
                return false;
            }
            match ev.key {
                rune::Key::Up => preview_step(s, target, -1, tx),
                rune::Key::Down => preview_step(s, target, 1, tx),
                _ => return false,
            }
            true
        })
        .on_submit(move |s: &mut Studio, tx| {
            // Enter in the search field activates the cursor row only;
            // with no cursor it is inert — no preview, no replacement.
            activate_cursor(s, target, tx);
        });

    let clear_enabled = browser_view.clear.enabled;
    let clear = fx::button(
        t,
        "forge-picker-clear",
        "Clear",
        56.,
        false,
        clear_enabled,
        |_| {},
    )
    .h(24.)
    .help(browser_view.clear.accessibility_help.clone());
    let clear = if clear_enabled {
        clear.on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
            if let Some(picker) = s.forge.picker.as_mut() {
                let selected = s
                    .forge
                    .editor
                    .as_ref()
                    .map(|e| e.draft.name().to_owned())
                    .unwrap_or_default();
                let library = picker.library.clone();
                picker.browser.clear_query_to_selection(&library, &selected);
                picker.search = TextEdit::default();
            }
            tx.focus("forge-picker-search", false);
            tx.instant();
        })
    } else {
        clear
    };

    let mut list = col().gap(FACTORY_BROWSER_SPACING);
    for item in &browser_view.items {
        match item {
            rizz_vm::forge::browser::FactoryBrowserItem::Group(group) => {
                list = list.child(
                    text(group.title.clone())
                        .font(CAPTION)
                        .color(t.secondary)
                        .max_lines(1)
                        .key(format!("forge-picker-group-{}", group.title))
                        .label(group.accessibility_label.clone())
                        .h(16.),
                );
            }
            rizz_vm::forge::browser::FactoryBrowserItem::Row(brow) => {
                let key = format!("forge-picker-row-{}", brow.match_index);
                let face = row()
                    .center_y()
                    .gap(6.)
                    .h(FACTORY_BROWSER_ROW_HEIGHT)
                    .padding(4.)
                    .radius(4.)
                    .fill(if brow.cursor {
                        t.accent.alpha(0.24)
                    } else if brow.selected {
                        t.accent.alpha(0.10)
                    } else {
                        Color::TRANSPARENT
                    })
                    .child(
                        text(brow.name.clone())
                            .font(LABEL)
                            .color(t.text)
                            .max_lines(1),
                    )
                    .child(spacer())
                    .child(
                        text(brow.metadata_summary.clone().unwrap_or_default())
                            .font(CAPTION)
                            .color(t.secondary)
                            .max_lines(1),
                    );
                let face = face
                    .key(key)
                    .role("option")
                    .label(brow.accessibility_label.clone())
                    .help(brow.accessibility_help.clone())
                    .checked(brow.selected)
                    .focus_ring(1.5, 1., t.accent);
                let match_index = brow.match_index;
                let expected = brow.name.clone();
                let expected_key = brow.name.clone();
                let face = face
                    .on_press(move |s: &mut Studio, tx: &mut rune::Tx| {
                        activate_row(s, target, match_index, &expected, tx);
                    })
                    .on_key_preview(move |s: &mut Studio, ev, tx| {
                        if ev.key == rune::Key::Enter && !ev.mods.shift {
                            activate_row(s, target, match_index, &expected_key, tx);
                            return true;
                        }
                        picker_key(s, target, &ev, tx)
                    });
                list = list.child(if ready { face.focusable(true) } else { face });
            }
        }
    }
    if browser_view.rows.is_empty() {
        list = list.child(
            text(browser_view.empty_text.clone())
                .font(LABEL)
                .color(t.secondary)
                .padding(6.),
        );
    }

    let status_text = if browser_view.query.is_empty() {
        factory_session_status(&e.draft).compact_text
    } else {
        browser_view.status_text.clone()
    };

    col()
        .key("forge-picker")
        .size(width, height)
        .padding(6.)
        .gap(4.)
        .fill(t.panel)
        .radius(t.panel_radius)
        .on_focus_within_change(|s: &mut Studio, within, tx| {
            // Cancel on focus loss: once the overlay has held focus, focus
            // leaving it entirely closes it without activation. No focus
            // steal — the musician's destination keeps focus.
            let close = if within {
                if let Some(picker) = s.forge.picker.as_mut() {
                    picker.had_focus = true;
                }
                false
            } else {
                s.forge.picker.as_ref().is_some_and(|p| p.had_focus)
            };
            if close {
                s.forge.picker = None;
                tx.instant();
            }
        })
        .child(row().center_y().gap(4.).child(search).child(clear))
        .child(
            col()
                .key("forge-picker-list")
                .size(width - 12., (height - 68.).max(40.))
                .scroll(rune::ScrollSpec::default())
                .child(list),
        )
        .child(
            text(status_text)
                .font(CAPTION)
                .color(t.secondary)
                .max_lines(1)
                .key("forge-picker-status")
                .label(browser_view.status_accessibility.clone()),
        )
}
