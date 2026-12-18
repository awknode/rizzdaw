//! Paired interaction vectors shared by Forge host adapters.
//!
//! These are deterministic, host-neutral scalar, direct-visual and structural
//! input scenarios. Plugin and Rune can replay the same vectors against their
//! native input plumbing and compare the canonical result instead of
//! duplicating expectations. The replay harness in this module uses only
//! editor drafts: focus routing, native event delivery, document ownership,
//! undo and publication remain host responsibilities.

use super::control::{
    ControlSection, DiscreteStepAccumulator, Gesture, Role, ScalarControl, ScalarGestureEnd,
    ScalarTransaction, control_section, knob_position_delta,
};
use super::embedding::physical_to_logical_points;
use super::{Draft, Target, json};
use serde::Serialize;
use serde_json::Value;

/// Relative floating-point tolerance for vector normalized positions.
pub const VECTOR_EPSILON: f64 = 1e-12;

/// Scalar state before the transaction under test begins.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum VectorOpening {
    /// Start from the canonical empty patch, so the control uses its implicit
    /// descriptor default and cancellation must restore an absent override.
    ImplicitDefault,
    /// Commit one normalized-position opening value before the test gesture.
    Position(f64),
    /// Commit one typed opening value before the test gesture.
    Typed(&'static str),
}

/// One host-neutral input while a scalar transaction is active.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum ScalarVectorInput {
    /// Cumulative pointer travel from pointer-down, measured in physical
    /// pixels before conversion through the host scale. This is not an
    /// incremental event delta: hosts accumulate physical travel, convert to
    /// logical points and pass the cumulative position for every update.
    PointerCumulative {
        dx: f32,
        dy: f32,
        host_scale: Option<f32>,
        fine: bool,
    },
    /// Mouse-wheel detents or fractional detents after the host's canonical
    /// wheel-unit conversion. Continuous controls consume fractions directly;
    /// discrete controls replay through `DiscreteStepAccumulator` so sub-detent
    /// movement survives independent wheel transactions.
    Wheel { detents: f64, fine: bool },
    /// Keyboard step count after the host filters focus and reserved chords.
    Key { steps: f64, fine: bool },
    /// A host-reserved keyboard chord. The host must swallow it before the
    /// canonical control sees it, so replay intentionally applies no input.
    HostReservedKey { steps: f64, fine: bool },
    /// Direct numeric or exact-choice entry.
    Type(&'static str),
    /// Reset to the descriptor default.
    Reset,
    /// Host automation/session/preset state replaced the scalar outside the
    /// active editor transaction. Later transaction input and cancellation
    /// must not overwrite this newer value.
    SupersedePosition(f64),
}

/// How the host ends the active scalar transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ScalarVectorEnd {
    Commit,
    Cancel,
    /// Focus loss is host-routed cancellation. It uses the same canonical
    /// transaction restoration as an explicit cancel.
    FocusLost,
}

/// Expected terminal result of a vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ScalarTerminalExpectation {
    Commit {
        changed: bool,
    },
    Cancel {
        restored: bool,
    },
    /// A host supersession invalidated the transaction; the terminal operation
    /// must fail stale validation and leave the newer host value untouched.
    Superseded,
}

/// Expected scalar state after replaying the vector.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ScalarVectorExpectation {
    pub normalized: f64,
    /// Whether the canonical patch has an explicit `set` entry for the key.
    pub explicit: bool,
    pub terminal: ScalarTerminalExpectation,
    /// Canonical input error expected before the terminal operation. Hosts
    /// must reject malformed input without mutating the draft or poisoning
    /// the still-fresh transaction.
    pub input_error: Option<&'static str>,
}

/// One complete scalar vector. Every vector starts with the canonical empty
/// Forge patch plus its declared opening state, so Plugin and Rune compare the
/// same wire representation rather than screenshots or host-specific events.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ScalarInteractionVector {
    pub id: &'static str,
    pub title: &'static str,
    pub key: &'static str,
    pub opening: VectorOpening,
    pub inputs: &'static [ScalarVectorInput],
    pub end: ScalarVectorEnd,
    pub expect: ScalarVectorExpectation,
}

use ScalarVectorInput as I;

const POINTER_DPI_100: &[ScalarVectorInput] = &[
    I::PointerCumulative {
        dx: 90.,
        dy: 0.,
        host_scale: Some(1.),
        fine: false,
    },
    I::PointerCumulative {
        dx: 45.,
        dy: 0.,
        host_scale: Some(1.),
        fine: false,
    },
];
const POINTER_DPI_125: &[ScalarVectorInput] = &[
    I::PointerCumulative {
        dx: 112.5,
        dy: 0.,
        host_scale: Some(1.25),
        fine: false,
    },
    I::PointerCumulative {
        dx: 56.25,
        dy: 0.,
        host_scale: Some(1.25),
        fine: false,
    },
];
const POINTER_DPI_FALLBACK: &[ScalarVectorInput] = &[
    I::PointerCumulative {
        dx: 90.,
        dy: 0.,
        host_scale: Some(0.),
        fine: false,
    },
    I::PointerCumulative {
        dx: 45.,
        dy: 0.,
        host_scale: Some(0.),
        fine: false,
    },
];
const POINTER_NONFINITE_OUTPUT: &[ScalarVectorInput] = &[I::PointerCumulative {
    dx: 100.,
    dy: 0.,
    host_scale: Some(f32::MIN_POSITIVE),
    fine: false,
}];
const KEYBOARD: &[ScalarVectorInput] = &[
    I::Key {
        steps: 1.,
        fine: false,
    },
    I::Key {
        steps: 1.,
        fine: true,
    },
    I::HostReservedKey {
        steps: 3.,
        fine: false,
    },
    I::Key {
        steps: -1.,
        fine: false,
    },
];
const WHEEL: &[ScalarVectorInput] = &[
    I::Wheel {
        detents: 0.5,
        fine: false,
    },
    I::Wheel {
        detents: -0.25,
        fine: false,
    },
    I::Wheel {
        detents: 2.,
        fine: true,
    },
];
const TYPED: &[ScalarVectorInput] = &[I::Type("0,625")];
const TYPED_UNIT: &[ScalarVectorInput] = &[I::Type("2 kHz")];
const TYPED_INTEGER: &[ScalarVectorInput] = &[I::Type("7")];
const TYPED_INTEGER_RANGE: &[ScalarVectorInput] = &[I::Type("99")];
const TYPED_CHOICE_RETRY: &[ScalarVectorInput] = &[I::Type("bright"), I::Type("band")];
const RESET: &[ScalarVectorInput] = &[I::Reset];
const FOCUS_CANCEL: &[ScalarVectorInput] = &[I::Key {
    steps: 5.,
    fine: false,
}];
const CANCEL_EXPLICIT: &[ScalarVectorInput] = &[I::Wheel {
    detents: 2.,
    fine: false,
}];
const SUPERSESSION: &[ScalarVectorInput] = &[
    I::Key {
        steps: 1.,
        fine: false,
    },
    I::SupersedePosition(0.7),
    I::Key {
        steps: 1.,
        fine: false,
    },
];
const DISCRETE: &[ScalarVectorInput] = &[
    I::Key {
        steps: 1.,
        fine: true,
    },
    I::Key {
        steps: -2.,
        fine: false,
    },
];
const DISCRETE_WHEEL: &[ScalarVectorInput] = &[
    I::Wheel {
        detents: 0.25,
        fine: false,
    },
    I::Wheel {
        detents: 0.25,
        fine: false,
    },
    I::Wheel {
        detents: 0.25,
        fine: false,
    },
    I::Wheel {
        detents: 0.25,
        fine: false,
    },
];
const DISCRETE_WHEEL_BOUNDARY: &[ScalarVectorInput] = &[
    I::Wheel {
        detents: 0.75,
        fine: false,
    },
    I::Wheel {
        detents: -1.,
        fine: false,
    },
];

