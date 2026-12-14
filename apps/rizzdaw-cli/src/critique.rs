//! A5: compare real `listen` evidence with a G0 style pack's measurable targets.
//! Offline, read-only and deterministic; repair snippets only use catalogued ops.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap, time::TICKS_PER_BAR};
use rizzdaw_cli::listen::{Request, Source, parse as parse_listen};
use serde_json::{Map, Value, json};

const PACK_LIMIT: u64 = 256 * 1024;
const SUPPORTED_OPS: &[&str] = &[
    "mix",
    "bus",
    "route",
    "automate",
    "tempo",
    "master",
    "loop",
    "clip",
    "trim",
    "crossfade",
    "uncrossfade",
    "insert",
    "device",
    "compose",
    "notes",
    "audio",
    "rack",
    "tone",
];
const SECTION_SILENCE_DBFS: f64 = -100.0;
const WOBBLE_MIN_RATIO: f64 = 0.75;
const HALF_TIME_MIN_RATIO: f64 = 0.9;
const SUB_MONO_MIN_CORRELATION: f64 = 0.95;

pub(crate) fn run(args: &[OsString]) -> u8 {
    let words = args
        .iter()
        .map(|s| {
            s.to_str()
                .map(str::to_owned)
                .ok_or_else(|| "critique: expected UTF-8 arguments".to_owned())
        })
        .collect::<std::result::Result<Vec<_>, _>>();
    let (request, pack) = match words.and_then(|w| command(&w)) {
        Ok(value) => value,
        Err(error) => {
            eprintln!("{error}");
            return crate::EXIT_USAGE;
        }
    };
    let result = crate::review::listen::measure(&request).and_then(|bytes| {
        let report: Value =
            serde_json::from_slice(&bytes).map_err(|e| format!("listen output: {e}"))?;
        evaluate(&report, &pack)
    });
    match result {
        Ok(value) => emit(&value),
        Err(error) => {
            eprintln!("Cannot critique {}: {error}", request.path.display());
            crate::EXIT_IO_ERROR
        }
    }
}

fn emit(value: &Value) -> u8 {
    let Ok(mut bytes) = serde_json::to_vec(value) else {
        return crate::EXIT_IO_ERROR;
    };
    bytes.push(b'\n');
    if std::io::stdout().lock().write_all(&bytes).is_ok() {
        crate::EXIT_OK
    } else {
        crate::EXIT_IO_ERROR
    }
}

fn command(words: &[String]) -> Result<(Request, Value), String> {
    let usage = "critique: expected <project.rizz> --style STYLE [--range FIRST:LAST]";
    let (project, options) = words.split_first().ok_or(usage)?;
    if project.starts_with("--") {
        return Err(usage.into());
    }
    let mut style = None;
    let mut range = None;
    let mut it = options.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .filter(|v| !v.trim().is_empty() && !v.starts_with("--"))
            .ok_or_else(|| format!("{flag}: missing value"))?;
        match flag.as_str() {
            "--style" if style.is_none() => style = Some(value.clone()),
            "--range" if range.is_none() => range = Some(value.clone()),
            _ => return Err(format!("{flag}: unknown or duplicate option")),
        }
    }
    let style = style.ok_or("--style: expected a style slug or local pack path")?;
    let mut listen_words = vec![project.clone()];
    if let Some(value) = range {
        listen_words.push("--range".into());
        listen_words.push(value);
    }
    let request = parse_listen(&listen_words)?;
    if !matches!(request.source, Source::Project { .. }) {
        return Err("critique: expected a .rizz project".into());
    }
    let pack = load_pack(&style)?;
    Ok((request, pack))
}

fn load_pack(spec: &str) -> Result<Value, String> {
    if spec.is_empty() || spec.chars().any(char::is_control) {
        return Err("--style: invalid style name or path".into());
    }
    let path = pack_path(spec)?;
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|e| format!("--style: cannot read {}: {e}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "--style: {} is not a regular style.json file",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|f| f.take(PACK_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("--style: {}: {e}", path.display()))?;
    if bytes.len() as u64 > PACK_LIMIT {
        return Err("style.json exceeds 256 KiB".into());
    }
    let pack = parse_pack(&bytes)?;
    crate::style::generate(&pack, 0).map_err(|e| format!("style {spec}: {e}"))?;
    Ok(pack)
}

fn safe_slug(spec: &str) -> bool {
    let mut chars = spec.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        && spec.len() <= 64
}

fn looks_like_path(spec: &str) -> bool {
    spec.contains('/')
        || spec.contains('\\')
        || spec.starts_with('.')
        || Path::new(spec).is_absolute()
        || spec.contains(':')
}

fn pack_path(spec: &str) -> Result<PathBuf, String> {
    if spec.split(['/', '\\']).any(|part| part == "..")
        || Path::new(spec)
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err("--style: unsafe path (parent traversal is not allowed)".into());
    }
    if looks_like_path(spec) {
        let path = Path::new(spec);
        if let Ok(meta) = std::fs::symlink_metadata(path)
            && meta.file_type().is_symlink()
        {
            return Err(format!("--style: unsafe symlink path {spec:?}"));
        }
        let candidate = if path.file_name().and_then(|n| n.to_str()) == Some("style.json") {
            path.to_path_buf()
        } else {
            path.join("style.json")
        };
        return Ok(candidate);
    }
    if !safe_slug(spec) {
        return Err(format!("--style: unsafe or invalid style name {spec:?}"));
    }
    repository_style(spec)
}

