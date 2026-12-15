//! Detachable panel windows: stable viewport IDs, placement prefs and geometry.
//! No project, session or panel contents are owned by a window.

use std::collections::BTreeMap;

use egui::{Context, IconData, Ui, ViewportBuilder, ViewportClass, ViewportId, ViewportInfo};
use serde::{Deserialize, Serialize};

/// Default inner size of the mixer window in logical points.
pub const MIXER_DEFAULT_INNER: [f32; 2] = [1440., 360.];
const MIN_INNER: [f32; 2] = [320., 160.];
const FALLBACK_WORK: [f32; 4] = [0., 0., 1920., 1040.];

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum DetachablePanel {
    Mixer,
}

impl DetachablePanel {
    pub fn id(self) -> ViewportId {
        ViewportId::from_hash_of(("rizz-panel", self))
    }

    /// Stable key for per-panel preferences.
    pub fn key(self) -> &'static str {
        match self {
            Self::Mixer => "mixer",
        }
    }

    pub fn title(self, project: &str) -> String {
        match self {
            Self::Mixer => format!("Mixer — {project}"),
        }
    }

    pub fn default_inner(self) -> [f32; 2] {
        match self {
            Self::Mixer => MIXER_DEFAULT_INNER,
        }
    }

    fn named_builder(self, project: &str) -> ViewportBuilder {
        ViewportBuilder::default()
            .with_title(self.title(project))
            .with_app_id("rizz-panel")
    }

    /// Builder for production: placement and icon are supplied only on the
    /// first frame so dragging is never fought by a saved rectangle.
    pub fn window_builder(self, project: &str, initial_size: Option<[f32; 2]>) -> ViewportBuilder {
        let mut builder = self.named_builder(project);
        // Wait for the child's actual scale before issuing an absolute move.
        if let Some(size) = initial_size {
            builder = builder.with_inner_size(size).with_icon(app_icon());
        }
        builder
    }

    /// Production immediate driver with class and viewport info.
    pub fn show<T>(
        self,
        ctx: &Context,
        builder: ViewportBuilder,
        mut draw: impl FnMut(&mut Ui, ViewportClass, &ViewportInfo) -> T,
    ) -> T {
        ctx.show_viewport_immediate(self.id(), builder, |ui, class| {
            let info = ui.ctx().input(|i| i.viewport().clone());
            draw(ui, class, &info)
        })
    }
}

/// Shared icon for the main window and detached panels.
pub fn app_icon() -> IconData {
    const N: usize = 32;
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let dx = (x as f32 + 0.5) / N as f32 - 0.5;
            let dy = (y as f32 + 0.5) / N as f32 - 0.5;
            let d = (dx * dx + dy * dy).sqrt();
            let alpha = ((0.46 - d) * 20.0).clamp(0.0, 1.0);
            let i = (y * N + x) * 4;
            rgba[i] = (30.0 + 150.0 * (0.5 - dy)).clamp(0.0, 255.0) as u8;
            rgba[i + 1] = (185.0 + 55.0 * (0.5 - dx)).clamp(0.0, 255.0) as u8;
            rgba[i + 2] = 225;
            rgba[i + 3] = (alpha * 255.0) as u8;
        }
    }
    IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
}

/// One display in physical pixels with its usable work area and scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub name: Option<String>,
    pub bounds: [f32; 4],
    pub work: [f32; 4],
    pub scale: f32,
}

/// Per-panel window placement stored away from projects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelPlacement {
    /// Normal outer origin relative to the capture work area, logical points.
    pub origin: Option<[f32; 2]>,
    /// Inner size in logical points.
    pub inner_size: [f32; 2],
    /// Native scale factor at capture.
    pub scale: f32,
    /// Monitor hint: display name.
    pub monitor_name: Option<String>,
    /// Monitor hint: physical bounds [x, y, width, height].
    pub monitor_bounds: Option<[f32; 4]>,
    pub maximized: bool,
    pub fullscreen: bool,
}

impl Default for PanelPlacement {
    fn default() -> Self {
        Self {
            origin: None,
            inner_size: MIXER_DEFAULT_INNER,
            scale: 1.0,
            monitor_name: None,
            monitor_bounds: None,
            maximized: false,
            fullscreen: false,
        }
    }
}

