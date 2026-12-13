//! Persisted layout state (SPEC §6.3: "panel sizes persist in app settings").

use serde::{Deserialize, Serialize};

use crate::theme::UiSettings;

/// Tabs of the bottom dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DockTab {
    /// Channel strips.
    #[default]
    Mixer,
    /// Device chain of the selected track.
    Devices,
}

/// Tabs of the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BrowserTab {
    /// Audio files.
    #[default]
    Files,
    /// Built-in devices.
    Devices,
    /// CLAP plugins.
    Plugins,
}

/// Everything about the window layout that survives a restart.
///
/// The app crate stores [`LayoutState::to_json`] in its settings file and
/// passes the parsed value back to `RizzUi::with_layout`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutState {
    /// Browser (left dock) visible.
    pub browser_open: bool,
    /// Browser width in points.
    pub browser_width: f32,
    /// Selected browser tab.
    pub browser_tab: BrowserTab,
    /// Context inspector at the right of the arrangement.
    pub inspector_open: bool,
    /// Inspector width in points.
    pub inspector_width: f32,
    /// Bottom dock visible.
    pub dock_open: bool,
    /// Bottom dock height in points.
    pub dock_height: f32,
    /// Selected dock tab.
    pub dock_tab: DockTab,
    /// Studio floats over the workspace instead of replacing the bottom dock.
    pub studio_floating: bool,
    /// Fraction of the workspace used by docked Studio.
    pub studio_fraction: f32,
    /// Last floating Studio size in logical points.
    pub studio_size: [f32; 2],
    /// Arrange track height in points.
    pub track_height: f32,
    /// Show waveforms instead of note and step previews on musical clips.
    pub waveform_only: bool,
    /// Show the miniature song navigator below the arrangement.
    pub overview_open: bool,
    /// Appearance settings.
    pub settings: UiSettings,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            browser_open: true,
            browser_width: 240.0,
            browser_tab: BrowserTab::Files,
            inspector_open: false,
            inspector_width: 308.,
            dock_open: true,
            dock_height: 280.0,
            dock_tab: DockTab::Mixer,
            studio_floating: false,
            studio_fraction: 0.48,
            studio_size: [1040., 420.],
            track_height: 64.0,
            waveform_only: false,
            overview_open: true,
            settings: UiSettings::default(),
        }
    }
}

/// Browser width limits.
pub const BROWSER_WIDTH: (f32, f32) = (200.0, 420.0);
/// Inspector width limits.
pub const INSPECTOR_WIDTH: (f32, f32) = (278., 440.);
/// Dock height limits.
pub const DOCK_HEIGHT: (f32, f32) = (220.0, 560.0);

impl LayoutState {
    /// Serializes to JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Parses JSON. Unknown or missing fields fall back to defaults, and
    /// sizes are clamped to their limits.
    #[must_use]
    pub fn from_json(s: &str) -> Self {
        let mut l: Self = serde_json::from_str(s).unwrap_or_default();
        l.sanitize();
        l
    }

    /// Clamps sizes into their limits.
    pub fn sanitize(&mut self) {
        let fix = |v: f32, (lo, hi): (f32, f32), d: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { d }
        };
        self.browser_width = fix(self.browser_width, BROWSER_WIDTH, 240.0);
        self.inspector_width = fix(self.inspector_width, INSPECTOR_WIDTH, 308.);
        self.dock_height = fix(self.dock_height, DOCK_HEIGHT, 300.0);
        self.studio_fraction = fix(self.studio_fraction, (0.15, 0.8), 0.48);
        self.studio_size[0] = fix(self.studio_size[0], (560., 7680.), 1040.);
        self.studio_size[1] = fix(self.studio_size[1], (260., 4320.), 420.);
        self.track_height = fix(self.track_height, (32.0, 240.0), 64.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_roundtrip() {
        let l = LayoutState {
            browser_open: false,
            browser_width: 300.0,
            inspector_open: true,
            inspector_width: 365.,
            dock_tab: DockTab::Devices,
            dock_height: 412.0,
            studio_floating: true,
            studio_fraction: 0.6,
            studio_size: [950., 340.],
            waveform_only: true,
            overview_open: false,
            settings: UiSettings {
                reduce_motion: true,
            },
            ..LayoutState::default()
        };
        assert_eq!(LayoutState::from_json(&l.to_json()), l);
    }

    #[test]
    fn bad_input_is_sanitized() {
        let l = LayoutState::from_json(r#"{"dock_height": 9999, "browser_width": -5}"#);
        assert!((l.dock_height - DOCK_HEIGHT.1).abs() < f32::EPSILON);
        assert!((l.browser_width - BROWSER_WIDTH.0).abs() < f32::EPSILON);
        assert_eq!(l.studio_fraction, 0.48);
        assert!(!l.studio_floating);
        assert!(!l.waveform_only);
        assert!(l.overview_open);
        let bad = LayoutState::from_json(r#"{"studio_fraction":42,"studio_size":[-1,0]}"#);
        assert_eq!(bad.studio_fraction, 0.8);
        assert_eq!(bad.studio_size, [560., 260.]);
        assert_eq!(LayoutState::from_json("not json"), LayoutState::default());
    }
}