/// Canonical scalar vectors consumed by both Plugin and Rune test harnesses.
pub fn scalar_vectors() -> &'static [ScalarInteractionVector] {
    &[
        ScalarInteractionVector {
            id: "scalar-pointer-dpi-100",
            title: "cumulative logical knob drag at 100% scale",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: POINTER_DPI_100,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.5,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-pointer-dpi-125",
            title: "same logical knob travel through 125% physical pixels",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: POINTER_DPI_125,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.5,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-pointer-dpi-fallback",
            title: "same knob travel when malformed host scale falls back to one",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: POINTER_DPI_FALLBACK,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.5,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-pointer-rejects-nonfinite-dpi-output",
            title: "overflowing DPI conversion is rejected without editing or poisoning the transaction",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: POINTER_NONFINITE_OUTPUT,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.25,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: false },
                input_error: Some("Non-finite vector pointer"),
            },
        },
        ScalarInteractionVector {
            id: "scalar-keyboard-fine-and-reserved",
            title: "keyboard coarse and fine steps while host-reserved chords do not edit",
            key: "osc1.pos",
            opening: VectorOpening::Typed("0.5"),
            inputs: KEYBOARD,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.501,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-wheel-fractional-fine",
            title: "fractional wheel detents and fine movement",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: WHEEL,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.2545,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-typed-decimal-comma",
            title: "typed exact decimal-comma value",
            key: "osc1.pos",
            opening: VectorOpening::ImplicitDefault,
            inputs: TYPED,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.625,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-typed-unit-scaled",
            title: "typed exact value with a scaled physical unit",
            key: "filter1.cutoff",
            opening: VectorOpening::ImplicitDefault,
            inputs: TYPED_UNIT,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 2. / 3.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-typed-integer",
            title: "typed exact integer item",
            key: "osc1.unison",
            opening: VectorOpening::ImplicitDefault,
            inputs: TYPED_INTEGER,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 6. / 15.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-typed-integer-out-of-range",
            title: "out-of-range typed integer is rejected without mutation",
            key: "osc1.unison",
            opening: VectorOpening::ImplicitDefault,
            inputs: TYPED_INTEGER_RANGE,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.,
                explicit: false,
                terminal: ScalarTerminalExpectation::Commit { changed: false },
                input_error: Some("Outside control range"),
            },
        },
        ScalarInteractionVector {
            id: "scalar-typed-choice-retry",
            title: "invalid typed choice is rejected and a corrected choice still commits",
            key: "filter1.mode",
            opening: VectorOpening::ImplicitDefault,
            inputs: TYPED_CHOICE_RETRY,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 2. / 8.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: Some("Choose a listed value"),
            },
        },
        ScalarInteractionVector {
            id: "scalar-reset-explicit",
            title: "reset an explicit continuous value",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.625),
            inputs: RESET,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 0.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-focus-cancel-implicit",
            title: "focus-loss cancellation restores absent override representation",
            key: "osc1.pos",
            opening: VectorOpening::ImplicitDefault,
            inputs: FOCUS_CANCEL,
            end: ScalarVectorEnd::FocusLost,
            expect: ScalarVectorExpectation {
                normalized: 0.,
                explicit: false,
                terminal: ScalarTerminalExpectation::Cancel { restored: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-cancel-explicit",
            title: "explicit cancellation restores the opening wire representation",
            key: "osc1.pos",
            opening: VectorOpening::Typed("0.625"),
            inputs: CANCEL_EXPLICIT,
            end: ScalarVectorEnd::Cancel,
            expect: ScalarVectorExpectation {
                normalized: 0.625,
                explicit: true,
                terminal: ScalarTerminalExpectation::Cancel { restored: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-host-supersession-wins",
            title: "newer host scalar state wins over a stale edit and cancellation",
            key: "osc1.pos",
            opening: VectorOpening::Position(0.25),
            inputs: SUPERSESSION,
            end: ScalarVectorEnd::Cancel,
            expect: ScalarVectorExpectation {
                normalized: 0.7,
                explicit: true,
                terminal: ScalarTerminalExpectation::Superseded,
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-discrete-fine-step",
            title: "fine mode still moves a discrete control one whole item",
            key: "osc1.unison",
            opening: VectorOpening::Typed("4"),
            inputs: DISCRETE,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 2. / 15.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-discrete-wheel-accumulates",
            title: "fractional wheel detents accumulate across discrete control items",
            key: "osc1.unison",
            opening: VectorOpening::Typed("4"),
            inputs: DISCRETE_WHEEL,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 4. / 15.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
        ScalarInteractionVector {
            id: "scalar-discrete-wheel-boundary",
            title: "outward fractional wheel input at a bound does not swallow reverse movement",
            key: "osc1.unison",
            opening: VectorOpening::Typed("16"),
            inputs: DISCRETE_WHEEL_BOUNDARY,
            end: ScalarVectorEnd::Commit,
            expect: ScalarVectorExpectation {
                normalized: 14. / 15.,
                explicit: true,
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                input_error: None,
            },
        },
    ]
}

/// Result of replaying one scalar vector through canonical draft semantics.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ScalarVectorReport {
    pub vector_id: &'static str,
    pub key: &'static str,
    pub wire: Option<Value>,
    pub normalized: Option<f64>,
    pub explicit: bool,
    /// Canonical physical/exact value text after opening setup and after the
    /// terminal operation. Consumers derive editable value announcements from
    /// these strings instead of formatting duplicate units or choice labels.
    pub readout_before: String,
    pub readout_after: String,
    pub end: Option<ScalarGestureEnd>,
    pub errors: Vec<String>,
}

fn apply_opening(draft: &mut Draft, key: &str, opening: VectorOpening) -> Result<(), String> {
    let gesture = match opening {
        VectorOpening::ImplicitDefault => return Ok(()),
        VectorOpening::Position(x) => Gesture::SetPosition(x),
        VectorOpening::Typed(text) => Gesture::Type(text.into()),
    };
    let control = ScalarControl::bind(draft, key).ok_or("Missing vector control")?;
    control.apply(draft, gesture)?;
    Ok(())
}

fn pointer_gesture(
    tx: &ScalarTransaction,
    dx: f32,
    dy: f32,
    host_scale: Option<f32>,
    fine: bool,
) -> Result<Gesture, String> {
    let logical_dx =
        physical_to_logical_points(dx, host_scale).ok_or("Non-finite vector pointer dx")?;
    let logical_dy =
        physical_to_logical_points(dy, host_scale).ok_or("Non-finite vector pointer dy")?;
    let delta = knob_position_delta(logical_dx, logical_dy, fine)
        .ok_or("Non-finite vector pointer delta")?;
    Ok(Gesture::SetPosition(
        (tx.baseline_normalized() + delta).clamp(0., 1.),
    ))
}

/// Replay a vector against a fresh canonical empty patch. The report is data;
/// use [`validate_scalar_vector`] for the paired pass/fail comparison.
pub fn replay_scalar_vector(
    vector: &ScalarInteractionVector,
    target: Target,
) -> Result<ScalarVectorReport, String> {
    let mut draft = Draft::new(target, json!({"version":1,"set":{}}))?;
    apply_opening(&mut draft, vector.key, vector.opening)?;
    let readout_before = ScalarControl::bind(&draft, vector.key)
        .ok_or("Missing vector control")?
        .readout();
    let mut tx = ScalarTransaction::begin(&draft, vector.key).ok_or("Missing vector control")?;
    let mut discrete_wheel = DiscreteStepAccumulator::default();
    let mut errors = Vec::new();
    fn record(errors: &mut Vec<String>, result: Result<bool, String>) {
        if let Err(error) = result {
            errors.push(error);
        }
    }

    for input in vector.inputs {
        match *input {
            I::PointerCumulative {
                dx,
                dy,
                host_scale,
                fine,
            } => match pointer_gesture(&tx, dx, dy, host_scale, fine) {
                Ok(gesture) => record(&mut errors, tx.change(&mut draft, gesture)),
                Err(error) => errors.push(error),
            },
            I::Wheel { detents, fine } => {
                let discrete = !matches!(tx.control().role(), Role::Slider);
                let units = if discrete {
                    match discrete_wheel.push(tx.control(), detents) {
                        Ok(units) => units,
                        Err(error) => {
                            errors.push(error);
                            0.
                        }
                    }
                } else {
                    detents
                };
                if units != 0. {
                    let gesture = tx.control().step_gesture(units, fine);
                    record(&mut errors, tx.change(&mut draft, gesture));
                }
            }
            I::Key { steps, fine } => {
                let gesture = tx.control().step_gesture(steps, fine);
                record(&mut errors, tx.change(&mut draft, gesture));
            }
            I::HostReservedKey { .. } => {}
            I::Type(text) => record(
                &mut errors,
                tx.change(&mut draft, Gesture::Type(text.into())),
            ),
            I::Reset => record(&mut errors, tx.change(&mut draft, Gesture::Reset)),
            I::SupersedePosition(position) => {
                let control =
                    ScalarControl::bind(&draft, vector.key).ok_or("Missing vector control")?;
                record(
                    &mut errors,
                    control.apply(&mut draft, Gesture::SetPosition(position)),
                );
            }
        }
    }

    let end = match vector.end {
        ScalarVectorEnd::Commit => tx.commit(&mut draft),
        ScalarVectorEnd::Cancel | ScalarVectorEnd::FocusLost => tx.cancel(&mut draft),
    };
    let end = match end {
        Ok(end) => Some(end),
        Err(error) => {
            errors.push(error);
            None
        }
    };

    let wire = draft.patch()["set"].get(vector.key).cloned();
    let explicit = wire.is_some();
    let normalized = ScalarControl::bind(&draft, vector.key).map(|control| control.normalized());
    let readout_after = ScalarControl::bind(&draft, vector.key)
        .ok_or("Missing vector control")?
        .readout();
    Ok(ScalarVectorReport {
        vector_id: vector.id,
        key: vector.key,
        wire,
        normalized,
        explicit,
        readout_before,
        readout_after,
        end,
        errors,
    })
}

/// Replay and compare one vector with its canonical expectation.
pub fn validate_scalar_vector(
    vector: &ScalarInteractionVector,
    target: Target,
) -> Result<ScalarVectorReport, String> {
    let report = replay_scalar_vector(vector, target)?;
    let close = report
        .normalized
        .is_some_and(|x| (x - vector.expect.normalized).abs() <= VECTOR_EPSILON);
    if !close {
        return Err(format!(
            "{} normalized mismatch: got {:?}, expected {}",
            vector.id, report.normalized, vector.expect.normalized
        ));
    }
    if report.explicit != vector.expect.explicit {
        return Err(format!(
            "{} representation mismatch: explicit={}, expected {}",
            vector.id, report.explicit, vector.expect.explicit
        ));
    }
    let terminal_matches = match (vector.expect.terminal, report.end) {
        (
            ScalarTerminalExpectation::Commit { changed },
            Some(ScalarGestureEnd::Commit { changed: actual }),
        ) => changed == actual,
        (
            ScalarTerminalExpectation::Cancel { restored },
            Some(ScalarGestureEnd::Cancel { restored: actual }),
        ) => restored == actual,
        (ScalarTerminalExpectation::Superseded, None) => report
            .errors
            .iter()
            .any(|error| error.contains("Stale Forge scalar")),
        _ => false,
    };
    if !terminal_matches {
        return Err(format!(
            "{} terminal mismatch: got {:?}, errors {:?}, expected {:?}",
            vector.id, report.end, report.errors, vector.expect.terminal
        ));
    }
    match vector.expect.input_error {
        Some(expected) if !report.errors.iter().any(|error| error.contains(expected)) => {
            return Err(format!(
                "{} missing expected input error {expected:?}: {:?}",
                vector.id, report.errors
            ));
        }
        None if vector.expect.terminal != ScalarTerminalExpectation::Superseded
            && !report.errors.is_empty() =>
        {
            return Err(format!(
                "{} unexpected input errors: {:?}",
                vector.id, report.errors
            ));
        }
        _ => {}
    }
    Ok(report)
}

// ---------- Accessibility reference vectors ----------

/// Canonical keyboard-roving membership for one deep-editor section. Visual
/// layout remains responsive and host-owned; this is the semantic order a
/// host exposes to keyboard and assistive-technology navigation.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilitySectionVector {
    pub index: usize,
    pub title: &'static str,
    pub caption: &'static str,
    pub control_keys: Vec<&'static str>,
}

/// Representative accessibility metadata for one scalar flavor. The values
/// are validated against canonical descriptors instead of copied into host
/// harnesses by hand.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilityControlVector {
    pub key: &'static str,
    pub section_caption: Option<&'static str>,
    pub role: &'static str,
    pub fallback_label: String,
    pub help: &'static str,
    pub default_readout: String,
    pub default_normalized: f64,
    pub normalized_step: f64,
}

