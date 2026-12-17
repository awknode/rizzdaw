//! G0: compile a pack to a clip scaffold and a bounded v1 edit recipe.
//! No publication or plugin access here. See examples/styles/generate.py.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use rizzdaw_cli::chains::Chain;
use serde_json::{Value, json};

mod instrument;
mod song;
pub(crate) use song::{Arrangement, arrange, bundled_pack, section};

const SCHEMA: &str = include_str!("../../../docs/schema/style.schema.json");
const LIMIT: u64 = 256 * 1024;
type Result<T> = std::result::Result<T, String>;

pub(crate) fn run(args: &[OsString]) -> u8 {
    if let [id, flag, ..] = args
        && flag == "--out"
        && id.to_str().is_some_and(|s| !s.starts_with('-'))
    {
        let mut song = vec![OsString::from("--style")];
        song.extend_from_slice(args);
        return crate::new_song::run(&song);
    }
    let (code, response) = match command(args) {
        Ok(output) => (crate::EXIT_OK, output),
        Err(error) => (
            crate::EXIT_USAGE,
            json!({"version":1,"ok":false,"error":{"code":"invalid_style","message":error}}),
        ),
    };
    if writeln!(std::io::stdout().lock(), "{response}").is_err() {
        return crate::EXIT_IO_ERROR;
    }
    code
}

fn command(args: &[OsString]) -> Result<Value> {
    if matches!(args,[cmd] if cmd=="list") {
        return song::list();
    }
    let (dir, seed, check) = match args {
        [flag, dir] if flag == "--check" => (dir, 0, true),
        [flag, dir, opt, seed] if flag == "--generate" && opt == "--seed" => (
            dir,
            seed.to_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or("expected unsigned seed")?,
            false,
        ),
        _ => return Err("style --check DIR | style --generate DIR --seed N".into()),
    };
    let dir = Path::new(dir);
    let mut bytes = Vec::new();
    File::open(dir.join("style.json"))
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("style.json: {e}"))?;
    if bytes.len() as u64 > LIMIT {
        return Err("style.json exceeds 256 KiB".into());
    }
    let pack = parse(&bytes)?;
    let plan = generate(&pack, seed)?;
    for t in array(&pack["tracks"]) {
        if let Some(file) = t["source"]["sample"].as_str() {
            let meta = dir
                .join(file)
                .symlink_metadata()
                .map_err(|e| format!("sample {file}: {e}"))?;
            if !meta.is_file() || meta.len() > 16 << 20 {
                return Err(format!("sample {file}: expected regular WAV up to 16 MiB"));
            }
            let wav = hound::WavReader::open(dir.join(file))
                .map_err(|e| format!("sample {file}: {e}"))?;
            if !(1..=2).contains(&wav.spec().channels)
                || !(8000..=192000).contains(&wav.spec().sample_rate)
                || wav.duration() == 0
            {
                return Err(format!("sample {file}: unsupported format or empty"));
            }
        }
    }
    if check {
        Ok(json!({"version":1,"ok":true,"name":pack["meta"]["name"],"bars":plan["bars"]}))
    } else {
        Ok(plan)
    }
}

// In valid JSON each object member has one unquoted colon. Compare counts
// before and after decoding to catch duplicate (even escaped) member names,
// which Value would otherwise silently collapse at any nesting depth.
fn parse(bytes: &[u8]) -> Result<Value> {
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

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}

