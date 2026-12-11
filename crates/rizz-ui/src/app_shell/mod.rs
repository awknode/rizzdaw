//! The main window shell (SPEC §6.3).

pub mod arrange;
pub mod spike;
pub mod transport;

use crate::keymap::CommandId;
use crate::model::ModelAction;

/// User intents collected while drawing one frame; the shell dispatches them
/// after the views are drawn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intents {
    /// Commands (from buttons, menus, palette, shortcuts).
    pub commands: Vec<CommandId>,
    /// Direct model actions (fader moves, seeks, ...).
    pub actions: Vec<ModelAction>,
}

impl Intents {
    /// Queues a command.
    pub fn command(&mut self, id: CommandId) {
        self.commands.push(id);
    }
    /// Queues a model action.
    pub fn action(&mut self, a: ModelAction) {
        self.actions.push(a);
    }
}
