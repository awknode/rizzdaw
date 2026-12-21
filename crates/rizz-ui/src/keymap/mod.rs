//! The single keyboard-shortcut table (R-UI-08) and the command registry.
//!
//! [`COMMANDS`] lists every command that the palette (R-UI-05), menus and
//! shortcuts can invoke. Each entry has at most one shortcut. Help →
//! Shortcuts renders this same table, so the displayed bindings cannot drift
//! from the real ones.

use egui::{Context, Key, KeyboardShortcut, Modifiers};

/// Identifies a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[allow(missing_docs)]
pub enum CommandId {
    // Transport
    PlayStop,
    ReturnToStart,
    ToggleLoop,
    LoopSelection,
    LoopOne,
    LoopTwo,
    LoopFour,
    LoopEight,
    MidiStudio,
    Drums,
    MixMap,
    Ideas,
    AgentLink,
    Sampler,
    Record,
    GoToStart,
    GoToEnd,
    // Edit
    Undo,
    Redo,
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    Split,
    Consolidate,
    EditSelectedClip,
    NudgeLeft,
    NudgeRight,
    NudgeUp,
    NudgeDown,
    Crossfade,
    ToggleAutoCrossfade,
    SelectAll,
    PreviousTrack,
    NextTrack,
    FirstTrack,
    LastTrack,
    PreviousClip,
    NextClip,
    FirstClip,
    LastClip,
    // File
    NewProject,
    OpenProject,
    Save,
    SaveAs,
    ImportAudio,
    // View
    CommandPalette,
    ToggleBottomDock,
    ToggleBrowser,
    ToggleInspector,
    ShowMixer,
    ToggleMixerWindow,
    ShowDevices,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleOverview,
    ToggleReduceMotion,
    // Help / developer
    ShowShortcuts,
    About,
    ToggleDevOverlay,
    StyleGallery,
}

/// Command group, used for headings in Help → Shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Group {
    Transport,
    Navigate,
    Edit,
    File,
    View,
    Help,
}

impl Group {
    /// Display name.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Transport => "Transport",
            Self::Navigate => "Navigate",
            Self::Edit => "Edit",
            Self::File => "File",
            Self::View => "View",
            Self::Help => "Help",
        }
    }
}

/// One row of the command table.
#[derive(Debug, Clone, Copy)]
pub struct CommandSpec {
    /// The command.
    pub id: CommandId,
    /// Human label shown in the palette and menus.
    pub label: &'static str,
    /// Group heading.
    pub group: Group,
    /// Default shortcut, if any.
    pub shortcut: Option<KeyboardShortcut>,
    /// Extra search keywords for the palette.
    pub keywords: &'static str,
}

const NONE: Modifiers = Modifiers::NONE;
const ALT: Modifiers = Modifiers::ALT;
const CTRL: Modifiers = Modifiers::COMMAND;
const CTRL_SHIFT: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: true,
    mac_cmd: false,
    command: true,
};

const fn sc(modifiers: Modifiers, key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(modifiers, key))
}

macro_rules! cmd {
    ($id:ident, $label:literal, $group:ident, $sc:expr, $kw:literal) => {
        CommandSpec {
            id: CommandId::$id,
            label: $label,
            group: Group::$group,
            shortcut: $sc,
            keywords: $kw,
        }
    };
}