fn repository_style(slug: &str) -> Result<PathBuf, String> {
    let mut roots = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/styles")];
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(6) {
            roots.push(ancestor.join("examples/styles"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("examples/styles"));
    }
    for root in roots {
        let candidate = root.join(slug).join("style.json");
        if candidate.symlink_metadata().is_ok() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "--style: unavailable style {slug:?}; no repository examples/styles/{slug} pack"
    ))
}

// Duplicate object keys silently collapse in serde_json; reject them before use.
fn parse_pack(bytes: &[u8]) -> Result<Value, String> {
    let pack: Value = serde_json::from_slice(bytes).map_err(|e| format!("style.json: {e}"))?;
    let mut quoted = false;
    let mut chars = bytes.iter();
    let mut count = 0;
    while let Some(&c) = chars.next() {
        match c {
            b'\\' => {
                chars.next();
            }
            b'"' => quoted = !quoted,
            b':' if !quoted => count += 1,
            _ => (),
        }
    }
    fn members(v: &Value) -> usize {
        match v {
            Value::Object(o) => o.len() + o.values().map(members).sum::<usize>(),
            Value::Array(a) => a.iter().map(members).sum(),
            _ => 0,
        }
    }
    if count != members(&pack) {
        return Err("style.json: duplicate object field".into());
    }
    Ok(pack)
}

fn recipe(actions: Vec<Value>) -> Value {
    json!({"version": 1, "actions": actions})
}

fn supported_recipe(actions: &[Value]) -> Option<Value> {
    if actions.is_empty()
        || actions.iter().any(|a| {
            a["op"]
                .as_str()
                .is_none_or(|op| !SUPPORTED_OPS.contains(&op))
        })
    {
        return None;
    }
    Some(recipe(actions.to_vec()))
}

fn round2(value: f64) -> f64 {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn round4(value: f64) -> f64 {
    let rounded = (value * 10_000.0).round() / 10_000.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

fn reading(summary: &Value, key: &str) -> Result<Option<f64>, String> {
    match summary.get(key) {
        None => Err(format!("listen report: missing summary.{key}")),
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| format!("listen summary.{key}: expected finite number or null")),
    }
}

fn count(summary: &Value, key: &str) -> Result<u64, String> {
    summary
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("listen report: missing or invalid summary.{key}"))
}

fn target_range(targets: &Value, key: &str) -> Result<(f64, f64), String> {
    let pair = targets
        .get(key)
        .and_then(Value::as_array)
        .filter(|a| a.len() == 2)
        .ok_or_else(|| format!("style mix.targets.{key}: expected [low, high]"))?;
    let low = pair[0]
        .as_f64()
        .ok_or_else(|| format!("style mix.targets.{key}: invalid lower bound"))?;
    let high = pair[1]
        .as_f64()
        .ok_or_else(|| format!("style mix.targets.{key}: invalid upper bound"))?;
    if !low.is_finite() || !high.is_finite() || low > high {
        return Err(format!("style mix.targets.{key}: invalid range"));
    }
    Ok((low, high))
}

fn range_severity(value: f64, low: f64, high: f64) -> &'static str {
    if value < low {
        "low"
    } else if value > high {
        "high"
    } else {
        "ok"
    }
}

fn finding(
    id: &str,
    severity: &str,
    measured: Value,
    target: Value,
    place: &str,
    fix: Value,
    note: Option<&str>,
) -> Value {
    let mut fields = Map::new();
    fields.insert("id".into(), json!(id));
    fields.insert("severity".into(), json!(severity));
    fields.insert("measured".into(), measured);
    fields.insert("target".into(), target);
    fields.insert("where".into(), json!(place));
    fields.insert("fix".into(), fix);
    if let Some(note) = note {
        fields.insert("note".into(), json!(note));
    }
    Value::Object(fields)
}

fn hint_fix(pack: &Value, id: &str, severity: &str) -> Option<Value> {
    let keys: &[&str] = match id {
        "integrated_lufs" => &[
            "loud",
            "quiet",
            "volume",
            "pull back",
            "level",
            "heavier",
            "softer",
        ],
        "true_peak_estimate_dbtp" | "clipped_samples" => {
            &["peak", "clip", "limit", "headroom", "quieter"]
        }
        "sub_mono" => &["mono", "sub"],
        "tilt_db_per_octave" => &["bright", "dark", "tilt", "mud", "air", "tone"],
        "sidechain_dip_db" => &["sidechain", "duck", "pump"],
        "wobble" => &["wobble"],
        _ => &[],
    };
    if keys.is_empty() {
        return None;
    }
    for hint in pack["agent"].as_array()? {
        let request = hint["request"].as_str()?.to_ascii_lowercase();
        if !keys.iter().any(|key| request.contains(key)) {
            continue;
        }
        let actions = hint["actions"].as_array()?;
        if id == "integrated_lufs" {
            let total: f64 = actions.iter().filter_map(|a| a["volume_db"].as_f64()).sum();
            if (severity == "low" && total <= 0.0) || (severity == "high" && total >= 0.0) {
                continue;
            }
        }
        if let Some(recipe) = supported_recipe(actions) {
            return Some(recipe);
        }
    }
    None
}