impl PanelPlacement {
    pub fn sanitize(&mut self) {
        if !valid_size(self.inner_size) {
            self.inner_size = MIXER_DEFAULT_INNER;
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            self.scale = 1.0;
        }
        if let Some(origin) = self.origin
            && !origin.iter().all(|v| v.is_finite())
        {
            self.origin = None;
        }
        if let Some(bounds) = self.monitor_bounds
            && !valid_bounds(bounds)
        {
            self.monitor_bounds = None;
        }
    }
}

/// Restored placement passed to the builder for the first frame.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowPlan {
    /// Target monitor logical coordinates. `None` uses compositor placement.
    pub position: Option<[f32; 2]>,
    pub target_scale: f32,
    pub inner_size: [f32; 2],
    pub maximized: bool,
    pub fullscreen: bool,
}

impl WindowPlan {
    /// egui-winit converts commands to pixels at the receiver's current DPI
    /// and UI zoom, even for a move to a different monitor.
    pub(super) fn receiver_position(
        &self,
        position: [f32; 2],
        pixels_per_point: f32,
    ) -> egui::Pos2 {
        egui::Pos2::from(position) * (self.target_scale / pixels_per_point)
    }
}

/// Per-panel preferences, stored separately from projects.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetachedPreferences {
    pub open_mixer_detached_on_launch: bool,
    pub mixer_strip_size: crate::vm::mixer::layout::Size,
    pub panels: BTreeMap<String, PanelPlacement>,
}

impl DetachedPreferences {
    pub fn placement(&self, panel: DetachablePanel) -> PanelPlacement {
        self.panels.get(panel.key()).cloned().unwrap_or_default()
    }

    pub fn set_placement(&mut self, panel: DetachablePanel, placement: PanelPlacement) {
        self.panels.insert(panel.key().to_owned(), placement);
    }

    pub fn sanitize(&mut self) {
        for placement in self.panels.values_mut() {
            placement.sanitize();
        }
    }
}

fn valid_size(size: [f32; 2]) -> bool {
    size.iter().all(|v| v.is_finite() && *v > 0.0)
}

fn valid_bounds(bounds: [f32; 4]) -> bool {
    bounds.iter().all(|v| v.is_finite()) && bounds[2] > 0.0 && bounds[3] > 0.0
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5
}

fn matching_display(placement: &PanelPlacement, displays: &[Display]) -> Option<usize> {
    let mut matched = None;
    for (index, display) in displays.iter().enumerate() {
        let by_bounds = placement.monitor_bounds.is_some_and(|bounds| {
            valid_bounds(bounds)
                && valid_bounds(display.bounds)
                && (0..4).all(|i| close(bounds[i], display.bounds[i]))
        });
        let by_name = placement
            .monitor_name
            .as_deref()
            .is_some_and(|name| !name.is_empty() && display.name.as_deref() == Some(name));
        if by_bounds || by_name {
            if matched.is_some() {
                return None;
            }
            matched = Some(index);
        }
    }
    matched
}

fn clamp_axis(position: f32, start: f32, span: f32, size: f32) -> f32 {
    if size >= span {
        start
    } else {
        position.clamp(start, start + (span - size))
    }
}

