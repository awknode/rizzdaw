//! The RizzDAW widget kit (SPEC §6.1, §6.5 item 6).
//!
//! Every interactive widget:
//! - has hover, active (pressed/dragged), keyboard-focus and disabled states;
//! - animates its state changes over 120 ms, or instantly with Reduce Motion;
//! - reports an AccessKit role, name and value through `Response::widget_info`;
//! - is reachable with Tab and operable from the keyboard.

pub mod button;
pub mod card;
pub mod fader;
pub mod knob;
pub mod meter;
pub mod tabs;
pub mod toggle;
pub mod units;
pub mod value_field;
pub mod waveform;

pub use button::{Button, ButtonKind};
pub use card::{Card, panel_header};
pub use fader::Fader;
pub use knob::{DoubleClick, Knob};
pub use meter::{Orientation, StereoMeter};
pub use toggle::Toggle;
pub use value_field::ValueField;

use egui::{Response, Ui};

use crate::theme;

/// Animated interaction state shared by all widgets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractState {
    /// Hover amount in `0..=1` (animated).
    pub hover: f32,
    /// Pressed or dragged right now.
    pub pressed: bool,
    /// Has keyboard focus.
    pub focused: bool,
    /// Enabled.
    pub enabled: bool,
}

impl InteractState {
    /// Computes the state of `response`.
    #[must_use]
    pub fn new(ui: &Ui, response: &Response, enabled: bool) -> Self {
        let hovered = enabled && (response.hovered() || response.dragged());
        let hover = theme::animate_bool(ui.ctx(), response.id.with("hover"), hovered);
        Self {
            hover,
            pressed: enabled && (response.is_pointer_button_down_on() || response.dragged()),
            focused: enabled && response.has_focus(),
            enabled,
        }
    }

    /// A fixed state, used by the style gallery to show every state at once.
    #[must_use]
    pub fn fixed(hover: bool, pressed: bool, focused: bool, enabled: bool) -> Self {
        Self {
            hover: if hover { 1.0 } else { 0.0 },
            pressed,
            focused,
            enabled,
        }
    }
}

/// Picks the accessible name: an explicit one, else the visible label.
#[must_use]
pub fn a11y_label(explicit: Option<&str>, label: Option<&str>) -> String {
    explicit.or(label).unwrap_or_default().to_owned()
}

/// Keeps arrow keys on a focused value widget (knob, fader, field) instead of
/// letting egui move focus with them.
pub fn lock_arrows(ui: &Ui, id: egui::Id) {
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            id,
            egui::EventFilter {
                tab: false,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: false,
            },
        );
    });
}
