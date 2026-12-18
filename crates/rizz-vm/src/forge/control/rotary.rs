//! Host-neutral rotary scalar-control geometry and input reducers.
//!
//! Coordinates are logical points in the host-independent y-down UI coordinate
//! system, before the host applies its scale factor. The values here are paint
//! and hit-test geometry only; hosts own colors, rasterization, platform input
//! routing, focus chrome, undo and edit publication.

use super::{Gesture, Role, ScalarSnapshot, ScalarTransaction, knob_position_delta};
use crate::forge::Draft;
use crate::forge::embedding::LogicalSize;
use serde::Serialize;

pub const OSC1_POSITION_KEY: &str = "osc1.pos";
pub const OSC1_POSITION_CAPTION: &str = "Position";

/// Compact production oscillator-control size used by the shared editor at
/// unit scale. Host scale multiplies physical pixels, not these logical values.
pub const OSC1_POSITION_PREFERRED_SIZE: LogicalSize = LogicalSize::new(60., 94.);
/// Minimum logical control size. Below this, hosts should scroll or allocate
/// more room rather than shrinking hit targets further.
pub const OSC1_POSITION_MINIMUM_SIZE: LogicalSize = LogicalSize::new(56., 90.);

const _: () = assert!(OSC1_POSITION_MINIMUM_SIZE.width < OSC1_POSITION_PREFERRED_SIZE.width);

const CAPTION_OFFSET: f32 = 14.;
const READOUT_HEIGHT: f32 = 16.;
const TRACK_INSET: f32 = 2.;
const BODY_INSET: f32 = 7.;
const START_ANGLE: f32 = std::f32::consts::PI * 0.75;
const SWEEP_ANGLE: f32 = std::f32::consts::PI * 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LogicalPoint {
    pub x: f32,
    pub y: f32,
}

impl LogicalPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LogicalRect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center(self) -> LogicalPoint {
        LogicalPoint::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    pub fn contains(self, point: LogicalPoint) -> bool {
        point.x >= self.x
            && point.x <= self.right()
            && point.y >= self.y
            && point.y <= self.bottom()
    }