// Only the closed vocabulary used by our embedded schema. Patterned tokens
// are checked separately below; never accept a caller-supplied schema.
fn shape(root: &Value, s: &Value, v: &Value, path: &str) -> Result<()> {
    if let Some(reference) = s["$ref"].as_str() {
        let def = reference
            .strip_prefix('#')
            .and_then(|p| root.pointer(p))
            .ok_or_else(|| format!("{path}: unresolved schema reference {reference}"))?;
        shape(root, def, v, path)?;
    }
    if let Some(branches) = s["oneOf"].as_array() {
        let mut reasons = Vec::new();
        for b in branches {
            if let Err(e) = shape(root, b, v, path) {
                reasons.push(e);
            }
        }
        if reasons.len() + 1 != branches.len() {
            return Err(format!(
                "{path}: expected one alternative: {}",
                reasons.join("; ")
            ));
        }
    }
    if s.get("const").is_some_and(|c| v != c)
        || s["enum"].as_array().is_some_and(|a| !a.contains(v))
    {
        return Err(format!("{path}: invalid choice"));
    }
    let bounds = |n: f64, lo: &str, hi: &str| {
        s[lo].as_f64().is_none_or(|a| n >= a) && s[hi].as_f64().is_none_or(|b| n <= b)
    };
    let valid = match text(&s["type"]) {
        "" => true,
        "object" if v.is_object() => {
            for key in array(&s["required"]) {
                if v.get(text(key)).is_none() {
                    return Err(format!("{path}.{}: required", text(key)));
                }
            }
            for (key, x) in v.as_object().into_iter().flatten() {
                let child = s["properties"]
                    .get(key)
                    .unwrap_or(&s["additionalProperties"]);
                if child == false {
                    if s["properties"].get(key).is_some() {
                        return Err(format!("{path}.{key}: unavailable in this version"));
                    }
                    return Err(format!("{path}.{key}: unknown field"));
                }
                if child.is_object() {
                    shape(root, child, x, &format!("{path}.{key}"))?;
                }
            }
            true
        }
        "array" if v.is_array() => {
            let items = array(v);
            if !bounds(items.len() as f64, "minItems", "maxItems") {
                return Err(format!("{path}: invalid item count"));
            }
            for (i, x) in items.iter().enumerate() {
                if s["uniqueItems"] == true && items[..i].contains(x) {
                    return Err(format!("{path}[{i}]: duplicate"));
                }
                shape(root, &s["items"], x, &format!("{path}[{i}]"))?;
            }
            true
        }
        "string" => v.as_str().is_some_and(|t| {
            !t.trim().is_empty()
                && !t.chars().any(char::is_control)
                && bounds(t.chars().count() as f64, "minLength", "maxLength")
        }),
        "number" | "integer" => {
            v.is_number()
                && (s["type"] != "integer" || v.is_u64())
                && bounds(number(v), "minimum", "maximum")
        }
        "boolean" => v.is_boolean(),
        _ => false,
    };
    if !valid {
        return Err(format!(
            "{path}: expected {} within schema bounds",
            s["type"]
        ));
    }
    Ok(())
}

fn metadata(pack: &Value) -> Result<u32> {
    let m = &pack["meta"];
    let b = &m["bpm"];
    if !(number(&b["min"])..=number(&b["max"])).contains(&number(&b["default"])) {
        return Err("meta.bpm: expected min <= default <= max".into());
    }
    for k in array(&m["keys"]) {
        let k = text(k).strip_suffix('m').unwrap_or(text(k));
        if !matches!(k.as_bytes(), [b'A'..=b'G'] | [b'A'..=b'G', b'b' | b'#']) {
            return Err("meta.keys: expected e.g. Fm or Ab".into());
        }
    }
    for name in ["integrated_lufs", "tilt_db_per_octave", "sidechain_dip_db"] {
        let range = &pack["mix"]["targets"][name];
        if number(&range[0]) > number(&range[1]) {
            return Err(format!("mix.targets.{name}: reversed range"));
        }
    }
    match text(&m["feel"]) {
        "straight" | "half-time" | "double-time" => Ok(0),
        feel => feel
            .strip_prefix("swing:")
            .filter(|s| s.len() == 2)
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|x| (50..=80).contains(x))
            .map(|x| 2 * (x - 50))
            .ok_or("meta.feel: expected straight, half-time, double-time or swing:50..80".into()),
    }
}

