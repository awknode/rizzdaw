//! Studio v1 wire compatibility. Desktop restore requires both editors even
//! when opening just Drums. Mirror its guards without instantiating a sampler
//! (which would start a decode worker for a File source).

use serde_json::{Value, json};

// MidiStudio::default().save() and Sampler::default().save() in apps/rizzdaw.
pub(super) fn defaults() -> Value {
    json!({
        "version":1, "instrument":"synth",
        "midi":{"version":1,"bars":2,"step":240,"root":0,"scale":"Chromatic","tone":"Silk","notes":[]},
        "sampler":{
            "version":1,"source":"Demo","edges":[0,12000,24000,36000,48000,60000,72000,84000,96000],
            "selected":0,"pitched":false,"root":60,"pitch":0.0,"reverse":false,"gain_db":0.0,
            "attack_ms":0.0,"release_ms":4.0,"sustain":false,"beat":true,
            "steps":[0,null,1,null,2,null,3,null,4,null,5,null,6,null,7,null]
        }
    })
}

pub(super) fn supported(data: &Value) -> bool {
    data["version"] == 1
        && matches!(data["instrument"].as_str(), Some("synth" | "sampler"))
        && midi(&data["midi"])
        && sampler(&data["sampler"])
}

fn fields(value: &Value, count: usize) -> bool {
    value.as_object().is_some_and(|m| m.len() == count)
}

fn integer(value: &Value, min: u64, max: u64) -> bool {
    value.as_u64().is_some_and(|n| (min..=max).contains(&n))
}

fn number(value: &Value, min: f64, max: f64) -> bool {
    value.as_f64().is_some_and(|n| (min..=max).contains(&n))
}

pub(in crate::agent) fn midi(m: &Value) -> bool {
    if !fields(m, 7)
        || m["version"] != 1
        || !integer(
            &m["bars"],
            1,
            u64::from(rizz_engine::music::MAX_PATTERN_BARS),
        )
    {
        return false;
    }
    let length = m["bars"].as_u64().unwrap_or_default() * rizz_core::time::TICKS_PER_BAR as u64;
    matches!(m["step"].as_u64(), Some(960 | 480 | 320 | 240 | 160 | 120))
        && integer(&m["root"], 0, 11)
        && matches!(
            m["scale"].as_str(),
            Some("Chromatic" | "Major" | "Minor" | "Dorian" | "Pentatonic")
        )
        && serde_json::from_value::<rizz_engine::inspire::Tone>(m["tone"].clone()).is_ok()
        && m["notes"].as_array().is_some_and(|notes| {
            notes.len() <= 4096
                && notes.iter().all(|n| {
                    fields(n, 4)
                        && integer(&n["key"], 0, 127)
                        && integer(&n["velocity"], 1, 127)
                        && n["start"].as_u64().is_some_and(|start| {
                            start < length && integer(&n["duration"], 1, length - start)
                        })
                })
        })
}

fn source_frames(source: &Value) -> Option<u64> {
    if source == "Demo" {
        return Some(96_000);
    }
    let file = &source["File"];
    if fields(source, 1)
        && fields(file, 4)
        && file["path"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
        && file["hash"]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        && integer(&file["rate"], 8000, 192000)
        && integer(&file["frames"], 1, 6_000_000)
    {
        file["frames"].as_u64()
    } else {
        None
    }
}

fn sampler(s: &Value) -> bool {
    let (Some(frames), Some(edges)) = (source_frames(&s["source"]), s["edges"].as_array()) else {
        return false;
    };
    if !(2..=17).contains(&edges.len()) || !edges.windows(2).all(|pair| {
        matches!((pair[0].as_u64(), pair[1].as_u64()), (Some(a), Some(b)) if a < b && b <= frames)
    }) {
        return false;
    }
    let last_slice = edges.len() as u64 - 2;
    let last_pad = if s["pitched"] == true { 15 } else { last_slice };
    let optional = ["source_bpm", "fit_steps"]
        .iter()
        .filter(|key| s.get(**key).is_some())
        .count();
    fields(s, 14 + optional)
        && s["version"] == 1
        && ["pitched", "reverse", "sustain", "beat"]
            .iter()
            .all(|key| s[*key].is_boolean())
        && integer(&s["selected"], 0, last_slice)
        && integer(&s["root"], 0, 112)
        && number(&s["pitch"], -24., 24.)
        && number(&s["gain_db"], -60., 12.)
        && number(&s["attack_ms"], 0., 500.)
        && number(&s["release_ms"], 0., 500.)
        && (s["source_bpm"].is_null() || number(&s["source_bpm"], 20., 999.))
        && (s["fit_steps"].is_null() || integer(&s["fit_steps"], 1, 64))
        && s["steps"].as_array().is_some_and(|steps| {
            steps.len() == 16
                && steps
                    .iter()
                    .all(|step| step.is_null() || integer(step, 0, last_pad))
        })
}
