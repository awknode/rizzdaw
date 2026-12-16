//! A5: compare real `listen` evidence with a G0 style pack's measurable targets.
//! Offline, read-only and deterministic; repair snippets only use catalogued ops.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rizz_core::{ConstantTempoMap, TempoBpm, Ticks, TimeMap, time::TICKS_PER_BAR};
use rizzdaw_cli::listen::{Request, Source, parse as parse_listen};
use serde_json::{Map, Value, json};

use crate::project::BuiltinParamCodec;

const PACK_LIMIT: u64 = 256 * 1024;
const PROJECT_LIMIT: u64 = 2 << 20;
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
    match execute(&request, &pack) {
        Ok(value) => emit(&value),
        Err(error) => {
            eprintln!("Cannot critique {}: {error}", request.path.display());
            crate::EXIT_IO_ERROR
        }
    }
}

struct ProjectTrack {
    level: f64,
    id: String,
    name: String,
}

struct ProjectContext {
    document: Arc<rizz_core::Document>,
    tracks: Vec<ProjectTrack>,
    taps: BTreeMap<String, Value>,
    tap_errors: BTreeMap<String, String>,
}

fn read_project_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|e| format!("project {}: {e}", path.display()))?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "project {}: expected a regular file",
            path.display()
        ));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(PROJECT_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("project {}: {e}", path.display()))?;
    if bytes.len() as u64 > PROJECT_LIMIT {
        return Err("project exceeds 2 MiB".into());
    }
    if rizz_persist::container::has_magic(&bytes)
        && rizz_persist::container::read_header(&bytes)
            .map_err(|e| format!("invalid project: {e}"))?
            .uncompressed_len
            > PROJECT_LIMIT
    {
        return Err("expanded project exceeds 2 MiB".into());
    }
    Ok(bytes)
}

fn decode_project(bytes: &[u8]) -> Result<Arc<rizz_core::Document>, String> {
    let loaded = rizz_persist::decode_any(bytes, &BuiltinParamCodec)
        .map_err(|e| format!("invalid project: {e}"))?;
    if loaded.read_only || !loaded.warnings.is_empty() {
        return Err("resolve project version or load warnings before critique".into());
    }
    Ok(loaded.document)
}

fn project_tracks(document: &rizz_core::Document) -> Vec<ProjectTrack> {
    document
        .tracks()
        .iter()
        .map(|track| ProjectTrack {
            level: f64::from(track.volume_db().get()),
            id: track.id().to_string(),
            name: track.name().to_owned(),
        })
        .collect()
}

fn normalized_role(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn role_matches(track_name: &str, role: &str) -> bool {
    let name = normalized_role(track_name);
    let role = normalized_role(role);
    name == role
        || matches!(
            (role.as_str(), name.as_str()),
            ("hats", "hat")
                | ("hat", "hats")
                | ("chords", "chord")
                | ("chord", "chords")
                | ("perc", "percussion")
                | ("percussion", "perc")
        )
}

fn resolve_role<'a>(tracks: &'a [ProjectTrack], role: &str) -> Result<&'a ProjectTrack, String> {
    let matches: Vec<&ProjectTrack> = tracks
        .iter()
        .filter(|track| role_matches(&track.name, role))
        .collect();
    match matches.len() {
        0 => Err(format!("no project track matches style role {role:?}")),
        1 => Ok(matches[0]),
        _ => Err(format!("multiple project tracks match style role {role:?}")),
    }
}