/// Before/after editable value text for one successful scalar interaction.
/// `value_announcement` is intentionally the canonical readout after the
/// terminal mutation; consumers must not reformat physical units or labels.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilityEditableValueVector {
    pub vector_id: &'static str,
    pub key: &'static str,
    pub fallback_label: String,
    pub before_readout: String,
    pub after_readout: String,
    pub value_announcement: String,
}

/// Boundary statement for host navigation implementations.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilityFocusContract {
    pub section_order: &'static str,
    pub within_section_order: &'static str,
    pub matrix_slots: &'static str,
    pub host_owned: &'static [&'static str],
}

/// Canonical assistive-technology action semantics. Platform bridge exposure
/// remains host-owned, but the value domain and mutation behavior are shared.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilityActionContract {
    pub range_value: &'static str,
    pub increment_decrement: &'static str,
    pub exact_entry: &'static str,
    pub reset: &'static str,
    pub editable_value: &'static str,
}

/// Machine-readable accessibility evidence shared by consumer probes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AccessibilityVectorReport {
    pub sections: Vec<AccessibilitySectionVector>,
    pub controls: Vec<AccessibilityControlVector>,
    pub typed_entry_vectors: Vec<&'static str>,
    pub editable_value_vectors: Vec<AccessibilityEditableValueVector>,
    pub focus_contract: AccessibilityFocusContract,
    pub action_contract: AccessibilityActionContract,
    pub patch_fixture: &'static str,
}