fn sidechain_fix(
    pack: &Value,
    severity: &str,
    low: f64,
    high: f64,
    measured: f64,
) -> Option<Value> {
    let duck = pack["mix"]["ducks"]
        .as_array()
        .and_then(|ducks| ducks.first());
    let (pair, current) = match duck {
        Some(d) => (
            (
                d["track"].as_str()?.to_owned(),
                d["duck_from"].as_str()?.to_owned(),
            ),
            d["duck_db"].as_f64().unwrap_or(low),
        ),
        None => {
            let roles: Vec<&str> = pack["tracks"]
                .as_array()?
                .iter()
                .filter_map(|t| t["role"].as_str())
                .collect();
            let bass = roles.iter().find(|r| **r == "bass" || **r == "sub")?;
            let kick = roles.iter().find(|r| **r == "kick")?;
            let pair = ((*bass).to_owned(), (*kick).to_owned());
            (pair, low)
        }
    };
    // Keep the suggestion directionally larger/smaller than the style's duck.
    let duck_db = if severity == "low" {
        (current + (low - measured).max(1.0)).clamp(low, high)
    } else {
        (current - (measured - high).max(1.0)).clamp(low, high)
    };
    let duck_db = round2(duck_db.clamp(0.0, 24.0));
    Some(recipe(vec![json!({
        "op": "route",
        "track": pair.0,
        "duck_from": pair.1,
        "duck_db": duck_db
    })]))
}

fn wobble_expected(pack: &Value) -> bool {
    let mut text = String::new();
    for value in [&pack["meta"]["name"], &pack["meta"]["description"]] {
        if let Some(s) = value.as_str() {
            text.push_str(s);
            text.push(' ');
        }
    }
    for key in ["tags", "keys"] {
        for value in pack["meta"][key].as_array().into_iter().flatten() {
            if let Some(s) = value.as_str() {
                text.push_str(s);
                text.push(' ');
            }
        }
    }
    for hint in pack["agent"].as_array().into_iter().flatten() {
        if let Some(s) = hint["request"].as_str() {
            text.push_str(s);
            text.push(' ');
        }
    }
    let text = text.to_ascii_lowercase();
    text.contains("wobble") || text.contains("dubstep")
}

fn modulation_active(interval: &Value) -> bool {
    ["wobble", "journey"].iter().any(|key| {
        let band = &interval[*key];
        band["division"].as_str().is_some_and(|d| d != "none") && band["rate_hz"].as_f64().is_some()
    })
}

fn modulation_depth(interval: &Value) -> f64 {
    ["wobble", "journey"]
        .iter()
        .filter_map(|key| interval[*key]["depth_db"].as_f64())
        .fold(0.0_f64, f64::max)
}

struct SectionSpec {
    index: usize,
    name: String,
    first: u64,
    last: u64,
    active: Vec<String>,
}

