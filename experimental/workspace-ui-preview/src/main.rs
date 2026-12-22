//! Standalone preview harness for the reusable workspace chrome (UIW01).
//! Development fixture only: no Studio, no engine, no audio. The harness
//! plays the host role — it applies emitted intents to its own model truth
//! and re-supplies the passive view model — and records every intent in a
//! visible log so reviewers can watch exactly what the chrome emits. The
//! module itself never enters the Studio binary until Astra registers it.
#![forbid(unsafe_code)]

// The design token source is the same file the Studio binary compiles,
// included unmodified so `crate::design` resolves exactly as it will when
// Astra composes the module inside rizzdaw-rune.
#[path = "../../rune/src/design.rs"]
pub mod design;

#[allow(dead_code)]
#[path = "../../rune/src/studio/workspace_ui/mod.rs"]
mod workspace_ui;

use design::{CAPTION, Direction};
use rune::tok::space::{S2, S6};
use rune::{Cx, El, col, text};
use workspace_ui::{Host, Intent, Menu, MenuItem, State, Tab};

pub struct Preview {
    chrome: State,
    /// Every emitted intent, newest last — visible proof of the typed
    /// contract.
    log: Vec<String>,
    direction: Direction,
}

impl Default for Preview {
    fn default() -> Self {
        let mut notes = Tab::new("notes", "Notes");
        notes.modified = true;
        let mut devices = Tab::new("devices", "Devices");
        devices.disabled = Some("No audio device available".to_owned());
        let mut forge = Tab::new("forge", "Forge");
        forge.pinned = true;
        let mixer = Tab::new("mixer", "Mixer");
        let arrangement = Tab::new("arrangement", "Arrangement");
        let menus = vec![
            Menu {
                key: "view".to_owned(),
                label: "View".to_owned(),
                items: vec![
                    MenuItem {
                        shortcut_hint: Some("Ctrl+1".to_owned()),
                        ..MenuItem::new("arrangement", "Arrangement")
                    },
                    MenuItem {
                        shortcut_hint: Some("Ctrl+2".to_owned()),
                        ..MenuItem::new("notes", "Notes")
                    },
                    MenuItem {
                        shortcut_hint: Some("Ctrl+3".to_owned()),
                        ..MenuItem::new("mixer", "Mixer")
                    },
                ],
            },
            Menu {
                key: "panel".to_owned(),
                label: "Panel".to_owned(),
                items: vec![
                    MenuItem::new("pin", "Pin active tab"),
                    MenuItem::new("follow", "Follow active target"),
                    MenuItem {
                        key: "close-others".to_owned(),
                        label: "Close other tabs".to_owned(),
                        enabled: false,
                        shortcut_hint: None,
                    },
                ],
            },
        ];
        let chrome = State {
            tabs: vec![arrangement, notes, mixer, devices, forge],
            active: Some("arrangement".to_owned()),
            menus,
            focus: 0,
            open_menu: None,
            menu_cursor: 0,
        };
        Self {
            chrome,
            log: Vec::new(),
            direction: Direction::Instrument,
        }
    }
}

impl Host for Preview {
    fn workspace_ui(&self) -> &State {
        &self.chrome
    }
    fn workspace_ui_mut(&mut self) -> &mut State {
        &mut self.chrome
    }
    fn emit(&mut self, intent: Intent) {
        self.log.push(format!("{intent:?}"));
        // The host role: apply the intent to host-owned truth, which the
        // passive model then reflects. This is the integration contract in
        // miniature — the chrome itself never mutates the model.
        match intent {
            Intent::ActivateTab { tab } => {
                self.chrome.active = Some(tab);
            }
            Intent::TogglePin { tab } => {
                if let Some(tb) = self.chrome.tabs.iter_mut().find(|t| t.key == tab) {
                    tb.pinned = !tb.pinned;
                }
            }
            Intent::ToggleFollow { tab } => {
                if let Some(tb) = self.chrome.tabs.iter_mut().find(|t| t.key == tab) {
                    tb.follow = !tb.follow;
                }
            }
            Intent::ToggleMaximize { tab } => {
                if let Some(tb) = self.chrome.tabs.iter_mut().find(|t| t.key == tab) {
                    tb.maximized = !tb.maximized;
                }
            }
            Intent::MenuAction { .. } => {}
        }
    }
}

fn view(s: &Preview, _cx: &mut Cx<Preview>) -> El {
    let t = s.direction.tokens();
    let mut root = col()
        .key("wui-preview")
        .fill(t.background)
        .child(workspace_ui::menu::bar::<Preview>(s, t))
        .child(workspace_ui::strip::view::<Preview>(s, t));
    if !s.log.is_empty() {
        let mut log = col().padding(S6).gap(S2 / 2.0).child(
            text("Emitted intents").font(CAPTION).color(t.secondary),
        );
        for line in s.log.iter().rev().take(8).rev() {
            log = log.child(text(line.clone()).font(CAPTION).color(t.accent));
        }
        root = root.child(log);
    }
    // The dropdown overlay mounts last: paint and hit order above the bar.
    root.child(workspace_ui::menu::overlay::<Preview>(s, t))
}

fn main() {
    rune::run(rune::AppSpec::new(
        "RizzDAW / workspace chrome preview",
        (1920.0, 1080.0),
        Preview::default,
        view,
    ));
}

#[cfg(test)]
mod harness_tests;
