//! Application menus: a menu bar of anchored dropdown overlays consolidating
//! what used to be scattered chrome buttons.
//!
//! Design, distilled from the menubar-model desktop DAWs (Bitwig, Live 12's
//! integrated menu bar) and keyboard-first productivity apps (Linear, VS
//! Code):
//!
//! - One level of hierarchy, sections split by separators only: screen
//!   readers treat anything that is not an item, group or separator as noise
//!   (WAI-ARIA `menu` role contract).
//! - Every item shows its shortcut in a trailing dim column, so picking from
//!   the menu today teaches the key for tomorrow.
//! - Toggles are `menuitemcheckbox` and pages `menuitemradio` with real
//!   checked state; inapplicable actions stay visible but unavailable
//!   (`aria-disabled`, still focusable) so their existence is discoverable.
//! - Arrows move focus (wrapping), Enter/Space activates, Escape or a click
//!   outside light-dismisses and focus returns to the trigger. Left/Right
//!   walk the menu bar itself.
//! - Long menus (View carries every workspace and tool page) fit the window
//!   and scroll, rather than growing columns or nested submenus.
use super::{Page, Palette, Studio, session};
use rune::{Align, El, HasPopup, Key, Side, Transition, Tx, el};
use std::cell::Cell;

const ROW: f32 = 28.;
const SEP: f32 = 9.;
const PAD: f32 = 6.;
const WIDTH: f32 = 252.;
const BAR_H: f32 = 32.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Menu {
    File,
    Edit,
    View,
    Transport,
    Help,
}

const MENUS: [(Menu, &str); 5] = [
    (Menu::File, "File"),
    (Menu::Edit, "Edit"),
    (Menu::View, "View"),
    (Menu::Transport, "Transport"),
    (Menu::Help, "Help"),
];

/// Trigger widths in unscaled points, in [`MENUS`] order.
const TRIGGER_W: [f32; 5] = [46., 44., 50., 80., 48.];

/// Trigger rectangles `[x0, y0, x1, y1]` in scaled window points, sharing the
/// bar's layout math with the scrim's press hit-test so a press landing on a
/// trigger while a menu is open switches instead of merely dismissing.
fn trigger_rects(u: f32) -> [(Menu, [f32; 4]); 5] {
    let mut x = 8. * u;
    let mut out = [(Menu::File, [0.; 4]); 5];
    for (i, (menu, _)) in MENUS.into_iter().enumerate() {
        let w = TRIGGER_W[i] * u;
        out[i] = (menu, [x, 0., x + w, BAR_H * u]);
        x += w + 2. * u;
    }
    out
}

pub struct State {
    open: Option<Menu>,
    /// Keyboard/hover highlight position within the open menu's items.
    hot: usize,
    /// Pixel scroll offset of a menu taller than its window-fitted height.
    scroll: f32,
    /// Viewport height the last layout pass gave the open menu, for
    /// scroll-into-view during keyboard navigation. Mirrors the arrangement's
    /// `visible_rows` write-during-layout pattern.
    viewport: Cell<f32>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            open: None,
            hot: 0,
            scroll: 0.,
            viewport: Cell::new(200.),
        }
    }
}

impl State {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
    pub fn close(&mut self) {
        self.open = None;
    }
}

pub fn open(s: &mut Studio, menu: Menu) {
    if s.prompt.is_none() && !s.commands.is_open() && !s.dock.modal() && !s.link.open {
        s.menus = State {
            open: Some(menu),
            ..Default::default()
        };
    }
}

fn toggle(s: &mut Studio, tx: &mut Tx, menu: Menu) {
    if s.menus.open == Some(menu) {
        s.menus.close();
    } else {
        open(s, menu);
    }
    tx.instant();
}

enum Role {
    Action,
    Check(bool),
    Radio(bool),
}

struct Item {
    key: &'static str,
    label: String,
    shortcut: &'static str,
    role: Role,
    enabled: bool,
}

enum Entry {
    Item(Item),
    Separator,
}

impl Entry {
    fn item(
        key: &'static str,
        label: impl Into<String>,
        shortcut: &'static str,
        enabled: bool,
    ) -> Self {
        Entry::Item(Item {
            key,
            label: label.into(),
            shortcut,
            role: Role::Action,
            enabled,
        })
    }
    fn check(
        key: &'static str,
        label: impl Into<String>,
        shortcut: &'static str,
        on: bool,
    ) -> Self {
        Entry::Item(Item {
            key,
            label: label.into(),
            shortcut,
            role: Role::Check(on),
            enabled: true,
        })
    }
    fn radio(
        key: &'static str,
        label: impl Into<String>,
        shortcut: &'static str,
        on: bool,
    ) -> Self {
        Entry::Item(Item {
            key,
            label: label.into(),
            shortcut,
            role: Role::Radio(on),
            enabled: true,
        })
    }
}