/// The one shortcut table (R-UI-08).
pub const COMMANDS: &[CommandSpec] = &[
    cmd!(
        PlayStop,
        "Play / Stop",
        Transport,
        sc(NONE, Key::Space),
        "start pause transport"
    ),
    cmd!(
        ReturnToStart,
        "Return to Start",
        Transport,
        sc(NONE, Key::Enter),
        "rewind home"
    ),
    cmd!(
        ToggleLoop,
        "Toggle Loop",
        Transport,
        sc(NONE, Key::L),
        "cycle repeat"
    ),
    cmd!(
        LoopSelection,
        "Loop Selection",
        Transport,
        None,
        "cycle selected clips"
    ),
    cmd!(LoopOne, "Loop 1 bar", Transport, None, "repeat playhead"),
    cmd!(LoopTwo, "Loop 2 bars", Transport, None, "repeat playhead"),
    cmd!(LoopFour, "Loop 4 bars", Transport, None, "repeat playhead"),
    cmd!(LoopEight, "Loop 8 bars", Transport, None, "repeat playhead"),
    cmd!(
        MidiStudio,
        "MIDI Studio",
        Transport,
        sc(ALT, Key::Num1),
        "studio notes"
    ),
    cmd!(
        Drums,
        "Drums",
        Transport,
        sc(ALT, Key::Num2),
        "studio beat pattern step sequencer"
    ),
    cmd!(
        MixMap,
        "Mix Map",
        View,
        sc(ALT, Key::Num5),
        "studio routing groups buses sends echo room duck automation volume pan"
    ),
    cmd!(
        Ideas,
        "Ideas",
        View,
        sc(ALT, Key::Num6),
        "studio local assistant track fade pan filter quieter send duck recipe"
    ),
    cmd!(
        Sampler,
        "Sampler",
        Transport,
        sc(ALT, Key::Num3),
        "studio sample"
    ),
    cmd!(
        Record,
        "Record",
        Transport,
        sc(ALT, Key::Num4),
        "studio capture microphone"
    ),
    cmd!(
        GoToStart,
        "Go to Project Start",
        Transport,
        sc(NONE, Key::Home),
        "beginning"
    ),
    cmd!(
        GoToEnd,
        "Go to Project End",
        Transport,
        sc(NONE, Key::End),
        "finish"
    ),
    cmd!(
        Crossfade,
        "Toggle Crossfade on Selection",
        Edit,
        None,
        "audio blend overlap"
    ),
    cmd!(
        ToggleAutoCrossfade,
        "Toggle Automatic Crossfades",
        Edit,
        None,
        "audio blend overlap"
    ),
    cmd!(Undo, "Undo", Edit, sc(CTRL, Key::Z), "revert back"),
    cmd!(Redo, "Redo", Edit, sc(CTRL, Key::Y), "again forward"),
    cmd!(Copy, "Copy", Edit, sc(CTRL, Key::C), "clipboard"),
    cmd!(Cut, "Cut", Edit, sc(CTRL, Key::X), "clipboard"),
    cmd!(Paste, "Paste", Edit, sc(CTRL, Key::V), "clipboard insert"),
    cmd!(
        Duplicate,
        "Duplicate",
        Edit,
        sc(CTRL, Key::D),
        "clone repeat"
    ),
    cmd!(
        Delete,
        "Delete",
        Edit,
        sc(NONE, Key::Delete),
        "remove erase"
    ),
    cmd!(
        Split,
        "Split at Playhead",
        Edit,
        sc(NONE, Key::S),
        "cut razor scissors"
    ),
    cmd!(
        Consolidate,
        "Consolidate clips",
        Edit,
        sc(CTRL, Key::J),
        "merge join glue combine selected midi notes audio region"
    ),
    cmd!(
        EditSelectedClip,
        "Open selected clip in Studio",
        Edit,
        sc(CTRL, Key::E),
        "clip piano roll midi notes drums beat steps sampler audio"
    ),
    cmd!(
        NudgeLeft,
        "Nudge Left",
        Edit,
        sc(NONE, Key::ArrowLeft),
        "move earlier grid"
    ),
    cmd!(
        NudgeRight,
        "Nudge Right",
        Edit,
        sc(NONE, Key::ArrowRight),
        "move later grid"
    ),
    cmd!(
        NudgeUp,
        "Move to Track Above",
        Edit,
        sc(NONE, Key::ArrowUp),
        "move"
    ),
    cmd!(
        NudgeDown,
        "Move to Track Below",
        Edit,
        sc(NONE, Key::ArrowDown),
        "move"
    ),
    cmd!(
        SelectAll,
        "Select All",
        Edit,
        sc(CTRL, Key::A),
        "everything"
    ),
    cmd!(
        PreviousTrack,
        "Select Previous Track",
        Navigate,
        sc(ALT, Key::ArrowUp),
        "navigate arrangement lane above"
    ),
    cmd!(
        NextTrack,
        "Select Next Track",
        Navigate,
        sc(ALT, Key::ArrowDown),
        "navigate arrangement lane below"
    ),
    cmd!(
        FirstTrack,
        "Select First Track",
        Navigate,
        sc(ALT, Key::PageUp),
        "navigate arrangement top lane"
    ),
    cmd!(
        LastTrack,
        "Select Last Track",
        Navigate,
        sc(ALT, Key::PageDown),
        "navigate arrangement bottom lane"
    ),
    cmd!(
        PreviousClip,
        "Select Previous Clip",
        Navigate,
        sc(ALT, Key::ArrowLeft),
        "navigate arrangement earlier"
    ),
    cmd!(
        NextClip,
        "Select Next Clip",
        Navigate,
        sc(ALT, Key::ArrowRight),
        "navigate arrangement later"
    ),
    cmd!(
        FirstClip,
        "Select First Clip on Track",
        Navigate,
        sc(ALT, Key::Home),
        "navigate arrangement start"
    ),
    cmd!(
        LastClip,
        "Select Last Clip on Track",
        Navigate,
        sc(ALT, Key::End),
        "navigate arrangement end"
    ),
    cmd!(
        NewProject,
        "New Project",
        File,
        sc(CTRL, Key::N),
        "create blank"
    ),
    cmd!(
        OpenProject,
        "Open Project…",
        File,
        sc(CTRL, Key::O),
        "load file"
    ),
    cmd!(Save, "Save", File, sc(CTRL, Key::S), "write store"),
    cmd!(
        SaveAs,
        "Save As…",
        File,
        sc(CTRL_SHIFT, Key::S),
        "write copy"
    ),
    cmd!(
        ImportAudio,
        "Import Audio…",
        File,
        None,
        "add files wav sample"
    ),
    cmd!(
        AgentLink,
        "Agent Link…",
        File,
        None,
        "pair connect disconnect local live transport status mcp"
    ),
    cmd!(
        CommandPalette,
        "Command Palette",
        View,
        sc(CTRL, Key::K),
        "search actions"
    ),
    cmd!(
        ToggleBottomDock,
        "Toggle Bottom Dock",
        View,
        sc(NONE, Key::Tab),
        "mixer devices panel"
    ),
    cmd!(
        ToggleBrowser,
        "Toggle Browser",
        View,
        None,
        "files sidebar panel"
    ),
    cmd!(ShowMixer, "Show Mixer", View, None, "channels faders"),
    cmd!(
        ToggleMixerWindow,
        "Mixer in separate window",
        View,
        sc(CTRL_SHIFT, Key::M),
        "detach pop out bring back dock"
    ),
    cmd!(
        ToggleInspector,
        "Toggle Inspector",
        View,
        sc(NONE, Key::I),
        "clip track properties position duration trim fades gain pan routing panel"
    ),
    cmd!(ShowDevices, "Show Devices", View, None, "chain effects"),
    cmd!(
        ZoomIn,
        "Zoom In",
        View,
        sc(CTRL, Key::Equals),
        "magnify timeline"
    ),
    cmd!(ZoomOut, "Zoom Out", View, sc(CTRL, Key::Minus), "timeline"),
    cmd!(
        ZoomReset,
        "Zoom to Fit",
        View,
        sc(CTRL, Key::Num0),
        "reset timeline"
    ),
    cmd!(
        ToggleOverview,
        "Toggle Arrangement Overview",
        View,
        None,
        "timeline navigator minimap pan zoom"
    ),
    cmd!(
        ToggleReduceMotion,
        "Toggle Reduce Motion",
        View,
        None,
        "animation accessibility"
    ),
    cmd!(
        About,
        "About RizzDAW",
        Help,
        None,
        "version credits license repository issues"
    ),
    cmd!(
        ShowShortcuts,
        "Keyboard Shortcuts",
        Help,
        None,
        "keys bindings keymap help"
    ),
    cmd!(
        ToggleDevOverlay,
        "Developer Overlay",
        Help,
        sc(NONE, Key::F12),
        "frame time debug fps"
    ),
    cmd!(
        StyleGallery,
        "Style Gallery",
        Help,
        None,
        "widgets design debug"
    ),
];