fn accessibility_role(role: Role) -> &'static str {
    match role {
        Role::Slider => "slider",
        Role::SpinButton => "spin-button",
        Role::CheckBox => "check-box",
        Role::Choice => "choice",
    }
}

const ACCESSIBILITY_REPRESENTATIVES: &[(&str, Role, &str)] = &[
    ("osc1.pos", Role::Slider, "Oscillator 1 · osc1.pos"),
    ("filter1.cutoff", Role::Slider, "Filter 1 · filter1.cutoff"),
    ("env1.decay", Role::Slider, "Envelope 1 · env1.decay"),
    (
        "osc1.unison",
        Role::SpinButton,
        "Oscillator 1 · osc1.unison",
    ),
    ("filter1.mode", Role::Choice, "Filter 1 · filter1.mode"),
    ("lfo1.global", Role::CheckBox, "LFO 1 · lfo1.global"),
    ("macro1", Role::Slider, "Performance macros · macro1"),
    (
        "matrix.1.depth",
        Role::Slider,
        "Modulation matrix · matrix.1.depth",
    ),
];

const TYPED_ENTRY_VECTOR_IDS: &[&str] = &[
    "scalar-typed-decimal-comma",
    "scalar-typed-unit-scaled",
    "scalar-typed-integer",
    "scalar-typed-integer-out-of-range",
    "scalar-typed-choice-retry",
];

const EDITABLE_VALUE_VECTOR_IDS: &[&str] = &[
    "scalar-keyboard-fine-and-reserved",
    "scalar-typed-unit-scaled",
    "scalar-typed-integer",
    "scalar-typed-choice-retry",
    "scalar-reset-explicit",
];