/// Display names double as wayfinding labels in the strip below the header.
pub fn page_name(page: Page) -> &'static str {
    match page {
        Page::Arrange => "Arrange",
        Page::Mixer => "Mixer",
        Page::Devices => "Devices",
        Page::Edit => "Edit",
        Page::Notes => "MIDI notes",
        Page::Drums => "Drums",
        Page::Browser => "Browser",
        Page::Routing => "Mix Map",
        Page::Sampler => "Sampler",
        Page::Output => "Export",
        Page::Automation => "Automation",
        Page::Stretch => "Stretch",
        Page::Bounce => "Bounce",
        Page::Comp => "Comp",
        Page::Relink => "Relink",
        Page::Record => "Record",
        Page::Plugins => "Plugins",
        Page::Tracks => "Tracks",
        Page::Settings => "Settings",
        Page::Ideas => "Ideas",
    }
}

/// The page navigation entries shared by the View menu. Active state mirrors
/// the workspace tab logic the menus replace: mixer, devices and browser are
/// zone toggles in the unified window, everything else is a full page.
fn pages(s: &Studio) -> Vec<(&'static str, Page, &'static str, bool)> {
    use super::layout::BottomTab;
    let zone = |tab: BottomTab, page: Page| {
        (s.page == Page::Arrange && s.layout.bottom_open && s.layout.bottom_tab == tab)
            || s.page == page
    };
    [
        ("arrange", Page::Arrange, "Ctrl+1", s.page == Page::Arrange),
        (
            "mixer",
            Page::Mixer,
            "Ctrl+2",
            zone(BottomTab::Mixer, Page::Mixer),
        ),
        (
            "devices",
            Page::Devices,
            "Ctrl+3",
            zone(BottomTab::Devices, Page::Devices),
        ),
        ("edit", Page::Edit, "Ctrl+4", s.page == Page::Edit),
        ("notes", Page::Notes, "Ctrl+5", s.page == Page::Notes),
        ("drums", Page::Drums, "Ctrl+6", s.page == Page::Drums),
        ("browser", Page::Browser, "Ctrl+7", {
            (s.page == Page::Arrange && s.layout.browser_open) || s.page == Page::Browser
        }),
        ("routing", Page::Routing, "Ctrl+9", s.page == Page::Routing),
        ("sampler", Page::Sampler, "Alt+3", s.page == Page::Sampler),
    ]
    .into_iter()
    .collect()
}