/// Looks up a command spec.
#[must_use]
pub fn spec(id: CommandId) -> &'static CommandSpec {
    COMMANDS
        .iter()
        .find(|c| c.id == id)
        .expect("every CommandId has a COMMANDS row")
}

/// Formats a shortcut as Windows-style text, e.g. `Ctrl+Shift+S`.
#[must_use]
pub fn format_shortcut(sc: &KeyboardShortcut) -> String {
    let mut s = String::new();
    let m = sc.modifiers;
    if m.command || m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    let key = match sc.logical_key {
        Key::Equals => "+".to_owned(),
        Key::Minus => "−".to_owned(),
        Key::Num0 => "0".to_owned(),
        Key::ArrowLeft => "←".to_owned(),
        Key::ArrowRight => "→".to_owned(),
        Key::ArrowUp => "↑".to_owned(),
        Key::ArrowDown => "↓".to_owned(),
        k => k.name().to_owned(),
    };
    s.push_str(&key);
    s
}

/// Shortcut text of a command, if it has one.
#[must_use]
pub fn shortcut_text(id: CommandId) -> Option<String> {
    spec(id).shortcut.as_ref().map(format_shortcut)
}

fn is_tool(id: CommandId) -> bool {
    use CommandId::*;
    matches!(id, MidiStudio | Drums | Sampler | Record | MixMap | Ideas)
}

