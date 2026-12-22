//! Compact stereo cue readout (UIW155–164): reusable peak meter primitive
//! for Studio Grains and other cue paths. Level truth is three-valued-plus:
//! live measured peaks vs unavailable vs stale vs measured silence are all
//! distinct states — never conflated, never simulated. Timing ownership
//! (33ms read cadence, 120ms expiry) belongs to the HOST: the module renders
//! exactly what the host supplies at the revision it supplies; stale is a
//! host-declared state, not a module-computed timeout. No motion is ever
//! simulated — bars render measured values or nothing.

use crate::design::{CAPTION, Tokens};
use rune::{col, row, text, Cx, El};

#[derive(Clone, Debug, PartialEq)]
pub enum CueLevels {
    /// Live measured peaks [L, R] linear — exact host measurement.
    Live([f32; 2]),
    /// Measured silence — distinct from unavailable: the meter works and
    /// the signal is genuinely zero.
    MeasuredSilence,
    /// Host cannot measure right now — never presented as silence.
    Unavailable,
    /// Reading exceeded the host's freshness budget — the LAST measured
    /// value is shown greyed with the stale marker, never animated.
    Stale([f32; 2]),
}

#[derive(Clone, Debug, PartialEq)]
pub struct CueMeterModel {
    pub key: String,
    pub label: String,
    pub levels: CueLevels,
    pub revision: u64,
}

fn dbfs(v: f32) -> String {
    if !v.is_finite() {
        return "—".to_owned();
    }
    if v <= 0.0 {
        return "-inf dBFS".to_owned();
    }
    let db = 20.0 * v.log10();
    format!("{:+.1} dBFS", db)
}

/// Peak-bar height fraction — finite-clamped, clip-safe (UIW157/158):
/// non-finite input maps to zero rather than NaN layout, over-unity peaks
/// clamp at full scale with the overload state handled by color, never
/// by drawing outside bounds.
fn bar_fraction(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else {
        v.min(1.0)
    }
}

pub fn view<S>(_s: &S, _cx: &mut Cx<S>, t: Tokens, model: &CueMeterModel) -> El {
    let key = format!("wui-cue-{}", model.key);
    let (state_text, levels, live) = match &model.levels {
        CueLevels::Live(lv) => ("live".to_owned(), Some(*lv), true),
        CueLevels::MeasuredSilence => ("silence".to_owned(), Some([0.0, 0.0]), true),
        CueLevels::Unavailable => ("unavailable".to_owned(), None, false),
        CueLevels::Stale(lv) => ("stale".to_owned(), Some(*lv), false),
    };
    let mut face = col()
        .key(key.clone())
        .role("meter")
        .focusable(true)
        .label(format!("{} — {state_text}", model.label));
    // Physical dBFS text per channel — exact, units always present.
    if let Some([l, r]) = levels {
        let dbtext = format!("L {} R {}", dbfs(l), dbfs(r));
        let color = if live { t.text } else { t.secondary };
        face = face.child(text(dbtext.clone()).font(CAPTION).color(color).key(format!("{key}-db")));
        face = face.child(
            text("".to_owned())
                .key(format!("{key}-db-acc"))
                .label(format!("left {}, right {}", dbfs(l), dbfs(r)))
                .role("text"),
        );
        // Peak bars — asymmetric channels rendered independently; stale
        // bars are static (greyed), never animated.
        for (ch, v) in [("l", l), ("r", r)] {
            let frac = bar_fraction(v);
            let bar_color = if !live {
                t.secondary
            } else if v > 1.0 {
                t.danger // overload — clipped, visibly distinct
            } else {
                t.accent
            };
            face = face.child(
                row()
                    .key(format!("{key}-bar-{ch}"))
                    .label(format!("{ch} peak {:.0}%", frac * 100.0))
                    .child(
                        text(if frac > 0.0 { "█".repeat((frac * 10.0).ceil() as usize).to_string() } else { "▁".to_owned() })
                            .font(CAPTION)
                            .color(bar_color)
                            .key(format!("{key}-bar-{ch}-fill")),
                    ),
            );
        }
    } else {
        face = face.child(
            text(format!("{} — unavailable", model.label))
                .font(CAPTION)
                .color(t.secondary)
                .key(format!("{key}-unavail")),
        );
    }
    // State annotation — explicit, accessible, never hidden.
    face.child(
        text(state_text.clone())
            .font(CAPTION)
            .color(t.secondary)
            .key(format!("{key}-state")),
    )
}
