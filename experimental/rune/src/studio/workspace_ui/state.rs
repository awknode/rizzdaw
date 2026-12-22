//! Passive view model and interaction-state reducer for the workspace
//! chrome. The model (tabs, active target, menus) is host-supplied truth:
//! the reducer never mutates it — it owns only interaction state (roving
//! focus, open menu, menu cursor) and emits typed intents. The host decides
//! what every intent means and re-supplies the model.

use rune::TextEdit;

/// One workspace tab. `key` is the stable identity every intent carries;
/// presentation order is the host's. All state booleans are display truth
/// supplied by the host — the chrome never invents them.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub key: String,
    pub title: String,
    /// Unsaved-changes indicator.
    pub modified: bool,
    /// Inert with this honest reason when `Some`; enabled when `None`.
    /// Disabled tabs never emit activation — they render dimmed and their
    /// reason is the accessibility help.
    pub disabled: Option<String>,
    pub pinned: bool,
    pub follow: bool,
    pub maximized: bool,
}

impl Tab {
    pub fn new(key: &str, title: &str) -> Self {
        Self {
            key: key.to_owned(),
            title: title.to_owned(),
            modified: false,
            disabled: None,
            pinned: false,
            follow: false,
            maximized: false,
        }
    }
}

/// One menu item. `shortcut_hint` is display-only teaching text — actual
/// shortcuts are always the host's; the chrome never binds global keys.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub key: String,
    pub label: String,
    /// Inapplicable actions stay visible but unavailable so their existence
    /// is discoverable; they never emit.
    pub enabled: bool,
    pub shortcut_hint: Option<String>,
}

impl MenuItem {
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            enabled: true,
            shortcut_hint: None,
        }
    }
}

/// One chrome menu: a trigger in the menu bar plus its flat item list.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub key: String,
    pub label: String,
    pub items: Vec<MenuItem>,
}

/// One reusable unit-entry value control (UIW02). `value` is host truth;
/// the control never mutates it locally — every change is an absolute
/// `SetValue` intent the host applies or refuses.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueControl {
    pub key: String,
    pub label: String,
    pub unit: Option<String>,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    /// Coarse arrow step in physical units; fine step is 1/10 of this.
    pub step: f32,
    pub value: f32,
}

impl ValueControl {
    pub fn clamp(&self, value: f32) -> f32 {
        value.clamp(self.min, self.max)
    }
}

/// Honest capability declaration for one chrome instance (UIW13). Every
/// flag defaults to `false`: a host that has not declared a capability
/// never sees the action — the chrome does not assume reorder or close is
/// meaningful everywhere. Astra's `Host::target_actions()` maps onto these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChromeCapabilities {
    /// Tabs may be reordered; reorder intents may be emitted.
    pub reorder: bool,
    /// Tabs may be closed; close intents may be emitted.
    pub close: bool,
}

/// The passive view model. Hosts write these fields directly whenever the
/// truth changes; interaction state below is the chrome's own.
#[derive(Clone, Debug, Default)]
pub struct State {
    // ---- passive model, host-supplied ----
    pub tabs: Vec<Tab>,
    /// Key of the active target tab, if any.
    pub active: Option<String>,
    pub menus: Vec<Menu>,
    /// What this instance honestly supports (UIW13). Host-supplied.
    pub capabilities: ChromeCapabilities,
    // ---- value controls, host-supplied truth (UIW02) ----
    pub values: Vec<ValueControl>,
    // ---- interaction state, chrome-owned ----
    /// Roving keyboard focus index into `tabs`.
    pub focus: usize,
    pub open_menu: Option<String>,
    pub menu_cursor: usize,
    /// Key of the value control currently in exact-entry mode.
    pub entry: Option<String>,
    /// Permanent entry buffer — never inside an Option. The framework
    /// writes through `on_edit` even for focus-off transitions delivered
    /// after cancellation, so the buffer must always exist.
    pub entry_edit: TextEdit,
    pub entry_error: Option<String>,
    /// Overflow selector open (UIW34): the strip is bounded — long strips
    /// window around the focus and the rest live behind this selector.
    pub overflow_open: bool,
    /// Host-supplied width budget for tab faces in points (UIW36): the
    /// window never mounts faces wider than this, so sibling toolbar
    /// controls are never clipped off-screen. 0 = unbounded (legacy).
    pub strip_width: f32,
}