/// Validate and emit canonical accessibility vectors. This covers fallback
/// labels, semantic focus membership/order and the typed-entry scalar vector
/// ids; native focus delivery, tab-chain construction, platform events and
/// visual placement remain host-owned.
pub fn validate_accessibility_vectors(target: Target) -> Result<AccessibilityVectorReport, String> {
    let draft = Draft::new(
        target,
        json!({"version":1,"set":{},"route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.0}]}),
    )?;
    let mut sections = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (index, section) in ControlSection::ALL.into_iter().enumerate() {
        let control_keys: Vec<_> = section
            .controls()
            .map(|descriptor| descriptor.key)
            .collect();
        if control_keys.is_empty() {
            return Err(format!("{} has no scalar controls", section.title()));
        }
        for key in &control_keys {
            if key.starts_with("matrix.") {
                return Err(format!("matrix slot {key} leaked into deep-section roving"));
            }
            if !seen.insert(*key) {
                return Err(format!("duplicate deep-section roving key {key}"));
            }
        }
        sections.push(AccessibilitySectionVector {
            index,
            title: section.title(),
            caption: section.accessibility_caption(),
            control_keys,
        });
    }

    let mut controls = Vec::new();
    for &(key, expected_role, expected_label) in ACCESSIBILITY_REPRESENTATIVES {
        let control = ScalarControl::bind(&draft, key)
            .ok_or_else(|| format!("missing accessibility vector control {key}"))?;
        if control.role() != expected_role {
            return Err(format!(
                "{key} role mismatch: got {:?}, expected {expected_role:?}",
                control.role()
            ));
        }
        let fallback_label = control.accessibility_fallback_label();
        if fallback_label != expected_label {
            return Err(format!(
                "{key} fallback label mismatch: got {fallback_label:?}, expected {expected_label:?}"
            ));
        }
        controls.push(AccessibilityControlVector {
            key,
            section_caption: control_section(key).map(|section| section.accessibility_caption()),
            role: accessibility_role(control.role()),
            fallback_label,
            help: control.accessibility_help(),
            default_readout: control.readout(),
            default_normalized: control.normalized(),
            normalized_step: control.normalized_step(),
        });
    }

    let typed_entry_vectors: Vec<_> = scalar_vectors()
        .iter()
        .filter(|vector| {
            vector
                .inputs
                .iter()
                .any(|input| matches!(input, ScalarVectorInput::Type(_)))
        })
        .map(|vector| vector.id)
        .collect();
    if typed_entry_vectors != TYPED_ENTRY_VECTOR_IDS {
        return Err(format!(
            "typed-entry vector ids mismatch: got {typed_entry_vectors:?}, expected {TYPED_ENTRY_VECTOR_IDS:?}"
        ));
    }

    let mut editable_value_vectors = Vec::new();
    for id in EDITABLE_VALUE_VECTOR_IDS {
        let vector = scalar_vectors()
            .iter()
            .find(|vector| vector.id == *id)
            .ok_or_else(|| format!("missing editable-value scalar vector {id}"))?;
        let report = validate_scalar_vector(vector, target)?;
        let control = ScalarControl::bind(&draft, vector.key)
            .ok_or_else(|| format!("missing editable-value control {}", vector.key))?;
        if report.readout_before == report.readout_after {
            return Err(format!(
                "{id} readout did not change: {:?}",
                report.readout_after
            ));
        }
        editable_value_vectors.push(AccessibilityEditableValueVector {
            vector_id: vector.id,
            key: vector.key,
            fallback_label: control.accessibility_fallback_label(),
            before_readout: report.readout_before,
            after_readout: report.readout_after.clone(),
            value_announcement: report.readout_after,
        });
    }

    Ok(AccessibilityVectorReport {
        sections,
        controls,
        typed_entry_vectors,
        editable_value_vectors,
        focus_contract: AccessibilityFocusContract {
            section_order: "ControlSection::ALL ascending",
            within_section_order: "canonical descriptor registry order",
            matrix_slots: "excluded from deep-section roving; matrix surface order is host-owned",
            host_owned: &[
                "native focus delivery and visual focus indication",
                "tab-chain construction and platform key routing",
                "screen-reader/braille bridge implementation",
                "responsive visual layout and hit testing",
            ],
        },
        action_contract: AccessibilityActionContract {
            range_value: concat!(
                "programmatic SetValue uses normalized wire position 0..=1; ",
                "readout carries the physical or exact discrete value"
            ),
            increment_decrement: concat!(
                "Increment/Decrement move by normalized_step; continuous fine input uses ",
                "FINE_STEP_RATIO while discrete controls move one item"
            ),
            exact_entry: concat!(
                "typed entry uses canonical physical units or exact discrete labels; ",
                "malformed input is non-mutating and retryable"
            ),
            reset: concat!(
                "reset uses the descriptor default through the same scalar ",
                "transaction semantics"
            ),
            editable_value: concat!(
                "editable value announcements derive from canonical readout text ",
                "after successful mutation; malformed or superseded input leaves ",
                "the prior value and must not be announced as a change"
            ),
        },
        patch_fixture: concat!(
            "canonical empty scalar patch plus occupied slot 1 ",
            "lfo1→filter1.cutoff at zero depth so the matrix-depth control exists"
        ),
    })
}

// ---------- Playable direct-manipulation vectors ----------

/// Direct-visual normalized comparison tolerance. Physical/log-taper visual
/// witnesses use canonical descriptors and can differ at the last few ulps.
pub const DIRECT_VECTOR_EPSILON: f64 = 1e-9;

/// Which playable visualization a direct-manipulation vector exercises.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum DirectVectorKind {
    /// Horizontal travel on the oscillator waveform/table preview moves the
    /// canonical `oscN.pos` wire position.
    OscillatorPosition { n: usize },
    /// Direct manipulation of one canonical envelope junction.
    EnvelopeHandle {
        n: usize,
        handle: super::envelope::EnvelopeHandle,
    },
    /// Horizontal/vertical travel on the canonical filter response moves
    /// cutoff and resonance together.
    FilterResponse { n: usize },
}

/// Patch topology needed by a direct vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DirectPatchSetup {
    Empty,
    /// Slot 1 routes LFO 1 to filter 1 cutoff with depth +0.4.
    RoutedFilterCutoff,
}

/// One cumulative direct-manipulation input. As with scalar pointer input,
/// deltas are measured from pointer-down, not incrementally from the previous
/// event; hosts convert their pixels/geometry into these canonical units.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum DirectVectorInput {
    /// Cumulative normalized oscillator-position travel.
    OscillatorPositionDelta(f64),
    /// Cumulative envelope time seconds and normalized amplitude travel.
    EnvelopeDelta { seconds: f64, level: f64 },
    /// Cumulative normalized filter cutoff-axis and resonance travel.
    FilterDelta { cutoff: f64, resonance: f64 },
    /// Physical-pointer witness for an envelope graph in a fixture geometry.
    /// `dy_physical` is positive downward, the fixture width/height are logical
    /// points, and host scale conversion happens before dividing by geometry.
    /// Horizontal travel uses the opening canonical preview time span.
    EnvelopePhysicalDelta {
        dx_physical: f32,
        dy_physical: f32,
        host_scale: Option<f32>,
        width_logical: f32,
        height_logical: f32,
    },
    /// Physical-pointer witness for a filter response in a fixture geometry.
    /// Horizontal logical travel is divided by width for normalized cutoff
    /// travel; upward vertical logical travel is divided by height for
    /// normalized resonance. The geometry is conformance-only, not a layout.
    FilterPhysicalDelta {
        dx_physical: f32,
        dy_physical: f32,
        host_scale: Option<f32>,
        width_logical: f32,
        height_logical: f32,
    },
    /// Newer host/session state replaced one scalar outside the active direct
    /// drag. Later drag input or cancellation must fail stale validation and
    /// must not overwrite this value.
    ExternalSetPosition { key: &'static str, normalized: f64 },
}

/// Expected route feedback visible while or after a vector runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ModulationExpectation {
    pub destination: &'static str,
    pub source: &'static str,
    pub depth: f64,
}

/// Expected direct-vector result. Wire positions are normalized canonical
/// control positions; physical units can be derived through descriptors.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DirectVectorExpectation {
    pub normalized: &'static [(&'static str, f64)],
    pub terminal: ScalarTerminalExpectation,
    pub last_touched: Option<&'static str>,
    pub modulation: Option<ModulationExpectation>,
    /// True means the canonical visual witness must differ from opening state;
    /// false means exact cancellation must make it identical again.
    pub visual_change: bool,
}

/// One playable direct-manipulation vector shared by Plugin and Rune.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct DirectInteractionVector {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: DirectVectorKind,
    pub patch: DirectPatchSetup,
    pub inputs: &'static [DirectVectorInput],
    pub end: ScalarVectorEnd,
    pub expect: DirectVectorExpectation,
}

use DirectVectorInput as D;