/// Consume tool launch chords before a focused editor can treat digits as pad
/// hits. Ignore auto-repeat and require exact modifiers (not AltGr or Shift).
#[must_use]
pub fn pressed_tool(ctx: &Context) -> Option<CommandId> {
    if ctx.text_edit_focused()
        || ctx.any_popup_open()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return None;
    }
    let mut tool = None;
    ctx.input_mut(|i| {
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                repeat,
                ..
            } = event
            else {
                return true;
            };
            if !modifiers.alt {
                return true;
            }
            let Some(row) = COMMANDS.iter().find(|row| {
                is_tool(row.id)
                    && row.shortcut.is_some_and(|sc| {
                        sc.logical_key == *key && modifiers.matches_exact(sc.modifiers)
                    })
            }) else {
                return true;
            };
            if !repeat {
                tool = Some(row.id);
            }
            false
        })
    });
    tool
}

/// Returns the commands whose shortcuts were pressed this frame, consuming
/// the key events.
///
/// Single-key shortcuts (no Ctrl/Alt) are ignored while a widget has keyboard
/// focus or a text field is being edited, so typing and keyboard navigation
/// keep working. Tab toggles the dock only when no widget is focused; once a
/// widget has focus, Tab moves focus as usual.
#[must_use]
pub fn pressed_commands(ctx: &Context) -> Vec<CommandId> {
    let focused = ctx.memory(|m| m.focused().is_some()) || ctx.egui_wants_keyboard_input();
    // Opening an editor transfers focus. Keep text fields and host dialogs in control.
    let editing_text = ctx.text_edit_focused();
    let editor_blocked = editing_text
        || ctx.any_popup_open()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some());
    let mut out = Vec::new();
    out.extend(pressed_tool(ctx));
    ctx.input_mut(|i| {
        // egui's consume_shortcut accepts additional Alt/Shift. Never let a
        // blocked or unbound navigation chord fall through to a destructive
        // nudge (or Home/End seek). Keep repeated presses in input order.
        if !focused && !editor_blocked && i.focused && !i.pointer.any_down() {
            i.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                else {
                    return true;
                };
                if let Some(c) = COMMANDS.iter().find(|c| {
                    navigation_key(c)
                        && c.shortcut.is_some_and(|sc| {
                            sc.logical_key == *key && modifiers.matches_exact(sc.modifiers)
                        })
                }) {
                    out.push(c.id);
                    return false;
                }
                true
            });
        }
        // Longest modifier sets first, so Ctrl+Shift+S wins over Ctrl+S.
        let mut rows: Vec<&CommandSpec> = COMMANDS
            .iter()
            .filter(|c| c.shortcut.is_some() && !is_tool(c.id) && !navigation_key(c))
            .collect();
        rows.sort_by_key(|c| {
            let m = c.shortcut.map(|s| s.modifiers).unwrap_or_default();
            std::cmp::Reverse(u8::from(m.shift) + u8::from(m.command) + u8::from(m.alt))
        });
        for c in rows {
            let Some(sc) = c.shortcut else { continue };
            // A held chord must not repeatedly create and destroy the child.
            // Like the child viewport, match the exact registered modifiers.
            if c.id == CommandId::ToggleMixerWindow {
                if i.focused && !editor_blocked {
                    let before = i.events.len();
                    i.events.retain(|event| {
                        !matches!(event, egui::Event::Key {
                            key, modifiers, pressed: true, repeat: false, ..
                        } if *key == sc.logical_key && modifiers.matches_exact(sc.modifiers))
                    });
                    if i.events.len() != before {
                        out.push(c.id);
                    }
                }
                continue;
            }
            if matches!(c.id, CommandId::EditSelectedClip | CommandId::Consolidate)
                && editor_blocked
            {
                continue;
            }
            if c.id == CommandId::ZoomIn && editing_text {
                continue;
            }
            let plain = !sc.modifiers.command && !sc.modifiers.alt && !sc.modifiers.ctrl;
            if plain && focused && sc.logical_key != Key::F12 {
                continue;
            }
            // egui matches logical Plus with or without Shift. Consume both
            // spellings even if they arrive together, but dispatch only once.
            let plus = c.id == CommandId::ZoomIn && i.consume_key(sc.modifiers, Key::Plus);
            if i.consume_shortcut(&sc) || plus {
                out.push(c.id);
            }
        }
    });
    out
}

