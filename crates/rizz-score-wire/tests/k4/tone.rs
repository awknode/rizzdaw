//! Closed wire shape only. Even an unknown preset must pass these checks.
use super::raw::{Check, get, integer, object, string};
use rizz_score_wire::{Invalid, elements};

pub(super) fn shape(raw: &str) -> Check<()> {
    let name = if raw.starts_with('{') {
        let fields = object(raw)?;
        if fields.len() != 2 {
            return Err(Invalid);
        }
        for (key, value) in object(get(&fields, "patch")?)? {
            override_value(&key, value)?;
        }
        get(&fields, "preset")?
    } else {
        raw
    };
    if !(1..=128).contains(&string(name)?.chars().count()) {
        return Err(Invalid);
    }
    Ok(())
}

fn choice(raw: &str, choices: &[&str]) -> Check<()> {
    choices
        .contains(&string(raw)?.as_str())
        .then_some(())
        .ok_or(Invalid)
}

fn matrix(raw: &str) -> Check<()> {
    let mut count = 0;
    elements(raw, |item| {
        if count == 4 {
            return Err(Invalid);
        }
        let route = object(item)?;
        if route.len() != 3 {
            return Err(Invalid);
        }
        choice(
            get(&route, "source")?,
            &["Lfo", "Envelope", "Velocity", "Key"],
        )?;
        choice(
            get(&route, "target")?,
            &["Cutoff", "Blend", "Phase", "Level", "Ring"],
        )?;
        integer(get(&route, "depth")?, -100, 100)?;
        count += 1;
        Ok(())
    })?;
    (count == 4).then_some(()).ok_or(Invalid)
}

fn override_value(key: &str, raw: &str) -> Check<()> {
    let (min, max) = match key {
        "a" | "b" => {
            return choice(
                raw,
                &[
                    "Sine", "Triangle", "Saw", "Pulse", "Reed", "Bell", "Wire", "Comb",
                ],
            );
        }
        "filter" => return choice(raw, &["Low", "Band", "High"]),
        "arp" => {
            return choice(
                raw,
                &[
                    "Off", "Octaves", "Fifths", "Minor", "Major", "Pendulum", "Pulse",
                ],
            );
        }
        "matrix" => return matrix(raw),
        "division" => {
            return matches!(raw, "1" | "2" | "3" | "4" | "6" | "8")
                .then_some(())
                .ok_or(Invalid);
        }
        "blend" | "sub" | "noise" | "cutoff" | "resonance" | "sustain" | "drive" | "ring"
        | "chorus" => (0, 100),
        "brightness" | "motion" | "body" | "space" => (-100, 100),
        "interval" => (-24, 24),
        "unison" => (1, 5),
        "detune" => (0, 50),
        "attack" => (1, 2000),
        "decay" | "fall" => (1, 3000),
        "release" => (5, 2000),
        "rise" => (0, 2000),
        "lfo" => (1, 200),
        "gate" => (10, 100),
        _ => return Err(Invalid),
    };
    integer(raw, min, max).map(|_| ())
}