fn entries(s: &Studio, menu: Menu) -> Vec<Entry> {
    use Entry::Separator as Sep;
    let (item, check, radio) = (Entry::item, Entry::check, Entry::radio);
    match menu {
        Menu::File => {
            let mut list = vec![
                item("new-project", "New project…", "Ctrl+N", true),
                item("open-project", "Open…", "Ctrl+O", true),
                Sep,
                item("menu-save", "Save", "Ctrl+S", true),
                item("save-as", "Save as…", "Ctrl+Shift+S", true),
                item("save-copy", "Save a copy", "", true),
                Sep,
                item("import", "Import audio…", "Ctrl+I", true),
                item("menu-import-midi", "Import MIDI file…", "", true),
                item("export", "Export / output…", "Ctrl+8", true),
            ];
            if s.recovery.candidate().is_some() {
                list.push(Sep);
                list.push(item("recover", "Recover autosave", "", true));
            }
            list.push(Sep);
            list.push(item("menu-quit", "Quit RizzDAW", "", true));
            list
        }
        Menu::Edit => {
            let undo = s.song.ctl.undo_stack().can_undo();
            let redo = s.song.ctl.undo_stack().can_redo();
            vec![
                item("edit-undo", "Undo", "Ctrl+Z", undo),
                item("edit-redo", "Redo", "Ctrl+Y", redo),
                Sep,
                item("menu-cut", "Cut", "Ctrl+X", true),
                item("menu-copy", "Copy", "Ctrl+C", true),
                item("menu-paste", "Paste at playhead", "Ctrl+V", true),
                item("menu-duplicate", "Duplicate", "Ctrl+D", true),
                item("menu-delete", "Delete", "Delete", true),
                item("menu-select-all", "Select all", "Ctrl+A", true),
                Sep,
                item("menu-split", "Split at playhead", "S", true),
                item("menu-consolidate", "Consolidate clips", "Ctrl+J", true),
            ]
        }
        Menu::View => {
            let mut list: Vec<Entry> = pages(s)
                .into_iter()
                .map(|(key, page, keys, active)| radio(key, page_name(page), keys, active))
                .collect();
            list.push(Sep);
            for (key, page) in [
                ("automation", Page::Automation),
                ("stretch", Page::Stretch),
                ("menu-bounce-page", Page::Bounce),
                ("comp", Page::Comp),
                ("menu-relink-page", Page::Relink),
                ("record", Page::Record),
                ("plugins", Page::Plugins),
                ("tracks", Page::Tracks),
                ("ideas", Page::Ideas),
                ("settings", Page::Settings),
            ] {
                list.push(radio(key, page_name(page), "", page == s.page));
            }
            list.push(Sep);
            let style = match s.style {
                super::Style::Precision => "Precision",
                super::Style::Instrument => "Instrument",
                super::Style::Minimal => "Minimal",
            };
            list.extend([
                item("menu-zoom-in", "Zoom in", "Ctrl++", true),
                item("menu-zoom-out", "Zoom out", "Ctrl+−", true),
                item("menu-zoom-fit", "Fit song", "Ctrl+0", true),
                Sep,
                check("menu-follow", "Follow playhead", "", s.follow),
                check(
                    "menu-overview",
                    "Song overview",
                    "",
                    !s.settings.hide_overview,
                ),
                check(
                    "menu-bottom-panel",
                    "Bottom panel",
                    "Tab",
                    s.page == Page::Arrange && s.layout.bottom_open,
                ),
                check(
                    "menu-inspector",
                    "Clip inspector",
                    "I",
                    s.layout.bottom_open
                        && s.layout.bottom_tab == super::layout::BottomTab::Editor
                        && s.page == Page::Arrange,
                ),
                check(
                    "menu-reduced-motion",
                    "Reduced motion",
                    "",
                    s.settings.reduced,
                ),
                Sep,
                Entry::item("appearance", format!("Appearance: {style}   ›"), "", true),
            ]);
            list
        }
        Menu::Transport => vec![
            item("menu-play-stop", "Play / stop", "Space", true),
            item("menu-play-pause", "Play / pause", "Shift+Space", true),
            item("menu-return", "Return to start", "Home", true),
            Sep,
            check("menu-loop", "Loop", "L", s.song.doc().loop_enabled()),
            Sep,
            item("menu-tempo-up", "Increase tempo", "", true),
            item("menu-tempo-down", "Decrease tempo", "", true),
            item("menu-record", "Record audio…", "Alt+4", true),
        ],
        Menu::Help => vec![
            item("menu-commands", "Command palette…", "Ctrl+K", true),
            item("menu-help", "Keyboard shortcuts", "", true),
            item("menu-styles", "Style gallery…", "", true),
            Sep,
            item("menu-link", "Agent Link / pairing…", "", true),
            item("menu-diagnostics", "Developer diagnostics", "F12", true),
            item("menu-about", "Settings / audio / About…", "", true),
        ],
    }
}

