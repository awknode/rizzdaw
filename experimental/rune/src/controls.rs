//! UI-thread parameter gestures. Keep one `Control` per stable parameter ID,
//! across view rebuilds. Only `Change::Commit` belongs in document history.

/// Track/master volume and Gain/Pan device gain have different ranges and tapers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Parameter {
    Volume,
    Pan,
    Gain,
    Frequency,
    SendLevel,
    DuckAmount,
    DuckAttack,
    DuckRelease,
}

impl Parameter {
    /// Finite bounds for assistive technology. The fader's bottom represents silence.
    pub fn bounds(self) -> (f32, f32) {
        match self {
            Self::Volume => (-70.0, 6.0),
            Self::Pan => (-1.0, 1.0),
            Self::Gain => (-60.0, 24.0),
            Self::Frequency => (20.0, 20_000.0),
            Self::SendLevel => (-60.0, 6.0),
            Self::DuckAmount => (0.0, 24.0),
            Self::DuckAttack => (0.1, 50.0),
            Self::DuckRelease => (10.0, 1000.0),
        }
    }

    pub fn reset_value(self) -> f32 {
        match self {
            Self::Frequency => 1000.0,
            Self::SendLevel => -12.0,
            Self::DuckAmount => 9.0,
            Self::DuckAttack => 6.0,
            Self::DuckRelease => 140.0,
            _ => 0.0,
        }
    }

    fn valid(self, value: f32) -> bool {
        let (lo, hi) = self.bounds();
        value <= hi && (self == Self::Volume || value >= lo)
    }

    // Keep the accumulator in f64, independent of rounded readouts and f32 previews.
    fn position(self, value: f32) -> f64 {
        let (lo, hi) = self.bounds();
        if value <= lo {
            return 0.0;
        }
        let (lo, hi, v) = (lo as f64, hi as f64, value as f64);
        match self {
            Self::Volume => 10f64.powf((v - hi) / 80.0),
            Self::Frequency => (v / lo).ln() / (hi / lo).ln(),
            _ => (v - lo) / (hi - lo),
        }
    }

    fn plain(self, pos: f64) -> f32 {
        let (lo, hi) = self.bounds();
        let (lo, hi) = (lo as f64, hi as f64);
        let v = match self {
            Self::Volume => hi + 80.0 * pos.log10(),
            Self::Frequency => lo * (hi / lo).powf(pos),
            _ => lo + pos * (hi - lo),
        };
        if self == Self::Volume && v <= lo {
            return f32::NEG_INFINITY;
        }
        // Returning exactly to the detent shouldn't create a tiny nonzero pan/gain.
        if v.abs() < 1e-12 { 0.0 } else { v as f32 }
    }

    // Clamp the accumulator itself. Reversing at an end stop must respond immediately.
    fn nudge(self, value: f32, steps: &mut f64) -> f32 {
        let (lo, hi) = self.bounds();
        if self == Self::Frequency {
            let base = self.position(value);
            *steps = steps.clamp(-50.0 * base, 50.0 * (1.0 - base));
            return self.plain((base + *steps / 50.0).clamp(0.0, 1.0));
        }
        let step = if self == Self::Pan { 0.01 } else { 0.5 };
        let base = value.max(lo) as f64;
        *steps = steps.clamp((lo as f64 - base) / step, (hi as f64 - base) / step);
        let v = (base + *steps * step) as f32;
        if self == Self::Volume && v <= lo {
            f32::NEG_INFINITY
        } else {
            v.clamp(lo, hi)
        }
    }

