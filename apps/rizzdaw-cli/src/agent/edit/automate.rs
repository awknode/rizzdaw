//! Expand on the musical grid, independently of engine rate and tempo.
use super::{Track, Value, catalog::LAST_TICK, modulate, text};
use rizz_dsp::motion::division::{Division, Feel};
use rizz_engine::automation::{Lane, Lanes, Parameter, Point, Shape};
use rizz_engine::{mix::MusicRack, rack::macro_lanes};

const LIMIT: usize = 1024;
fn tick(v: &Value) -> Result<i64, String> {
    v.as_i64()
        .filter(|t| (0..=LAST_TICK).contains(t))
        .ok_or_else(|| format!("tick: expected integer 0..={LAST_TICK}"))
}
struct Bounds<'a> {
    key: &'a str,
    min: f32,
    max: f32,
}

fn plain(v: &Value, p: &Bounds<'_>) -> Result<f64, String> {
    v.as_f64()
        .filter(|x| {
            (f64::from(p.min)..=f64::from(p.max)).contains(x) && (*x == 0. || *x as f32 != 0.)
        })
        .ok_or_else(|| format!("{}: expected {}..={}", p.key, p.min, p.max))
}
fn period(value: &str) -> Option<i64> {
    let n = value.strip_prefix("1/")?;
    let (digits, feel) = if let Some(n) = n.strip_suffix('D') {
        (n, Feel::Dotted)
    } else if let Some(n) = n.strip_suffix('T') {
        (n, Feel::Triplet)
    } else {
        (n, Feel::Straight)
    };
    let d = digits.parse::<u8>().ok()?;
    if digits != d.to_string() {
        return None;
    }
    Some(Division::new(d, feel)?.ticks())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Generator {
    from_tick: Value,
    to_tick: Value,
    period: String,
    shape: String,
    min: Value,
    max: Value,
    #[serde(default)]
    steps: Value,
}

fn generate(raw: &Value, p: &Bounds<'_>) -> Result<Vec<Point>, String> {
    if !raw.is_object() {
        return Err("generator: expected a named object".into());
    }
    let g: Generator = serde_json::from_value(raw.clone()).map_err(super::message)?;
    let start = tick(&g.from_tick)?;
    let end = tick(&g.to_tick)?;
    let (min, max) = (plain(&g.min, p)?, plain(&g.max, p)?);
    if start >= end || min >= max {
        return Err("generator: require increasing ticks and min < max".into());
    }
    if g.shape != "steps" && raw.get("steps").is_some() {
        return Err("generator.steps requires shape steps".into());
    }
    // One-shot ramps store the exact requested endpoints, including when
    // subtraction and re-addition would round the second value differently.
    if g.period == "span" {
        let (from, to) = match g.shape.as_str() {
            "ramp_up" => (min, max),
            "ramp_down" => (max, min),
            _ => return Err("generator.period: span requires ramp_up or ramp_down".into()),
        };
        return Ok(vec![
            Point {
                tick: start,
                value: from,
                shape: Shape::Linear,
            },
            Point {
                tick: end,
                value: to,
                shape: Shape::Linear,
            },
        ]);
    }
    let period = period(&g.period).ok_or("generator.period: expected a musical division")?;
    let steps = if g.shape == "steps" {
        g.steps
            .as_array()
            .filter(|s| (2..=64).contains(&s.len()))
            .ok_or("generator.steps: expected 2–64 normalized values")?
            .iter()
            .map(|v| {
                v.as_f64()
                    .filter(|x| (0. ..=1.).contains(x))
                    .ok_or("generator.steps: expected 0..1")
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let (segments, shape) = match g.shape.as_str() {
        "sine" => (16, Shape::Linear),
        "triangle" => (2, Shape::Linear),
        "square" => (2, Shape::Step),
        "steps" => (steps.len() as i64, Shape::Step),
        "ramp_up" | "ramp_down" => (2, Shape::Linear),
        _ => return Err("generator.shape: unsupported waveform".into()),
    };
    if segments > period {
        return Err("generator: multiple steps on the same tick".into());
    }
    let ramp = matches!(g.shape.as_str(), "ramp_up" | "ramp_down");
    // Count interior boundaries and the inclusive endpoint before allocation.
    // Each boundary is relative to its own cycle, avoiding accumulated drift.
    let span = end - start;
    let boundary = |i: i64| {
        if ramp && i == 1 {
            period - 1
        } else {
            i * period / segments
        }
    };
    let remainder = span % period;
    let count = span / period * segments
        + (0..segments)
            .take_while(|&i| boundary(i) < remainder)
            .count() as i64
        + 1;
    if count > LIMIT as i64 {
        return Err("generator: maximum 1024 points".into());
    }
    let mut points = Vec::with_capacity(count as usize);
    for n in 0..count {
        let at = if n == count - 1 {
            span
        } else {
            n / segments * period + boundary(n % segments)
        };
        let phase = at % period;
        let x = phase as f64 / period as f64;
        let unit = match g.shape.as_str() {
            "sine" => {
                if phase == 0 || phase * 2 == period {
                    0.5
                } else {
                    0.5 + 0.5 * (std::f64::consts::TAU * x).sin()
                }
            }
            "triangle" => 1. - (2. * x - 1.).abs(),
            "square" => {
                if phase < period / 2 {
                    1.
                } else {
                    0.
                }
            }
            "steps" => steps[(((phase + 1) * segments - 1) / period) as usize],
            "ramp_up" => phase as f64 / (period - 1) as f64,
            _ => 1. - phase as f64 / (period - 1) as f64,
        };
        points.push(Point {
            tick: start + at,
            value: (min + (max - min) * unit).clamp(min, max),
            shape,
        });
    }
    Ok(points)
}

#[test]
fn span_uses_two_exact_inclusive_endpoints_and_only_accepts_ramps() {
    let bounds = Bounds {
        key: "osc1.level",
        min: 0.,
        max: 1.,
    };
    let mut g = serde_json::json!({"shape":"ramp_up","period":"span","min":0.1,"max":0.95,"from_tick":17,"to_tick":18});
    for (shape, start, end) in [("ramp_up", 0.1, 0.95), ("ramp_down", 0.95, 0.1)] {
        g["shape"] = serde_json::json!(shape);
        for last in [18, LAST_TICK] {
            g["to_tick"] = serde_json::json!(last);
            let points = generate(&g, &bounds).unwrap();
            assert_eq!(points.len(), 2);
            assert_eq!((points[0].tick, points[0].value), (17, start));
            assert_eq!((points[1].tick, points[1].value), (last, end));
        }
    }
    g["shape"] = serde_json::json!("sine");
    assert!(generate(&g, &bounds).is_err());
    assert!(
        generate(
            &serde_json::json!([0, 10, "span", "ramp_up", 0, 1]),
            &bounds
        )
        .is_err()
    );
}

fn explicit(value: &Value, p: &Bounds<'_>) -> Result<Vec<Point>, String> {
    let input = value
        .as_array()
        .filter(|a| a.len() <= LIMIT)
        .ok_or("points: expected up to 1024 entries")?;
    let mut points = Vec::with_capacity(input.len());
    let mut last = -1;
    for (i, v) in input.iter().enumerate() {
        if !v.as_object().is_some_and(|m| m.len() == 2) {
            return Err(format!("points[{i}]: expected only tick and value"));
        }
        let tick = tick(&v["tick"])?;
        if tick <= last {
            return Err(format!("points[{i}]: ticks must strictly increase"));
        }
        last = tick;
        points.push(Point {
            tick,
            value: plain(&v["value"], p)?,
            shape: Shape::Linear,
        });
    }
    Ok(points)
}

fn curve(a: &Value, bounds: Bounds<'_>) -> Result<Vec<Point>, String> {
    if let Some(g) = a.get("generator") {
        generate(g, &bounds)
    } else {
        explicit(&a["points"], &bounds)
    }
}

pub(in crate::agent) fn matrix_depth(
    t: &Track,
    a: &Value,
    suffix: &str,
    slot: &rizz_core::NativeInstrumentSlot,
) -> Result<Track, String> {
    use rizz_engine::forge_node::lanes::{Lanes, bounds};
    let target = format!("forge.{suffix}");
    let (min, max) = bounds(&target)
        .ok_or("target: expected forge:matrix.1.depth through forge:matrix.16.depth")?;
    let points = curve(
        a,
        Bounds {
            key: &target,
            min,
            max,
        },
    )?;
    let mut bank = Lanes::read(t)?;
    if points.is_empty() && !bank.lanes.iter().any(|l| l.target == target) {
        return Ok(t.clone());
    }
    bank.set_depth(slot, &target, points)?;
    Ok(t.clone().with_passthrough(bank.apply(t)?))
}

pub(super) fn forge(t: &Track, a: &Value, suffix: &str) -> Result<Track, String> {
    use rizz_engine::forge_node::lanes::{Lane, Lanes, bounds};
    let target = format!("forge.{suffix}");
    let (min, max) = bounds(&target).ok_or("target: expected continuous Forge control")?;
    let points = curve(
        a,
        Bounds {
            key: &target,
            min,
            max,
        },
    )?;
    let mut bank = Lanes::read(t)?;
    match bank.lanes.iter().position(|l| l.target == target) {
        Some(i) if points.is_empty() => {
            bank.lanes.remove(i);
        }
        Some(i) => bank.lanes[i].points = points,
        None if points.is_empty() => return Ok(t.clone()),
        None => bank.lanes.push(Lane { target, points }),
    }
    Ok(t.clone().with_passthrough(bank.apply(t)?))
}

pub(super) fn rack(t: &Track, a: &Value, suffix: &str) -> Result<Track, String> {
    let target = format!("rack.{suffix}");
    let index = macro_lanes::index(&target)?;
    let rack = MusicRack::read(t)?.ok_or("target: apply a music rack first")?;
    rack.check_track(t)?;
    let mut bank = macro_lanes::Lanes::read(t)?;
    let points = curve(
        a,
        Bounds {
            key: &target,
            min: 0.,
            max: 1.,
        },
    )?;
    let existing = bank.lanes.iter().position(|lane| lane.target == target);
    if points.is_empty() {
        // A removed mapping should not strand an existing lane on the rack.
        let Some(i) = existing else {
            return Ok(t.clone());
        };
        bank.lanes.remove(i);
    } else {
        // Match the enabled, nonconstant continuous consumers admitted by M2.
        let mapped =
            rack.chains.iter().flat_map(|c| &c.stages).any(|stage| {
                stage.enabled
                    && stage.descriptors().any(|d| {
                        !d.is_discrete()
                            && d.check().is_ok()
                            && stage.params.get(d.key).and_then(|p| p.mapping).is_some_and(
                                |(m, start, end)| usize::from(m) == index && start != end,
                            )
                    })
            });
        let mapped_forge =
            rizz_engine::forge_node::lanes::Mappings::read(t)?.is_some_and(|m| m.uses(index));
        if rack.bypass || !(mapped || mapped_forge) {
            return Err(format!(
                "target: {target} needs an enabled continuous mapping"
            ));
        }
        if let Some(i) = existing {
            bank.lanes[i].points = points;
        } else {
            bank.lanes.push(macro_lanes::Lane { target, points });
        }
    }
    Ok(t.clone().with_passthrough(bank.apply(t)?))
}

pub(super) fn device(t: &Track, a: &Value) -> Result<Track, String> {
    let (selector, key) = text(a, "target")?
        .strip_prefix("device:")
        .and_then(|s| s.rsplit_once('/'))
        .ok_or("target: expected device:<insert>/<key>")?;
    let (device, kind, desc) = modulate::control(t, selector, key)?;
    let parameter = Parameter::Builtin {
        kind,
        key: key.into(),
    };
    let mut lanes = Lanes::read(t)?;
    let index = lanes
        .lanes
        .iter()
        .position(|l| l.device == device && l.parameter == parameter);
    let points = curve(
        a,
        Bounds {
            key: desc.key,
            min: desc.min,
            max: desc.max,
        },
    )?;
    if let Some(i) = index {
        if points.is_empty() {
            lanes.lanes.remove(i);
        } else {
            lanes.lanes[i].points = points;
        }
    } else if points.is_empty() {
        return Ok(t.clone());
    } else {
        lanes.lanes.push(Lane {
            device,
            parameter,
            points,
        });
    }
    Ok(t.clone().with_passthrough(lanes.apply(t)?))
}