/// Operator input, host- or view-delivered.
#[derive(Clone, Debug)]
pub enum Action {
    /// Move the roving tab focus, wrapping.
    MoveFocus(isize),
    FocusFirst,
    FocusLast,
    /// Activate the focused tab — emits nothing when it is disabled.
    ActivateFocused,
    /// Pointer activation of a tab by key.
    ClickTab(String),
    /// Toggle pin / follow / maximize on the currently active tab.
    TogglePin,
    ToggleFollow,
    ToggleMaximize,
    /// Open a menu, or close it when already open.
    ToggleMenu(String),
    CloseMenu,
    /// Move the menu cursor, wrapping over enabled and disabled items
    /// alike (inapplicable items stay focusable for discoverability).
    MoveMenuCursor(isize),
    /// Choose the item under the cursor — emits nothing when disabled.
    ActivateMenuItem,
    /// Pointer choice of a specific item.
    ClickMenuItem {
        menu: String,
        item: String,
    },
    // ---- value control actions (UIW02) ----
    BeginEntry {
        control: String,
        seed: String,
    },
    CommitEntry,
    CancelEntry,
    /// Arrow step in units of the control's coarse step (fine: 1/10).
    StepValue {
        control: String,
        delta: f32,
        fine: bool,
    },
    ResetValue {
        control: String,
    },
    /// Drag positioning / absolute target.
    SetValueAbsolute {
        control: String,
        value: f32,
    },
    // ---- multi-instance chrome actions (UIW13) ----
    /// Move a tab by key within the presentation order — a request only;
    /// the host owns the order.
    ReorderTab { tab: String, delta: isize },
    /// Reorder the roving-focused tab.
    ReorderFocused(isize),
    /// Close a tab by key — a request only; the host decides.
    CloseTab(String),
    CloseFocused,
    /// Toggle the bounded-strip overflow selector (UIW34).
    ToggleOverflow,
}

/// Typed output intents. Hosts own every consequence.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    ActivateTab {
        tab: String,
    },
    TogglePin {
        tab: String,
    },
    ToggleFollow {
        tab: String,
    },
    ToggleMaximize {
        tab: String,
    },
    MenuAction {
        menu: String,
        item: String,
    },
    /// Absolute value target for a control — the host applies or refuses.
    SetValue {
        control: String,
        value: f32,
    },
    /// Presentation-order move request. Never applied locally.
    ReorderTab { tab: String, delta: isize },
    /// Close request. Never applied locally — the tab list is host truth.
    CloseTab { tab: String },
}

fn activate(state: &State, key: &str) -> Option<Intent> {
    let tab = state.tabs.iter().find(|t| t.key == key)?;
    if tab.disabled.is_some() {
        // Honest inert: a disabled tab never emits, no matter the input path.
        return None;
    }
    Some(Intent::ActivateTab {
        tab: key.to_owned(),
    })
}