/// Every action a menu item can run. Item activation closes the menu first,
/// then performs the same operation the consolidated chrome buttons and
/// command palette entries already exposed — this is a reorganization of
/// existing functionality, not new behaviour.
fn execute(s: &mut Studio, tx: &mut Tx, key: &str) {
    s.menus.close();
    tx.instant();
    match key {
        "new-project" => session::save_dialog(s, tx, true),
        "open-project" => session::open(s, tx),
        "menu-save" => s.save_current(tx),
        "save-as" => session::save_dialog(s, tx, false),
        "save-copy" => s.save(),
        "import" => session::import_dialog(s, tx),
        "menu-import-midi" => super::notes::import(s, tx),
        "export" => s.switch(Page::Output),
        "recover" => {
            if let Some(path) = s.recovery.candidate().map(|p| p.to_owned()) {
                s.request(session::Transition::Open(path), tx);
            }
        }
        "menu-quit" => s.request(session::Transition::Quit, tx),
        "edit-undo" => s.run(|c| c.undo().map(drop)),
        "edit-redo" => s.run(|c| c.redo().map(drop)),
        "menu-cut" => edit_action(s, "cut"),
        "menu-copy" => edit_action(s, "copy"),
        "menu-paste" => edit_action(s, "paste"),
        "menu-duplicate" => edit_action(s, "duplicate"),
        "menu-delete" => edit_action(s, "delete"),
        "menu-select-all" => edit_action(s, "select-all"),
        "menu-split" => edit_action(s, "split"),
        "menu-consolidate" => super::bounce::consolidate(s),
        "menu-zoom-in" => {
            s.switch(Page::Arrange);
            s.zoom_at(true, None);
        }
        "menu-zoom-out" => {
            s.switch(Page::Arrange);
            s.zoom_at(false, None);
        }
        "menu-zoom-fit" => {
            s.switch(Page::Arrange);
            s.zoom = 1;
            s.left = 0.;
        }
        "menu-follow" => {
            s.follow = !s.follow;
            s.notice = if s.follow {
                "Playhead follow on"
            } else {
                "Playhead follow off"
            }
            .into();
        }
        "menu-overview" => super::settings::overview(s),
        "menu-bottom-panel" => super::bottom::toggle(s),
        "menu-inspector" => super::bottom::select_keep_editor(s),
        "menu-reduced-motion" => super::settings::motion(s),
        "appearance" => {
            s.style = match s.style {
                super::Style::Precision => super::Style::Instrument,
                super::Style::Instrument => super::Style::Minimal,
                super::Style::Minimal => super::Style::Precision,
            };
        }
        "menu-play-stop" => s.play_stop(),
        "menu-play-pause" => s.toggle(),
        "menu-return" => s.seek(0),
        "menu-loop" => s.apply_action("loop"),
        "menu-tempo-up" => s.apply_action("tempo-up"),
        "menu-tempo-down" => s.apply_action("tempo-down"),
        "menu-record" => s.switch(Page::Record),
        "menu-commands" => super::commands::open(s),
        "menu-help" => super::dock::help(s),
        "menu-styles" => super::dock::styles(s),
        "menu-link" => super::link::show(s),
        "menu-diagnostics" => super::dock::diagnostics(s),
        "menu-about" => s.switch(Page::Settings),
        page_key => {
            if let Some((_, page, _, _)) = pages(s).into_iter().find(|(k, _, _, _)| *k == page_key)
            {
                match page {
                    Page::Mixer => super::bottom::select(s, super::layout::BottomTab::Mixer),
                    Page::Devices => super::bottom::select(s, super::layout::BottomTab::Devices),
                    Page::Browser => s.toggle_browser(),
                    _ => s.switch(page),
                }
            } else {
                let tool = match page_key {
                    "automation" => Some(Page::Automation),
                    "stretch" => Some(Page::Stretch),
                    "menu-bounce-page" => Some(Page::Bounce),
                    "comp" => Some(Page::Comp),
                    "menu-relink-page" => Some(Page::Relink),
                    "record" => Some(Page::Record),
                    "plugins" => Some(Page::Plugins),
                    "tracks" => Some(Page::Tracks),
                    "ideas" => Some(Page::Ideas),
                    "settings" => Some(Page::Settings),
                    _ => None,
                };
                if let Some(page) = tool {
                    s.switch(page);
                }
            }
        }
    }
}

/// Clip edits share the command palette's semantics: they act on the
/// arrangement selection, dropping into the Edit page when invoked elsewhere.
fn edit_action(s: &mut Studio, action: &'static str) {
    if !matches!(s.page, Page::Arrange | Page::Edit) {
        s.switch(Page::Edit);
    }
    s.apply_action(action);
}

fn item_index(entries: &[Entry], key: &str) -> Option<usize> {
    entries.iter().position(|e| match e {
        Entry::Item(item) => item.key == key,
        Entry::Separator => false,
    })
}

/// Vertical geometry of one entry in unscaled points: top edge and height.
fn entry_y(entries: &[Entry], index: usize) -> (f32, f32) {
    let mut y = PAD;
    for (i, entry) in entries.iter().enumerate() {
        let h = match entry {
            Entry::Item(_) => ROW,
            Entry::Separator => SEP,
        };
        if i == index {
            return (y, h);
        }
        y += h;
    }
    (y, 0.)
}

fn content_height(entries: &[Entry]) -> f32 {
    PAD + entries
        .iter()
        .map(|e| match e {
            Entry::Item(_) => ROW,
            Entry::Separator => SEP,
        })
        .sum::<f32>()
}

fn item_keys(entries: &[Entry]) -> Vec<&'static str> {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::Item(item) => Some(item.key),
            Entry::Separator => None,
        })
        .collect()
}