/// Resolves saved logical geometry against the current displays and scale.
/// A unique matching monitor restores the saved offset; otherwise the root
/// display is used and the window is centred. Off-screen origins are clamped
/// on both axes after inner dimensions are bounded to the work area.
pub fn resolve_placement(
    placement: &PanelPlacement,
    displays: &[Display],
    root_display: Option<usize>,
    default_inner: [f32; 2],
    decorations: [f32; 2],
) -> WindowPlan {
    let default_inner = if valid_size(default_inner) {
        default_inner
    } else {
        MIXER_DEFAULT_INNER
    };
    let decorations = if decorations.iter().all(|v| v.is_finite() && *v >= 0.0) {
        decorations
    } else {
        [0.0, 0.0]
    };
    let requested = if valid_size(placement.inner_size) {
        placement.inner_size
    } else {
        default_inner
    };
    let flags = (placement.maximized, placement.fullscreen);
    if displays.is_empty() {
        return WindowPlan {
            position: None,
            target_scale: 1.,
            inner_size: [
                requested[0].max(MIN_INNER[0]),
                requested[1].max(MIN_INNER[1]),
            ],
            maximized: flags.0,
            fullscreen: flags.1,
        };
    }
    let matched = matching_display(placement, displays);
    let display_index = matched.unwrap_or_else(|| {
        root_display
            .filter(|index| *index < displays.len())
            .unwrap_or(0)
    });
    let display = &displays[display_index];
    let scale = if display.scale.is_finite() && display.scale > 0.0 {
        display.scale
    } else {
        1.0
    };
    let work = if valid_bounds(display.work) {
        display.work
    } else if valid_bounds(display.bounds) {
        display.bounds
    } else {
        FALLBACK_WORK
    };
    let max_width = (work[2] / scale - decorations[0]).max(1.0);
    let max_height = (work[3] / scale - decorations[1]).max(1.0);
    let inner = [
        requested[0].clamp(MIN_INNER[0].min(max_width), max_width),
        requested[1].clamp(MIN_INNER[1].min(max_height), max_height),
    ];
    let outer_width = (inner[0] + decorations[0]) * scale;
    let outer_height = (inner[1] + decorations[1]) * scale;
    let restored = matched.and_then(|_| {
        placement
            .origin
            .filter(|origin| origin.iter().all(|v| v.is_finite()))
    });
    let (x, y) = if let Some(origin) = restored {
        (
            clamp_axis(work[0] + origin[0] * scale, work[0], work[2], outer_width),
            clamp_axis(work[1] + origin[1] * scale, work[1], work[3], outer_height),
        )
    } else {
        (
            work[0] + (work[2] - outer_width) * 0.5,
            work[1] + (work[3] - outer_height) * 0.5,
        )
    };
    WindowPlan {
        position: Some([x / scale, y / scale]),
        target_scale: scale,
        inner_size: inner,
        maximized: flags.0,
        fullscreen: flags.1,
    }
}