const OSC_DRAG: &[DirectVectorInput] = &[D::OscillatorPositionDelta(0.625)];
const ENV_DRAG: &[DirectVectorInput] = &[D::EnvelopeDelta {
    seconds: 0.3,
    level: -0.2,
}];
const FILTER_DRAG: &[DirectVectorInput] = &[D::FilterDelta {
    cutoff: 0.1,
    resonance: 0.35,
}];
const ENV_PHYSICAL_DRAG: &[DirectVectorInput] = &[D::EnvelopePhysicalDelta {
    dx_physical: 375.,
    dy_physical: 40.,
    host_scale: Some(1.25),
    width_logical: 655.,
    height_logical: 160.,
}];
const FILTER_PHYSICAL_DRAG: &[DirectVectorInput] = &[D::FilterPhysicalDelta {
    dx_physical: 40.,
    dy_physical: -70.,
    host_scale: Some(1.25),
    width_logical: 320.,
    height_logical: 160.,
}];
const FILTER_STALE_OWNER: &[DirectVectorInput] = &[
    D::FilterDelta {
        cutoff: 0.1,
        resonance: 0.35,
    },
    D::ExternalSetPosition {
        key: "filter1.cutoff",
        normalized: 0.8,
    },
    D::ExternalSetPosition {
        key: "filter1.resonance",
        normalized: 0.1,
    },
    D::FilterDelta {
        cutoff: 0.2,
        resonance: 0.1,
    },
];
const ENV_STALE_OWNER: &[DirectVectorInput] = &[
    D::EnvelopeDelta {
        seconds: 0.3,
        level: -0.2,
    },
    D::ExternalSetPosition {
        key: "env1.decay",
        normalized: 0.7,
    },
    D::ExternalSetPosition {
        key: "env1.sustain",
        normalized: 0.3,
    },
    D::EnvelopeDelta {
        seconds: 0.1,
        level: 0.1,
    },
];

/// Canonical playable drag vectors. The scalar vector catalog covers generic
/// focus/DPI/typing/host-supersession semantics; these vectors pin the visual
/// direct-manipulation mappings and modulation feedback witnesses.
pub fn direct_vectors() -> &'static [DirectInteractionVector] {
    &[
        DirectInteractionVector {
            id: "direct-osc1-waveform-drag",
            title: "oscillator waveform drag moves the canonical table position",
            kind: DirectVectorKind::OscillatorPosition { n: 1 },
            patch: DirectPatchSetup::Empty,
            inputs: OSC_DRAG,
            end: ScalarVectorEnd::Commit,
            expect: DirectVectorExpectation {
                normalized: &[("osc1.pos", 0.625)],
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                last_touched: Some("osc1.pos"),
                modulation: None,
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-env1-decay-sustain-drag",
            title: "envelope decay junction atomically drags time and sustain",
            kind: DirectVectorKind::EnvelopeHandle {
                n: 1,
                handle: super::envelope::EnvelopeHandle::DecayEnd,
            },
            patch: DirectPatchSetup::Empty,
            inputs: ENV_DRAG,
            end: ScalarVectorEnd::Commit,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("env1.decay", 0.62751713),
                    ("env1.sustain", 0.600000011920929),
                ],
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                last_touched: None,
                modulation: None,
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-filter1-response-drag-routed",
            title: "filter response drag moves cutoff and resonance with route feedback",
            kind: DirectVectorKind::FilterResponse { n: 1 },
            patch: DirectPatchSetup::RoutedFilterCutoff,
            inputs: FILTER_DRAG,
            end: ScalarVectorEnd::Commit,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("filter1.cutoff", 0.6663233347786729),
                    ("filter1.resonance", 0.35),
                ],
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                last_touched: Some("filter1.cutoff"),
                modulation: Some(ModulationExpectation {
                    destination: "filter1.cutoff",
                    source: "lfo1",
                    depth: 0.4,
                }),
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-filter1-response-cancel-routed",
            title: "filter response cancellation restores patch, visual and feedback state",
            kind: DirectVectorKind::FilterResponse { n: 1 },
            patch: DirectPatchSetup::RoutedFilterCutoff,
            inputs: FILTER_DRAG,
            end: ScalarVectorEnd::Cancel,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("filter1.cutoff", 0.5663233347786729),
                    ("filter1.resonance", 0.),
                ],
                terminal: ScalarTerminalExpectation::Cancel { restored: true },
                last_touched: None,
                modulation: Some(ModulationExpectation {
                    destination: "filter1.cutoff",
                    source: "lfo1",
                    depth: 0.4,
                }),
                visual_change: false,
            },
        },
        DirectInteractionVector {
            id: "direct-env1-decay-sustain-cancel",
            title: "envelope decay/sustain cancellation restores patch and visual state",
            kind: DirectVectorKind::EnvelopeHandle {
                n: 1,
                handle: super::envelope::EnvelopeHandle::DecayEnd,
            },
            patch: DirectPatchSetup::Empty,
            inputs: ENV_DRAG,
            end: ScalarVectorEnd::Cancel,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("env1.decay", 0.5349951053547011),
                    ("env1.sustain", 0.800000011920929),
                ],
                terminal: ScalarTerminalExpectation::Cancel { restored: true },
                last_touched: None,
                modulation: None,
                visual_change: false,
            },
        },
        DirectInteractionVector {
            id: "direct-env1-decay-sustain-scaled-pointer",
            title: "scaled physical pointer travel maps to the canonical envelope preview",
            kind: DirectVectorKind::EnvelopeHandle {
                n: 1,
                handle: super::envelope::EnvelopeHandle::DecayEnd,
            },
            patch: DirectPatchSetup::Empty,
            inputs: ENV_PHYSICAL_DRAG,
            end: ScalarVectorEnd::Commit,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("env1.decay", 0.6275171274276365),
                    ("env1.sustain", 0.600000011920929),
                ],
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                last_touched: None,
                modulation: None,
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-filter1-response-scaled-pointer",
            title: "scaled physical pointer travel maps to canonical log-frequency and resonance axes",
            kind: DirectVectorKind::FilterResponse { n: 1 },
            patch: DirectPatchSetup::RoutedFilterCutoff,
            inputs: FILTER_PHYSICAL_DRAG,
            end: ScalarVectorEnd::Commit,
            expect: DirectVectorExpectation {
                normalized: &[
                    ("filter1.cutoff", 0.6663233347786729),
                    ("filter1.resonance", 0.35),
                ],
                terminal: ScalarTerminalExpectation::Commit { changed: true },
                last_touched: Some("filter1.cutoff"),
                modulation: Some(ModulationExpectation {
                    destination: "filter1.cutoff",
                    source: "lfo1",
                    depth: 0.4,
                }),
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-filter1-response-stale-owner-refusal",
            title: "newer host state wins over stale filter-drag cancellation",
            kind: DirectVectorKind::FilterResponse { n: 1 },
            patch: DirectPatchSetup::RoutedFilterCutoff,
            inputs: FILTER_STALE_OWNER,
            end: ScalarVectorEnd::Cancel,
            expect: DirectVectorExpectation {
                normalized: &[("filter1.cutoff", 0.8), ("filter1.resonance", 0.1)],
                terminal: ScalarTerminalExpectation::Superseded,
                last_touched: Some("filter1.cutoff"),
                modulation: Some(ModulationExpectation {
                    destination: "filter1.cutoff",
                    source: "lfo1",
                    depth: 0.4,
                }),
                visual_change: true,
            },
        },
        DirectInteractionVector {
            id: "direct-env1-decay-sustain-stale-owner-refusal",
            title: "newer host state wins over stale envelope-drag cancellation",
            kind: DirectVectorKind::EnvelopeHandle {
                n: 1,
                handle: super::envelope::EnvelopeHandle::DecayEnd,
            },
            patch: DirectPatchSetup::Empty,
            inputs: ENV_STALE_OWNER,
            end: ScalarVectorEnd::Cancel,
            expect: DirectVectorExpectation {
                normalized: &[("env1.decay", 0.7), ("env1.sustain", 0.3)],
                terminal: ScalarTerminalExpectation::Superseded,
                last_touched: None,
                modulation: None,
                visual_change: true,
            },
        },
    ]
}