/// Move keyboard focus to the item at `target` in items-only order, then
/// scroll the focused row into view. Disabled items stay focusable per the
/// ARIA menu pattern: they are discoverable, read as unavailable, and simply
/// do not activate.
fn focus_item(s: &mut Studio, tx: &mut Tx, menu: Menu, target: usize) {
    let list = entries(s, menu);
    let keys = item_keys(&list);
    if keys.is_empty() {
        return;
    }
    let next = target.min(keys.len() - 1);
    s.menus.hot = next;
    let key = keys[next];
    tx.focus(key, true);
    if let Some(index) = item_index(&list, key) {
        let (top, h) = entry_y(&list, index);
        let view = s.menus.viewport.get();
        let scroll = s.menus.scroll;
        if top < scroll + PAD {
            s.menus.scroll = (top - PAD).max(0.);
        } else if top + h > scroll + view {
            s.menus.scroll = top + h - view;
        }
    }
    tx.instant();
}

/// Activate the roving item, as Enter or Space would on a focused menu item.
fn activate_hot(s: &mut Studio, tx: &mut Tx, menu: Menu) {
    let list = entries(s, menu);
    let keys = item_keys(&list);
    if let Some(key) = keys.get(s.menus.hot).copied() {
        let enabled = list.iter().any(|e| match e {
            Entry::Item(item) => item.key == key && item.enabled,
            Entry::Separator => false,
        });
        if enabled {
            execute(s, tx, key);
        }
    }
}

/// Arrow stepping wraps; Home/End and the page keys clamp through the wrap.
fn step_focus(s: &mut Studio, tx: &mut Tx, menu: Menu, step: isize) {
    let count = item_keys(&entries(s, menu)).len();
    if count == 0 {
        return;
    }
    let n = count as isize;
    let hot = s.menus.hot.min(count - 1) as isize;
    let next = (hot + step).rem_euclid(n) as usize;
    focus_item(s, tx, menu, next);
}

/// The menu bar row: triggers on the left, quick-edit and the command palette
/// entry on the right. Height [`BAR_H`].
pub fn bar(s: &Studio, p: &Palette, w: f32) -> El {
    let u = p.scale;
    let mut row = el()
        .key("menu-bar")
        .role("menubar")
        .label("Application menus")
        .size(w, BAR_H * u)
        .fill(p.panel)
        .border_sides([0., 0., 1., 0.], p.grid);
    for ((menu, name), (_, rect)) in MENUS.into_iter().zip(trigger_rects(u)) {
        let shown = s.menus.open == Some(menu);
        let key = format!("menu-{}", name.to_ascii_lowercase());
        let trigger = el()
            .key(key.clone())
            .role("button")
            .label(format!("{name} menu"))
            .focusable(true)
            .expanded(shown)
            .has_popup(HasPopup::Menu)
            .controls("menu-popup")
            .size((rect[2] - rect[0]).max(1.), 24. * u)
            .center()
            .radius(4. * u)
            .fill(if shown { p.accent } else { p.panel })
            .hover_fill(if shown {
                p.accent
            } else {
                p.grid.mix(p.ink, 0.12)
            })
            .focus_ring(2., 1., p.accent)
            .on_press(move |s: &mut Studio, tx: &mut Tx| toggle(s, tx, menu))
            .on_hover_change(move |s: &mut Studio, hovering, tx| {
                // Menubar light-switch: while a menu is open, hovering a
                // sibling trigger adopts it, as desktop menu bars do. The
                // overlay's scrim passes hover through, so this fires.
                if hovering && s.menus.open.is_some() && s.menus.open != Some(menu) {
                    open(s, menu);
                    tx.instant();
                }
            })
            .child(p.label(name, 12.5, 650., if shown { p.bg } else { p.ink }));
        row = row.child(trigger.absolute(rect[0], 4. * u));
    }
    // Right cluster: undo/redo quick access, dirty state, palette entry.
    let mut right = w - 10. * u;
    let commands_w = 132. * u;
    right -= commands_w;
    row = row.child(
        p.control(
            "commands",
            "Commands   Ctrl+K",
            132.,
            false,
            super::commands::open,
        )
        .absolute(right, 2. * u),
    );
    // Placed right to left: Redo outermost, Undo to its left, so the pair
    // reads Undo then Redo in the conventional order.
    for (name, undo, enabled) in [
        ("Redo", false, s.song.ctl.undo_stack().can_redo()),
        ("Undo", true, s.song.ctl.undo_stack().can_undo()),
    ] {
        right -= 64. * u;
        let button = if enabled {
            p.control(name, name, 58., false, move |s| {
                s.run(|c| {
                    if undo {
                        c.undo()?;
                    } else {
                        c.redo()?;
                    }
                    Ok(())
                })
            })
        } else {
            el().key(name)
                .size(58. * u, 28. * u)
                .center()
                .aria_disabled(true)
                .label(format!(
                    "{name} (nothing to {})",
                    if undo { "undo" } else { "redo" }
                ))
                .child(p.label(name, 12., 500., p.dim))
        };
        row = row.child(button.absolute(right, 2. * u));
    }
    if s.song.ctl.undo_stack().is_dirty() || s.song.ctl.plugin_changes_pending() {
        right -= 62. * u;
        row = row.child(
            p.label("Edited  ●", 11., 650., p.accent)
                .key("dirty-indicator")
                .absolute(right, 9. * u),
        );
    }
    row
}