    /// Parse plain values, allowing the same unit suffixes used in the readout.
    pub fn parse(self, text: &str) -> Result<f32, EntryError> {
        let text = text.trim().replace('−', "-").to_ascii_lowercase();
        let s = text.as_str();
        let (number, scale) = match self {
            Self::Gain | Self::Volume | Self::SendLevel | Self::DuckAmount => {
                let n = s.strip_suffix("db").unwrap_or(s).trim();
                if self == Self::Volume && matches!(n, "-inf" | "-∞") {
                    return Ok(f32::NEG_INFINITY);
                }
                (n, 1.0)
            }
            Self::DuckAttack | Self::DuckRelease => (s.strip_suffix("ms").unwrap_or(s), 1.0),
            Self::Frequency => match s.strip_suffix("khz") {
                Some(n) => (n, 1000.0),
                None => (s.strip_suffix("hz").unwrap_or(s), 1.0),
            },
            Self::Pan if s == "c" => return Ok(0.0),
            Self::Pan => match s.strip_suffix(['l', 'r']) {
                Some(n) if !n.starts_with(['-', '+']) => {
                    (n, if s.ends_with('l') { -0.01 } else { 0.01 })
                }
                _ => (s, 1.0),
            },
        };
        let value = number
            .trim()
            .parse::<f64>()
            .map_err(|_| EntryError::Invalid)?
            * scale;
        if !value.is_finite() || !(value as f32).is_finite() {
            return Err(EntryError::Invalid);
        }
        let (lo, hi) = self.bounds();
        if value > hi as f64 || (self != Self::Volume && value < lo as f64) {
            return Err(EntryError::OutsideRange);
        }
        Ok(value as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryError {
    Invalid,
    OutsideRange,
    Busy,
}

/// Consecutive wheel messages without a native end phase form one burst.
pub const WHEEL_IDLE: f64 = 0.25;

#[derive(Clone, Copy, Debug)]
pub enum Input {
    /// Fader travel in window points, sampled on press. Knobs use 200 points.
    Down {
        travel: f32,
    },
    /// Cumulative displacement from the press in window points, positive down.
    Drag {
        dy: f32,
        fine: bool,
        released: bool,
    },
    Wheel {
        ticks: f32,
        fine: bool,
        now: f64,
    },
    WheelEnd,
    WheelCancel,
    Poll(f64),
    Key {
        steps: i32,
        fine: bool,
    },
    KeyUp,
    /// Discrete assistive increment/decrement, without a keyboard release.
    Step(i32),
    /// Absolute assistive value in the advertised finite range.
    Set(f64),
    Limit(bool),
    Reset,
    DoubleClick,
    Enter,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Preview(f32),
    Restore(f32),
    Commit {
        before: f32,
        after: f32,
    },
    /// Open a text field, select this unrounded plain value, and call `submit` on Return.
    Edit(String),
}

#[derive(Clone, Copy, Debug)]
enum Source {
    Drag {
        previous: f32,
        travel: f64,
        position: f64,
    },
    Wheel {
        due: f64,
        steps: f64,
    },
    Key {
        steps: f64,
    },
}

#[derive(Clone, Debug)]
pub struct Control {
    parameter: Parameter,
    value: f32,
    before: f32,
    source: Option<Source>,
}

impl Control {
    pub fn new(parameter: Parameter, value: f32) -> Self {
        let value = if parameter.valid(value) {
            value
        } else {
            parameter.reset_value()
        };
        Self {
            parameter,
            value,
            before: value,
            source: None,
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn position(&self) -> f32 {
        self.parameter.position(self.value) as f32
    }

    pub fn active(&self) -> bool {
        self.source.is_some()
    }

    pub fn readout(&self) -> String {
        let v = self.value;
        match self.parameter {
            Parameter::Volume if v == f32::NEG_INFINITY => "−∞ dB".into(),
            Parameter::Volume | Parameter::Gain | Parameter::SendLevel => format!("{v:+.2} dB"),
            Parameter::DuckAmount => format!("{v:.1} dB"),
            Parameter::Frequency => format!("{v:.2} Hz"),
            Parameter::DuckAttack | Parameter::DuckRelease => format!("{v:.1} ms"),
            Parameter::Pan if v == 0.0 => "C".into(),
            Parameter::Pan => format!("{:.1}{}", v.abs() * 100.0, if v < 0.0 { 'L' } else { 'R' }),
        }
    }

    /// (now, min, max) for Rune `range_value`; never expose infinity in AccessKit.
    pub fn accessible_range(&self) -> (f64, f64, f64) {
        let (lo, hi) = self.parameter.bounds();
        (self.value.max(lo) as f64, lo as f64, hi as f64)
    }

    fn finish(&mut self, emit: &mut impl FnMut(Change)) {
        self.source = None;
        if self.before != self.value {
            emit(Change::Commit {
                before: self.before,
                after: self.value,
            });
            self.before = self.value;
        }
    }

    /// The text editor owns its draft. Invalid input leaves it open for correction;
    /// discarding the draft requires no document/engine write.
    pub fn submit(&mut self, text: &str, mut emit: impl FnMut(Change)) -> Result<(), EntryError> {
        if self.active() {
            return Err(EntryError::Busy);
        }
        self.value = self.parameter.parse(text)?;
        self.finish(&mut emit);
        Ok(())
    }

    /// Route one event on the UI thread. An expired wheel burst can finish just
    /// before a second, independent command, so this emits rather than returns.
    pub fn input(&mut self, event: Input, mut emit: impl FnMut(Change)) {
        use Input::*;
        if matches!(event, WheelCancel) && !matches!(self.source, Some(Source::Wheel { .. })) {
            return;
        }
        if matches!(event, Cancel | WheelCancel) {
            self.source = None;
            if self.value != self.before {
                self.value = self.before;
                emit(Change::Restore(self.value));
            }
            return;
        }
        if let Some(Source::Wheel { due, .. }) = self.source {
            match event {
                Poll(now) | Wheel { now, .. } if now < due => {}
                KeyUp | Drag { .. } => return,
                _ => self.finish(&mut emit),
            }
        }
        let old = self.value;
        let sensitivity = |fine| if fine { 0.1 } else { 1.0 };
        match event {
            Down { travel } if !self.active() => {
                let travel =
                    if self.parameter == Parameter::Volume && travel.is_finite() && travel > 0.0 {
                        travel as f64
                    } else {
                        200.0
                    };
                self.source = Some(Source::Drag {
                    previous: 0.0,
                    travel,
                    position: self.parameter.position(old),
                });
            }
            Drag { dy, fine, released } => {
                let Some(Source::Drag {
                    previous,
                    travel,
                    position,
                }) = &mut self.source
                else {
                    return;
                };
                if dy.is_finite() && dy != *previous {
                    *position = (*position
                        + (*previous as f64 - dy as f64) * sensitivity(fine) / *travel)
                        .clamp(0.0, 1.0);
                    *previous = dy;
                    self.value = self.parameter.plain(*position);
                }
                if released {
                    if self.value == self.before && self.value != old {
                        emit(Change::Restore(self.before));
                    }
                    return self.finish(&mut emit);
                }
            }
            Wheel { ticks, fine, now } if ticks.is_finite() && ticks != 0.0 && now.is_finite() => {
                let Source::Wheel { due, steps } = self.source.get_or_insert(Source::Wheel {
                    due: now,
                    steps: 0.0,
                }) else {
                    return;
                };
                *due = now + WHEEL_IDLE;
                *steps += ticks as f64 * sensitivity(fine);
                self.value = self.parameter.nudge(self.before, steps);
            }
            Key { steps: delta, fine } => {
                let Source::Key { steps } = self.source.get_or_insert(Source::Key { steps: 0.0 })
                else {
                    return;
                };
                *steps += delta as f64 * sensitivity(fine);
                self.value = self.parameter.nudge(self.before, steps);
            }
            KeyUp if matches!(self.source, Some(Source::Key { .. })) => {
                return self.finish(&mut emit);
            }
            _ if self.active() => return,
            _ => {
                let (lo, hi) = self.parameter.bounds();
                self.value = match event {
                    Reset => self.parameter.reset_value(),
                    DoubleClick if self.parameter == Parameter::Pan => 0.0,
                    DoubleClick | Enter => return emit(Change::Edit(old.to_string())),
                    Step(n) => self.parameter.nudge(old, &mut (n as f64)),
                    Limit(upper) => self.parameter.plain(if upper { 1.0 } else { 0.0 }),
                    Set(v) if v.is_finite() && v <= hi as f64 && v >= lo as f64 => {
                        if v == lo as f64 {
                            self.parameter.plain(0.0)
                        } else {
                            v as f32
                        }
                    }
                    _ => return,
                };
                return self.finish(&mut emit);
            }
        }
        if old != self.value {
            emit(Change::Preview(self.value));
        }
    }
}

/// Attach Rune input + slider semantics to an already painted control. The
/// dispatcher is a Copy closure `Fn(&mut App, Input, &mut rune::Tx)`; see
/// docs/rune/controls.md for polling, text entry and undo. Resolving Rune at
/// the call site also lets the state machine run standalone without a GUI.
/// The optional seventh argument names a composite ancestor that owns keyboard
/// focus while this control is one of its roving items, so wheel gestures over
/// the item still reach the same state machine.
#[macro_export]
macro_rules! bind_rune_control {
    ($el:expr, $control:expr, $key:expr, $label:expr, $state:ty, $dispatch:expr) => {{ $crate::bind_rune_control!($el, $control, $key, $label, $state, $dispatch, "") }};
    ($el:expr, $control:expr, $key:expr, $label:expr, $state:ty, $dispatch:expr, $composite_focus:expr) => {{
        $crate::bind_rune_control!(
            $el,
            $control,
            $key,
            $label,
            $state,
            $dispatch,
            $composite_focus,
            false
        )
    }};
    ($el:expr, $control:expr, $key:expr, $label:expr, $state:ty, $dispatch:expr, $composite_focus:expr, $composite_item:expr) => {{
        use ::rune::{GesturePhase, Key, Mods, Phase, Tx};
        use $crate::controls::{Input, WHEEL_IDLE};
        let control = $control;
        let (value, min, max) = control.accessible_range();
        let control_active = control.active();
        let key = $key.to_string();
        let composite_item = $composite_item;
        let step = |k: &Key| match k {
            Key::Up | Key::Right => Some(1),
            Key::Down | Key::Left => Some(-1),
            Key::PageUp => Some(10),
            Key::PageDown => Some(-10),
            _ => None,
        };
        let bound = $el
            .key(key.clone())
            .role("slider")
            .label($label)
            .focusable(true)
            .range_value(value, min, max)
            .a11y_value(control.readout())
            .on_step(move |s: &mut $state, n, tx| ($dispatch)(s, Input::Step(n), tx))
            .on_step_limit(move |s: &mut $state, high, tx| ($dispatch)(s, Input::Limit(high), tx))
            .on_set_value(move |s: &mut $state, v, tx| ($dispatch)(s, Input::Set(v), tx))
            .on_press_with(Mods::CMD, move |s: &mut $state, tx: &mut Tx| {
                ($dispatch)(s, Input::Reset, tx)
            })
            .on_double_press(move |s: &mut $state, tx: &mut Tx| {
                ($dispatch)(s, Input::DoubleClick, tx)
            })
            .touch_drag_axis(false)
            .on_drag(move |s: &mut $state, d, tx| {
                let action = match d.phase {
                    Phase::Down => Input::Down { travel: d.h },
                    Phase::Up if d.cancelled() => Input::Cancel,
                    _ => Input::Drag {
                        dy: d.dy,
                        fine: tx.mods().shift,
                        released: d.phase == Phase::Up,
                    },
                };
                ($dispatch)(s, action, tx);
            })
            .on_wheel(move |s: &mut $state, w, tx| {
                if (tx.focused() != Some(key.as_str()) && tx.focused() != Some($composite_focus))
                    || w.mods.cmd
                    || w.mods.alt
                    || w.touch
                {
                    return false;
                }
                if w.momentum {
                    return true;
                }
                if w.cancelled {
                    ($dispatch)(s, Input::WheelCancel, tx);
                    return true;
                }
                // Rune wheel deltas are positive in the content-down direction;
                // control steps are positive toward the top/end of the control.
                let ticks = -w
                    .ticks
                    .unwrap_or_else(|| w.unrouted_dy.unwrap_or(w.dy) / 40.0);
                if ticks != 0.0 {
                    let now = tx.clock();
                    ($dispatch)(
                        s,
                        Input::Wheel {
                            ticks,
                            fine: w.mods.shift,
                            now,
                        },
                        tx,
                    );
                    tx.wake_at(now + WHEEL_IDLE);
                }
                if w.phase == GesturePhase::Ended {
                    ($dispatch)(s, Input::WheelEnd, tx);
                }
                ticks != 0.0 || w.phase == GesturePhase::Ended
            });
        if composite_item {
            // The composite ancestor owns arrow-key navigation. Roving items keep
            // pointer, wheel and assistive-technology actions, but are not Tab
            // stops and do not install item-level keyboard stepping handlers.
            bound.focusable(false)
        } else {
            bound
                .on_key_preview(move |s: &mut $state, e, tx| {
                    if e.mods.cmd || e.mods.alt || e.mods.ctrl || e.mods.logo {
                        return false;
                    }
                    let action = match e.key {
                        Key::Enter => Input::Enter,
                        Key::Escape if control_active => Input::Cancel,
                        Key::Home => Input::Reset,
                        Key::End => Input::Limit(true),
                        _ => match step(&e.key) {
                            Some(steps) => Input::Key {
                                steps,
                                fine: e.mods.shift,
                            },
                            None => return false,
                        },
                    };
                    ($dispatch)(s, action, tx);
                    true
                })
                .on_key_up(move |s: &mut $state, e, tx| {
                    if step(&e.key).is_none() {
                        return false;
                    }
                    ($dispatch)(s, Input::KeyUp, tx);
                    true
                })
                .on_focus_change(move |s: &mut $state, focused, tx| {
                    if !focused {
                        ($dispatch)(s, Input::Cancel, tx);
                    }
                })
        }
    }};
}

/// Attach a control as a roving item of a composite widget. This is the same
/// input/state-machine binding as [`bind_rune_control!`], except the item is
/// never an independent keyboard focus stop and item-level arrow/Page/Home/End
/// handlers are not installed: the composite container owns those keys. Wheel
/// input still reaches the control when the named composite is focused, and
/// pointer dragging plus assistive increment/decrement/set-value actions are
/// unchanged.
#[macro_export]
macro_rules! bind_rune_composite_control {
    ($el:expr, $control:expr, $key:expr, $label:expr, $state:ty, $dispatch:expr) => {{ $crate::bind_rune_composite_control!($el, $control, $key, $label, $state, $dispatch, "") }};
    ($el:expr, $control:expr, $key:expr, $label:expr, $state:ty, $dispatch:expr, $composite_focus:expr) => {{
        $crate::bind_rune_control!(
            $el,
            $control,
            $key,
            $label,
            $state,
            $dispatch,
            $composite_focus,
            true
        )
    }};
}

/// UI ballistics per stereo channel. Feed fresh linear peak and engine-windowed RMS.
/// The moving bars are host display ballistics; held peaks, the over-range
/// latch and measurement availability belong to the shared measured-peak
/// contract: held means held until an explicit reset, never a time-dependent
/// release, and unavailable measurement is identified rather than displayed
/// as stale evidence.
#[derive(Debug, Clone, Copy)]
pub struct Meter {
    pub peak_db: [f32; 2],
    pub rms_db: [f32; 2],
    contract: rizz_vm::forge::peak::OutputPeakMeter,
}

impl Default for Meter {
    fn default() -> Self {
        Self {
            peak_db: [-60.0; 2],
            rms_db: [-60.0; 2],
            contract: rizz_vm::forge::peak::OutputPeakMeter::default(),
        }
    }
}

impl Meter {
    pub fn update(&mut self, peak: [f32; 2], rms: [f32; 2], seconds: f32) {
        let dt = if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
        let db = |a: f32| {
            if a.is_finite() {
                (20.0 * a.abs().log10()).max(-60.0)
            } else {
                -60.0
            }
        };
        if let Ok(measurement) = rizz_vm::forge::peak::OutputLevelMeasurement::new(peak[0], peak[1])
        {
            // Invalid input is rejected inside the contract without changing
            // held evidence; neither path is a substitute for measurement.
            let _ = self.contract.observe(measurement);
        }
        for i in 0..2 {
            let p = db(peak[i]);
            self.peak_db[i] = p.max(self.peak_db[i] - dt * 20.0);
            self.rms_db[i] = db(rms[i]).max(self.rms_db[i] - dt * 20.0);
        }
    }

    /// Held peak per channel in dBFS, latching only upward until the explicit
    /// reset. -60 is the display floor: no hold line is drawn at or below it.
    pub fn hold_db(&self) -> [f32; 2] {
        let db = |a: f32| {
            if a.is_finite() && a > 0.0 {
                (20.0 * a.log10()).max(-60.0)
            } else {
                -60.0
            }
        };
        match self.contract.held() {
            Some(held) => [db(held.left_peak), db(held.right_peak)],
            None => [-60.0; 2],
        }
    }

    /// Measured over-range since the last reset. Resetting while the current
    /// measurement is itself over full scale truthfully remains latched.
    pub fn clipped(&self) -> bool {
        self.contract.over_range()
    }

    /// Whether the host is supplying measured output at all. Unavailable is
    /// not silence: it must be identified, never displayed as a stale zero.
    pub fn available(&self) -> bool {
        self.contract.available()
    }

    /// The explicit user reset: clear held peaks and the over-range latch.
    /// The current measurement becomes the new held baseline.
    pub fn reset(&mut self) {
        self.contract.reset_held();
    }

    /// Measurement is gone (device loss, fault reset): drop every trace so
    /// nothing stale presents as current host evidence.
    pub fn mark_unavailable(&mut self) {
        self.contract.mark_unavailable();
        self.peak_db = [-60.0; 2];
        self.rms_db = [-60.0; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::{Change::*, Input::*, Parameter::*, *};

    fn run(c: &mut Control, events: &[Input]) -> Vec<Change> {
        let mut out = Vec::new();
        for &event in events {
            c.input(event, |change| out.push(change));
        }
        out
    }

    fn drag(dy: f32, fine: bool, released: bool) -> Input {
        Drag { dy, fine, released }
    }
    fn wheel(ticks: f32, now: f64) -> Input {
        Wheel {
            ticks,
            now,
            fine: false,
        }
    }
    const DOWN: Input = Down { travel: 160.0 };

    #[test]
    fn gain_drag_changes_precision_without_jumping_and_uses_final_up_position() {
        let mut c = Control::new(Gain, 0.0);
        assert_eq!(
            run(
                &mut c,
                &[
                    DOWN,
                    drag(-50.0, false, false),
                    drag(-50.0, true, false),
                    drag(-60.0, true, false),
                    drag(-50.0, true, true),
                    drag(-50.0, true, true)
                ]
            ),
            [
                Preview(21.0),
                Preview(21.42),
                Commit {
                    before: 0.0,
                    after: 21.0
                }
            ]
        );
        assert!(!c.active());
    }

    #[test]
    fn cancel_ignores_late_events_and_restores_engine_without_history() {
        let mut c = Control::new(Pan, -0.25);
        assert_eq!(
            run(
                &mut c,
                &[
                    DOWN,
                    drag(-25.0, false, false),
                    wheel(2.0, 0.0),
                    WheelCancel,
                    Reset,
                    Cancel,
                    Cancel,
                    drag(-500.0, false, true)
                ]
            ),
            [Preview(0.0), Restore(-0.25)]
        );
        assert_eq!(c.value(), -0.25);
        assert_eq!(
            run(
                &mut c,
                &[DOWN, drag(-25.0, false, false), drag(0.0, false, true)]
            ),
            [Preview(0.0), Restore(-0.25)]
        );
        assert!(run(&mut c, &[DOWN, drag(0.0, false, true)]).is_empty());
    }

    #[test]
    fn logarithmic_knob_and_default_are_in_plain_hz() {
        let mut c = Control::new(Frequency, 20.0);
        run(&mut c, &[DOWN, drag(-100.0, false, true)]);
        assert!((c.value() - 632.4555).abs() < 0.001);
        run(&mut c, &[Reset]);
        assert_eq!(c.value(), 1000.0);
        assert_eq!(run(&mut c, &[DoubleClick]), [Edit("1000".into())]);
        assert_eq!(Frequency.parse("2.25 kHz"), Ok(2250.0));
        assert_eq!(Frequency.parse("20 Hz"), Ok(20.0));
        assert!(Frequency.parse("20.01 kHz").is_err());
    }

    #[test]
    fn fourth_root_fader_silence_and_finite_accessibility_floor() {
        let mut c = Control::new(Volume, 0.0);
        assert!((c.position() - 0.841395).abs() < 1e-5);
        run(&mut c, &[DOWN, drag(160.0, false, true)]);
        assert_eq!(c.value(), f32::NEG_INFINITY);
        assert_eq!(c.accessible_range(), (-70.0, -70.0, 6.0));
        assert_eq!(Volume.parse(&c.readout()), Ok(f32::NEG_INFINITY));
        run(&mut c, &[Step(1)]);
        assert_eq!(c.value(), -69.5);
        run(&mut c, &[Set(-70.0), DOWN, drag(-160.0, false, true)]);
        assert_eq!(c.value(), 6.0);
        assert_eq!(
            run(&mut c, &[Reset]),
            [Commit {
                before: 6.0,
                after: 0.0
            }]
        );
        assert_eq!(Volume.parse("-85 dB"), Ok(-85.0));
        assert!(Volume.parse("+7 dB").is_err());
    }

    #[test]
    fn wheel_groups_fractional_ticks_and_expires_even_if_poll_was_late() {
        let mut c = Control::new(Gain, 1.0);
        let out = run(
            &mut c,
            &[
                wheel(0.5, 0.0),
                wheel(0.5, 0.1),
                Poll(0.26),
                Wheel {
                    ticks: -1.0,
                    fine: true,
                    now: 0.5,
                },
                Poll(0.8),
                WheelEnd,
            ],
        );
        assert_eq!(
            out,
            [
                Preview(1.25),
                Preview(1.5),
                Commit {
                    before: 1.0,
                    after: 1.5
                },
                Preview(1.45),
                Commit {
                    before: 1.5,
                    after: 1.45
                }
            ]
        );
        assert_eq!(
            run(&mut c, &[wheel(1.0, 1.0), WheelCancel, Poll(5.0)]),
            [Preview(1.95), Restore(1.45)]
        );
    }

    #[test]
    fn key_repeat_is_one_undo_and_reverses_at_the_stop() {
        let mut c = Control::new(Gain, 23.5);
        let inc = Key {
            steps: 1,
            fine: false,
        };
        assert_eq!(
            run(
                &mut c,
                &[
                    inc,
                    inc,
                    inc,
                    Key {
                        steps: -1,
                        fine: true
                    },
                    KeyUp,
                    KeyUp
                ]
            ),
            [
                Preview(24.0),
                Preview(23.95),
                Commit {
                    before: 23.5,
                    after: 23.95
                }
            ]
        );
        assert_eq!(run(&mut c, &[inc, Cancel]), [Preview(24.0), Restore(23.95)]);
    }

    #[test]
    fn direct_entry_rejects_invalid_values_and_round_trips_pan() {
        let mut c = Control::new(Pan, 0.123456);
        assert_eq!(run(&mut c, &[Enter]), [Edit("0.123456".into())]);
        let mut out = Vec::new();
        for bad in ["", "NaN", "inf", "1.5", "101L", "-20R", "3 kHz"] {
            assert!(c.submit(bad, |v| out.push(v)).is_err());
        }
        assert_eq!(c.value(), 0.123456);
        c.submit("25L", |v| out.push(v)).unwrap();
        c.submit(&c.readout(), |v| out.push(v)).unwrap();
        assert_eq!(
            out,
            [Commit {
                before: 0.123456,
                after: -0.25
            }]
        );
        assert_eq!(
            run(&mut c, &[DoubleClick]),
            [Commit {
                before: -0.25,
                after: 0.0
            }]
        );
        assert_eq!(Pan.parse("C"), Ok(0.0));
        assert_eq!(Gain.parse("−60 dB"), Ok(-60.0));
        assert!(Gain.parse("-inf").is_err());
    }

    #[test]
    fn nonfinite_input_does_not_poison_future_gestures() {
        let mut c = Control::new(Pan, f32::NAN);
        assert!(
            run(
                &mut c,
                &[
                    Set(f64::INFINITY),
                    wheel(f32::NAN, 0.0),
                    DOWN,
                    drag(f32::NAN, false, true)
                ]
            )
            .is_empty()
        );
        assert_eq!(
            run(&mut c, &[Step(1)]),
            [Commit {
                before: 0.0,
                after: 0.01
            }]
        );
    }

    #[test]
    fn peak_bars_decay_but_held_peaks_latch_until_explicit_reset() {
        let mut m = Meter::default();
        assert!(
            !m.available(),
            "no measurement yet is unavailable, not silence"
        );
        m.update([1.0, 0.5], [std::f32::consts::FRAC_1_SQRT_2, 0.0], 0.0);
        assert!(m.available());
        assert!(
            !m.clipped(),
            "exactly full scale is not over-range in the measured contract"
        );
        assert!((m.rms_db[0] + 3.0103).abs() < 0.001);
        assert!((m.peak_db[1] + 6.0206).abs() < 0.001);
        m.update([1.2, 0.5], [0.0; 2], 0.0);
        let held_db = 20.0 * 1.2_f32.log10();
        assert!(m.clipped(), "measured over-range latches");
        m.update([0.0; 2], [0.0; 2], 1.0);
        assert!(
            (m.peak_db[0] - (held_db - 20.0)).abs() < 0.001,
            "moving bar decays 20 dB per second"
        );
        assert!(
            (m.hold_db()[0] - held_db).abs() < 0.001,
            "held peak never decays with time"
        );
        m.update([0.0; 2], [0.0; 2], 0.75);
        assert!((m.hold_db()[0] - held_db).abs() < 0.001);
        m.update([0.0; 2], [0.0; 2], 10.0);
        assert!(
            (m.hold_db()[0] - held_db).abs() < 0.001,
            "even long silence never releases the held measurement"
        );
        assert!(m.clipped(), "over-range latch survives silence");
        m.reset();
        assert!(!m.clipped(), "explicit reset clears the latch in silence");
        assert_eq!(
            m.hold_db()[0],
            -60.0,
            "reset in silence drops the held line to the floor"
        );
    }

    #[test]
    fn reset_during_an_ongoing_over_range_measurement_stays_truthful() {
        let mut m = Meter::default();
        m.update([1.4, 1.0], [0.0; 2], 0.0);
        assert!(m.clipped());
        m.reset();
        // The contract resets the baseline to the current measurement: an
        // ongoing over-range input must never read as cleared.
        m.update([1.4, 1.0], [0.0; 2], 0.016);
        assert!(
            m.clipped(),
            "reset while still clipping cannot hide the ongoing measurement"
        );
    }

    #[test]
    fn invalid_measurement_is_rejected_without_touching_held_evidence() {
        let mut m = Meter::default();
        m.update([0.5, 0.5], [0.0; 2], 0.0);
        let held = m.hold_db();
        m.update([f32::NAN, 0.9], [0.0; 2], 0.016);
        assert_eq!(m.hold_db(), held, "NaN input never rewrites the latch");
        m.update([-0.5, 0.9], [0.0; 2], 0.016);
        assert_eq!(m.hold_db(), held, "negative input never rewrites the latch");
    }

    #[test]
    fn mark_unavailable_drops_stale_evidence_until_measurement_resumes() {
        let mut m = Meter::default();
        m.update([1.0, 1.0], [0.5; 2], 0.0);
        m.mark_unavailable();
        assert!(!m.available());
        assert!(!m.clipped(), "stale latch is not presented as current");
        assert_eq!(m.hold_db(), [-60.0; 2]);
        assert_eq!(m.peak_db, [-60.0; 2]);
        m.update([0.25, 0.25], [0.0; 2], 0.016);
        assert!(m.available(), "fresh measurement restores availability");
    }
}