/// Replay evidence for one direct vector, including the patch and canonical
/// visual witnesses before and after the input.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DirectVectorReport {
    pub vector_id: &'static str,
    pub patch_before: Value,
    pub patch_after: Value,
    pub wires: std::collections::BTreeMap<String, Value>,
    pub normalized: std::collections::BTreeMap<String, f64>,
    pub visual_before: Value,
    pub visual_after: Value,
    pub last_touched: Option<&'static str>,
    pub routes: Vec<Value>,
    pub end: Option<ScalarGestureEnd>,
    pub errors: Vec<String>,
}

fn direct_patch(setup: DirectPatchSetup) -> Value {
    match setup {
        DirectPatchSetup::Empty => json!({"version":1,"set":{}}),
        DirectPatchSetup::RoutedFilterCutoff => json!({
            "version":1,
            "set":{},
            "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.4}]
        }),
    }
}

fn probes(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let last = samples.len() - 1;
    [0, last / 4, last / 2, last * 3 / 4, last]
        .into_iter()
        .map(|i| samples[i])
        .collect()
}

fn visual_witness(draft: &Draft, kind: DirectVectorKind) -> Value {
    use super::analysis;
    match kind {
        DirectVectorKind::OscillatorPosition { n } => {
            let prefix = format!("osc{n}");
            let table = draft
                .value(&format!("{prefix}.table"))
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default();
            let position = draft.plain(&format!("{prefix}.pos")).unwrap_or_default() as f32;
            let Some(recipe) = rizz_dsp::forge::recipes::find(&table) else {
                return json!({"kind":"oscillator-waveform","table":table,"error":"unknown table"});
            };
            let frames = analysis::Frames::build(recipe);
            let samples = frames.samples(position);
            let mean_abs = samples.iter().map(|x| x.abs()).sum::<f32>() / samples.len() as f32;
            json!({
                "kind":"oscillator-waveform",
                "table":frames.name,
                "position":position,
                "mean_abs":mean_abs,
                "probes":probes(&samples),
            })
        }
        DirectVectorKind::EnvelopeHandle { n, handle } => {
            let shape = analysis::EnvelopeShape::read(draft, n);
            let samples = shape.samples(64);
            let layout = super::envelope::handle_layout(&shape)
                .into_iter()
                .find(|item| item.handle == handle)
                .map(|item| json!({"x":item.x,"level":item.level}));
            json!({
                "kind":"envelope",
                "attack_s":shape.attack_s,
                "decay_s":shape.decay_s,
                "sustain":shape.sustain,
                "release_s":shape.release_s,
                "handle":layout,
                "probes":probes(&samples),
            })
        }
        DirectVectorKind::FilterResponse { n } => {
            let response = analysis::Response::read(draft, n);
            let samples = response.curve();
            let layout = super::filter::handle_layout(&response);
            json!({
                "kind":"filter-response",
                "cutoff_x":layout.x,
                "resonance":layout.resonance,
                "probes":probes(&samples),
            })
        }
    }
}

enum ActiveDirectDrag {
    Oscillator { tx: ScalarTransaction },
    Envelope(super::envelope::EnvelopeDrag),
    Filter(super::filter::FilterDrag),
}

fn scaled_physical_xy(
    dx_physical: f32,
    dy_physical: f32,
    host_scale: Option<f32>,
    width_logical: f32,
    height_logical: f32,
) -> Result<(f64, f64), String> {
    if !width_logical.is_finite()
        || width_logical <= 0.
        || !height_logical.is_finite()
        || height_logical <= 0.
    {
        return Err("Invalid direct vector fixture geometry".into());
    }
    let logical_dx = physical_to_logical_points(dx_physical, host_scale)
        .ok_or("Non-finite direct pointer dx")?;
    let logical_dy = physical_to_logical_points(dy_physical, host_scale)
        .ok_or("Non-finite direct pointer dy")?;
    let x = f64::from(logical_dx) / f64::from(width_logical);
    let y = f64::from(-logical_dy) / f64::from(height_logical);
    if !x.is_finite() || !y.is_finite() {
        return Err("Non-finite direct pointer delta".into());
    }
    Ok((x, y))
}

