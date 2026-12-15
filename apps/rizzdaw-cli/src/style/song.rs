//! G6. A recipe can select a compiled-in data pack, never a filesystem path.
//! Reuse the G0 validation and placement plan; `agent` hints are never run.
use super::{Chain, Result, Value, array, generate, json, number, parse, text};
use rizz_core::{
    Clip, ClipId, Db, DeviceId, Document, MediaId, NativeInstrumentSlot, Passthrough, Rgb,
    TempoBpm, Ticks, Track, TrackId, edit::DeviceTarget, time::TICKS_PER_BAR,
};
use rizz_engine::mix::{Patch, Role, validate_graph};
use std::{collections::BTreeMap, sync::Arc};

const BANK: &[(&str, &[u8])] = &[
    (
        "minimal",
        include_bytes!("../../../../examples/styles/minimal/style.json"),
    ),
    (
        "dubstep",
        include_bytes!("../../../../examples/styles/dubstep/style.json"),
    ),
    (
        "house",
        include_bytes!("../../../../examples/styles/house/style.json"),
    ),
    (
        "techno",
        include_bytes!("../../../../examples/styles/techno/style.json"),
    ),
    (
        "ukg",
        include_bytes!("../../../../examples/styles/ukg/style.json"),
    ),
];

/// Exact compiled-in IDs only. Workshop requests never resolve a pack path.
pub(crate) fn bundled_pack(id: &str) -> Result<Value> {
    let (_, bytes) = BANK
        .iter()
        .find(|(name, _)| *name == id)
        .ok_or("unavailable style; see style list")?;
    parse(bytes)
}

fn load(id: &str, seed: u64) -> Result<Value> {
    let pack = bundled_pack(id)?;
    generate(&pack, seed)
}

pub(super) fn list() -> Result<Value> {
    let mut styles = vec![];
    for (id, _) in BANK {
        let plan = load(id, 0)?;
        let meta = &plan["pack"]["meta"];
        styles.push(json!({"id":id,"name":meta["name"],"bpm":meta["bpm"],"keys":meta["keys"]}));
    }
    Ok(json!({"ok":true,"version":1,"styles":styles}))
}

