//! Exact entry in plain descriptor units. Musical times resolve through the
//! destination's choices; never guess a tempo or use a universal enum index.
use rizz_core::params::{ParamDesc, ParamUnit};

fn division(text: &str) -> Option<String> {
    let (fraction, feel) = if let Some(s) = text.strip_suffix('t') {
        (s, "_triplet")
    } else if let Some(s) = text.strip_suffix('.') {
        (s, "_dotted")
    } else {
        (text, "")
    };
    let note = match fraction {
        "1/1" => "whole",
        "1/2" => "half",
        "1/4" => "quarter",
        "1/8" => "eighth",
        "1/16" => "sixteenth",
        "1/32" => "thirty_second",
        "1/64" => "sixty_fourth",
        _ => return None,
    };
    Some(format!("{note}{feel}"))
}

pub fn parameter(desc: &ParamDesc, text: &str) -> Option<f32> {
    let token = text.trim().to_ascii_lowercase();
    if desc.is_discrete() {
        let name = division(&token).unwrap_or_else(|| token.replace(' ', "_"));
        if let Some(i) = desc.choices.iter().position(|choice| {
            *choice == name
                || choice
                    .strip_prefix("dotted_")
                    .is_some_and(|n| Some(n) == name.strip_suffix("_dotted"))
        }) {
            return Some(i as f32);
        }
        let i = token.parse::<f32>().ok()?;
        return (i.fract() == 0. && i >= 0. && i < desc.choices.len() as f32).then_some(i);
    }
    let v = number(text, Some(desc.unit))? as f32;
    v.is_finite().then(|| desc.clamp(v))
}

/// Untyped callers accept common plain-unit suffixes. Typed callers reject
/// dimensions that don't belong to the destination before clamping.
pub fn number(text: &str, unit: Option<ParamUnit>) -> Option<f64> {
    use ParamUnit::*;
    let text = text
        .trim()
        .to_ascii_lowercase()
        .replace('−', "-")
        .replace(',', ".");
    if unit == Some(Pan) && matches!(text.as_str(), "c" | "center") {
        return Some(0.);
    }
    let mut raw = text.as_str();
    let mut factor = 1.;
    for (suffix, kind, scale) in [
        ("khz", Hz, 1000.),
        ("hz", Hz, 1.),
        ("k", Hz, 1000.),
        ("db", Db, 1.),
        ("ms", Ms, 1.),
        ("s", Ms, 1000.),
        (":1", Ratio, 1.),
        ("%", Percent, 1.),
        ("l", Pan, -0.01),
        ("r", Pan, 0.01),
    ] {
        if let Some(n) = text.strip_suffix(suffix) {
            if unit == Some(Pan) && kind == Percent {
                factor = 0.01;
            } else if unit.is_some_and(|u| u != kind) {
                return Option::None;
            } else {
                factor = scale;
            }
            raw = n.trim_end();
            break;
        }
    }
    let value = raw.parse::<f64>().ok()? * factor;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::BuiltinKind as K;
    #[test]
    fn strict_units() {
        use ParamUnit::*;
        for (s, u, v) in [
            ("1.2k", Hz, 1200.),
            ("1,2 kHz", Hz, 1200.),
            ("−6dB", Db, -6.),
            ("0.125s", Ms, 125.),
            ("25L", Pan, -0.25),
            ("4:1", Ratio, 4.),
        ] {
            assert_eq!(number(s, Some(u)), Some(v));
        }
        for s in ["3ms", "6dB", "12oops34", "1/8T", "NaN", "1e400"] {
            assert!(number(s, Some(Hz)).is_none());
        }
    }
    #[test]
    fn divisions_follow_each_devices_order() {
        let get = |k, key| {
            rizz_dsp::builtin_params(k)
                .iter()
                .find(|p| p.key == key)
                .unwrap()
        };
        let delay = get(K::Delay, "division");
        let filter = get(K::AutoFilter, "lfo_sync");
        assert_eq!(parameter(delay, "1/8T"), Some(1.));
        assert_eq!(parameter(filter, "1/8T"), Some(12.));
        assert_eq!(parameter(delay, "1/8."), Some(4.));
        assert_eq!(parameter(filter, "1/8."), Some(11.));
        assert_eq!(parameter(delay, "1/3T"), None);
    }
}
