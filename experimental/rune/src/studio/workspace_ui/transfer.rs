//! Wavefolder transfer display (UIW25): two DISTINCT supplied datasets —
//! the static analytical transfer curve and the measured fixed-experiment
//! capture. They are never conflated: the active mode is host truth,
//! switching is a typed intent, each mode renders its own dataset with an
//! exact distinct label, and a dataset that was never supplied renders the
//! honest empty state rather than borrowing the other mode's curve. The
//! dry reference (y = x) is always drawn as a reference, labelled as such.
//! Axis labels exact. Self-contained behind `TransferHost`.

use crate::design::{CAPTION, Tokens};
use rune::tok::space::S1;
use rune::{Cx, El, Key, LineCap, Shape, canvas, col, row, text};

pub const TRANSFER_WIDTH: f32 = 240.0;
pub const TRANSFER_HEIGHT: f32 = 240.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferMode {
    /// Static analytical curve — host-supplied, exact math output.
    Analytical,
    /// Measured fixed-experiment capture — host-supplied real
    /// measurements, a different kind of truth, never interchangeable.
    Measured,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransferModel {
    pub key: String,
    pub mode: TransferMode,
    /// Static analytical transfer curve as (input, output) pairs in
    /// -1..=1, host-supplied. Empty = not supplied.
    pub analytical: Vec<(f32, f32)>,
    /// Measured fixed-experiment capture, same units, host-supplied.
    /// Empty = not supplied.
    pub measured: Vec<(f32, f32)>,
    pub revision: u64,
}

impl TransferModel {
    pub fn active_curve(&self) -> &[ (f32, f32) ] {
        match self.mode {
            TransferMode::Analytical => &self.analytical,
            TransferMode::Measured => &self.measured,
        }
    }
    pub fn active_label(&self) -> &'static str {
        match self.mode {
            TransferMode::Analytical => "analytical (static)",
            TransferMode::Measured => "measured (experiment)",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TransferUi {
    pub gesture_seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferAction {
    SelectMode { transfer: String, mode: TransferMode, revision: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferIntent {
    ModeSelect { transfer: String, mode: TransferMode, gesture_id: u64 },
}

pub trait TransferHost {
    fn transfer_ui(&self) -> &TransferUi;
    fn transfer_ui_mut(&mut self) -> &mut TransferUi;
    fn transfer_model(&self, key: &str) -> Option<&TransferModel>;
    fn emit_transfer(&mut self, intent: TransferIntent);
}

pub fn reduce<S: TransferHost>(s: &mut S, action: TransferAction) -> Vec<TransferIntent> {
    let TransferAction::SelectMode { transfer, mode, revision } = action;
    let Some(model) = s.transfer_model(&transfer) else { return vec![] };
    if model.revision != revision {
        return vec![];
    }
    // Cannot select a mode whose dataset was never supplied — the user
    // would be looking at nothing while believing otherwise.
    let available = match mode {
        TransferMode::Analytical => !model.analytical.is_empty(),
        TransferMode::Measured => !model.measured.is_empty(),
    };
    if !available || mode == model.mode {
        return vec![];
    }
    let ui = s.transfer_ui_mut();
    ui.gesture_seq += 1;
    let id = ui.gesture_seq;
    vec![TransferIntent::ModeSelect { transfer, mode, gesture_id: id }]
}

pub fn dispatch_transfer<S: TransferHost>(s: &mut S, action: TransferAction) {
    for intent in reduce(s, action) {
        s.emit_transfer(intent);
    }
}

fn transfer_shape(model: &TransferModel, t: Tokens) -> Shape {
    let mut shape = Shape::new();
    let to_xy = |(xi, yi): (f32, f32)| -> [f32; 2] {
        [
            (xi * 0.5 + 0.5) * TRANSFER_WIDTH,
            (1.0 - (yi * 0.5 + 0.5)) * TRANSFER_HEIGHT,
        ]
    };
    // Dry reference y = x, always present, visually distinct (dim).
    let steps = 16;
    for i in 0..steps {
        let a = -1.0 + 2.0 * i as f32 / steps as f32;
        let b = -1.0 + 2.0 * (i + 1) as f32 / steps as f32;
        shape = shape.line(to_xy((a, a)), to_xy((b, b)), 1.0, LineCap::Round, t.secondary.alpha(0.5));
    }
    // Active dataset, exactly as supplied.
    let curve = model.active_curve();
    for pair in curve.windows(2) {
        shape = shape.line(to_xy(pair[0]), to_xy(pair[1]), 1.5, LineCap::Round, t.accent);
    }
    shape
}

pub fn view<S: TransferHost + 'static>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &TransferModel) -> El {
    let key = format!("wui-tf-{}", model.key);
    let revision = model.revision;
    let tkey = model.key.clone();

    let mut panel = col()
        .key(key.clone())
        .role("group")
        .label("Transfer curve")
        .gap(S1);

    if model.active_curve().is_empty() {
        return panel.child(
            text(format!("{} — no data supplied", model.active_label()))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-nodata")),
        );
    }

    // Mode switcher: distinct honest choices, unavailable modes disabled.
    let other = match model.mode {
        TransferMode::Analytical => TransferMode::Measured,
        TransferMode::Measured => TransferMode::Analytical,
    };
    let other_available = match other {
        TransferMode::Analytical => !model.analytical.is_empty(),
        TransferMode::Measured => !model.measured.is_empty(),
    };
    let other_label = match other {
        TransferMode::Analytical => "analytical (static)",
        TransferMode::Measured => "measured (experiment)",
    };
    let mut switcher = row()
        .key(format!("{key}-switch"))
        .role("button")
        .label(format!("switch to {other_label}"));
    if other_available {
        switcher = switcher
            .focusable(true)
            .on_press(move |s: &mut S, _tx: &mut rune::Tx| {
                let live = match s.transfer_model(&tkey) {
                    Some(m) => m.revision,
                    None => return,
                };
                dispatch_transfer(s, TransferAction::SelectMode {
                    transfer: tkey.clone(),
                    mode: other,
                    revision: live,
                });
            });
    } else {
        switcher = switcher.disabled(true);
    }
    panel = panel.child(switcher.child(
        text(if other_available {
            format!("show {other_label}")
        } else {
            format!("{other_label} unavailable — no data")
        })
        .font(CAPTION)
        .color(if other_available { t.accent } else { t.secondary })
        .key(format!("{key}-switch-label")),
    ));

    panel = panel.child(
        canvas(transfer_shape(model, t).view_box(TRANSFER_WIDTH, TRANSFER_HEIGHT))
            .key(format!("{key}-canvas"))
            .w(TRANSFER_WIDTH)
            .h(TRANSFER_HEIGHT),
    );
    // Exact axis labels and mode disclosure.
    panel.child(
        text(format!(
            "{} · input −1..+1 × output −1..+1 · dashed dim line: dry reference (y = x)",
            model.active_label(),
        ))
        .font(CAPTION)
        .color(t.secondary)
        .key(format!("{key}-axes")),
    )
}
