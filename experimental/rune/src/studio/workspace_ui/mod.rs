//! Reusable native workspace chrome (UIW01): tabs with active
//! target/follow/pin and maximized/modified/disabled state, plus menu-bar
//! menus operable by keyboard and click. The module is a passive view
//! model with typed intent callbacks, generic over the host `S` — it never
//! touches Studio, the engine or global shortcuts. Keys are scoped `wui-*`.
//!
//! Composition contract for the integrating host: mount [`menu::bar`] and
//! [`strip::view`] inside the chrome root, and mount [`menu::overlay`] as
//! the LAST child of that root so dropdown paint and hit order sit above.
//! The host owns all model truth (tabs, active target, menus) and the
//! meaning of every intent; interaction state (roving focus, open menu,
//! menu cursor) belongs to the reducer.

pub mod cloud;
pub mod envelope;
pub mod eq;
pub mod menu;
pub mod multiband;
pub mod oscillator;
pub mod drop_overlay;
pub mod console_nav;
pub mod create_track;
pub mod label_fit;
pub mod meter_detail;
pub mod mod_routes;
pub mod arp_lane;
pub mod progress_list;
pub mod automation_list;
pub mod preset_switcher;
pub mod surface_picker;
pub mod transfer;
pub mod transport_header;
pub mod portability_collect;
pub mod automation_precision;
pub mod stereo_report;
pub mod notes_toolbar;
pub mod matrix_ext;
pub mod panel_drop;
pub mod rack_gaps;
pub mod patterns;
pub mod precision;
pub mod strings;
pub mod compare;
pub mod export_issues;
pub mod cue_meter;
pub mod strip_meter;
pub mod automation_strip;
pub mod recovery_review;
pub mod exact_entry;
pub mod key_routes;
pub mod param_list;
pub mod route_chooser;
pub mod native_part;
pub mod row_focus;
pub mod transform_preview;
pub mod send_strip;
pub mod state;
pub mod strip;
pub mod value;

pub use state::{
    Action, ChromeCapabilities, Intent, Menu, MenuItem, State, Tab, ValueControl, reduce,
};

/// Host surface: state access plus the typed intent sink.
pub trait Host {
    /// Hosts with contextual editors can supply their own scoped actions.
    fn target_actions() -> bool {
        true
    }
    fn workspace_ui(&self) -> &State;
    fn workspace_ui_mut(&mut self) -> &mut State;
    fn emit(&mut self, intent: Intent);
}

/// Run one operator action: reduce interaction state, then deliver every
/// emitted intent to the host in order.
pub fn dispatch<S: Host>(s: &mut S, action: Action) {
    // UIW54: retire hidden focus — host truth (tab close/replacement) can
    // shrink the list out from under the roving focus without any action
    // flowing through here. Normalize on every dispatch so the next key
    // press never moves focus deeper into unmounted territory.
    {
        let st = s.workspace_ui_mut();
        let count = st.tabs.len();
        if count == 0 {
            st.focus = 0;
        } else if st.focus >= count {
            st.focus = count - 1;
        }
    }
    let intents = reduce(s.workspace_ui_mut(), action);
    for intent in intents {
        s.emit(intent);
    }
}
