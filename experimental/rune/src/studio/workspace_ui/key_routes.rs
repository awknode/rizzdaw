//! Compact key-route strip (UIW101/102): mixer-overview visualization of
//! sidechain key routes — real source→track names, tap point, resolution
//! state, and supplied key meter level. Display-only while browsing:
//! no route is ever created, changed, or removed by merely viewing or
//! navigating the strip — mutation requires explicit host action outside
//! this overview. Meter truth is three-valued: a routed key with no
//! signal is NOT the same as a meter the host cannot read, and neither
//! is the same as a host that does not support metering this route.

use crate::design::{CAPTION, Tokens};
use rune::{col, text, Cx, El};

#[derive(Clone, Debug, PartialEq)]
pub enum KeyMeter {
    /// Host meters this route — exact linear level.
    Level(f32),
    /// Routed and metered, but currently silent — distinct from unreadable.
    NoSignal,
    /// Host cannot read the meter right now (e.g. engine offline) — the
    /// route may be fine; never presented as silence.
    NoReading,
    /// Host does not support metering this route at all.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyRoute {
    pub route_id: String,
    /// Real source and target names exactly as the host names them.
    pub source_name: String,
    pub target_name: String,
    pub pre_fader: bool,
    /// Resolution: whether the key source currently resolves to a real
    /// track. An unresolved route renders its state — never hidden, never
    /// presented as working.
    pub resolved: bool,
    pub meter: KeyMeter,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyRoutesModel {
    pub key: String,
    pub routes: Vec<KeyRoute>,
    pub revision: u64,
}

/// Read-only view — this strip exposes NO mutation actions by design
/// (browsing must never route). Host editing happens elsewhere.
pub fn view<S>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &KeyRoutesModel) -> El {
    let key = format!("wui-keyroute-{}", model.key);
    let mut face = col()
        .key(key.clone())
        .role("group")
        .label("key routes");
    if model.routes.is_empty() {
        face = face.child(text("No key routes.").font(CAPTION).color(t.secondary).key(format!("{key}-empty")));
    }
    for route in &model.routes {
        let tap_label = if route.pre_fader { "pre" } else { "post" };
        let meter_text = match &route.meter {
            KeyMeter::Level(v) => format!("{:.1} dB", 20.0 * v.max(1e-6).log10()),
            KeyMeter::NoSignal => "no signal".to_owned(),
            KeyMeter::NoReading => "no reading".to_owned(),
            KeyMeter::Unsupported => "meter unsupported".to_owned(),
        };
        let resolution = if route.resolved { "" } else { " — unresolved source" };
        let label = format!(
            "{} → {} ({tap_label} tap) — {meter_text}{resolution}",
            route.source_name, route.target_name
        );
        // Color encodes meter truth: level bright, no-signal dim,
        // no-reading and unsupported distinct — never a fake zero.
        let color = match &route.meter {
            KeyMeter::Level(_) => t.text,
            KeyMeter::NoSignal => t.secondary,
            KeyMeter::NoReading | KeyMeter::Unsupported => t.accent,
        };
        face = face.child(
            text(label.clone())
                .font(CAPTION)
                .color(if route.resolved { color } else { t.danger })
                .key(format!("{key}-row-{}", route.route_id)),
        );
    }
    face
}