fn message(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn chain(doc: Document, stages: &Value, target: DeviceTarget) -> Result<Document> {
    let chain = if let Some(name) = stages.as_str() {
        Chain::factory(name)?
    } else {
        if array(stages).is_empty() {
            return Ok(doc);
        }
        serde_json::from_value(json!({"version":1,"stages":stages})).map_err(message)?
    };
    let mut out = Arc::new(doc);
    for cmd in chain.append(target, 0)? {
        out = rizz_core::edit::apply(&out, &cmd).map_err(message)?;
    }
    Ok(Arc::unwrap_or_clone(out))
}

fn pitch(key: &str) -> i64 {
    let n = match key.as_bytes()[0] {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        _ => 11,
    };
    n + match key.as_bytes().get(1) {
        Some(b'#') => 1,
        Some(b'b') => -1,
        _ => 0,
    }
}

/// A section edit is pure, like `compose`: use the rate and backing of an
/// existing live synth clip. Never open project paths or manufacture media.
fn backing(doc: &Document, role: &str) -> Result<MediaId> {
    let find = |t: &Arc<Track>| {
        t.clips().iter().find_map(|c| {
            let data: Value = serde_json::from_str(c.passthrough().as_json()?).ok()?;
            let pattern = &data["org.rizzdaw.pattern"];
            (pattern["instrument"] == "synth"
                && pattern["version"] == 1
                && doc.media().contains_key(&c.media()))
            .then_some(c.media())
        })
    };
    doc.tracks()
        .iter()
        .filter(|t| t.name().eq_ignore_ascii_case(role))
        .find_map(find)
        .or_else(|| doc.tracks().iter().find_map(find))
        .ok_or_else(|| "style sections need a project with editable synth media".into())
}

/// Bind native slots only when their compatibility media is ready. The
/// worker keeps the original clips until each conversion has succeeded.
pub(crate) struct Arrangement {
    pub doc: Document,
    pub instruments: Vec<(TrackId, NativeInstrumentSlot)>,
}

pub(crate) fn section(doc: &Document, a: &Value) -> Result<Arrangement> {
    if a["section"].as_str().is_none_or(str::is_empty) {
        return Err("expected section name".into());
    }
    arrange(doc.clone(), a)
}

pub(crate) fn arrange(doc: Document, a: &Value) -> Result<Arrangement> {
    let seed = a["seed"].as_u64().unwrap_or(0);
    let plan = load(text(&a["style"]), seed)?;
    arrange_plan(doc, a, &plan)
}

fn arrange_plan(mut doc: Document, a: &Value, plan: &Value) -> Result<Arrangement> {
    let pack = &plan["pack"];
    let meta = &pack["meta"];
    let requested = a["section"].as_str();
    let offset = a["at_bar"].as_i64().unwrap_or(1) - 1;
    let bars = a["bars"]
        .as_i64()
        .or_else(|| plan["bars"].as_i64())
        .ok_or("invalid bars")?;
    if !(1..=64).contains(&bars) || offset < 0 || offset + bars > 1_000_000_000 / TICKS_PER_BAR {
        return Err("expected 1–64 bars inside project limits".into());
    }
    let key = a.get("key").unwrap_or(&meta["keys"][0]);
    if !array(&meta["keys"]).contains(key) {
        return Err("key is not declared by this style".into());
    }
    let shift = pitch(text(key)) - pitch(text(&meta["keys"][0]));
    if requested.is_none() {
        doc = doc.with_tempo(TempoBpm::new(number(&meta["bpm"]["default"])).map_err(message)?);
    }
    let sections = array(&pack["sections"]);
    let indices: Vec<_> = sections
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            requested
                .is_none_or(|name| text(&s["name"]).eq_ignore_ascii_case(name))
                .then_some(i)
        })
        .collect();
    if indices.is_empty() || requested.is_some() && indices.len() != 1 {
        return Err("unknown or ambiguous section".into());
    }
    // Only the original minimal section reuses an existing synth backing.
    let generated = a["style"] != "minimal";
    // A long drop can exceed the per-recipe print limit. A role subset
    // uses the same seeded plan; it never substitutes a cheaper voice.
    let subset = a.get("roles").map(array);
    if let Some(roles) = subset {
        let active = array(&sections[indices[0]]["active"]);
        if a["style"] != "dubstep"
            || requested.is_none()
            || roles.is_empty()
            || roles.len() > active.len()
            || roles
                .iter()
                .enumerate()
                .any(|(i, role)| !active.contains(role) || roles[..i].contains(role))
        {
            return Err("roles: choose distinct active parts of a dubstep section".into());
        }
    }
    let mut rows: BTreeMap<&str, Vec<Arc<Clip>>> = BTreeMap::new();
    // Share dry prints only across identical rack snapshots and spans.
    let mut drum_media = BTreeMap::new();
    let mut at = 0;
    let mut cues = Vec::new();
    let mut count = 0;
    // Repeat the validated order and truncate the last section at the exact
    // requested bar, preserving G0's variation selection and energy gain.
    for i in indices.into_iter().cycle() {
        if at == bars {
            break;
        }
        let part = &sections[i];
        let len = (bars - at).min(part["bars"].as_i64().ok_or("section length")?);
        if requested.is_none() {
            cues.push(
                json!({"label":text(&part["name"]).chars().take(64).collect::<String>(),
                "color":i%12,"start_ticks":at*TICKS_PER_BAR,"end_ticks":(at+len)*TICKS_PER_BAR}),
            );
        }
        let name = format!("Part {}", i + 1);
        for item in array(&part["active"]) {
            if subset.is_some_and(|roles| !roles.contains(item)) {
                continue;
            }
            let role = text(item);
            let gain =
                Db::new(((number(&part["energy"]) - 1.) * 6.) as f32).ok_or("invalid clip gain")?;
            let source = array(&pack["tracks"])
                .iter()
                .find(|t| t["role"] == role)
                .ok_or("Missing style source")?;
            if let Some(rack) = source["source"].get("rack") {
                let stride = rack["length"]
                    .as_i64()
                    .filter(|n| matches!(*n, 16 | 32 | 64))
                    .ok_or("Invalid rack length")?
                    / 16;
                for start in (0..len).step_by(stride as usize) {
                    count += 1;
                    if count > 128 {
                        return Err("style exceeds 128 clips".into());
                    }
                    let span = stride.min(len - start);
                    let placement = if start == 0 {
                        name.clone()
                    } else {
                        format!("{name} +{start}")
                    };
                    let row = array(&plan["clips"])
                        .iter()
                        .find(|c| c["track"] == role && c["name"] == placement)
                        .ok_or("Missing rack placement")?;
                    let mut data = json!({"org.rizzdaw.rack":row.get("rack").unwrap_or(rack)});
                    data.sort_all_objects();
                    let key = data.to_string();
                    let media = *drum_media
                        .entry((role, span, key.clone()))
                        .or_insert_with(MediaId::new);
                    let clip = Clip::new(
                        ClipId::new(),
                        media,
                        Ticks((offset + at + start) * TICKS_PER_BAR),
                        Ticks(span * TICKS_PER_BAR),
                    )
                    .map_err(message)?
                    .with_name(format!(
                        "{} {}",
                        text(&part["name"]),
                        offset + at + start + 1
                    ))
                    .with_gain_db(gain)
                    .map_err(message)?
                    .with_passthrough(Passthrough::from_json(key));
                    rows.entry(role).or_default().push(Arc::new(clip));
                }
                continue;
            }
            count += 1;
            if count > 128 {
                return Err("style exceeds 128 clips".into());
            }
            let mut spec = array(&plan["recipe"]["actions"])
                .iter()
                .find(|op| op["op"] == "compose" && op["track"] == role && op["clip"] == name)
                .ok_or("style entry points require compose or synthesized rack sources")?["spec"]
                .clone();
            spec["bars"] = json!(len);
            let mut root = spec["root"].as_i64().unwrap_or(60) + shift;
            if root < 24 {
                root += 12;
            } else if root > 84 {
                root -= 12;
            }
            spec["root"] = json!(root);
            let midi = rizz_engine::compose::generate(&spec)?;
            let mut data =
                json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":midi}});
            data.sort_all_objects();
            let media = if requested.is_some() && !generated {
                backing(&doc, role)?
            } else {
                MediaId::new()
            };
            let clip = Clip::new(
                ClipId::new(),
                media,
                Ticks((offset + at) * TICKS_PER_BAR),
                Ticks(len * TICKS_PER_BAR),
            )
            .map_err(message)?
            .with_name(format!("{} {}", text(&part["name"]), offset + at + 1))
            .with_gain_db(gain)
            .map_err(message)?
            .with_passthrough(Passthrough::from_json(data.to_string()));
            rows.entry(role).or_default().push(Arc::new(clip));
        }
        at += len;
    }
    if !cues.is_empty() {
        let mut data: Value =
            serde_json::from_str(doc.passthrough().as_json().unwrap_or("{}")).map_err(message)?;
        data["extensions"]["org.rizzdaw.sections"] = json!({"version":1,"cues":cues});
        data.sort_all_objects();
        doc = doc.with_passthrough(Passthrough::from_json(data.to_string()));
    }
    let mix = &pack["mix"];
    let label = |role: &str| {
        if generated {
            return role.to_owned();
        }
        requested.map_or_else(
            || role.to_owned(),
            |s| format!("{role} · {s} {}", offset + 1),
        )
    };
    let mut ids = BTreeMap::new();
    for role in rows
        .keys()
        .copied()
        .chain(array(&mix["buses"]).iter().map(|b| text(&b["name"])))
    {
        // Never silently qualify a new part while an unqualified routing
        // selector would still address a pre-existing track.
        if doc
            .tracks()
            .iter()
            .any(|t| t.name().eq_ignore_ascii_case(&label(role)))
        {
            return Err(format!("track already exists: {}", label(role)));
        }
        ids.insert(role, TrackId::new());
    }
    if doc.tracks().len() + ids.len() > 256 {
        return Err("style would exceed 256 tracks".into());
    }
    let mut chains = Vec::new();
    for t in array(&pack["tracks"]) {
        let role = text(&t["role"]);
        let Some(clips) = rows.remove(role) else {
            continue;
        };
        let id = ids[role];
        let m = &t["mix"];
        let mut patch = Patch {
            output: ids.get(text(&m["bus"])).copied(),
            ..Default::default()
        };
        if let Some(send) = array(&mix["sends"]).iter().find(|s| s["track"] == role) {
            patch.send = ids.get(text(&send["send"])).copied();
            patch.send_db = number(&send["send_db"]) as f32;
        }
        if let Some(duck) = array(&mix["ducks"]).iter().find(|s| s["track"] == role)
            && let Some(source) = ids.get(text(&duck["duck_from"]))
        {
            patch.duck_from = Some(*source);
            patch.duck_db = number(&duck["duck_db"]) as f32;
        }
        let track = Track::new(id, label(role), Rgb::new(95, 175, 201))
            .with_clips(clips)
            .with_pan(number(&m["pan"]) as f32)
            .map_err(message)?
            .with_volume_db(Db::new(number(&m["gain_db"]) as f32).ok_or("invalid gain")?)
            .map_err(message)?;
        // Section requests may move, repeat or shorten the original builds.
        let track = if t["build"] == "cutoff_rise" {
            let spans = track
                .clips()
                .iter()
                .map(|c| (c.start().get(), c.end().get()));
            let action = super::instrument::rise(role, spans)?;
            crate::agent::style_cutoff(&track, &action)?
        } else {
            track
        };
        doc = doc.with_track(Arc::new(patch.apply(&track)?));
        chains.push((DeviceTarget::Track(id), &t["chain"]));
    }
    for bus in array(&mix["buses"]) {
        let name = text(&bus["name"]);
        let role = match text(&bus["role"]) {
            "echo" => Role::Echo,
            "room" => Role::Room,
            _ => Role::Group,
        };
        let track = Track::new(ids[name], label(name), Rgb::new(189, 141, 217));
        doc = doc.with_track(Arc::new(
            Patch {
                role,
                ..Default::default()
            }
            .apply(&track)?,
        ));
    }
    if requested.is_none() {
        chains.push((DeviceTarget::Master, &mix["master"]));
    }
    for (target, stages) in chains {
        doc = chain(doc, stages, target)?;
    }
    validate_graph(&doc)?;
    let mut instruments = Vec::new();
    for action in array(&plan["recipe"]["actions"]) {
        let Some(&id) = ids.get(text(&action["track"])) else {
            continue;
        };
        match text(&action["op"]) {
            "forge" => instruments.push((
                id,
                NativeInstrumentSlot {
                    id: DeviceId::new(),
                    enabled: true,
                    patch_json: rizzdaw_cli::forge_edit::patch(None, action)?,
                },
            )),
            "modulate" => {
                let mut tracks = doc.tracks().to_vec();
                let owner = tracks
                    .iter_mut()
                    .find(|t| t.id() == id)
                    .ok_or("Missing style instrument")?;
                *owner = Arc::new(crate::agent::style_motion(&doc, owner, action)?);
                doc = doc.with_tracks(tracks);
            }
            _ => (),
        }
    }
    Ok(Arrangement { doc, instruments })
}

