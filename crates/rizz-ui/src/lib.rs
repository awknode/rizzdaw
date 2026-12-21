//! RizzDAW user interface: design system, widget kit, main-window shell
//! (SPEC §6, task T-15).
//!
//! - [`theme`]: design tokens (§6.2), bundled fonts and icons, motion helpers.
//! - [`widgets`]: the widget kit, including the GPU waveform renderer.
//! - [`app_shell`]: the transport bar, arrange shell, docks and dialogs.
//! - [`palette`]: the command palette (R-UI-05).
//! - [`keymap`]: the one shortcut table (R-UI-08).
//! - [`toasts`]: toasts, banners and empty states (R-UI-07).
//! - [`dev`]: frame statistics and the F12 overlay (§6.6).
//! - [`model`]: the [`model::UiModel`] seam plus a mock model.

pub mod app_shell;
pub mod dev;
pub mod keymap;
pub mod model;
pub mod palette;
pub mod theme;
pub mod toasts;
pub mod views;
pub mod vm;
pub mod widgets;

pub use app_shell::{LayoutState, RizzUi};
pub use model::{MockModel, UiModel};