fn insert(chain: &Value, track: Option<&str>, actions: &mut Vec<Value>) -> Result<()> {
    let chain = if let Some(name) = chain.as_str() {
        Chain::factory(name)?
    } else {
        if array(chain).is_empty() {
            return Ok(());
        }
        serde_json::from_value(json!({"version":1,"stages":chain})).map_err(|e| e.to_string())?
    };
    actions.extend_from_slice(array(&chain.recipe(track)?["actions"]));
    Ok(())
}

fn routing(pack: &Value, roles: &BTreeSet<&str>, actions: &mut Vec<Value>) -> Result<()> {
    let mix = &pack["mix"];
    let mut buses = BTreeMap::new();
    for b in array(&mix["buses"]) {
        let name = text(&b["name"]);
        if roles.contains(name)
            || name.parse::<rizz_core::TrackId>().is_ok()
            || buses.insert(name, text(&b["role"])).is_some()
        {
            return Err(format!("mix.buses: invalid or duplicate name {name}"));
        }
        actions.push(json!({"op":"bus","name":name,"role":b["role"]}));
    }
    let mut outputs = BTreeMap::new();
    for t in array(&pack["tracks"]) {
        let role = text(&t["role"]);
        let m = &t["mix"];
        actions.push(json!({"op":"mix","track":role,"volume_db":m["gain_db"],"pan":m["pan"]}));
        if let Some(bus) = m["bus"].as_str() {
            if buses.get(bus) != Some(&"group") {
                return Err(format!("{role}.mix.bus: expected group bus"));
            }
            outputs.insert(role, bus);
            actions.push(json!({"op":"route","track":role,"output":bus}));
        }
        insert(&t["chain"], Some(role), actions).map_err(|e| format!("{role}.chain: {e}"))?;
    }
    // Group inserts process the sum once, after the individual feed chains.
    for bus in array(&mix["buses"]) {
        if let Some(chain) = bus.get("chain") {
            let name = text(&bus["name"]);
            insert(chain, Some(name), actions).map_err(|e| format!("{name}.chain: {e}"))?;
        }
    }
    let mut ducks = BTreeMap::new();
    for field in ["sends", "ducks"] {
        let mut seen = BTreeSet::new();
        for entry in array(&mix[field]) {
            let role = text(&entry["track"]);
            if !roles.contains(role) || !seen.insert(role) {
                return Err(format!("mix.{field}: unknown or duplicate track {role}"));
            }
            if field == "ducks" {
                let from = text(&entry["duck_from"]);
                if !roles.contains(from) {
                    return Err(format!("mix.ducks: unknown source {from}"));
                }
                ducks.insert(role, from);
                let mut current = from;
                while let Some(&next) = ducks.get(current) {
                    if current == role {
                        return Err("mix.ducks: cycle".into());
                    }
                    current = next;
                }
            } else {
                let bus = text(&entry["send"]);
                if !buses.contains_key(bus) || outputs.get(role) == Some(&bus) {
                    return Err(format!("mix.sends: expected distinct bus for {role}"));
                }
            }
            let mut op = entry.clone();
            op["op"] = json!("route");
            actions.push(op);
        }
    }
    insert(&mix["master"], None, actions).map_err(|e| format!("mix.master: {e}"))
}

fn roll(mut rack: rizz_engine::rack::Rack) -> Result<Vec<Value>> {
    if rack.length != 64 {
        return Err("snare_roll requires a four-bar rack".into());
    }
    let mut halves = crate::rack::apply_build(&mut rack, 8)?;
    // Leave three silent sixteenths after the last double stroke.
    let last = halves.last_mut().ok_or("missing build ending")?;
    let snare = last
        .pads
        .iter_mut()
        .find(|p| p.sound == "snare")
        .ok_or("missing build snare")?;
    snare.page_mut(3)[13..].fill(0);
    snare.expression[3].ratchets[13..].fill(1);
    last.validate()?;
    Ok(halves.into_iter().map(|r| json!(r)).collect())
}