#[test]
fn techno_hook_notes_match_scaffold_and_native_clips() {
    use rizz_core::{ProjectId, ProjectMeta};
    let pack = parse(include_bytes!(
        "../../../../examples/styles/techno/style.json"
    ))
    .unwrap();
    for (seed, roots) in [
        (7, [[62, 62, 64, 62], [74, 76, 74, 74], [64, 62, 62, 62]]),
        (8, [[62, 62, 62, 64], [74, 74, 74, 76], [62, 62, 64, 62]]),
    ] {
        let plan = generate(&pack, seed).unwrap();
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Hook",
            "2026-01-01T00:00:00Z",
            env!("CARGO_PKG_VERSION"),
        ));
        let song = arrange_plan(doc, &json!({"style":"techno","seed":seed}), &plan).unwrap();
        let lead = song
            .doc
            .tracks()
            .iter()
            .find(|t| t.name() == "lead")
            .unwrap();
        let scaffold: Vec<_> = array(&plan["clips"])
            .iter()
            .filter(|c| c["track"] == "lead")
            .collect();
        assert_eq!(lead.clips().len(), 3);
        assert_eq!(scaffold.len(), 3);
        for (i, clip) in lead.clips().iter().enumerate() {
            let data: Value = serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
            let midi = &data["org.rizzdaw.pattern"]["midi"];
            assert_eq!(midi, &scaffold[i]["midi"]);
            let notes = array(&midi["notes"]);
            let attacks = [6, 3, 6][i];
            assert_eq!(notes.len(), 4 * attacks);
            assert_eq!(notes[0]["velocity"], [106, 110, 103][i]);
            for (bar, phrase) in notes.chunks_exact(attacks).enumerate() {
                let root = roots[i][bar];
                // D minor: degree II has a diminished fifth and a semitone to III.
                let intervals = if root % 12 == 4 {
                    [0, 3, 6, 3, 1, 0]
                } else {
                    [0, 3, 7, 3, 2, 0]
                };
                for (j, note) in phrase.iter().enumerate() {
                    assert_eq!(note["key"], root + intervals[j]);
                    assert_eq!(
                        note["start"],
                        bar * 3840 + [0, 480, 960, 1920, 2400, 2880][j]
                    );
                    assert_eq!(note["duration"], [432, 432, 864, 432, 432, 864][j]);
                }
            }
        }
    }
}