/// Replay one direct vector against its declared patch setup.
pub fn replay_direct_vector(
    vector: &DirectInteractionVector,
    target: Target,
) -> Result<DirectVectorReport, String> {
    let mut draft = Draft::new(target, direct_patch(vector.patch))?;
    let patch_before = draft.patch().clone();
    let visual_before = visual_witness(&draft, vector.kind);
    let envelope_preview_seconds = match vector.kind {
        DirectVectorKind::EnvelopeHandle { n, .. } => {
            f64::from(super::analysis::EnvelopeShape::read(&draft, n).preview_total_seconds())
        }
        _ => 1.,
    };

    let mut active = match vector.kind {
        DirectVectorKind::OscillatorPosition { n } => {
            let key = match n {
                1 => "osc1.pos",
                2 => "osc2.pos",
                _ => return Err("Unsupported oscillator vector".into()),
            };
            ActiveDirectDrag::Oscillator {
                tx: ScalarTransaction::begin(&draft, key).ok_or("Missing oscillator control")?,
            }
        }
        DirectVectorKind::EnvelopeHandle { n, handle } => ActiveDirectDrag::Envelope(
            super::envelope::EnvelopeDrag::begin(&draft, handle, n)
                .ok_or("Missing envelope drag control")?,
        ),
        DirectVectorKind::FilterResponse { n } => ActiveDirectDrag::Filter(
            super::filter::FilterDrag::begin(&draft, n).ok_or("Missing or disabled filter drag")?,
        ),
    };

    let mut errors = Vec::new();
    fn record(errors: &mut Vec<String>, result: Result<bool, String>) {
        if let Err(error) = result {
            errors.push(error);
        }
    }
    for input in vector.inputs {
        let result = match (&mut active, *input) {
            (ActiveDirectDrag::Oscillator { tx }, D::OscillatorPositionDelta(delta))
                if delta.is_finite() =>
            {
                tx.change(
                    &mut draft,
                    Gesture::SetPosition((tx.baseline_normalized() + delta).clamp(0., 1.)),
                )
            }
            (ActiveDirectDrag::Envelope(drag), D::EnvelopeDelta { seconds, level }) => {
                drag.change(&mut draft, seconds, level)
            }
            (
                ActiveDirectDrag::Envelope(drag),
                D::EnvelopePhysicalDelta {
                    dx_physical,
                    dy_physical,
                    host_scale,
                    width_logical,
                    height_logical,
                },
            ) => scaled_physical_xy(
                dx_physical,
                dy_physical,
                host_scale,
                width_logical,
                height_logical,
            )
            .and_then(|(x, level)| drag.change(&mut draft, x * envelope_preview_seconds, level)),
            (ActiveDirectDrag::Filter(drag), D::FilterDelta { cutoff, resonance }) => {
                drag.change(&mut draft, cutoff, resonance)
            }
            (
                ActiveDirectDrag::Filter(drag),
                D::FilterPhysicalDelta {
                    dx_physical,
                    dy_physical,
                    host_scale,
                    width_logical,
                    height_logical,
                },
            ) => scaled_physical_xy(
                dx_physical,
                dy_physical,
                host_scale,
                width_logical,
                height_logical,
            )
            .and_then(|(cutoff, resonance)| drag.change(&mut draft, cutoff, resonance)),
            (_, D::ExternalSetPosition { key, normalized }) => ScalarControl::bind(&draft, key)
                .ok_or("Missing direct vector external control".into())
                .and_then(|control| control.apply(&mut draft, Gesture::SetPosition(normalized))),
            _ => Err("Direct vector input does not match its visualization".into()),
        };
        record(&mut errors, result);
    }

    let end = match (vector.end, active) {
        (ScalarVectorEnd::Commit, ActiveDirectDrag::Oscillator { tx }) => tx.commit(&mut draft),
        (
            ScalarVectorEnd::Cancel | ScalarVectorEnd::FocusLost,
            ActiveDirectDrag::Oscillator { tx },
        ) => tx.cancel(&mut draft),
        (ScalarVectorEnd::Commit, ActiveDirectDrag::Envelope(drag)) => drag.commit(&mut draft),
        (
            ScalarVectorEnd::Cancel | ScalarVectorEnd::FocusLost,
            ActiveDirectDrag::Envelope(drag),
        ) => drag.cancel(&mut draft),
        (ScalarVectorEnd::Commit, ActiveDirectDrag::Filter(drag)) => drag.commit(&mut draft),
        (ScalarVectorEnd::Cancel | ScalarVectorEnd::FocusLost, ActiveDirectDrag::Filter(drag)) => {
            drag.cancel(&mut draft)
        }
    };
    let end = match end {
        Ok(end) => Some(end),
        Err(error) => {
            errors.push(error);
            None
        }
    };

    let mut wires = std::collections::BTreeMap::new();
    let mut normalized = std::collections::BTreeMap::new();
    for (key, _) in vector.expect.normalized {
        if let Some(wire) = draft.patch()["set"].get(*key).cloned() {
            wires.insert((*key).into(), wire);
        }
        if let Some(control) = ScalarControl::bind(&draft, key) {
            normalized.insert((*key).into(), control.normalized());
        }
    }
    let routes = vector
        .expect
        .modulation
        .map(|expect| {
            draft
                .routes_to(expect.destination)
                .into_iter()
                .map(|row| {
                    json!({
                        "slot":row.slot,
                        "source":row.source,
                        "via":row.via,
                        "destination":row.destination,
                        "base_depth":row.base_depth,
                        "depth":row.depth,
                        "depth_overridden":row.depth_overridden,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let patch_after = draft.patch().clone();
    let visual_after = visual_witness(&draft, vector.kind);
    Ok(DirectVectorReport {
        vector_id: vector.id,
        patch_before,
        patch_after,
        wires,
        normalized,
        visual_before,
        visual_after,
        last_touched: draft.last_touched(),
        routes,
        end,
        errors,
    })
}

/// Replay and compare one direct vector with its canonical expectation.
pub fn validate_direct_vector(
    vector: &DirectInteractionVector,
    target: Target,
) -> Result<DirectVectorReport, String> {
    let report = replay_direct_vector(vector, target)?;
    for (key, expected) in vector.expect.normalized {
        let actual = report.normalized.get(*key).copied();
        if !actual.is_some_and(|actual| (actual - expected).abs() <= DIRECT_VECTOR_EPSILON) {
            return Err(format!(
                "{} {key} normalized mismatch: got {:?}, expected {expected}",
                vector.id, actual
            ));
        }
    }
    let terminal_matches = match (vector.expect.terminal, report.end) {
        (
            ScalarTerminalExpectation::Commit { changed },
            Some(ScalarGestureEnd::Commit { changed: actual }),
        ) => changed == actual,
        (
            ScalarTerminalExpectation::Cancel { restored },
            Some(ScalarGestureEnd::Cancel { restored: actual }),
        ) => restored == actual,
        (ScalarTerminalExpectation::Superseded, None) => report
            .errors
            .iter()
            .any(|error| error.contains("Stale Forge")),
        _ => false,
    };
    if !terminal_matches {
        return Err(format!(
            "{} terminal mismatch: got {:?}, errors {:?}, expected {:?}",
            vector.id, report.end, report.errors, vector.expect.terminal
        ));
    }
    if report.last_touched != vector.expect.last_touched {
        return Err(format!(
            "{} last-touched mismatch: got {:?}, expected {:?}",
            vector.id, report.last_touched, vector.expect.last_touched
        ));
    }
    if let Some(expect) = vector.expect.modulation {
        let found = report.routes.iter().any(|row| {
            row["source"] == expect.source
                && row["destination"] == expect.destination
                && row["depth"]
                    .as_f64()
                    .is_some_and(|depth| (depth - expect.depth).abs() <= DIRECT_VECTOR_EPSILON)
        });
        if !found {
            return Err(format!(
                "{} modulation feedback missing: {:?}",
                vector.id, report.routes
            ));
        }
    }
    if (report.visual_before != report.visual_after) != vector.expect.visual_change {
        return Err(format!(
            "{} visual witness mismatch: before {:?}, after {:?}, expected change {}",
            vector.id, report.visual_before, report.visual_after, vector.expect.visual_change
        ));
    }
    if vector.expect.terminal != ScalarTerminalExpectation::Superseded && !report.errors.is_empty()
    {
        return Err(format!(
            "{} unexpected direct input errors: {:?}",
            vector.id, report.errors
        ));
    }
    Ok(report)
}

mod topology;

pub use topology::{
    StaleApplyFixtureReport, TopologyInteractionVector, TopologyRouteWitness, TopologyStageReport,
    TopologyVectorInput, TopologyVectorKind, TopologyVectorOpening, TopologyVectorReport,
    replay_topology_vector, topology_vectors, validate_stale_apply_fixture,
    validate_topology_vector,
};