/// Captures the normal window geometry in the stored logical/work-relative
/// form. Returns the placement and measured decoration size in logical points.
pub fn capture_placement(
    info: &ViewportInfo,
    displays: &[Display],
) -> Option<(PanelPlacement, [f32; 2])> {
    let inner = info.inner_rect?;
    let outer = info.outer_rect.unwrap_or(inner);
    if !inner.min.is_finite()
        || !inner.max.is_finite()
        || !outer.min.is_finite()
        || !outer.max.is_finite()
    {
        return None;
    }
    let inner_size = [inner.width(), inner.height()];
    if !valid_size(inner_size) {
        return None;
    }
    let scale = info
        .native_pixels_per_point
        .filter(|scale| scale.is_finite() && *scale > 0.0)
        .unwrap_or(1.0);
    let mut decorations = [
        (outer.width() - inner.width()).max(0.0),
        (outer.height() - inner.height()).max(0.0),
    ];
    if !decorations.iter().all(|v| v.is_finite() && *v >= 0.0) {
        decorations = [0.0, 0.0];
    }
    let center = [outer.center().x * scale, outer.center().y * scale];
    let located = displays
        .iter()
        .enumerate()
        .filter_map(|(index, display)| {
            if !valid_bounds(display.bounds) {
                return None;
            }
            let contains = center[0] >= display.bounds[0]
                && center[0] <= display.bounds[0] + display.bounds[2]
                && center[1] >= display.bounds[1]
                && center[1] <= display.bounds[1] + display.bounds[3];
            let dx = center[0] - (display.bounds[0] + display.bounds[2] * 0.5);
            let dy = center[1] - (display.bounds[1] + display.bounds[3] * 0.5);
            Some((!contains, dx * dx + dy * dy, index))
        })
        .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)))
        .map(|(_, _, index)| index);
    let (monitor_name, monitor_bounds, work_origin) =
        if let Some(display) = located.and_then(|index| displays.get(index)) {
            let work = if valid_bounds(display.work) {
                display.work
            } else {
                FALLBACK_WORK
            };
            (
                display.name.clone(),
                valid_bounds(display.bounds).then_some(display.bounds),
                [work[0] / scale, work[1] / scale],
            )
        } else {
            (None, None, [0.0, 0.0])
        };
    let origin = [outer.min.x - work_origin[0], outer.min.y - work_origin[1]];
    Some((
        PanelPlacement {
            origin: (info.outer_rect.is_some()
                && located.is_some()
                && origin.iter().all(|v| v.is_finite()))
            .then_some(origin),
            inner_size,
            scale,
            monitor_name,
            monitor_bounds,
            maximized: info.maximized.unwrap_or(false),
            fullscreen: info.fullscreen.unwrap_or(false),
        },
        decorations,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    fn primary() -> Display {
        Display {
            name: Some("Primary".into()),
            bounds: [0., 0., 1920., 1080.],
            work: [0., 0., 1920., 1040.],
            scale: 1.0,
        }
    }

    fn side() -> Display {
        Display {
            name: Some("Side".into()),
            bounds: [1920., -200., 2560., 1440.],
            work: [1920., -200., 2560., 1400.],
            scale: 1.5,
        }
    }

    #[test]
    fn preferences_default_off_and_round_trip() {
        let defaults = DetachedPreferences::default();
        assert!(!defaults.open_mixer_detached_on_launch);
        let mut prefs = DetachedPreferences {
            open_mixer_detached_on_launch: true,
            mixer_strip_size: crate::vm::mixer::layout::Size::Large,
            ..Default::default()
        };
        prefs.set_placement(
            DetachablePanel::Mixer,
            PanelPlacement {
                origin: Some([-140., 52.]),
                inner_size: [880., 420.],
                scale: 1.5,
                monitor_name: Some("Side".into()),
                monitor_bounds: Some([1920., -200., 2560., 1440.]),
                maximized: true,
                fullscreen: false,
            },
        );
        let json = serde_json::to_string(&prefs).unwrap();
        let restored: DetachedPreferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, prefs);
        assert_eq!(
            restored.placement(DetachablePanel::Mixer).origin,
            Some([-140., 52.])
        );
    }

    #[test]
    fn capture_round_trips_work_relative_origin_across_scales() {
        let displays = [primary(), side()];
        let info = ViewportInfo {
            inner_rect: Some(Rect::from_min_size(pos2(1400., 100.), vec2(800., 400.))),
            outer_rect: Some(Rect::from_min_size(pos2(1395., 80.), vec2(810., 435.))),
            native_pixels_per_point: Some(1.5),
            ..Default::default()
        };
        let (placement, decorations) = capture_placement(&info, &displays).unwrap();
        assert_eq!(placements_monitor(&placement), Some("Side"));
        assert_eq!(decorations, [10., 35.]);
        let plan = resolve_placement(
            &placement,
            &displays,
            Some(0),
            MIXER_DEFAULT_INNER,
            decorations,
        );
        let position = plan.position.unwrap();
        assert!((position[0] - 1395.).abs() < 0.01 && (position[1] - 80.).abs() < 0.01);
        let clamped = resolve_placement(
            &PanelPlacement {
                origin: Some([-85., 0.]),
                ..placement
            },
            &displays,
            Some(0),
            MIXER_DEFAULT_INNER,
            decorations,
        );
        assert_eq!(clamped.position.unwrap()[0], 1280.);
        let pos = clamped.position.unwrap();
        assert_eq!(clamped.receiver_position(pos, 1.).x, 1920.);
        assert_eq!(clamped.receiver_position(pos, 1.25).x, 1536.);
        assert_eq!(clamped.receiver_position(pos, 1.5).x, 1280.);
        assert_eq!(plan.inner_size, [800., 400.]);
        // Same logical placement on a 100% display uses the new scale.
        let primary_only = [primary()];
        let plan = resolve_placement(
            &PanelPlacement {
                monitor_name: Some("Primary".into()),
                monitor_bounds: Some([0., 0., 1920., 1080.]),
                origin: Some([100., 20.]),
                inner_size: [800., 400.],
                ..Default::default()
            },
            &primary_only,
            Some(0),
            MIXER_DEFAULT_INNER,
            [0., 0.],
        );
        assert_eq!(plan.position, Some([100., 20.]));
        assert_eq!(plan.inner_size, [800., 400.]);
    }

    fn placements_monitor(placement: &PanelPlacement) -> Option<&str> {
        placement.monitor_name.as_deref()
    }

    #[test]
    fn compositor_size_survives_without_absolute_positions() {
        let info = ViewportInfo {
            inner_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(700., 350.))),
            ..Default::default()
        };
        let (placement, _) = capture_placement(&info, &[]).unwrap();
        assert_eq!(placement.origin, None);
        assert_eq!(placement.inner_size, [700., 350.]);
    }

    #[test]
    fn mixed_scales_clamp_on_both_axes_and_allow_negative_origins() {
        let displays = [primary(), side()];
        let placement = PanelPlacement {
            origin: Some([5000., -5000.]),
            inner_size: [800., 400.],
            scale: 1.5,
            monitor_name: Some("Side".into()),
            monitor_bounds: Some([1920., -200., 2560., 1440.]),
            ..Default::default()
        };
        let plan = resolve_placement(
            &placement,
            &displays,
            Some(0),
            MIXER_DEFAULT_INNER,
            [0., 0.],
        );
        let outer_w = 800. * 1.5;
        let right_px = 1920. + 2560. - outer_w;
        let position = plan.position.unwrap();
        assert!((position[0] * 1.5 - right_px).abs() < 0.01);
        assert!((position[1] * 1.5 - (-200.)).abs() < 0.01);
        assert!(position[0] > 0.0);
        // Centred placement on a display left of the primary keeps negative coords.
        let left = Display {
            name: Some("Left".into()),
            bounds: [-1920., 0., 1920., 1080.],
            work: [-1920., 0., 1920., 1040.],
            scale: 1.0,
        };
        let plan = resolve_placement(
            &PanelPlacement {
                inner_size: [800., 400.],
                ..Default::default()
            },
            &[primary(), left.clone()],
            Some(0),
            [800., 400.],
            [0., 0.],
        );
        let pos = plan.position.unwrap();
        assert_eq!(pos, [560., 320.]);
        let plan = resolve_placement(
            &PanelPlacement {
                inner_size: [800., 400.],
                monitor_name: Some("Left".into()),
                monitor_bounds: Some([-1920., 0., 1920., 1080.]),
                ..Default::default()
            },
            &[primary(), left],
            Some(0),
            [800., 400.],
            [0., 0.],
        );
        assert_eq!(plan.position, Some([-1360., 320.]));
        // Decoration-aware clamp pulls off-screen saved rects back in.
        let plan = resolve_placement(
            &PanelPlacement {
                origin: Some([5000., -5000.]),
                inner_size: [800., 400.],
                monitor_name: Some("Primary".into()),
                monitor_bounds: Some([0., 0., 1920., 1080.]),
                ..Default::default()
            },
            &[primary()],
            Some(0),
            MIXER_DEFAULT_INNER,
            [20., 40.],
        );
        assert_eq!(plan.position, Some([1920. - 820., 0.]));
    }

    #[test]
    fn missing_monitor_and_invalid_bounds_fall_back_safely() {
        let displays = [primary(), side()];
        let first = resolve_placement(
            &PanelPlacement::default(),
            &displays,
            Some(0),
            MIXER_DEFAULT_INNER,
            [0., 0.],
        );
        assert_eq!(first.position, Some([240., 340.]));
        let missing = PanelPlacement {
            origin: Some([500., 500.]),
            inner_size: [800., 400.],
            monitor_name: Some("Unplugged".into()),
            monitor_bounds: Some([8000., 0., 1920., 1080.]),
            ..Default::default()
        };
        let plan = resolve_placement(&missing, &displays, Some(0), MIXER_DEFAULT_INNER, [0., 0.]);
        assert_eq!(plan.position, Some([560., 320.]));
        let invalid = PanelPlacement {
            origin: Some([f32::NAN, f32::INFINITY]),
            inner_size: [f32::NAN, -5.],
            scale: f32::NAN,
            monitor_bounds: Some([f32::NAN, 0., 0., 0.]),
            ..Default::default()
        };
        let plan = resolve_placement(
            &invalid,
            &displays,
            Some(1),
            MIXER_DEFAULT_INNER,
            [f32::NAN, 0.],
        );
        assert!(plan.position.unwrap().iter().all(|v| v.is_finite()));
        assert!(plan.inner_size[0] <= 2560. && plan.inner_size[1] <= 1400.);
        let tiny_work = [Display {
            name: None,
            bounds: [0., 0., 200., 120.],
            work: [0., 0., 200., 120.],
            scale: 1.0,
        }];
        let plan = resolve_placement(
            &PanelPlacement {
                inner_size: [4000., 4000.],
                ..Default::default()
            },
            &tiny_work,
            None,
            MIXER_DEFAULT_INNER,
            [20., 40.],
        );
        assert_eq!(plan.inner_size, [180., 80.]);
        assert_eq!(plan.position, Some([0., 0.]));
        let plan = resolve_placement(&invalid, &[], None, MIXER_DEFAULT_INNER, [0., 0.]);
        assert_eq!(plan.position, None);
        assert_eq!(plan.inner_size, MIXER_DEFAULT_INNER);
    }
}