#[test]
fn mono_sub_last_note_stays_two_octaves_below_mid_bass_in_every_key() {
    use rizz_core::{ProjectId, ProjectMeta};
    for (key, low) in [("Em", 35), ("Fm", 36), ("Gm", 38)] {
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "Drop",
            "2026-01-01T00:00:00Z",
            env!("CARGO_PKG_VERSION"),
        ));
        let song = arrange(doc, &json!({"style":"dubstep", "seed":7, "key":key})).unwrap();
        for (role, root) in [("sub", low), ("bass", low + 24)] {
            let track = song.doc.tracks().iter().find(|t| t.name() == role).unwrap();
            let (_, slot) = song
                .instruments
                .iter()
                .find(|(id, _)| *id == track.id())
                .unwrap();
            let patch: Value = serde_json::from_str(&slot.patch_json).unwrap();
            assert_eq!(patch["set"]["mode"], "mono");
            let mut keys = std::collections::BTreeSet::new();
            for clip in track.clips() {
                let data: Value =
                    serde_json::from_str(clip.passthrough().as_json().unwrap()).unwrap();
                let notes = array(&data["org.rizzdaw.pattern"]["midi"]["notes"]);
                for group in notes.chunk_by(|a, b| a["start"] == b["start"]) {
                    // Simultaneous gates are delivered in lane order; mono
                    // retains the last one, not the chord's compose root.
                    let note = group.last().unwrap()["key"].as_i64().unwrap();
                    keys.insert(note);
                    if role == "sub" {
                        assert!(440. * 2_f64.powf((note - 69) as f64 / 12.) < 100.);
                    }
                }
            }
            assert_eq!(keys, [root, root + 1].into(), "{key} {role}");
        }
    }
}