    fn finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CircleGeometry {
    pub center: LogicalPoint,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct LineGeometry {
    pub start: LogicalPoint,
    pub end: LogicalPoint,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArcGeometry {
    pub center: LogicalPoint,
    pub radius: f32,
    /// Radians in the logical y-down coordinate system.
    pub start_angle: f32,
    /// Radians in the logical y-down coordinate system.
    pub end_angle: f32,
    pub line_width: f32,
    /// Deterministic polyline for hosts that do not have native arc output.
    pub points: Vec<LogicalPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RotaryControlPaint {
    pub track_arc: ArcGeometry,
    /// None at exact zero travel, matching the shared editor's paint omission.
    pub value_arc: Option<ArcGeometry>,
    pub shadow: CircleGeometry,
    pub body: CircleGeometry,
    pub indicator: LineGeometry,
    /// Square focus geometry around the rotary body when focused.
    pub focus_rect: Option<LogicalRect>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RotaryControlText {
    pub caption: String,
    /// Center-top text anchor in logical points.
    pub caption_position: LogicalPoint,
    pub caption_font_size: f32,
    pub value: String,
    /// Center-center text anchor in logical points.
    pub value_position: LogicalPoint,
    pub value_font_size: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RotaryControlAccessibility {
    pub role: Role,
    pub label: String,
    pub value: String,
    pub help: String,
    pub numeric_value: f64,
    pub numeric_minimum: f64,
    pub numeric_maximum: f64,
    pub numeric_step: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RotaryControlLayout {
    /// Full logical bounds allocated by the host.
    pub bounds: LogicalRect,
    /// Primary mouse/touch hit region for press, drag and keyboard focus.
    pub hit_region: LogicalRect,
    /// Square hit region useful for hosts that distinguish rotary dragging
    /// from exact value entry in the readout.
    pub rotary_hit_region: LogicalRect,
    pub readout_rect: LogicalRect,
    pub caption_position: LogicalPoint,
    pub center: LogicalPoint,
    pub diameter: f32,
    pub start_angle: f32,
    pub sweep_angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ScalarGestureVisualState {
    Idle,
    Active,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Osc1PositionView {
    pub key: String,
    pub normalized: f64,
    pub layout: RotaryControlLayout,
    pub paint: RotaryControlPaint,
    pub text: RotaryControlText,
    pub accessibility: RotaryControlAccessibility,
    pub gesture: ScalarGestureVisualState,
}

fn angled(center: LogicalPoint, angle: f32, radius: f32) -> LogicalPoint {
    LogicalPoint::new(
        center.x + angle.cos() * radius,
        center.y + angle.sin() * radius,
    )
}

fn arc(center: LogicalPoint, radius: f32, start: f32, end: f32, width: f32) -> ArcGeometry {
    let segments = ((end - start).abs() / 0.08).ceil().max(2.) as usize;
    let points = (0..=segments)
        .map(|index| {
            let angle = start + (end - start) * index as f32 / segments as f32;
            angled(center, angle, radius)
        })
        .collect();
    ArcGeometry {
        center,
        radius,
        start_angle: start,
        end_angle: end,
        line_width: width,
        points,
    }
}

/// Resolve deterministic rotary layout inside host-allocated logical bounds.
/// The rotary diameter is bounded by width and by the vertical space remaining
/// after caption/readout reserves, matching the shared production editor.
pub fn rotary_control_layout(bounds: LogicalRect) -> Result<RotaryControlLayout, String> {
    if !bounds.finite() || bounds.width <= 0. || bounds.height <= 0. {
        return Err("Forge rotary control bounds must be finite and positive".into());
    }
    let diameter = bounds.width.min((bounds.height - 34.).max(0.));
    if diameter < 1. {
        return Err("Forge rotary control bounds leave no rotary body".into());
    }
    let center = LogicalPoint::new(
        bounds.x + bounds.width * 0.5,
        bounds.y + CAPTION_OFFSET + diameter * 0.5,
    );
    let rotary_hit_region = LogicalRect::new(
        center.x - diameter * 0.5,
        center.y - diameter * 0.5,
        diameter,
        diameter,
    );
    let readout_rect = LogicalRect::new(
        bounds.x,
        bounds.bottom() - READOUT_HEIGHT,
        bounds.width,
        READOUT_HEIGHT,
    );
    Ok(RotaryControlLayout {
        bounds,
        hit_region: bounds,
        rotary_hit_region,
        readout_rect,
        caption_position: LogicalPoint::new(bounds.x + bounds.width * 0.5, bounds.y),
        center,
        diameter,
        start_angle: START_ANGLE,
        sweep_angle: SWEEP_ANGLE,
    })
}

/// Construct the complete logical view for the production oscillator-one
/// table-position control. `snapshot` must bind `osc1.pos`; hosts rebind it
/// after canonical revision changes. `focused` only affects focus paint and
/// `gesture` only affects pressed/active paint state. Text is physical-unit
/// canonical readout, while numeric accessibility remains normalized `0..=1`.
pub fn osc1_position_view(
    bounds: LogicalRect,
    snapshot: &ScalarSnapshot,
    focused: bool,
    gesture: ScalarGestureVisualState,
) -> Result<Osc1PositionView, String> {
    let control = snapshot.control();
    if control.key() != OSC1_POSITION_KEY {
        return Err(format!(
            "osc1_position_view requires {OSC1_POSITION_KEY}, got {}",
            control.key()
        ));
    }
    if bounds.width < OSC1_POSITION_MINIMUM_SIZE.width
        || bounds.height < OSC1_POSITION_MINIMUM_SIZE.height
    {
        return Err(format!(
            "osc1_position_view requires at least {}x{} logical points",
            OSC1_POSITION_MINIMUM_SIZE.width, OSC1_POSITION_MINIMUM_SIZE.height
        ));
    }
    let layout = rotary_control_layout(bounds)?;
    let normalized = control.normalized().clamp(0., 1.);
    let track_radius = layout.diameter * 0.5 - TRACK_INSET;
    let body_radius = layout.diameter * 0.5 - BODY_INSET;
    let start = layout.start_angle;
    let end = start + layout.sweep_angle * normalized as f32;
    let value_arc =
        ((end - start).abs() > 0.01).then(|| arc(layout.center, track_radius, start, end, 3.));
    let indicator_angle = end;
    let view = Osc1PositionView {
        key: control.key().to_owned(),
        normalized,
        paint: RotaryControlPaint {
            track_arc: arc(
                layout.center,
                track_radius,
                start,
                start + layout.sweep_angle,
                3.,
            ),
            value_arc,
            shadow: CircleGeometry {
                center: LogicalPoint::new(layout.center.x, layout.center.y + 1.5),
                radius: body_radius,
            },
            body: CircleGeometry {
                center: layout.center,
                radius: body_radius,
            },
            indicator: LineGeometry {
                start: angled(layout.center, indicator_angle, body_radius * 0.35),
                end: angled(layout.center, indicator_angle, body_radius - 2.),
                width: 2.,
            },
            focus_rect: focused.then_some(layout.rotary_hit_region),
        },
        text: RotaryControlText {
            caption: OSC1_POSITION_CAPTION.to_owned(),
            caption_position: layout.caption_position,
            caption_font_size: 11.,
            value: control.readout(),
            value_position: layout.readout_rect.center(),
            value_font_size: 11.,
        },
        accessibility: RotaryControlAccessibility {
            role: control.role(),
            label: control.accessibility_label(OSC1_POSITION_CAPTION),
            value: control.readout(),
            help: control.accessibility_help().to_owned(),
            numeric_value: normalized,
            numeric_minimum: 0.,
            numeric_maximum: 1.,
            numeric_step: control.normalized_step(),
        },
        gesture,
        layout,
    };
    Ok(view)
}

/// Primary hit test for the oscillator-position control in logical points.
pub fn osc1_position_hit(layout: &RotaryControlLayout, point: LogicalPoint) -> bool {
    layout.hit_region.contains(point)
}

/// Begin a canonical oscillator-position transaction.
pub fn osc1_position_begin(draft: &Draft) -> Option<ScalarTransaction> {
    ScalarTransaction::begin(draft, OSC1_POSITION_KEY)
}

/// Apply cumulative logical-point drag travel since gesture start. Right or
/// upward travel is positive, the dominant axis wins, and fine mode is one
/// tenth sensitivity. The canonical baseline captured at transaction start is
/// retained, so exact reversal restores the original wire representation.
pub fn osc1_position_drag(
    transaction: &mut ScalarTransaction,
    draft: &mut Draft,
    cumulative_dx: f32,
    cumulative_dy: f32,
    fine: bool,
) -> Result<bool, String> {
    if transaction.control().key() != OSC1_POSITION_KEY {
        return Err("osc1_position_drag requires an osc1.pos transaction".into());
    }
    let delta = knob_position_delta(cumulative_dx, cumulative_dy, fine)
        .ok_or("Unsupported Forge gesture")?;
    transaction.change(
        draft,
        Gesture::SetPosition(transaction.baseline_normalized() + delta),
    )
}

/// Apply a canonical keyboard, wheel or accessibility step to an open
/// oscillator-position transaction.
pub fn osc1_position_step(
    transaction: &mut ScalarTransaction,
    draft: &mut Draft,
    steps: f64,
    fine: bool,
) -> Result<bool, String> {
    if transaction.control().key() != OSC1_POSITION_KEY {
        return Err("osc1_position_step requires an osc1.pos transaction".into());
    }
    transaction.change(draft, transaction.control().step_gesture(steps, fine))
}

/// Apply canonical reset input to an open oscillator-position transaction.
pub fn osc1_position_reset(
    transaction: &mut ScalarTransaction,
    draft: &mut Draft,
) -> Result<bool, String> {
    if transaction.control().key() != OSC1_POSITION_KEY {
        return Err("osc1_position_reset requires an osc1.pos transaction".into());
    }
    transaction.change(draft, Gesture::Reset)
}

/// Apply canonical typed physical-unit input to an open oscillator-position
/// transaction.
pub fn osc1_position_type(
    transaction: &mut ScalarTransaction,
    draft: &mut Draft,
    text: &str,
) -> Result<bool, String> {
    if transaction.control().key() != OSC1_POSITION_KEY {
        return Err("osc1_position_type requires an osc1.pos transaction".into());
    }
    transaction.change(draft, Gesture::Type(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::{Draft, Target};
    use rizz_core::{DeviceId, TrackId};
    use serde_json::json;

    fn draft() -> Draft {
        Draft::new(
            Target {
                track: TrackId::new(),
                slot: DeviceId::new(),
                revision: 1,
            },
            json!({"version":1,"set":{"osc1.pos":0.5},"route":[]}),
        )
        .unwrap()
    }

    #[test]
    fn osc1_view_is_deterministic_logical_geometry() {
        let d = draft();
        let snapshot = ScalarSnapshot::bind(&d, OSC1_POSITION_KEY).unwrap();
        let bounds = LogicalRect::new(10., 20., 60., 94.);
        let a =
            osc1_position_view(bounds, &snapshot, true, ScalarGestureVisualState::Idle).unwrap();
        let b =
            osc1_position_view(bounds, &snapshot, true, ScalarGestureVisualState::Idle).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.layout.center, LogicalPoint::new(40., 64.));
        assert_eq!(a.text.caption, "Position");
        assert_eq!(a.text.value, "0.500");
        assert_eq!(a.accessibility.label, "Position · osc1.pos");
        assert!(osc1_position_hit(&a.layout, LogicalPoint::new(40., 64.)));
        assert!(a.paint.focus_rect.is_some());
    }

    #[test]
    fn osc1_layout_is_scale_independent_logical_geometry() {
        let d = draft();
        let snapshot = ScalarSnapshot::bind(&d, OSC1_POSITION_KEY).unwrap();
        let logical = LogicalRect::new(0., 0., 60., 94.);
        let unit =
            osc1_position_view(logical, &snapshot, false, ScalarGestureVisualState::Idle).unwrap();
        let nonunit =
            osc1_position_view(logical, &snapshot, false, ScalarGestureVisualState::Idle).unwrap();
        assert_eq!(unit.layout, nonunit.layout);
        assert_eq!(OSC1_POSITION_PREFERRED_SIZE.width, 60.);
        let minimum = rotary_control_layout(LogicalRect::new(
            0.,
            0.,
            OSC1_POSITION_MINIMUM_SIZE.width,
            OSC1_POSITION_MINIMUM_SIZE.height,
        ))
        .unwrap();
        assert_eq!(minimum.diameter, 56.);
        assert_eq!(minimum.hit_region.width, OSC1_POSITION_MINIMUM_SIZE.width);
    }

    #[test]
    fn osc1_transaction_drag_fine_reset_cancel_and_stale_validation() {
        let mut d = draft();
        let mut transaction = osc1_position_begin(&d).unwrap();
        assert!(osc1_position_drag(&mut transaction, &mut d, 18., 0., false).unwrap());
        assert!((d.value(OSC1_POSITION_KEY).unwrap().as_f64().unwrap() - 0.6).abs() < 1e-9);
        assert!(osc1_position_drag(&mut transaction, &mut d, -180., 0., true).unwrap());
        assert!((d.value(OSC1_POSITION_KEY).unwrap().as_f64().unwrap() - 0.4).abs() < 1e-9);
        assert!(osc1_position_reset(&mut transaction, &mut d).unwrap());
        assert_eq!(d.value(OSC1_POSITION_KEY), Some(json!(0.)));
        let end = transaction.cancel(&mut d).unwrap();
        assert!(matches!(
            end,
            super::super::ScalarGestureEnd::Cancel { restored: true }
        ));
        assert_eq!(d.value(OSC1_POSITION_KEY), Some(json!(0.5)));

        let transaction = osc1_position_begin(&d).unwrap();
        d.set_plain(OSC1_POSITION_KEY, 0.7).unwrap();
        assert!(transaction.validate(&d).is_err());
    }
}