pub(crate) fn execute(request: &Request, pack: &Value) -> Result<Value, String> {
    let before = read_project_bytes(&request.path)?;
    let revision = blake3::hash(&before);
    let document = decode_project(&before)?;
    let tracks = project_tracks(&document);
    let master_bytes = crate::review::listen::measure(request)?;
    let report: Value =
        serde_json::from_slice(&master_bytes).map_err(|e| format!("listen output: {e}"))?;
    let after = read_project_bytes(&request.path)?;
    if blake3::hash(&after) != revision {
        return Err("project changed during critique".into());
    }

    let measured_bars: BTreeSet<i64> = report["per_bar"]
        .as_array()
        .ok_or("listen report: missing per_bar")?
        .iter()
        .filter_map(|bar| bar["bar"].as_i64())
        .collect();
    let style_sections = sections(pack)?;
    let mut tap_names: Vec<String> = Vec::new();
    for section in &style_sections {
        let intersects =
            (section.first as i64..=section.last as i64).any(|bar| measured_bars.contains(&bar));
        if !intersects {
            continue;
        }
        for role in &section.active {
            if let Ok(track) = resolve_role(&tracks, role)
                && !tap_names.contains(&track.name)
            {
                tap_names.push(track.name.clone());
            }
        }
    }
    let mut project = ProjectContext {
        document,
        tracks,
        taps: BTreeMap::new(),
        tap_errors: BTreeMap::new(),
    };
    for name in tap_names {
        let tap_request = Request {
            path: request.path.clone(),
            source: Source::Project {
                track: Some(name.clone()),
            },
            bars: request.bars.clone(),
        };
        let result = crate::review::listen::measure(&tap_request).and_then(|bytes| {
            serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("listen track output: {e}"))
        });
        match result {
            Ok(tap) => {
                project.taps.insert(name, tap);
            }
            Err(error) => {
                project.tap_errors.insert(name, error);
            }
        }
    }
    let final_bytes = read_project_bytes(&request.path)?;
    if blake3::hash(&final_bytes) != revision {
        return Err("project changed during critique".into());
    }
    let mut result = evaluate(&report, pack, &project)?;
    result["revision"] = json!(revision.to_string());
    Ok(result)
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
    let usage =
        "critique: expected <project.rizz> --style STYLE [--range FIRST:LAST] [--section NAME]";
    let (project, options) = words.split_first().ok_or(usage)?;
    if project.starts_with("--") {
        return Err(usage.into());
    }
    let mut style = None;
    let mut range = None;
    let mut section = None;
    let mut it = options.iter();
    while let Some(flag) = it.next() {
        let value = it
            .next()
            .filter(|v| !v.trim().is_empty() && !v.starts_with("--"))
            .ok_or_else(|| format!("{flag}: missing value"))?;
        match flag.as_str() {
            "--style" if style.is_none() => style = Some(value.clone()),
            "--range" if range.is_none() => range = Some(value.clone()),
            "--section" if section.is_none() => section = Some(value.clone()),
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
    let mut pack = load_pack(&style)?;
    if let Some(name) = section {
        // A standalone section starts at bar one. Resolve the original pack
        // first and keep its entire role list, including any missing tracks.
        let bars = request
            .bars
            .as_ref()
            .filter(|bars| *bars.start() == 1 && *bars.end() <= 64)
            .ok_or("--section: specify a standalone range from 1:1 to 1:64")?;
        let mut parts = pack["sections"]
            .as_array()
            .ok_or("Missing sections")?
            .iter()
            .filter(|s| {
                s["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&name))
            });
        let mut part = parts.next().ok_or("--section: unknown section")?.clone();
        if parts.next().is_some() {
            return Err("--section: ambiguous section".into());
        }
        part["bars"] = json!(*bars.end());
        pack["sections"] = json!([part]);
    }
    Ok((request, pack))
}

fn reject_symlink_components(path: &Path) -> Result<(), String> {
    let mut cursor = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => cursor.push(prefix.as_os_str()),
            Component::RootDir => cursor.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err("--style: unsafe path (parent traversal is not allowed)".into());
            }
            Component::Normal(part) => {
                cursor.push(part);
                match std::fs::symlink_metadata(&cursor) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        return Err(format!(
                            "--style: unsafe symlink component {}",
                            cursor.display()
                        ));
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(format!(
                            "--style: cannot inspect {}: {error}",
                            cursor.display()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

fn load_pack(spec: &str) -> Result<Value, String> {
    if spec.is_empty() || spec.chars().any(char::is_control) {
        return Err("--style: invalid style name or path".into());
    }
    let path = pack_path(spec)?;
    reject_symlink_components(&path)?;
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
    // Walk up from apps/rizzdaw-cli without introducing traversal components
    // or canonicalizing away symlinks before load_pack checks the path.
    let mut roots = Vec::new();
    if let Some(repo) = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2) {
        roots.push(repo.join("examples/styles"));
    }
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

// Only accept hints whose exact shape, selectors and direction can be checked.
// A catalogued op name alone doesn't imply that its arguments will plan.
fn hint_fix(pack: &Value, id: &str, severity: &str, project: &ProjectContext) -> Option<Value> {
    if id != "integrated_lufs" {
        return None;
    }
    for hint in pack["agent"].as_array()? {
        let Some([action]) = hint["actions"].as_array().map(Vec::as_slice) else {
            continue;
        };
        if action["op"] != "mix" || action.as_object()?.len() != 3 {
            continue;
        }
        let Some(level) = action["volume_db"]
            .as_f64()
            .filter(|v| (-60.0..=6.0).contains(v))
        else {
            continue;
        };
        let Ok(track) = resolve_role(&project.tracks, action["track"].as_str()?) else {
            continue;
        };
        if (severity == "low" && level > track.level) || (severity == "high" && level < track.level)
        {
            return Some(recipe(vec![
                json!({"op":"mix","track":track.id,"volume_db":action["volume_db"]}),
            ]));
        }
    }
    None
}

fn sidechain_candidates(pack: &Value) -> Vec<(String, String, f64)> {
    let mut output: Vec<(String, String, f64)> = pack["mix"]["ducks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|duck| {
            Some((
                duck["track"].as_str()?.to_owned(),
                duck["duck_from"].as_str()?.to_owned(),
                duck["duck_db"].as_f64().unwrap_or(0.0),
            ))
        })
        .collect();
    if output.is_empty() {
        let roles: Vec<&str> = pack["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|track| track["role"].as_str())
            .collect();
        if let Some(bass) = roles
            .iter()
            .find(|role| **role == "bass" || **role == "sub")
            && let Some(kick) = roles.iter().find(|role| **role == "kick")
        {
            output.push(((*bass).to_owned(), (*kick).to_owned(), 0.0));
        }
    }
    output
}

fn sidechain_fix(
    pack: &Value,
    project: &ProjectContext,
    severity: &str,
    low: f64,
    high: f64,
    measured: f64,
) -> Option<Value> {
    let candidates = sidechain_candidates(pack);
    let mut chosen: Option<(String, String, f64)> = None;
    for priority in 0..=1 {
        for (track_role, from_role, current) in &candidates {
            let track_priority = if normalized_role(track_role) == "bass" {
                0
            } else if normalized_role(track_role) == "sub" {
                1
            } else {
                2
            };
            if track_priority != priority {
                continue;
            }
            let (Ok(track), Ok(from)) = (
                resolve_role(&project.tracks, track_role),
                resolve_role(&project.tracks, from_role),
            ) else {
                continue;
            };
            if track.id == from.id {
                continue;
            }
            chosen = Some((track.id.clone(), from.id.clone(), *current));
            break;
        }
        if chosen.is_some() {
            break;
        }
    }
    let (track, from, preset) = chosen?;
    let owner = project.document.track(track.parse().ok()?)?;
    let source = from.parse::<rizz_core::TrackId>().ok()?;
    let patch = rizz_engine::mix::v2::Patch::read(owner).ok()?;
    // Never disconnect a different key, reduce an already too-shallow dip,
    // or add a new duck to correct excessive attenuation.
    let current = match patch.duck_from {
        Some(id) if id == source => f64::from(patch.duck.amount_db),
        None if severity == "low" => 0.,
        _ => return None,
    };
    let amount = if severity == "low" {
        let base = if patch.duck_from.is_none() {
            preset
        } else {
            current
        };
        (base + (low - measured).max(1.)).max(low)
    } else {
        current - (measured - high).max(1.)
    };
    let duck_db = round2(amount.clamp(0., 24.));
    if (severity == "low" && duck_db <= current) || (severity == "high" && duck_db >= current) {
        return None;
    }
    let action = json!({
        "op": "route",
        "track": track,
        "duck_from": from,
        "duck_db": duck_db
    });
    crate::agent::route_is_valid(&project.document, &action).then(|| recipe(vec![action]))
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

fn wobble_active(interval: &Value) -> bool {
    let band = &interval["wobble"];
    band["division"].as_str().is_some_and(|d| d != "none") && band["rate_hz"].as_f64().is_some()
}

fn wobble_depth(interval: &Value) -> f64 {
    interval["wobble"]["depth_db"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

struct SectionSpec {
    index: usize,
    name: String,
    first: u64,
    last: u64,
    active: Vec<String>,
    energy: f64,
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
        let energy = section["energy"]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or("style section: invalid energy")?;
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
            energy,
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

fn evaluate(report: &Value, pack: &Value, project: &ProjectContext) -> Result<Value, String> {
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
    } else if let Some(recipe) = hint_fix(pack, "integrated_lufs", severity, project) {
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
    } else if let Some(recipe) = hint_fix(pack, "true_peak_estimate_dbtp", severity, project) {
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
    let (severity, base_note): (&str, Option<&str>) = if crossover > 120.0 {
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
    let approximation = crossover < 120.0;
    let note = match (base_note, approximation) {
        (Some(base), true) => Some(format!(
            "{base}; listen's fixed 20-120 Hz sub band is used as an approximation for the requested crossover"
        )),
        (Some(base), false) => Some(base.to_owned()),
        (None, true) => Some(
            "approximated with listen's fixed 20-120 Hz sub correlation band; exact crossovers below 120 Hz are unavailable".to_owned(),
        ),
        (None, false) => None,
    };
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "sub_mono", severity, project) {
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
        note.as_deref(),
    ));

    // Spectral tilt range.
    let (tilt_low, tilt_high) = target_range(targets, "tilt_db_per_octave")?;
    let tilt = reading(summary, "tilt_db_per_octave")?;
    let severity = tilt.map_or("missing", |v| range_severity(v, tilt_low, tilt_high));
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "tilt_db_per_octave", severity, project) {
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
    let mut sidechain_note = if severity == "missing" {
        Some("no defined kick/bass dip measurement was available".to_owned())
    } else {
        None
    };
    let fix = if severity == "ok" || severity == "missing" {
        Value::Null
    } else if let Some(recipe) = hint_fix(pack, "sidechain_dip_db", severity, project) {
        recipe
    } else if let Some(recipe) = sidechain_fix(
        pack,
        project,
        severity,
        dip_low,
        dip_high,
        dip.unwrap_or_default(),
    ) {
        recipe
    } else {
        let text = "no style duck pair resolves to a safe, directionally useful project route; no recipe snippet emitted";
        match &mut sidechain_note {
            Some(existing) => {
                existing.push_str("; ");
                existing.push_str(text);
            }
            None => sidechain_note = Some(text.into()),
        }
        Value::Null
    };
    findings.push(finding(
        "sidechain_dip_db",
        severity,
        json!(dip),
        json!([dip_low, dip_high]),
        "master sidechain dips",
        fix,
        sidechain_note.as_deref(),
    ));

    // Clipping is always an error against zero samples.
    let clipped = count(summary, "clipped_samples")?;
    let severity = if clipped == 0 { "ok" } else { "high" };
    let fix = if severity == "high" {
        if let Some(recipe) = hint_fix(pack, "clipped_samples", severity, project) {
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
    } else if let Some(recipe) = hint_fix(pack, "tempo_bpm", severity, project) {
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
    let style_sections = sections(pack)?;

    // Optional wobble expectation when the pack advertises it and schedules bass.
    if wobble_expected(pack) {
        let bass_sections: BTreeSet<i64> = style_sections
            .iter()
            .filter(|section| {
                section
                    .active
                    .iter()
                    .any(|role| normalized_role(role) == "bass")
            })
            .flat_map(|section| section.first as i64..=section.last as i64)
            .collect();
        let expected: Vec<i64> = measured_bars
            .iter()
            .filter(|bar| bass_sections.contains(bar))
            .copied()
            .collect();
        if !expected.is_empty() {
            let bass_track = resolve_role(&project.tracks, "bass").ok();
            let place = bass_track
                .map(|track| track.name.clone())
                .unwrap_or_else(|| "bass".to_owned());
            let target = json!({
                "min_ratio": WOBBLE_MIN_RATIO,
                "division": "any non-none",
                "band": "wobble_dbfs"
            });
            let bass_bars = bass_track
                .and_then(|track| project.taps.get(&track.name))
                .and_then(|tap| tap["per_bar"].as_array());
            if bass_bars.is_none() {
                let reason = if let Some(track) = bass_track {
                    let detail = project
                        .tap_errors
                        .get(&track.name)
                        .map_or("no per-bar evidence", String::as_str);
                    format!("bass tap unavailable: {detail}; no recipe snippet emitted")
                } else {
                    "no project track matches style role \"bass\"; inspect the track names before choosing a 'wobble' target".to_owned()
                };
                findings.push(finding(
                    "wobble",
                    "missing",
                    Value::Null,
                    target,
                    &place,
                    Value::Null,
                    Some(&reason),
                ));
            } else {
                let mut checked = 0_u32;
                let mut active = 0_u32;
                let mut max_depth = 0.0_f64;
                for bar in &expected {
                    let Some(entry) = bass_bars
                        .into_iter()
                        .flatten()
                        .find(|b| b["bar"].as_i64() == Some(*bar))
                    else {
                        continue;
                    };
                    checked += 1;
                    max_depth = max_depth.max(wobble_depth(entry));
                    if wobble_active(entry) {
                        active += 1;
                    }
                }
                if checked == 0 {
                    findings.push(finding(
                        "wobble",
                        "missing",
                        Value::Null,
                        target,
                        &place,
                        Value::Null,
                        Some("no matching per-bar wobble window was measured; listen to the bass over the active bars before editing"),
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
                        "inspect the bass modulation and listen to the active bars before planning 'wobble'; it adds a source, so choose the rate and depth manually",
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
                        target,
                        &place,
                        fix,
                        note,
                    ));
                }
            }
        }
    }

    // Half-time feel expects snare-on-three coverage in snare-active bars.
    if pack["meta"]["feel"].as_str() == Some("half-time") {
        let snare_bars: BTreeSet<i64> = style_sections
            .iter()
            .filter(|section| {
                section
                    .active
                    .iter()
                    .any(|role| normalized_role(role) == "snare")
            })
            .flat_map(|section| section.first as i64..=section.last as i64)
            .collect();
        let expected: Vec<i64> = measured_bars
            .iter()
            .filter(|bar| snare_bars.contains(bar))
            .copied()
            .collect();
        if !expected.is_empty() {
            let entries: Vec<&Value> = per_bar
                .iter()
                .filter(|bar| bar["bar"].as_i64().is_some_and(|at| expected.contains(&at)))
                .collect();
            if entries.is_empty() {
                findings.push(finding(
                    "half_time_snare",
                    "missing",
                    Value::Null,
                    json!(HALF_TIME_MIN_RATIO),
                    "master (half-time snare)",
                    Value::Null,
                    Some("no per-bar snare placement was measured in snare-active bars"),
                ));
            } else {
                let total = entries.len() as u32;
                let hits = entries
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
    }

    // Every style section that intersects measured bars checks each active role's
    // own processed track tap. Section energy is reported as an authoring hint;
    // listen has no absolute section-gain reference, so it is not turned into a
    // fabricated dB threshold.
    for section in style_sections {
        let bars: Vec<i64> = (section.first as i64..=section.last as i64)
            .filter(|bar| measured_bars.contains(bar))
            .collect();
        if bars.is_empty() {
            continue;
        }
        let mut roles = Map::new();
        let mut severity = "ok";
        let mut notes: Vec<String> = Vec::new();
        for role in &section.active {
            let (role_severity, track_name, peak, role_note) = match resolve_role(
                &project.tracks,
                role,
            ) {
                Ok(track) => match project.taps.get(&track.name) {
                    Some(tap) => match section_peak_dbfs(tap, &bars)? {
                        None => (
                            "missing",
                            Some(track.name.clone()),
                            None,
                            Some(format!(
                                "role {role:?}: no spectral frames were measured for track {:?}",
                                track.name
                            )),
                        ),
                        Some(value) if value < SECTION_SILENCE_DBFS => {
                            ("low", Some(track.name.clone()), Some(round2(value)), None)
                        }
                        Some(value) => ("ok", Some(track.name.clone()), Some(round2(value)), None),
                    },
                    None => {
                        let detail = project
                            .tap_errors
                            .get(&track.name)
                            .cloned()
                            .unwrap_or_else(|| "no track-tap measurement was captured".into());
                        (
                            "missing",
                            Some(track.name.clone()),
                            None,
                            Some(format!("role {role:?}: {detail}")),
                        )
                    }
                },
                Err(error) => ("missing", None, None, Some(error)),
            };
            if let Some(note) = role_note {
                notes.push(note);
            }
            if role_severity == "missing" {
                severity = "missing";
            } else if role_severity == "low" && severity == "ok" {
                severity = "low";
            }
            roles.insert(
                role.clone(),
                json!({
                    "track": track_name,
                    "peak_dbfs": peak,
                    "severity": role_severity
                }),
            );
        }
        let note = (!notes.is_empty()).then(|| notes.join("; "));
        findings.push(finding(
            &format!("section_activity.{}", section.index + 1),
            severity,
            json!({"roles": Value::Object(roles)}),
            json!({
                "min_dbfs": SECTION_SILENCE_DBFS,
                "section": section.name,
                "active": section.active,
                "energy": section.energy
            }),
            &format!(
                "section {} (bars {}-{})",
                section.name, section.first, section.last
            ),
            Value::Null,
            note.as_deref(),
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

    const LEAD_ID: &str = "00000000-0000-4000-8000-000000000001";
    const BASS_ID: &str = "00000000-0000-4000-8000-000000000002";
    const SNARE_ID: &str = "00000000-0000-4000-8000-000000000003";
    const KICK_ID: &str = "00000000-0000-4000-8000-000000000004";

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

    fn single_bar_report() -> Value {
        let mut report = clean_report();
        report["end_sample"] = json!(96000);
        report["frames"] = json!([frame(1000)]);
        report["per_bar"] = json!([interval(1)]);
        report
    }

    fn project_with(report: &Value, extra: &[(&str, &str)]) -> ProjectContext {
        let mut tracks = vec![
            ProjectTrack {
                level: 0.,
                id: LEAD_ID.into(),
                name: "Lead".into(),
            },
            ProjectTrack {
                level: 0.,
                id: BASS_ID.into(),
                name: "Bass".into(),
            },
        ];
        let mut taps = BTreeMap::new();
        taps.insert("Lead".into(), report.clone());
        taps.insert("Bass".into(), report.clone());
        for (name, id) in extra {
            tracks.push(ProjectTrack {
                level: 0.,
                id: (*id).into(),
                name: (*name).into(),
            });
            taps.insert((*name).into(), report.clone());
        }
        use rizz_core::{Document, ProjectId, ProjectMeta, Rgb, Track};
        let mut document = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Critique",
            "2026-12-14T00:00:00Z",
            "0.9.0",
        ));
        for track in &tracks {
            document = document.with_track(Arc::new(Track::new(
                track.id.parse().unwrap(),
                track.name.clone(),
                Rgb::new(1, 2, 3),
            )));
        }
        ProjectContext {
            document: Arc::new(document),
            tracks,
            taps,
            tap_errors: BTreeMap::new(),
        }
    }

    fn base_project(report: &Value) -> ProjectContext {
        project_with(report, &[])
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
        let project = base_project(&report);

        let output = evaluate(&report, &pack, &project).unwrap();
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
        let sub_note = by_id(&output, "sub_mono")["note"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(sub_note.contains("approximated"), "{sub_note}");
        assert_eq!(
            by_id(&output, "tilt_db_per_octave")["fix"]["actions"][0],
            json!({
                "op": "insert", "track": null, "type": "builtin.equalizer",
                "params": {"band8_gain_db": 2.0}
            })
        );
        let route = &by_id(&output, "sidechain_dip_db")["fix"]["actions"][0];
        assert_eq!(route["op"], "route");
        assert_eq!(route["track"], BASS_ID);
        assert_eq!(route["duck_from"], LEAD_ID);
        assert_eq!(route["duck_db"], 5.0);
        assert_eq!(
            by_id(&output, "section_activity.1")["measured"],
            json!({"roles": {"lead": {"track": "Lead", "peak_dbfs": -20.0, "severity": "ok"}}})
        );
        assert_eq!(
            by_id(&output, "section_activity.2")["measured"],
            json!({"roles": {
                "lead": {"track": "Lead", "peak_dbfs": -20.0, "severity": "ok"},
                "bass": {"track": "Bass", "peak_dbfs": -20.0, "severity": "ok"}
            }})
        );
        assert_eq!(
            by_id(&output, "section_activity.1")["target"]["energy"],
            0.4
        );
        assert_eq!(
            by_id(&output, "section_activity.2")["target"]["energy"],
            0.9
        );
        for item in &list {
            if item["id"] != "sub_mono" {
                assert!(item.get("note").is_none(), "unexpected note: {item}");
            }
        }
    }

    #[test]
    fn critique_clean_project_has_no_missing_or_high_findings() {
        let report = clean_report();
        let output = evaluate(&report, &minimal_pack(), &base_project(&report)).unwrap();
        let list = findings(&output);
        assert!(!list.is_empty());
        for item in &list {
            let severity = item["severity"].as_str().unwrap();
            assert!(
                severity == "ok" || severity == "low",
                "unexpected clean finding {item}"
            );
            assert!(severity != "missing" && severity != "high");
        }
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
        let missing_project = base_project(&missing);
        let output = evaluate(&missing, &pack, &missing_project).unwrap();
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
        let zero_project = base_project(&zero);
        let output = evaluate(&zero, &pack, &zero_project).unwrap();
        let item = by_id(&output, "sidechain_dip_db");
        assert_eq!(item["severity"], "low");
        assert_eq!(item["measured"], 0.0);
        assert_eq!(item["fix"]["actions"][0]["op"], "route");
        assert_eq!(item["fix"]["actions"][0]["track"], BASS_ID);
        assert_eq!(item["fix"]["actions"][0]["duck_from"], LEAD_ID);
        assert_eq!(item["fix"]["actions"][0]["duck_db"], 5.0);
    }
    #[test]
    fn critique_leaves_wobble_depth_and_rate_to_the_author() {
        let mut pack = minimal_pack();
        pack["meta"]["tags"] = json!(["wobble", "study"]);
        let report = clean_report();
        let project = base_project(&report);
        let output = evaluate(&report, &pack, &project).unwrap();
        let item = by_id(&output, "wobble");
        assert_eq!(item["severity"], "missing");
        assert_eq!(item["where"], "Bass");
        assert_eq!(
            item["measured"],
            json!({
                "bars_checked": 2, "bars_with_modulation": 0,
                "ratio": 0.0, "max_depth_db": 0.0
            })
        );
        assert_eq!(item["target"]["band"], "wobble_dbfs");
        assert!(item["fix"].is_null());
        let note = item["note"].as_str().unwrap();
        assert!(
            note.contains("'wobble'") && note.contains("adds a source"),
            "{note}"
        );
        for finding in findings(&output) {
            if let Some(actions) = finding["fix"]["actions"].as_array() {
                assert!(actions.iter().all(|a| a["op"] != "wobble"));
            }
        }
    }

    #[test]
    fn critique_wobble_is_not_reported_on_a_range_without_bass_sections() {
        let mut pack = minimal_pack();
        pack["meta"]["tags"] = json!(["wobble", "study"]);
        let report = single_bar_report();
        let project = base_project(&report);
        let output = evaluate(&report, &pack, &project).unwrap();
        assert!(findings(&output).iter().all(|f| f["id"] != "wobble"));
    }

    #[test]
    fn critique_wobble_uses_only_the_wobble_band_interval() {
        let mut pack = minimal_pack();
        pack["meta"]["tags"] = json!(["wobble", "study"]);
        let mut report = clean_report();
        for index in 2..4 {
            report["per_bar"][index]["wobble"] = json!({
                "division": "none", "rate_hz": null, "confidence_ratio": 0.0,
                "depth_db": 0.0, "peak_to_trough_db": 0.0
            });
            report["per_bar"][index]["journey"] = json!({
                "division": "1/4", "rate_hz": 2.0, "confidence_ratio": 0.9,
                "depth_db": 12.0, "peak_to_trough_db": 15.0
            });
        }
        let project = base_project(&report);
        let output = evaluate(&report, &pack, &project).unwrap();
        let item = by_id(&output, "wobble");
        assert_eq!(item["severity"], "missing");
        assert_eq!(item["measured"]["bars_with_modulation"], 0);
        assert_eq!(item["measured"]["max_depth_db"], 0.0);
    }

    #[test]
    fn wobble_follows_the_bass_tap_even_when_the_master_disagrees() {
        let mut pack = minimal_pack();
        pack["meta"]["tags"] = json!(["wobble"]);
        let steady = clean_report();
        let mut moving = steady.clone();
        for bar in moving["per_bar"].as_array_mut().unwrap() {
            bar["wobble"] = json!({"division":"1/8T", "rate_hz":7., "depth_db":16.});
        }
        for (master, bass, active) in [(&moving, &steady, 0), (&steady, &moving, 2)] {
            let mut project = base_project(master);
            project.taps.insert("Bass".into(), bass.clone());
            let output = evaluate(master, &pack, &project).unwrap();
            let measured = by_id(&output, "wobble");
            assert_eq!(measured["measured"]["bars_with_modulation"], active);
        }
        let mut unavailable = base_project(&moving);
        unavailable.taps.remove("Bass");
        unavailable
            .tap_errors
            .insert("Bass".into(), "no processing tap".into());
        let output = evaluate(&moving, &pack, &unavailable).unwrap();
        let item = by_id(&output, "wobble");
        assert!(item["measured"].is_null());
        assert!(item["note"].as_str().unwrap().contains("no processing tap"));
    }

    #[test]
    fn duck_recommendations_follow_existing_amount_and_reject_feedback() {
        let mut pack = minimal_pack();
        pack["mix"]["ducks"] = json!([{"track":"bass","duck_from":"kick","duck_db":2}]);
        let mut project = project_with(&clean_report(), &[("Kick", KICK_ID)]);
        let prepare = |track: &str, from: &str, amount: f32| {
            let doc = project_with(&clean_report(), &[("Kick", KICK_ID)]).document;
            let mut tracks = doc.tracks().to_vec();
            let t = tracks
                .iter_mut()
                .find(|t| t.id().to_string() == track)
                .unwrap();
            let mut patch = rizz_engine::mix::v2::Patch::read(t).unwrap();
            patch.duck_from = Some(from.parse().unwrap());
            patch.duck.amount_db = amount;
            *t = Arc::new(patch.apply(t).unwrap());
            Arc::new((*doc).clone().with_tracks(tracks))
        };
        project.document = prepare(BASS_ID, KICK_ID, 12.);
        let edit = sidechain_fix(&pack, &project, "low", 3., 6., 1.).unwrap();
        assert_eq!(edit["actions"][0]["duck_db"], 14.0);
        project.document = prepare(BASS_ID, KICK_ID, 24.);
        assert!(sidechain_fix(&pack, &project, "low", 3., 6., 1.).is_none());
        project.document = prepare(BASS_ID, LEAD_ID, 3.);
        assert!(sidechain_fix(&pack, &project, "low", 3., 6., 1.).is_none());
        project.document = prepare(KICK_ID, BASS_ID, 3.);
        assert!(sidechain_fix(&pack, &project, "low", 3., 6., 1.).is_none());
    }

    #[test]
    fn critique_agent_hint_and_ducks_resolve_concrete_track_selectors() {
        let mut pack = minimal_pack();
        pack["agent"] = json!([{
            "request": "Make the mix quieter",
            "actions": [{"op": "mix", "track": "bass", "volume_db": -3}]
        }]);
        let mut report = clean_report();
        report["summary"]["integrated_lufs"] = json!(-10.0);
        let project = base_project(&report);
        let output = evaluate(&report, &pack, &project).unwrap();
        let item = by_id(&output, "integrated_lufs");
        assert_eq!(item["severity"], "high");
        assert_eq!(
            item["fix"],
            json!({
                "version": 1,
                "actions": [{"op": "mix", "track": BASS_ID, "volume_db": -3}]
            })
        );

        pack["agent"][0]["actions"][0]["unknown"] = json!(true);
        assert!(hint_fix(&pack, "integrated_lufs", "high", &project).is_none());
        pack["mix"]["ducks"] = json!([
            {"track": "lead", "duck_from": "bass", "duck_db": 4},
            {"track": "bass", "duck_from": "kick", "duck_db": 2}
        ]);
        pack["mix"]["targets"]["sidechain_dip_db"] = json!([3.0, 6.0]);
        report["summary"]["sidechain_dip_db"] = json!(0.0);
        let project = project_with(&report, &[("Kick", KICK_ID)]);
        let output = evaluate(&report, &pack, &project).unwrap();
        assert_eq!(
            by_id(&output, "sidechain_dip_db")["fix"]["actions"][0],
            json!({
                "op": "route", "track": BASS_ID, "duck_from": KICK_ID, "duck_db": 5.0
            })
        );
    }

    #[test]
    fn critique_sections_require_active_roles_and_guard_absent_roles() {
        let mut pack = minimal_pack();
        pack["mix"]["targets"]["sidechain_dip_db"] = json!([3.0, 6.0]);
        let mut report = clean_report();
        report["summary"]["sidechain_dip_db"] = json!(0.0);
        let project = ProjectContext {
            document: base_project(&report).document,
            tracks: vec![ProjectTrack {
                level: 0.,
                id: BASS_ID.into(),
                name: "Bass".into(),
            }],
            taps: BTreeMap::from([("Bass".into(), report.clone())]),
            tap_errors: BTreeMap::new(),
        };
        let output = evaluate(&report, &pack, &project).unwrap();
        let section = by_id(&output, "section_activity.1");
        assert_eq!(section["severity"], "missing");
        assert!(section["measured"]["roles"]["lead"]["track"].is_null());
        assert!(section["measured"]["roles"]["lead"]["peak_dbfs"].is_null());
        assert!(
            section["note"]
                .as_str()
                .unwrap()
                .contains("no project track matches style role \"lead\"")
        );
        let sidechain = by_id(&output, "sidechain_dip_db");
        assert_eq!(sidechain["severity"], "low");
        assert!(sidechain["fix"].is_null());
        assert!(
            sidechain["note"]
                .as_str()
                .unwrap()
                .contains("no style duck pair resolves")
        );
    }

    #[test]
    fn critique_half_time_uses_snare_active_bars() {
        let mut pack = minimal_pack();
        pack["meta"]["feel"] = json!("half-time");
        pack["sections"] = json!([
            {"name": "Intro", "bars": 1, "energy": 0.3, "active": ["lead"], "variations": [0]},
            {"name": "Drop", "bars": 3, "energy": 0.9, "active": ["lead", "snare"], "variations": [0]}
        ]);
        let mut report = clean_report();
        for index in 0..4 {
            report["per_bar"][index]["snare_on_three"] = json!(index > 0);
        }
        let project = project_with(&report, &[("Snare", SNARE_ID)]);
        let output = evaluate(&report, &pack, &project).unwrap();
        let item = by_id(&output, "half_time_snare");
        assert_eq!(item["severity"], "ok");
        assert_eq!(item["measured"], 1.0);
        assert_eq!(item["target"], 0.9);
    }

    #[test]
    fn critique_standalone_drop_uses_all_active_roles_across_the_requested_span() {
        let parse = |section: &str, range: &str| {
            command(&[
                "test.rizz".into(),
                "--style".into(),
                "dubstep".into(),
                "--section".into(),
                section.into(),
                "--range".into(),
                range.into(),
            ])
        };
        let (_, pack) = parse("drop", "1:32").unwrap();
        let schedule = sections(&pack).unwrap();
        assert_eq!(schedule.len(), 1);
        assert_eq!((schedule[0].first, schedule[0].last), (1, 32));
        assert_eq!(schedule[0].active, ["kick", "snare", "hats", "sub", "bass"]);
        assert!(parse("Breakdown", "1:32").is_err());
        assert!(parse("Drop", "2:32").is_err());
        assert!(parse("Drop", "1:65").is_err());
    }

    #[test]
    fn critique_pack_path_rejects_unsafe_and_unavailable_names() {
        assert!(pack_path("../minimal").is_err());
        assert!(pack_path("minimal/../../minimal").is_err());
        assert!(pack_path("missing-style").is_err());
        assert!(pack_path("bad name").is_err());
        assert_eq!(
            load_pack("minimal").unwrap()["meta"]["name"],
            "Glass Orchard"
        );
        assert!(pack_path("examples/styles/minimal").is_ok());
    }
}