#[test]
fn moved_build_subset_keeps_distinct_roll_prints_and_resets_each_rise() {
    use rizz_core::{ProjectId, ProjectMeta};
    use rizz_engine::forge_node::lanes::Lanes;
    let doc = Document::new(ProjectMeta::new(
        ProjectId::new(),
        "Build",
        "2026-01-01T00:00:00Z",
        env!("CARGO_PKG_VERSION"),
    ));
    let result = section(
        &doc,
        &json!({"style":"dubstep","section":"Build 2","roles":["perc","fx"],"at_bar":5,"bars":12}),
    )
    .unwrap();
    let tracks = result.doc.tracks();
    assert_eq!(tracks.len(), 2);
    let clips = tracks[0].clips();
    assert_eq!(clips.len(), 3);
    assert_ne!(clips[0].media(), clips[1].media());
    assert_eq!(clips[0].media(), clips[2].media());
    let lanes = Lanes::read(&tracks[1]).unwrap();
    assert_eq!(lanes.lanes[0].target, "forge.filter1.cutoff");
    assert_eq!(
        lanes.lanes[0]
            .points
            .iter()
            .map(|p| (p.tick, p.value))
            .collect::<Vec<_>>(),
        [
            (15360, 160.),
            (46079, 14000.),
            (46080, 160.),
            (61439, 14000.)
        ]
    );
}