fn sections(pack: &Value) -> Result<Vec<SectionSpec>, String> {
    let mut next_bar = 1_u64;
    let mut output = Vec::new();
    for (index, section) in pack["sections"]
        .as_array()
        .ok_or("style sections: expected array")?
        .iter()
        .enumerate()
    {
        let name = section["name"]
            .as_str()
            .ok_or("style section: missing name")?
            .to_owned();
        let bars = section["bars"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("style section: invalid bars")?;
        let active = section["active"]
            .as_array()
            .ok_or("style section: missing active")?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let end_bar = next_bar
            .checked_add(bars - 1)
            .ok_or("style section: bar overflow")?;
        output.push(SectionSpec {
            index,
            name,
            first: next_bar,
            last: end_bar,
            active,
        });
        next_bar = end_bar + 1;
    }
    Ok(output)
}

fn frame_peak(frame: &Value) -> Option<f64> {
    [
        "sub_dbfs",
        "low_mid_dbfs",
        "mid_dbfs",
        "presence_dbfs",
        "air_dbfs",
        "wobble_dbfs",
        "journey_dbfs",
    ]
    .iter()
    .filter_map(|key| frame.get(*key).and_then(Value::as_f64))
    .filter(|v| v.is_finite())
    .fold(None, |peak: Option<f64>, v| {
        Some(peak.map_or(v, |p| p.max(v)))
    })
}

fn section_peak_dbfs(report: &Value, bars: &[i64]) -> Result<Option<f64>, String> {
    let rate = report["sample_rate_hz"]
        .as_u64()
        .ok_or("listen report: missing sample_rate_hz")?;
    let bpm = report["grid_bpm"]
        .as_f64()
        .ok_or("listen report: missing grid_bpm for section frames")?;
    let tempo = TempoBpm::new(bpm).map_err(|e| format!("listen report grid_bpm: {e}"))?;
    let grid = ConstantTempoMap::new(tempo, rate as u32)
        .map_err(|_| "listen report: invalid grid for section frames".to_owned())?;
    let first = *bars.iter().min().ok_or("section bars: empty")?;
    let last = *bars.iter().max().ok_or("section bars: empty")?;
    let start = grid
        .ticks_to_samples(Ticks((first - 1) * TICKS_PER_BAR))
        .get()
        .max(0) as u64;
    let end = grid
        .ticks_to_samples(Ticks(last * TICKS_PER_BAR))
        .get()
        .max(0) as u64;
    let frames = report["frames"]
        .as_array()
        .ok_or("listen report: missing frames")?;
    let mut peak: Option<f64> = None;
    let mut any = false;
    for frame in frames {
        if let Some(at) = frame["at_sample"].as_u64()
            && at >= start
            && at < end
        {
            any = true;
            if let Some(value) = frame_peak(frame) {
                peak = Some(peak.map_or(value, |p| p.max(value)));
            }
        }
    }
    Ok(if any { peak } else { None })
}

fn evaluate(report: &Value, pack: &Value) -> Result<Value, String> {
    let summary = report
        .get("summary")
        .filter(|v| v.is_object())
        .ok_or("listen report: missing summary")?;
    let targets = &pack["mix"]["targets"];
    let mut findings = Vec::new();
    let place = "master";

    // Integrated loudness range.
    let (lufs_low, lufs_high) = target_range(targets, "integrated_lufs")?;
    let lufs = reading(summary, "integrated_lufs")?;
    let severity = lufs.map_or("missing", |v| range_severity(v, lufs_low, lufs_high));
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "integrated_lufs", severity) {
        recipe
    } else {
        let measured = lufs.unwrap_or_default();
        let bound = if severity == "low" {
            lufs_low
        } else {
            lufs_high
        };
        let mut delta = round2(bound - measured);
        if delta == 0.0 {
            delta = if severity == "low" { 1.0 } else { -1.0 };
        }
        delta = delta.clamp(-60.0, 24.0);
        recipe(vec![json!({
            "op": "insert",
            "track": null,
            "type": "builtin.gain_pan",
            "params": {"gain_db": delta}
        })])
    };
    findings.push(finding(
        "integrated_lufs",
        severity,
        json!(lufs),
        json!([lufs_low, lufs_high]),
        place,
        fix,
        None,
    ));

    // True-peak ceiling.
    let ceiling = targets["true_peak_estimate_dbtp"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or("style mix.targets.true_peak_estimate_dbtp: expected number")?;
    let true_peak = reading(summary, "true_peak_estimate_dbtp")?;
    let severity = match true_peak {
        None => "missing",
        Some(v) if v > ceiling => "high",
        Some(_) => "ok",
    };
    let fix = if severity != "high" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "true_peak_estimate_dbtp", severity) {
        recipe
    } else {
        recipe(vec![json!({
            "op": "insert",
            "track": null,
            "type": "builtin.limiter",
            "params": {"ceiling_db": round2(ceiling.clamp(-24.0, 0.0))}
        })])
    };
    findings.push(finding(
        "true_peak_estimate_dbtp",
        severity,
        json!(true_peak),
        json!(ceiling),
        place,
        fix,
        None,
    ));

    // Sub mono below the requested crossover. listen's sub band is 20-120 Hz.
    let crossover = targets["sub_mono_below_hz"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or("style mix.targets.sub_mono_below_hz: expected number")?;
    let correlation = reading(summary, "sub_correlation_ratio")?;
    let rate = report["sample_rate_hz"].as_u64().unwrap_or(0);
    let (severity, note) = if crossover > 120.0 {
        (
            "missing",
            Some(
                "listen measures sub correlation only for 20-120 Hz; requested crossover is higher",
            ),
        )
    } else if rate >= 245_760 {
        (
            "missing",
            Some("sub band is unavailable at this sample rate"),
        )
    } else if let Some(value) = correlation {
        (
            if value < SUB_MONO_MIN_CORRELATION {
                "low"
            } else {
                "ok"
            },
            None,
        )
    } else {
        (
            "missing",
            Some("no sub-band correlation measurement was available"),
        )
    };
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "sub_mono", severity) {
        recipe
    } else {
        recipe(vec![json!({
            "op": "insert",
            "track": null,
            "type": "builtin.imager",
            "params": {"mono_bass_hz": round2(crossover)}
        })])
    };
    findings.push(finding(
        "sub_mono",
        severity,
        json!(correlation),
        json!({"below_hz": crossover, "min_correlation": SUB_MONO_MIN_CORRELATION}),
        "master sub band (20-120 Hz)",
        fix,
        note,
    ));

    // Spectral tilt range.
    let (tilt_low, tilt_high) = target_range(targets, "tilt_db_per_octave")?;
    let tilt = reading(summary, "tilt_db_per_octave")?;
    let severity = tilt.map_or("missing", |v| range_severity(v, tilt_low, tilt_high));
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "tilt_db_per_octave", severity) {
        recipe
    } else {
        let measured = tilt.unwrap_or_default();
        let mut delta = if severity == "low" {
            tilt_low - measured
        } else {
            tilt_high - measured
        };
        delta = round2(delta.clamp(-6.0, 6.0));
        if delta == 0.0 {
            delta = if severity == "low" { 1.0 } else { -1.0 };
        }
        recipe(vec![json!({
            "op": "insert",
            "track": null,
            "type": "builtin.equalizer",
            "params": {"band8_gain_db": delta}
        })])
    };
    findings.push(finding(
        "tilt_db_per_octave",
        severity,
        json!(tilt),
        json!([tilt_low, tilt_high]),
        place,
        fix,
        None,
    ));

    // Sidechain dip range. Null is missing evidence; 0.0 is a measured zero.
    let (dip_low, dip_high) = target_range(targets, "sidechain_dip_db")?;
    let dip = reading(summary, "sidechain_dip_db")?;
    let severity = dip.map_or("missing", |v| range_severity(v, dip_low, dip_high));
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "sidechain_dip_db", severity) {
        recipe
    } else {
        sidechain_fix(pack, severity, dip_low, dip_high, dip.unwrap_or_default())
            .unwrap_or(Value::Null)
    };
    findings.push(finding(
        "sidechain_dip_db",
        severity,
        json!(dip),
        json!([dip_low, dip_high]),
        "master sidechain dips",
        fix,
        if severity == "missing" {
            Some("no defined kick/bass dip measurement was available")
        } else {
            None
        },
    ));

    // Clipping is always an error against zero samples.
    let clipped = count(summary, "clipped_samples")?;
    let severity = if clipped == 0 { "ok" } else { "high" };
    let fix = if severity == "high" {
        if let Some(recipe) = hint_fix(pack, "clipped_samples", severity) {
            recipe
        } else {
            recipe(vec![json!({
                "op": "insert",
                "track": null,
                "type": "builtin.limiter",
                "params": {"ceiling_db": round2(ceiling.clamp(-24.0, 0.0))}
            })])
        }
    } else {
        Value::Null
    };
    findings.push(finding(
        "clipped_samples",
        severity,
        json!(clipped),
        json!(0),
        place,
        fix,
        None,
    ));

    // Project grid tempo against the pack's BPM range.
    let bpm_min = pack["meta"]["bpm"]["min"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or("style meta.bpm.min: expected number")?;
    let bpm_max = pack["meta"]["bpm"]["max"]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or("style meta.bpm.max: expected number")?;
    let grid_bpm = report.get("grid_bpm").and_then(Value::as_f64);
    let severity = grid_bpm.map_or("missing", |v| range_severity(v, bpm_min, bpm_max));
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "tempo_bpm", severity) {
        recipe
    } else {
        let default_bpm = pack["meta"]["bpm"]["default"]
            .as_f64()
            .ok_or("style meta.bpm.default: expected number")?;
        recipe(vec![json!({"op": "tempo", "bpm": default_bpm})])
    };
    findings.push(finding(
        "tempo_bpm",
        severity,
        json!(grid_bpm),
        json!([bpm_min, bpm_max]),
        "grid",
        fix,
        None,
    ));

    let per_bar = report["per_bar"]
        .as_array()
        .ok_or("listen report: missing per_bar")?;
    let measured_bars: BTreeSet<i64> = per_bar
        .iter()
        .filter_map(|bar| bar["bar"].as_i64())
        .collect();

    // Optional wobble expectation when the pack advertises it.
    if wobble_expected(pack) {
        let style_sections = sections(pack)?;
        let bass_sections: BTreeSet<i64> = style_sections
            .iter()
            .filter(|section| section.active.iter().any(|role| role == "bass"))
            .flat_map(|section| section.first as i64..=section.last as i64)
            .collect();
        let mut expected: Vec<i64> = measured_bars
            .iter()
            .filter(|bar| bass_sections.is_empty() || bass_sections.contains(bar))
            .copied()
            .collect();
        if expected.is_empty() {
            expected = measured_bars.iter().copied().collect();
        }
        let has_bass = pack["tracks"]
            .as_array()
            .is_some_and(|tracks| tracks.iter().any(|t| t["role"] == "bass"));
        let place = if has_bass { "bass" } else { "master" };
        if per_bar.is_empty() || expected.is_empty() {
            findings.push(finding(
                "wobble",
                "missing",
                Value::Null,
                json!({"min_ratio": WOBBLE_MIN_RATIO, "division": "any non-none"}),
                place,
                Value::Null,
                Some("no per-bar modulation window was measured; reserved action 'wobble' is not yet implementable"),
            ));
        } else {
            let mut checked = 0_u32;
            let mut active = 0_u32;
            let mut max_depth = 0.0_f64;
            for bar in &expected {
                let Some(entry) = per_bar.iter().find(|b| b["bar"].as_i64() == Some(*bar)) else {
                    continue;
                };
                checked += 1;
                max_depth = max_depth.max(modulation_depth(entry));
                if modulation_active(entry) {
                    active += 1;
                }
            }
            if checked == 0 {
                findings.push(finding(
                    "wobble",
                    "missing",
                    Value::Null,
                    json!({"min_ratio": WOBBLE_MIN_RATIO, "division": "any non-none"}),
                    place,
                    Value::Null,
                    Some("no matching per-bar modulation window was measured; reserved action 'wobble' is not yet implementable"),
                ));
            } else {
                let ratio = round4(f64::from(active) / f64::from(checked));
                let severity = if active == 0 {
                    "missing"
                } else if ratio < WOBBLE_MIN_RATIO {
                    "low"
                } else {
                    "ok"
                };
                let fix = Value::Null;
                let note = (severity != "ok").then_some(
                    "reserved action 'wobble' (A7) is not yet implementable; no recipe snippet emitted",
                );
                findings.push(finding(
                    "wobble",
                    severity,
                    json!({
                        "bars_checked": checked,
                        "bars_with_modulation": active,
                        "ratio": ratio,
                        "max_depth_db": round2(max_depth)
                    }),
                    json!({"min_ratio": WOBBLE_MIN_RATIO, "division": "any non-none"}),
                    place,
                    fix,
                    note,
                ));
            }
        }
    }

    // Half-time feel expects snare-on-three coverage in measured bars.
    if pack["meta"]["feel"].as_str() == Some("half-time") {
        if per_bar.is_empty() {
            findings.push(finding(
                "half_time_snare",
                "missing",
                Value::Null,
                json!(HALF_TIME_MIN_RATIO),
                "master (half-time snare)",
                Value::Null,
                Some("no per-bar snare placement was measured"),
            ));
        } else {
            let total = per_bar.len() as u32;
            let hits = per_bar
                .iter()
                .filter(|bar| bar["snare_on_three"].as_bool() == Some(true))
                .count() as u32;
            let ratio = round4(f64::from(hits) / f64::from(total));
            let severity = if ratio < HALF_TIME_MIN_RATIO {
                "low"
            } else {
                "ok"
            };
            findings.push(finding(
                "half_time_snare",
                severity,
                json!(ratio),
                json!(HALF_TIME_MIN_RATIO),
                "master (half-time snare)",
                Value::Null,
                (severity != "ok").then_some(
                    "no supported generic recipe snippet; edit snare notes/rack for beat 3",
                ),
            ));
        }
    }

    // Every style section that intersects measured bars must not be silent.
    let style_sections = sections(pack)?;
    for section in style_sections {
        let bars: Vec<i64> = (section.first as i64..=section.last as i64)
            .filter(|bar| measured_bars.contains(bar))
            .collect();
        if bars.is_empty() {
            continue;
        }
        let peak = section_peak_dbfs(report, &bars)?;
        let severity = match peak {
            None => "missing",
            Some(value) if value < SECTION_SILENCE_DBFS => "low",
            Some(_) => "ok",
        };
        findings.push(finding(
            &format!("section_activity.{}", section.index + 1),
            severity,
            json!(peak.map(round2)),
            json!({
                "min_dbfs": SECTION_SILENCE_DBFS,
                "section": section.name,
                "active": section.active
            }),
            &format!(
                "section {} (bars {}-{})",
                section.name, section.first, section.last
            ),
            Value::Null,
            (severity == "missing").then_some("no spectral frames were measured in this section"),
        ));
    }

    let range = match (measured_bars.first(), measured_bars.last()) {
        (Some(first), Some(last)) => json!({"first_bar": first, "last_bar": last}),
        _ => Value::Null,
    };
    Ok(json!({
        "version": 1,
        "style": pack["meta"]["name"],
        "range": range,
        "findings": findings
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_pack() -> Value {
        serde_json::from_str(include_str!("../../../examples/styles/minimal/style.json")).unwrap()
    }

    fn interval(bar: i64) -> Value {
        json!({
            "bar": bar,
            "snare_on_three": false,
            "wobble": {
                "division": "none", "rate_hz": null, "confidence_ratio": 0.0,
                "depth_db": 0.0, "peak_to_trough_db": 0.0
            },
            "journey": {
                "division": "none", "rate_hz": null, "confidence_ratio": 0.0,
                "depth_db": 0.0, "peak_to_trough_db": 0.0
            }
        })
    }

    fn frame(at: u64) -> Value {
        json!({
            "at_sample": at,
            "centroid_hz": 500.0,
            "flux_ratio": 0.0,
            "rolloff85_hz": 500.0,
            "sub_dbfs": -20.0,
            "low_mid_dbfs": -20.0,
            "mid_dbfs": -20.0,
            "presence_dbfs": -20.0,
            "air_dbfs": -20.0,
            "wobble_dbfs": -20.0,
            "journey_dbfs": -20.0
        })
    }

    fn clean_report() -> Value {
        json!({
            "version": 1,
            "tap": "master",
            "track": null,
            "sample_rate_hz": 48000,
            "start_sample": 0,
            "end_sample": 384000,
            "grid_bpm": 120.0,
            "summary": {
                "centroid_hz": 500.0,
                "flux_ratio": 0.0,
                "rolloff85_hz": 500.0,
                "tilt_db_per_octave": -3.0,
                "tempo_bpm": 120.0,
                "grid_alignment_ratio": 1.0,
                "half_time_ratio": null,
                "sub_correlation_ratio": 1.0,
                "sub_side_mid_ratio": 0.0,
                "sidechain_dip_db": 1.5,
                "crest_db": 10.0,
                "sample_peak_dbfs": -2.0,
                "clipped_samples": 0,
                "integrated_lufs": -16.0,
                "true_peak_estimate_dbtp": -2.0,
                "key": "D minor"
            },
            "frames": [frame(1000), frame(100_000), frame(200_000), frame(300_000)],
            "onsets": [],
            "kicks": [],
            "per_bar": [interval(1), interval(2), interval(3), interval(4)],
            "per_beat": []
        })
    }

    fn findings(output: &Value) -> Vec<Value> {
        output["findings"].as_array().unwrap().clone()
    }

    fn by_id(output: &Value, id: &str) -> Value {
        findings(output)
            .into_iter()
            .find(|f| f["id"] == id)
            .unwrap_or_else(|| panic!("missing finding {id}"))
    }

    fn supported(fix: &Value) -> bool {
        fix["version"] == 1
            && fix["actions"].as_array().is_some_and(|actions| {
                !actions.is_empty()
                    && actions.iter().all(|a| {
                        a["op"]
                            .as_str()
                            .is_some_and(|op| SUPPORTED_OPS.contains(&op))
                    })
            })
    }

    #[test]
    fn critique_golden_fixture_known_problems() {
        let mut pack = minimal_pack();
        pack["mix"]["targets"] = json!({
            "integrated_lufs": [-16.0, -14.0],
            "true_peak_estimate_dbtp": -1.0,
            "sub_mono_below_hz": 100.0,
            "tilt_db_per_octave": [-6.0, -2.0],
            "sidechain_dip_db": [3.0, 6.0]
        });
        let mut report = clean_report();
        report["summary"]["integrated_lufs"] = json!(-20.0);
        report["summary"]["true_peak_estimate_dbtp"] = json!(-0.5);
        report["summary"]["sub_correlation_ratio"] = json!(0.2);
        report["summary"]["tilt_db_per_octave"] = json!(-8.0);
        report["summary"]["sidechain_dip_db"] = json!(0.0);
        report["summary"]["clipped_samples"] = json!(3);

        let output = evaluate(&report, &pack).unwrap();
        let list = findings(&output);
        let actual: Vec<(&str, &str)> = list
            .iter()
            .map(|f| (f["id"].as_str().unwrap(), f["severity"].as_str().unwrap()))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("integrated_lufs", "low"),
                ("true_peak_estimate_dbtp", "high"),
                ("sub_mono", "low"),
                ("tilt_db_per_octave", "low"),
                ("sidechain_dip_db", "low"),
                ("clipped_samples", "high"),
                ("tempo_bpm", "ok"),
                ("section_activity.1", "ok"),
                ("section_activity.2", "ok"),
            ]
        );
        assert_eq!(output["style"], "Glass Orchard");
        assert_eq!(output["range"], json!({"first_bar": 1, "last_bar": 4}));
        assert_eq!(by_id(&output, "integrated_lufs")["measured"], -20.0);
        assert_eq!(
            by_id(&output, "integrated_lufs")["fix"]["actions"][0],
            json!({
                "op": "insert", "track": null, "type": "builtin.gain_pan",
                "params": {"gain_db": 4.0}
            })
        );
        assert_eq!(
            by_id(&output, "true_peak_estimate_dbtp")["fix"]["actions"][0],
            json!({
                "op": "insert", "track": null, "type": "builtin.limiter",
                "params": {"ceiling_db": -1.0}
            })
        );
        assert_eq!(
            by_id(&output, "sub_mono")["fix"]["actions"][0],
            json!({
                "op": "insert", "track": null, "type": "builtin.imager",
                "params": {"mono_bass_hz": 100.0}
            })
        );
        assert_eq!(
            by_id(&output, "tilt_db_per_octave")["fix"]["actions"][0],
            json!({
                "op": "insert", "track": null, "type": "builtin.equalizer",
                "params": {"band8_gain_db": 2.0}
            })
        );
        let route = &by_id(&output, "sidechain_dip_db")["fix"]["actions"][0];
        assert_eq!(route["op"], "route");
        assert_eq!(route["track"], "bass");
        assert_eq!(route["duck_from"], "lead");
        assert_eq!(route["duck_db"], 5.0);
        for item in &list {
            if let Some(fix) = item.get("fix").filter(|f| !f.is_null()) {
                assert!(supported(fix), "unsupported fix {fix}");
            }
        }
        assert!(list.iter().all(|f| f.get("note").is_none()));
    }

    #[test]
    fn critique_clean_project_has_no_missing_or_high_findings() {
        let output = evaluate(&clean_report(), &minimal_pack()).unwrap();
        let list = findings(&output);
        assert!(!list.is_empty());
        for item in &list {
            let severity = item["severity"].as_str().unwrap();
            assert!(
                severity == "ok" || severity == "low",
                "unexpected clean finding {item}"
            );
        }
        assert!(
            list.iter()
                .all(|item| item["severity"] != "missing" && item["severity"] != "high")
        );
        for item in list {
            for key in ["id", "severity", "measured", "target", "where", "fix"] {
                assert!(item.get(key).is_some(), "missing field {key}: {item}");
            }
        }
    }

    #[test]
    fn critique_distinguishes_missing_evidence_from_a_valid_zero() {
        let mut pack = minimal_pack();
        pack["mix"]["targets"]["sidechain_dip_db"] = json!([3.0, 6.0]);

        let mut missing = clean_report();
        missing["summary"]["sidechain_dip_db"] = Value::Null;
        missing["summary"]["integrated_lufs"] = Value::Null;
        missing["summary"]["true_peak_estimate_dbtp"] = Value::Null;
        missing["summary"]["sub_correlation_ratio"] = Value::Null;
        missing["summary"]["tilt_db_per_octave"] = Value::Null;
        let output = evaluate(&missing, &pack).unwrap();
        for id in [
            "integrated_lufs",
            "true_peak_estimate_dbtp",
            "sub_mono",
            "tilt_db_per_octave",
            "sidechain_dip_db",
        ] {
            let item = by_id(&output, id);
            assert_eq!(item["severity"], "missing", "{id}");
            assert!(item["measured"].is_null(), "{id}");
            assert!(item["fix"].is_null(), "{id}");
        }

        let mut zero = clean_report();
        zero["summary"]["sidechain_dip_db"] = json!(0.0);
        let output = evaluate(&zero, &pack).unwrap();
        let item = by_id(&output, "sidechain_dip_db");
        assert_eq!(item["severity"], "low");
        assert_eq!(item["measured"], 0.0);
        assert_eq!(item["fix"]["actions"][0]["op"], "route");
        assert_eq!(item["fix"]["actions"][0]["duck_db"], 5.0);
    }

    #[test]
    fn critique_notes_reserved_wobble_without_emitting_an_unsupported_fix() {
        let mut pack = minimal_pack();
        pack["meta"]["tags"] = json!(["wobble", "study"]);
        let output = evaluate(&clean_report(), &pack).unwrap();
        let item = by_id(&output, "wobble");
        assert_eq!(item["severity"], "missing");
        assert_eq!(
            item["measured"],
            json!({
                "bars_checked": 2, "bars_with_modulation": 0,
                "ratio": 0.0, "max_depth_db": 0.0
            })
        );
        assert!(item["fix"].is_null());
        let note = item["note"].as_str().unwrap();
        assert!(note.contains("reserved action 'wobble'"), "{note}");
        for finding in findings(&output) {
            if let Some(actions) = finding["fix"]["actions"].as_array() {
                assert!(actions.iter().all(|a| a["op"] != "wobble"));
            }
        }
    }

    #[test]
    fn critique_uses_style_agent_hint_for_supported_recipe() {
        let mut pack = minimal_pack();
        pack["agent"] = json!([{
            "request": "Make the mix quieter",
            "actions": [{"op": "mix", "track": "bass", "volume_db": -3}]
        }]);
        let mut report = clean_report();
        report["summary"]["integrated_lufs"] = json!(-10.0);
        let output = evaluate(&report, &pack).unwrap();
        let item = by_id(&output, "integrated_lufs");
        assert_eq!(item["severity"], "high");
        assert_eq!(
            item["fix"],
            json!({
                "version": 1,
                "actions": [{"op": "mix", "track": "bass", "volume_db": -3}]
            })
        );
    }

    #[test]
    fn critique_reports_half_time_snare_ratio_numerically() {
        let mut pack = minimal_pack();
        pack["meta"]["feel"] = json!("half-time");
        let output = evaluate(&clean_report(), &pack).unwrap();
        let item = by_id(&output, "half_time_snare");
        assert_eq!(item["severity"], "low");
        assert_eq!(item["measured"], 0.0);
        assert_eq!(item["target"], 0.9);
        assert!(item["fix"].is_null());
    }

    #[test]
    fn critique_pack_path_rejects_unsafe_and_unavailable_names() {
        assert!(pack_path("../minimal").is_err());
        assert!(pack_path("minimal/../../minimal").is_err());
        assert!(pack_path("dubstep").is_err());
        assert!(pack_path("bad name").is_err());
        assert!(pack_path("minimal").is_ok());
        assert!(pack_path("examples/styles/minimal").is_ok());
    }
}
