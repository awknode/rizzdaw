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

/// Compact single-unit signed value: no per-channel unit repetition.
fn dbfs_short(v: f32) -> String {
    if !v.is_finite() {
        return "\u{2014}".to_owned();
    }
    if v <= 0.0 {
        return "-inf".to_owned();
    }
    format!("{:+.1}", 20.0 * v.log10())
}

/// Unicode-safe truncation to `max_chars` with an ellipsis marker.
fn fit(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('\u{2026}');
    out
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

/// Compact single-row variant for the real Grains panel (UIW165–174).
/// 24 px high, passive only — no focusable, no callbacks, no tab theft:
/// one accessible stereo description on the root, bars are proportional
/// graphical rects (filled elements, never glyphs) with no fake minimum
/// fill — a zero peak is a zero-width bar. `width` is the exact budget the
/// host panel offers; all children stay inside it.
pub const COMPACT_H: f32 = 24.0;

/// Test-visible bar fraction (same math as the meter internals).
pub fn bar_frac_test(v: f32) -> f32 {
    bar_fraction(v)
}

pub fn compact(t: Tokens, model: &CueMeterModel, width: f32) -> El {
    let key = format!("wui-cuec-{}", model.key);
    let (state_text, levels, live) = match &model.levels {
        CueLevels::Live(lv) => ("live", Some(*lv), true),
        CueLevels::MeasuredSilence => ("silence", Some([0.0, 0.0]), false),
        CueLevels::Unavailable => ("unavailable", None, false),
        CueLevels::Stale(lv) => ("stale", Some(*lv), false),
    };
    // One accessible stereo description per meter — on the root only,
    // children carry no duplicate narration.
    let acc = match levels {
        Some([l, r]) => format!(
            "{} cue meter — {state_text}: left {}, right {}",
            model.label,
            dbfs(l),
            dbfs(r)
        ),
        None => format!("{} cue meter — unavailable", model.label),
    };
    let gap = 4.0;
    let bar_w = (width * 0.34).clamp(40.0, 140.0);
    // Reserve the state label's footprint in non-live states BEFORE
    // dividing the budget — the total is exact: text + state + bars +
    // gaps <= width, so every child rect stays inside the root (UIW185).
    let state_w = if live {
        0.0
    } else {
        state_text.chars().count() as f32 * 7.0 + 8.0
    };
    let n_gaps = if live { 2.0 } else { 3.0 };
    let text_w = (width - bar_w - state_w - n_gaps * gap).max(16.0);

    let mut root = row()
        .key(key.clone())
        .role("meter")
        .label(acc)
        .w(width)
        .h(COMPACT_H)
        .gap(gap);

    // Single text line: label + compact single-unit signed dBFS text
    // ("L-1.9 R-9.1 dBFS" — one unit, signed per channel), Unicode-safe
    // truncated to the reserved text budget so long localized labels can
    // never push the row's children outside it. The full explanation is
    // exposed on hover via help and in the root accessible label.
    let db = match levels {
        Some([l, r]) => format!("L{} R{} dBFS", dbfs_short(l), dbfs_short(r)),
        None => String::new(),
    };
    // The physical dBFS text is never truncated — the LABEL absorbs the
    // width pressure first, then is omitted entirely before the values.
    let max_chars = (text_w / 7.0).max(4.0) as usize;
    let line = if db.is_empty() {
        fit(&model.label, max_chars)
    } else {
        let db_len = db.chars().count();
        let label_budget = max_chars.saturating_sub(db_len + 1);
        if label_budget < 4 {
            // Narrowest budgets: values and unit only, label omitted.
            fit(&db, max_chars)
        } else {
            format!("{} {}", fit(&model.label, label_budget), db)
        }
    };
    let mut line_el = text(line)
        .font(CAPTION)
        .color(if live { t.text } else { t.secondary })
        .w(text_w)
        .key(format!("{key}-line"));
    if let Some([l, r]) = levels {
        line_el = line_el.help(format!(
            "{}: left {}, right {}",
            model.label,
            dbfs(l),
            dbfs(r)
        ));
    }
    root = root.child(line_el);
    // Explicit state marker for non-live states only, rendered exactly once.
    if !live {
        root = root.child(
            text(state_text.to_owned())
                .font(CAPTION)
                .color(t.secondary)
                .w(state_w)
                .key(format!("{key}-state")),
        );
    }
    // Proportional rect bars beside the text — L above R, each an exact
    // measured fraction of the bar lane. Zero peak → zero width: no fake
    // minimum fill. Overload clamps at the lane edge with danger color.
    let mut bars = col().key(format!("{key}-bars")).w(bar_w).gap(2.0);
    if let Some([l, r]) = levels {
        for (ch, v) in [("l", l), ("r", r)] {
            let frac = bar_fraction(v);
            let bar_color = if !live {
                t.secondary
            } else if v > 1.0 {
                t.danger
            } else {
                t.accent
            };
            bars = bars.child(
                row()
                    .key(format!("{key}-bar-{ch}"))
                    .w(bar_w)
                    .h(8.0)
                    .child(
                        row()
                            .key(format!("{key}-bar-{ch}-fill"))
                            .fill(bar_color)
                            .w(frac * bar_w)
                            .h(8.0),
                    ),
            );
        }
    } else {
        // Unavailable: no bars at all — never a fake zero-peak rendering.
        bars = bars.child(
            text("".to_owned())
                .font(CAPTION)
                .key(format!("{key}-bars-empty")),
        );
    }
    root.child(bars)
}