/// Dismiss the open menu, returning focus to its trigger with `tx` when the
/// dismissal came from the keyboard.
pub fn dismiss(s: &mut Studio, tx: &mut Tx, ring: bool) {
    if let Some(menu) = s.menus.open.take() {
        let name = MENUS
            .into_iter()
            .find(|(m, _)| *m == menu)
            .map(|(_, n)| n)
            .unwrap_or("Menu");
        tx.return_focus(format!("menu-{}", name.to_ascii_lowercase()), ring);
        tx.instant();
    }
}

/// The open menu's overlay layer: a window-sized press scrim below the
/// dropdown plus the anchored dropdown itself. Mounted at the root so it
/// escapes the chrome's clipping.
///
/// The scrim follows the non-modal menubar pattern (as native Win32/GTK
/// menu bars and rune-kit's `Menubar`): hover passes through it, so trigger
/// hover-switching keeps working, and presses on it are swallowed — except a
/// press landing on a menu trigger, which the scrim forwards as a switch (or
/// a close on the open menu's own trigger), hit-tested against the bar's
/// known trigger geometry. Escape light-dismisses wherever focus sits.
pub fn overlay(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let Some(menu) = s.menus.open else {
        return el();
    };
    let u = p.scale;
    let name = MENUS
        .into_iter()
        .find(|(m, _)| *m == menu)
        .map(|(_, n)| n)
        .unwrap_or("Menu");
    let trigger = format!("menu-{}", name.to_ascii_lowercase());
    let list = entries(s, menu);
    let content = content_height(&list) * u;
    let avail = (h - (BAR_H + 16.) * u).max(120. * u);
    let height = content.min(avail);
    s.menus.viewport.set(height / u);
    let max_scroll = (content - height).max(0.) / u;
    let scroll = s.menus.scroll.clamp(0., max_scroll);

    let scrim = el()
        .key("menu-scrim")
        .role("none")
        .absolute(0., 0.)
        .size(w, h)
        .hover_passes_below()
        .press_on_down()
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            let hit = tx.press_point().and_then(|point| {
                trigger_rects(u).into_iter().find_map(|(m, rect)| {
                    (point.window_x >= rect[0]
                        && point.window_x < rect[2]
                        && point.window_y >= rect[1]
                        && point.window_y < rect[3])
                        .then_some(m)
                })
            });
            match hit {
                // Pressing the open menu's own trigger toggles it closed.
                Some(m) if m == menu => dismiss(s, tx, false),
                // Pressing a sibling trigger adopts its menu in one press.
                Some(m) => {
                    open(s, m);
                    tx.instant();
                }
                // Anything else is swallowed: the menu closes and the
                // arrangement below never sees the press.
                None => dismiss(s, tx, false),
            }
        })
        .on_wheel(|s: &mut Studio, _, tx| {
            dismiss(s, tx, false);
            true
        });

    let mut popup = el()
        .key("menu-popup")
        .role("menu")
        .label(format!("{name} menu"))
        .on_press(|_: &mut Studio, _: &mut Tx| {})
        .on_escape(|s: &mut Studio, tx| dismiss(s, tx, true))
        .size(WIDTH * u, height)
        .fill(p.panel)
        .radius(7. * u)
        .border(1., p.grid)
        .clip_rounded(7. * u)
        .shadow(8., 24., p.bg.alpha(0.5))
        .anchored_fit(trigger, Side::Bottom, Align::Start, 3. * u)
        .anchored_margin(6. * u)
        .transition(
            Transition::scale_anchor(0.97, rune::Vec2::new(0.15, 0.0))
                .combined(Transition::opacity()),
        )
        .transition_motion(
            rune::Curve::tween(0.11, rune::Easing::EASE_OUT),
            rune::Curve::tween(0.07, rune::Easing::EASE_IN),
        )
        .on_wheel(move |s: &mut Studio, ev, tx| {
            if ev.cancelled {
                return true;
            }
            let step = ev.ticks.map_or(ev.dy / u, |t| t * ROW);
            let list = entries(s, menu);
            let max = (content_height(&list) - s.menus.viewport.get()).max(0.);
            let next = (s.menus.scroll - step).clamp(0., max);
            if next != s.menus.scroll {
                s.menus.scroll = next;
                tx.instant();
            }
            true
        })
        .key_layer(move |s: &mut Studio, ev, tx| {
            if ev.mods.cmd || ev.mods.alt {
                return false;
            }
            match ev.key {
                // Activation resolves through the roving position rather than
                // focus activation semantics (AppKit sends Return to the
                // default button); disabled items simply do not activate.
                Key::Enter => activate_hot(s, tx, menu),
                Key::Text(ref k) if k == " " => activate_hot(s, tx, menu),
                Key::Down => step_focus(s, tx, menu, 1),
                Key::Up => step_focus(s, tx, menu, -1),
                Key::Home => focus_item(s, tx, menu, 0),
                Key::End => focus_item(s, tx, menu, usize::MAX),
                Key::PageDown => step_focus(s, tx, menu, 8),
                Key::PageUp => step_focus(s, tx, menu, -8),
                Key::Right | Key::Left => {
                    let dir = if ev.key == Key::Right { 1 } else { -1 };
                    let pos = MENUS.iter().position(|(m, _)| *m == menu).unwrap_or(0) as isize;
                    let n = MENUS.len() as isize;
                    let (next, _) = MENUS[(pos + dir).rem_euclid(n) as usize];
                    open(s, next);
                    tx.instant();
                }
                _ => return false,
            }
            true
        });

    for (index, entry) in list.iter().enumerate() {
        let Entry::Item(item) = entry else {
            let (top, _) = entry_y(&list, index);
            popup = popup.child(
                el().size((WIDTH - 20.) * u, 1.)
                    .absolute(10. * u, (top + SEP / 2. - scroll) * u)
                    .fill(p.grid),
            );
            continue;
        };
        let (top, _) = entry_y(&list, index);
        let y = (top - scroll) * u;
        if y + ROW * u < 0. || y > height {
            continue;
        }
        let key = item.key;
        let (role, checked) = match item.role {
            Role::Action => ("menuitem", None),
            Role::Check(on) => ("menuitemcheckbox", Some(on)),
            Role::Radio(on) => ("menuitemradio", Some(on)),
        };
        let mut row = el()
            .key(key)
            .role(role)
            .label(if item.shortcut.is_empty() {
                item.label.clone()
            } else {
                format!("{} {}", item.label, item.shortcut)
            })
            .size((WIDTH - 12.) * u, (ROW - 4.) * u)
            .radius(4. * u)
            .focusable(true)
            .aria_disabled(!item.enabled)
            .hover_fill(if item.enabled {
                p.accent.alpha(0.16)
            } else {
                p.panel
            })
            .focus_fill(if item.enabled {
                p.accent.alpha(0.22)
            } else {
                p.grid.alpha(0.35)
            })
            .on_focus_change(move |s: &mut Studio, focused, _| {
                if focused {
                    let keys = item_keys(&entries(s, menu));
                    if let Some(pos) = keys.iter().position(|k| *k == key) {
                        s.menus.hot = pos;
                    }
                }
            })
            .on_hover_change(move |_: &mut Studio, hovering, tx| {
                if hovering {
                    tx.focus(key, false);
                }
            })
            .on_mount(move |_: &mut Studio, tx| {
                if index == 0 {
                    tx.focus(key, false);
                }
            });
        if let Some(on) = checked {
            row = row.checked(on);
        }
        if item.enabled {
            row = row.on_press(move |s: &mut Studio, tx: &mut Tx| execute(s, tx, key));
        }
        let ink = if item.enabled { p.ink } else { p.dim };
        // Checkzone: checkboxes and radios draw a tick when on; the column
        // stays reserved so labels align across the whole menu.
        let mut children = el().size((WIDTH - 12.) * u, (ROW - 4.) * u);
        if checked == Some(true) {
            children = children.child(p.label("✓", 12., 700., p.accent).absolute(6. * u, 4. * u));
        }
        children = children.child(
            p.label(&item.label, 12.5, 550., ink)
                .absolute(22. * u, 5. * u),
        );
        if !item.shortcut.is_empty() {
            children = children.child(
                p.label(item.shortcut, 10.5, 550., p.dim)
                    .absolute((WIDTH - 12. - 86.) * u, 7. * u),
            );
        }
        popup = popup.child(row.child(children.absolute(0., 0.)).absolute(6. * u, y));
    }
    el().key("menu-layer")
        .absolute(0., 0.)
        .size(w, h)
        .child(scrim)
        .child(popup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, KeyEvent, Runtime};

    fn runtime() -> anyhow::Result<Runtime<Studio>> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        Ok(Runtime::new(
            Studio::new(crate::Score::load(&path, true)?),
            crate::view,
            (1280., 720.),
            Env::new(true, 1.),
        ))
    }

    fn key(rt: &mut Runtime<Studio>, k: Key) {
        let event = KeyEvent::from(k);
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.016);
    }

    #[test]
    fn menu_opens_executes_and_light_dismisses() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        rt.frame(0.);
        assert!(rt.find("menu-popup").is_none());
        rt.click("menu-file");
        assert!(rt.find("menu-popup").is_some());
        // Open the View menu and activate a page: navigation happens, menu closes.
        rt.click("menu-view");
        assert!(rt.find("menu-popup").is_some());
        rt.click("notes");
        rt.frame(0.016);
        assert!(rt.state.page == Page::Notes);
        assert!(!rt.state.menus.is_open());
        // Disabled undo cannot activate but stays discoverable.
        rt.click("menu-edit");
        assert!(rt.find("edit-undo").is_some());
        let doc = rt.state.song.doc().clone();
        rt.click("edit-undo");
        rt.frame(0.016);
        assert!(std::sync::Arc::ptr_eq(&doc, rt.state.song.doc()));
        // Escape dismisses without activating anything.
        assert!(
            rt.state.menus.is_open(),
            "disabled item keeps the menu open"
        );
        key(&mut rt, Key::Escape);
        rt.frame(0.016);
        assert!(!rt.state.menus.is_open());
        Ok(())
    }

    #[test]
    fn keyboard_walks_items_wraps_and_runs_enter() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        rt.frame(0.);
        rt.click("menu-view");
        for _ in 0..4 {
            key(&mut rt, Key::Down);
        }
        key(&mut rt, Key::Enter);
        rt.frame(0.016);
        assert!(rt.state.page == Page::Notes, "{}", rt.state.notice);
        assert!(!rt.state.menus.is_open());
        // Right/Left walk the bar itself.
        rt.click("menu-file");
        key(&mut rt, Key::Right);
        assert!(rt.find("edit-undo").is_some(), "right adopts the Edit menu");
        key(&mut rt, Key::Left);
        assert!(rt.find("new-project").is_some(), "left returns to File");
        // In the View menu, Up from the first item (Arrange) wraps to the
        // last (Appearance), and Enter cycles the style.
        rt.click("menu-view");
        assert!(matches!(rt.state.style, super::super::Style::Precision));
        key(&mut rt, Key::Up);
        key(&mut rt, Key::Enter);
        rt.frame(0.016);
        assert!(matches!(rt.state.style, super::super::Style::Instrument));
        assert!(!rt.state.menus.is_open());
        Ok(())
    }

    #[test]
    fn toggles_reflect_and_flip_real_state() -> anyhow::Result<()> {
        let mut rt = runtime()?;
        rt.frame(0.);
        assert!(rt.state.follow);
        rt.click("menu-view");
        rt.click("menu-follow");
        rt.frame(0.016);
        assert!(!rt.state.follow);
        assert!(!rt.state.menus.is_open());
        // Afterglow ships with the loop on; the menu check reflects that and
        // activation flips it.
        assert!(rt.state.song.doc().loop_enabled());
        rt.click("menu-transport");
        rt.click("menu-loop");
        rt.frame(0.016);
        assert!(!rt.state.song.doc().loop_enabled());
        // Undo enabled state tracks the edit history.
        rt.click("menu-edit");
        assert!(rt.find("edit-undo").is_some());
        rt.click("edit-undo");
        rt.frame(0.016);
        assert!(rt.state.song.doc().loop_enabled());
        Ok(())
    }
}