pub fn reduce(state: &mut State, action: Action) -> Vec<Intent> {
    match action {
        Action::MoveFocus(delta) => {
            let count = state.tabs.len();
            if count > 0 {
                state.focus = (state.focus as isize + delta).rem_euclid(count as isize) as usize;
            }
            vec![]
        }
        Action::FocusFirst => {
            state.focus = 0;
            vec![]
        }
        Action::FocusLast => {
            if !state.tabs.is_empty() {
                state.focus = state.tabs.len() - 1;
            }
            vec![]
        }
        Action::ActivateFocused => match state.tabs.get(state.focus) {
            Some(tab) => activate(state, &tab.key.clone()).into_iter().collect(),
            None => vec![],
        },
        Action::ClickTab(key) => {
            // Pointer activation also moves the roving focus onto the tab.
            if let Some(index) = state.tabs.iter().position(|t| t.key == key) {
                state.focus = index;
            }
            activate(state, &key).into_iter().collect()
        }
        Action::TogglePin => match state.active.clone() {
            Some(tab) => vec![Intent::TogglePin { tab }],
            None => vec![],
        },
        Action::ToggleFollow => match state.active.clone() {
            Some(tab) => vec![Intent::ToggleFollow { tab }],
            None => vec![],
        },
        Action::ToggleMaximize => match state.active.clone() {
            Some(tab) => vec![Intent::ToggleMaximize { tab }],
            None => vec![],
        },
        Action::ToggleMenu(key) => {
            if state.open_menu.as_deref() == Some(key.as_str()) {
                state.open_menu = None;
            } else if state.menus.iter().any(|m| m.key == key) {
                state.open_menu = Some(key);
                state.menu_cursor = 0;
            }
            vec![]
        }
        Action::CloseMenu => {
            state.open_menu = None;
            vec![]
        }
        Action::MoveMenuCursor(delta) => {
            if let Some(menu) = state
                .open_menu
                .as_ref()
                .and_then(|key| state.menus.iter().find(|m| &m.key == key))
            {
                let count = menu.items.len();
                if count > 0 {
                    state.menu_cursor =
                        (state.menu_cursor as isize + delta).rem_euclid(count as isize) as usize;
                }
            }
            vec![]
        }
        Action::ActivateMenuItem => {
            let Some(menu) = state
                .open_menu
                .as_ref()
                .and_then(|key| state.menus.iter().find(|m| &m.key == key))
            else {
                return vec![];
            };
            let Some(item) = menu.items.get(state.menu_cursor) else {
                return vec![];
            };
            if !item.enabled {
                return vec![];
            }
            let intent = Intent::MenuAction {
                menu: menu.key.clone(),
                item: item.key.clone(),
            };
            state.open_menu = None;
            vec![intent]
        }
        Action::ClickMenuItem { menu, item } => {
            let Some(menu_model) = state.menus.iter().find(|m| m.key == menu) else {
                return vec![];
            };
            let Some(item_model) = menu_model.items.iter().find(|i| i.key == item) else {
                return vec![];
            };
            if !item_model.enabled {
                return vec![];
            }
            if state.open_menu.as_deref() == Some(menu.as_str()) {
                state.open_menu = None;
            }
            vec![Intent::MenuAction { menu, item }]
        }
        Action::BeginEntry { control, seed } => {
            if let Some(_vc) = state.values.iter().find(|v| v.key == control) {
                state.entry = Some(control);
                state.entry_error = None;
                // Entry opens blank (the validated Manifold contract): the
                // musician types a fresh exact value rather than editing a
                // seed whose selection state the text model cannot express.
                state.entry_edit.replace_text(&seed);
            }
            vec![]
        }
        Action::CommitEntry => {
            let Some(control) = state.entry.clone() else {
                return vec![];
            };
            let Some(vc) = state.values.iter().find(|v| v.key == control) else {
                state.entry = None;
                return vec![];
            };
            match super::value::parse_entry(vc, &state.entry_edit.text) {
                Ok(value) => {
                    state.entry = None;
                    state.entry_error = None;
                    vec![Intent::SetValue { control, value }]
                }
                Err(error) => {
                    // Honest refusal: nothing mutates, the error shows in
                    // the still-open entry.
                    state.entry_error = Some(error);
                    vec![]
                }
            }
        }
        Action::CancelEntry => {
            state.entry = None;
            state.entry_error = None;
            vec![]
        }
        Action::StepValue {
            control,
            delta,
            fine,
        } => {
            let Some(vc) = state.values.iter().find(|v| v.key == control) else {
                return vec![];
            };
            let step = if fine { vc.step / 10.0 } else { vc.step };
            let value = vc.clamp(vc.value + delta * step);
            vec![Intent::SetValue { control, value }]
        }
        Action::ResetValue { control } => {
            let Some(vc) = state.values.iter().find(|v| v.key == control) else {
                return vec![];
            };
            vec![Intent::SetValue {
                control,
                value: vc.default,
            }]
        }
        Action::SetValueAbsolute { control, value } => {
            let Some(vc) = state.values.iter().find(|v| v.key == control) else {
                return vec![];
            };
            vec![Intent::SetValue {
                control,
                value: vc.clamp(value),
            }]
        }
        Action::ReorderTab { tab, delta } => {
            if !state.capabilities.reorder || delta == 0 {
                return vec![];
            }
            if !state.tabs.iter().any(|t| t.key == tab) {
                return vec![];
            }
            vec![Intent::ReorderTab { tab, delta }]
        }
        Action::ReorderFocused(delta) => match state.tabs.get(state.focus) {
            Some(tab) => {
                let key = tab.key.clone();
                reduce(state, Action::ReorderTab { tab: key, delta })
            }
            None => vec![],
        },
        Action::CloseTab(tab) => {
            if !state.capabilities.close {
                return vec![];
            }
            if !state.tabs.iter().any(|t| t.key == tab) {
                return vec![];
            }
            vec![Intent::CloseTab { tab }]
        }
        Action::CloseFocused => match state.tabs.get(state.focus) {
            Some(tab) => {
                let key = tab.key.clone();
                reduce(state, Action::CloseTab(key))
            }
            None => vec![],
        },
        Action::ToggleOverflow => {
            state.overflow_open = !state.overflow_open;
            vec![]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> State {
        State {
            tabs: vec![
                Tab::new("arrangement", "Arrangement"),
                Tab {
                    key: "notes".to_owned(),
                    title: "Notes".to_owned(),
                    modified: true,
                    ..Tab::new("notes", "Notes")
                },
                Tab {
                    key: "devices".to_owned(),
                    title: "Devices".to_owned(),
                    disabled: Some("No audio device available".to_owned()),
                    ..Tab::new("devices", "Devices")
                },
            ],
            active: Some("arrangement".to_owned()),
            menus: vec![Menu {
                key: "view".to_owned(),
                label: "View".to_owned(),
                items: vec![
                    MenuItem::new("arrangement", "Arrangement"),
                    MenuItem {
                        key: "mixer".to_owned(),
                        label: "Mixer".to_owned(),
                        enabled: false,
                        shortcut_hint: None,
                    },
                ],
            }],
            focus: 0,
            capabilities: ChromeCapabilities::default(),
            open_menu: None,
            menu_cursor: 0,
            values: vec![],
            entry: None,
            entry_edit: TextEdit::default(),
            entry_error: None,
            overflow_open: false,
            strip_width: 0.0,
        }
    }

    #[test]
    fn disabled_tab_never_activates_by_any_path() {
        let mut s = fixture();
        assert!(reduce(&mut s, Action::ClickTab("devices".to_owned())).is_empty());
        s.focus = 2;
        assert!(reduce(&mut s, Action::ActivateFocused).is_empty());
        // But the roving focus still lands on it — disabled is discoverable.
        assert_eq!(s.focus, 2);
    }

    #[test]
    fn focus_wraps_and_activation_carries_key() {
        let mut s = fixture();
        reduce(&mut s, Action::MoveFocus(-1));
        assert_eq!(s.focus, 2, "up wraps to last");
        reduce(&mut s, Action::MoveFocus(1));
        assert_eq!(s.focus, 0);
        let intents = reduce(&mut s, Action::ActivateFocused);
        assert_eq!(
            intents,
            vec![Intent::ActivateTab {
                tab: "arrangement".to_owned()
            }]
        );
    }

    #[test]
    fn toggles_target_active_tab_only() {
        let mut s = fixture();
        assert_eq!(
            reduce(&mut s, Action::TogglePin),
            vec![Intent::TogglePin {
                tab: "arrangement".to_owned()
            }]
        );
        s.active = None;
        assert!(
            reduce(&mut s, Action::ToggleMaximize).is_empty(),
            "no active tab: no intent"
        );
    }

    #[test]
    fn menu_cursor_wraps_and_disabled_item_never_emits() {
        let mut s = fixture();
        reduce(&mut s, Action::ToggleMenu("view".to_owned()));
        assert_eq!(s.open_menu.as_deref(), Some("view"));
        reduce(&mut s, Action::MoveMenuCursor(1));
        assert_eq!(s.menu_cursor, 1);
        assert!(
            reduce(&mut s, Action::ActivateMenuItem).is_empty(),
            "disabled item inert"
        );
        assert_eq!(
            s.open_menu.as_deref(),
            Some("view"),
            "menu stays open on inert choice"
        );
        reduce(&mut s, Action::MoveMenuCursor(1));
        assert_eq!(s.menu_cursor, 0, "cursor wraps");
        let intents = reduce(&mut s, Action::ActivateMenuItem);
        assert_eq!(
            intents,
            vec![Intent::MenuAction {
                menu: "view".to_owned(),
                item: "arrangement".to_owned()
            }]
        );
        assert_eq!(s.open_menu, None, "choosing closes the menu");
    }

    #[test]
    fn model_is_never_mutated_by_interaction() {
        let mut s = fixture();
        let before = s.tabs.clone();
        let active_before = s.active.clone();
        reduce(&mut s, Action::ClickTab("notes".to_owned()));
        reduce(&mut s, Action::TogglePin);
        reduce(&mut s, Action::ToggleMenu("view".to_owned()));
        reduce(
            &mut s,
            Action::ClickMenuItem {
                menu: "view".to_owned(),
                item: "arrangement".to_owned(),
            },
        );
        assert_eq!(s.tabs, before, "passive model untouched");
        assert_eq!(s.active, active_before, "active target is host truth");
    }
}