pub(crate) fn generate(pack: &Value, seed: u64) -> Result<Value> {
    let schema: Value = serde_json::from_str(SCHEMA).map_err(|e| e.to_string())?;
    shape(&schema, &schema, pack, "style")?;
    let swing = metadata(pack)?;
    let tracks = array(&pack["tracks"]);
    let mut roles = BTreeSet::new();
    let mut rolls = BTreeMap::new();
    let mut actions = Vec::new();
    for t in tracks {
        let role = text(&t["role"]);
        if !roles.insert(role) {
            return Err(format!("tracks: duplicate role {role}"));
        }
        let source = &t["source"];
        if t["build"] == "cutoff_rise" && source.get("forge").is_none() {
            return Err(format!("{role}: cutoff_rise requires Forge"));
        }
        if let Some(file) = source["sample"].as_str()
            && !file.strip_suffix(".wav").is_some_and(|s| {
                (1..=64).contains(&s.len())
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
        {
            return Err(format!("{role}.source.sample: expected bare WAV name"));
        }
        if let Some(rack) = source.get("rack") {
            let drum: rizz_engine::rack::Rack = serde_json::from_value(rack.clone())
                .map_err(|e| format!("{role}.source.rack: {e}"))?;
            drum.validate()
                .map_err(|e| format!("{role}.source.rack: {e}"))?;
            if drum.pads.iter().any(|p| p.sound.starts_with("slice:")) {
                return Err(format!("{role}.source.rack: slice pads require a sample"));
            }
            if t["build"] == "snare_roll" {
                let halves = roll(drum)?;
                actions.push(json!({"op":"rack","rack":halves[0]}));
                rolls.insert(role, halves);
            } else {
                actions.push(json!({"op":"rack","rack":rack}));
            }
        } else if t["build"] == "snare_roll" {
            return Err(format!("{role}: snare_roll requires a rack"));
        }
    }
    for hint in array(&pack["agent"]) {
        for a in array(&hint["actions"]) {
            if !roles.contains(text(&a["track"])) {
                return Err("agent.actions: unknown role".into());
            }
        }
    }
    let mut bars = 0u64;
    let mut rises: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut clips = Vec::new();
    let mut used = BTreeSet::new();
    for (index, section) in array(&pack["sections"]).iter().enumerate() {
        let count = section["bars"].as_u64().ok_or("missing bars")?;
        let variations = array(&section["variations"]);
        let choice = seed.wrapping_add(index as u64) % variations.len() as u64;
        let rotation = number(&variations[choice as usize]) as usize;
        for active in array(&section["active"]) {
            let role = text(active);
            let t = tracks
                .iter()
                .find(|t| t["role"] == role)
                .ok_or_else(|| format!("sections[{index}].active: unknown role {role}"))?;
            used.insert(role);
            if t.get("build").is_some() && count != 8 {
                return Err(format!("{role}: build requires eight bars"));
            }
            if t["build"] == "cutoff_rise" {
                rises
                    .entry(role)
                    .or_default()
                    .push(((bars * 3840) as i64, ((bars + count) * 3840) as i64));
            }
            let name = format!("Part {}", index + 1);
            let mut clip =
                json!({"track":role,"name":name,"start_ticks":bars*3840,"length_ticks":count*3840});
            if let Some(mut spec) = t["source"].get("compose").cloned() {
                let degrees = spec["progression"]
                    .as_array_mut()
                    .ok_or("missing progression")?;
                let shift = rotation % degrees.len();
                degrees.rotate_left(shift);
                spec["bars"] = json!(count);
                spec["swing"] = json!(swing);
                clip["midi"] = rizz_engine::compose::generate(&spec)
                    .map_err(|e| format!("{role}.source.compose: {e}"))?;
                actions.push(json!({"op":"compose","track":role,"clip":name,"spec":spec}));
            }
            let stride = if clip.get("midi").is_some() {
                let frames =
                    count as f64 * 4. * 60. * 48000. / number(&pack["meta"]["bpm"]["default"]);
                if frames > 2_000_000. {
                    return Err(format!(
                        "sections[{index}]: split MIDI section for WAV import"
                    ));
                }
                count
            } else {
                t["source"]["rack"]["length"].as_u64().unwrap_or(16) / 16
            };
            for offset in (0..count).step_by(stride as usize) {
                let mut item = clip.clone();
                if let Some(halves) = rolls.get(role) {
                    item["rack"] = halves[(offset / stride) as usize].clone();
                }
                if offset != 0 {
                    item["name"] = json!(format!("{name} +{offset}"));
                }
                item["start_ticks"] = json!((bars + offset) * 3840);
                item["length_ticks"] = json!(stride.min(count - offset) * 3840);
                actions.push(json!({"op":"clip","track":role,"clip":item["name"],"gain_db":(number(&section["energy"])-1.)*6.}));
                clips.push(item);
                if actions.len() > 128 {
                    return Err("recipe exceeds 128 actions".into());
                }
            }
        }
        bars += count;
    }
    if roles != used {
        return Err("sections.active: every track must play at least once".into());
    }
    routing(pack, &roles, &mut actions)?;
    // Complete all source clip edits before the instrument takes ownership.
    for track in tracks {
        instrument::actions(track, &mut actions)?;
        let role = text(&track["role"]);
        if let Some(spans) = rises.remove(role) {
            actions.push(instrument::rise(role, spans.into_iter())?);
        }
    }
    let recipe = json!({"version":1,"actions":actions});
    if actions.len() > 128 || recipe.to_string().len() > 1 << 20 {
        return Err("recipe exceeds 128 actions or 1 MiB".into());
    }
    Ok(
        json!({"version":1,"ok":true,"seed":seed,"bars":bars,"pack":pack,"clips":clips,"recipe":recipe}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Value {
        parse(include_bytes!(
            "../../../examples/styles/minimal/style.json"
        ))
        .unwrap()
    }

    #[test]
    fn group_chain_is_explicit_and_independent_of_feed_count_and_names() {
        let mut pack = example();
        let previous = generate(&pack, 7).unwrap();
        pack["mix"]["buses"][0]["chain"] = json!([]);
        assert_eq!(generate(&pack, 7).unwrap()["recipe"], previous["recipe"]);
        let bus = &mut pack["mix"]["buses"][0];
        bus["name"] = json!("Keyboard sum");
        let chain = json!([
            {"type":"builtin.crush", "enabled":true, "params":{"bits":9}},
            {"type":"builtin.saturation", "enabled":true, "params":{"drive_db":6}}
        ]);
        bus["chain"] = chain.clone();
        for i in [0, 1] {
            pack["tracks"][i]["mix"]["bus"] = json!("Keyboard sum");
        }
        for target in ["Keyboard sum", "lead"] {
            let plan = generate(&pack, 7).unwrap();
            let stages: Vec<_> = array(&plan["recipe"]["actions"])
                .iter()
                .filter(|a| a["op"] == "insert" && !a["track"].is_null())
                .map(|a| (text(&a["track"]), text(&a["type"])))
                .collect();
            assert_eq!(
                stages,
                [(target, "builtin.crush"), (target, "builtin.saturation")]
            );
            pack["mix"]["buses"][0]
                .as_object_mut()
                .unwrap()
                .remove("chain");
            pack["tracks"][0]["chain"] = chain.clone();
        }
        pack["mix"]["buses"][0]["chain"] = json!("Unknown chain");
        assert!(
            generate(&pack, 7)
                .unwrap_err()
                .contains("Keyboard sum.chain")
        );
        pack["mix"]["buses"][0]["chain"] = json!("Close up");
        let plan = generate(&pack, 7).unwrap();
        assert!(
            array(&plan["recipe"]["actions"])
                .iter()
                .any(|a| a["op"] == "insert" && a["track"] == "Keyboard sum")
        );
        pack["mix"]["buses"][0]["chain"] =
            json!([{"type":"builtin.crush","enabled":true,"params":{"bits":-100}}]);
        assert!(generate(&pack, 7).is_err());
        pack["mix"]["buses"][0]["chain"] = chain;
        for i in [0, 1] {
            pack["tracks"][i]["mix"]
                .as_object_mut()
                .unwrap()
                .remove("bus");
        }
        for role in ["room", "echo"] {
            pack["mix"]["buses"][0]["role"] = json!(role);
            assert!(generate(&pack, 7).is_err());
        }
    }

    #[test]
    fn build_generators_require_matching_sources_and_eight_bar_sections() {
        let mut pack = example();
        for build in ["snare_roll", "cutoff_rise", "unknown"] {
            pack["tracks"][0]["build"] = json!(build);
            assert!(generate(&pack, 0).is_err());
        }
        let mut pack = parse(include_bytes!(
            "../../../examples/styles/dubstep/style.json"
        ))
        .unwrap();
        pack["sections"][1]["bars"] = json!(4);
        assert!(
            generate(&pack, 0)
                .unwrap_err()
                .contains("build requires eight bars")
        );
    }

    #[test]
    fn g0_seeded_edits_have_exact_bar_offsets_and_shared_harmony() {
        let pack = example();
        let plan = generate(&pack, 7).unwrap();
        assert_eq!(plan, generate(&pack, 7).unwrap());
        assert_ne!(plan["recipe"], generate(&pack, 8).unwrap()["recipe"]);
        assert_eq!(plan["bars"], 4);
        assert_eq!(plan["clips"][2]["start_ticks"], 7680);
        let ops = array(&plan["recipe"]["actions"]);
        for i in [2, 4] {
            assert_eq!(ops[i]["spec"]["progression"], json!([6, 4, 1, 3]));
            assert_eq!(ops[i]["spec"]["swing"], 12);
        }
        assert!(ops.iter().any(|a| a["op"] == "route" && a["duck_db"] == 2));
        assert!(
            ops.iter()
                .any(|a| a["op"] == "insert" && a["track"].is_null())
        );
    }

    #[test]
    fn g0_rejects_bad_packs_before_any_edits() {
        assert!(parse(br#"{"x":[{"a":1,"\u0061":2}]}"#).is_err());
        for (path, bad) in [
            ("/version", json!(2)),
            ("/meta/feel", json!("swing:90")),
            ("/meta/keys", json!(["Hm"])),
            ("/meta/bpm/default", json!(121)),
            ("/tracks/0/role", json!("bass")),
            ("/tracks/0/source", json!({"sample":"../old.wav"})),
            ("/tracks/0/mix/bus", json!("Missing")),
            ("/tracks/0/chain", json!("Unknown chain")),
            ("/tracks/0/source/compose/tone", json!("Unknown tone")),
            ("/sections/0/variations", json!([])),
            ("/sections/0/active", json!(["kick"])),
            ("/sections/0/energy", json!(1.01)),
            ("/sections/0/bars", json!(17)),
            ("/mix/ducks/0/duck_from", json!("bass")),
            ("/mix/targets/integrated_lufs", json!([-8, -12])),
            ("/mix/master/0/params", json!({"unknown":1})),
            ("/agent/0/actions/0/op", json!("audio")),
        ] {
            let mut pack = example();
            *pack.pointer_mut(path).unwrap() = bad;
            assert!(generate(&pack, 0).is_err(), "{path}");
        }
        let mut pack = example();
        pack["mix"]["ducks"][0]["extra"] = json!(1);
        assert!(generate(&pack, 0).is_err());
    }
}