/// A native mixer viewport owns a separate input stream. Do not take
/// timeline shortcuts or eat events destined for a text editor or popup.
pub(crate) fn mixer_commands(ctx: &Context) -> Vec<CommandId> {
    use CommandId::*;
    if ctx.text_edit_focused()
        || ctx.any_popup_open()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return Vec::new();
    }
    let mut commands = Vec::new();
    ctx.input_mut(|i| {
        if !i.focused {
            return;
        }
        i.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if let Some(row) = COMMANDS.iter().find(|row| {
                matches!(
                    row.id,
                    PlayStop | Undo | Redo | Save | SaveAs | ToggleMixerWindow
                ) && row.shortcut.is_some_and(|sc| {
                    sc.logical_key == *key && modifiers.matches_exact(sc.modifiers)
                })
            }) {
                commands.push(row.id);
                return false;
            }
            true
        });
    });
    commands
}

fn navigation_key(c: &CommandSpec) -> bool {
    use CommandId::*;
    c.group == Group::Navigate
        || matches!(
            c.id,
            NudgeLeft | NudgeRight | NudgeUp | NudgeDown | GoToStart | GoToEnd
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_command_has_one_row() {
        let ids: HashSet<_> = COMMANDS.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), COMMANDS.len());
    }

    #[test]
    fn root_mixer_toggle_requires_focus_and_exact_nonrepeated_chord() {
        let ctx = Context::default();
        ctx.input_mut(|i| {
            i.focused = false;
            for (modifiers, repeat) in [
                (CTRL_SHIFT | ALT, false),
                (CTRL_SHIFT, true),
                (CTRL_SHIFT, false),
            ] {
                i.events.push(egui::Event::Key {
                    key: Key::M,
                    physical_key: None,
                    modifiers,
                    pressed: true,
                    repeat,
                });
            }
        });
        assert!(pressed_commands(&ctx).is_empty());
        ctx.input_mut(|i| i.focused = true);
        assert_eq!(pressed_commands(&ctx), [CommandId::ToggleMixerWindow]);
        assert!(pressed_commands(&ctx).is_empty());
        assert_eq!(ctx.input(|i| i.events.len()), 2);
    }

    #[test]
    fn child_matches_only_global_chords_and_consumes_them_once() {
        let ctx = Context::default();
        ctx.input_mut(|i| {
            i.focused = false;
            for (key, modifiers) in [
                (Key::M, CTRL_SHIFT),
                (Key::Space, NONE),
                (Key::ArrowLeft, ALT),
                (Key::S, CTRL_SHIFT),
                (Key::M, CTRL_SHIFT | ALT),
            ] {
                i.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    modifiers,
                    pressed: true,
                    repeat: false,
                });
            }
        });
        assert!(mixer_commands(&ctx).is_empty());
        ctx.input_mut(|i| i.focused = true);
        use CommandId::*;
        assert_eq!(mixer_commands(&ctx), [ToggleMixerWindow, PlayStop, SaveAs]);
        assert!(mixer_commands(&ctx).is_empty());
        assert_eq!(ctx.input(|i| i.events.len()), 2);
    }

    #[test]
    fn no_duplicate_shortcuts() {
        let mut seen = HashSet::new();
        for c in COMMANDS {
            if let Some(sc) = c.shortcut {
                assert!(seen.insert(format_shortcut(&sc)), "duplicate {}", c.label);
            }
        }
    }

    #[test]
    fn tool_chords_do_not_retrigger_or_swallow_plain_pad_keys() {
        let ctx = Context::default();
        for (modifiers, repeat, expected, stays) in [
            (ALT, false, Some(CommandId::Drums), false),
            (ALT, true, None, false),
            (ALT | CTRL, false, None, true),
            (ALT | Modifiers::SHIFT, false, None, true),
            (NONE, false, None, true),
        ] {
            ctx.input_mut(|i| {
                i.events = vec![egui::Event::Key {
                    key: Key::Num2,
                    physical_key: None,
                    pressed: true,
                    repeat,
                    modifiers,
                }]
            });
            assert_eq!(
                pressed_commands(&ctx),
                expected.into_iter().collect::<Vec<_>>()
            );
            assert_eq!(ctx.input(|i| i.key_pressed(Key::Num2)), stays);
        }
    }

    #[test]
    fn navigation_chords_are_exact_and_never_fall_back_to_nudge_or_seek() {
        let ctx = Context::default();
        let keys = [
            (ALT, Key::ArrowRight),
            (ALT, Key::ArrowDown),
            (ALT, Key::ArrowRight),
            (ALT | Modifiers::SHIFT, Key::ArrowLeft),
            (ALT | CTRL, Key::ArrowUp),
            (ALT | Modifiers::SHIFT, Key::End),
        ];
        ctx.input_mut(|i| {
            i.focused = true;
            for (modifiers, key) in keys {
                i.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                });
            }
        });
        use CommandId::*;
        assert_eq!(pressed_commands(&ctx), [NextClip, NextTrack, NextClip]);
        assert_eq!(ctx.input(|i| i.events.len()), 3);
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("fader")));
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: Key::ArrowLeft,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: ALT,
            })
        });
        assert!(pressed_commands(&ctx).is_empty());
        assert_eq!(ctx.input(|i| i.events.len()), 4);
    }

    #[test]
    fn zoom_in_consumes_plus_and_equals_once_per_frame() {
        let ctx = Context::default();
        for keys in [
            &[(CTRL, Key::Equals)][..],
            &[(CTRL, Key::Plus)],
            &[(CTRL_SHIFT, Key::Plus)],
            &[(CTRL, Key::Equals), (CTRL_SHIFT, Key::Plus)],
        ] {
            ctx.input_mut(|i| {
                for &(modifiers, key) in keys {
                    i.events.push(egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    });
                }
            });
            assert_eq!(pressed_commands(&ctx), [CommandId::ZoomIn], "{keys:?}");
            assert!(pressed_commands(&ctx).is_empty());
        }
    }

    #[test]
    fn text_edit_keeps_ctrl_e_and_zoom_in_keys() {
        let mut h = egui_kittest::Harness::builder()
            .with_context_setup(crate::theme::install)
            .build_ui_state(
                |ui, state: &mut (String, Vec<CommandId>)| {
                    state.1.extend(pressed_commands(ui.ctx()));
                    let name = ui.label("Track name");
                    ui.text_edit_singleline(&mut state.0)
                        .labelled_by(name.id)
                        .request_focus();
                },
                (String::new(), vec![]),
            );
        h.run_steps(3);
        for (modifiers, key) in [
            (ALT, Key::Num3),
            (ALT, Key::ArrowRight),
            (ALT, Key::Home),
            (ALT, Key::PageUp),
            (CTRL, Key::E),
            (CTRL, Key::Equals),
            (CTRL, Key::Plus),
            (CTRL_SHIFT, Key::Plus),
        ] {
            h.key_press_modifiers(modifiers, key);
            h.run_steps(2);
            assert!(h.state().1.is_empty());
        }
    }

    #[test]
    fn r_ui_08_bindings() {
        let t = |id| shortcut_text(id).expect("bound");
        assert_eq!(t(CommandId::PlayStop), "Space");
        assert_eq!(t(CommandId::ReturnToStart), "Enter");
        assert_eq!(t(CommandId::ToggleLoop), "L");
        assert_eq!(t(CommandId::GoToStart), "Home");
        assert_eq!(t(CommandId::GoToEnd), "End");
        assert_eq!(t(CommandId::Undo), "Ctrl+Z");
        assert_eq!(t(CommandId::Redo), "Ctrl+Y");
        assert_eq!(t(CommandId::Copy), "Ctrl+C");
        assert_eq!(t(CommandId::Cut), "Ctrl+X");
        assert_eq!(t(CommandId::Paste), "Ctrl+V");
        assert_eq!(t(CommandId::Duplicate), "Ctrl+D");
        assert_eq!(t(CommandId::Delete), "Delete");
        assert_eq!(t(CommandId::Split), "S");
        assert_eq!(t(CommandId::EditSelectedClip), "Ctrl+E");
        assert_eq!(t(CommandId::MidiStudio), "Alt+1");
        assert_eq!(t(CommandId::Drums), "Alt+2");
        assert_eq!(t(CommandId::Sampler), "Alt+3");
        assert_eq!(t(CommandId::Record), "Alt+4");
        assert_eq!(t(CommandId::MixMap), "Alt+5");
        assert_eq!(t(CommandId::Ideas), "Alt+6");
        assert_eq!(t(CommandId::NudgeLeft), "←");
        assert_eq!(t(CommandId::NextClip), "Alt+→");
        assert_eq!(t(CommandId::PreviousClip), "Alt+←");
        assert_eq!(t(CommandId::NextTrack), "Alt+↓");
        assert_eq!(t(CommandId::PreviousTrack), "Alt+↑");
        assert_eq!(t(CommandId::FirstTrack), "Alt+PageUp");
        assert_eq!(t(CommandId::LastTrack), "Alt+PageDown");
        assert_eq!(t(CommandId::FirstClip), "Alt+Home");
        assert_eq!(t(CommandId::LastClip), "Alt+End");
        assert_eq!(t(CommandId::SelectAll), "Ctrl+A");
        assert_eq!(t(CommandId::Save), "Ctrl+S");
        assert_eq!(t(CommandId::SaveAs), "Ctrl+Shift+S");
        assert_eq!(t(CommandId::OpenProject), "Ctrl+O");
        assert_eq!(t(CommandId::NewProject), "Ctrl+N");
        assert_eq!(t(CommandId::CommandPalette), "Ctrl+K");
        assert_eq!(t(CommandId::ToggleBottomDock), "Tab");
        assert_eq!(t(CommandId::ZoomIn), "Ctrl++");
        assert_eq!(t(CommandId::ZoomOut), "Ctrl+−");
        assert_eq!(t(CommandId::ZoomReset), "Ctrl+0");
    }
}
