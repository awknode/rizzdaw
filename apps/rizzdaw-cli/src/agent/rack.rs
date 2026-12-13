//! The drum draft belongs to the project, independently of tracks and clips.
//! Only persist the shared recipe; slice samples are chosen in Studio.

pub(super) mod studio;

use rizz_engine::rack::Rack;
use rizz_persist::Extensions;
use serde::Deserialize;
use serde_json::{Value, json};

pub(super) const STUDIO: &str = "org.rizzdaw.studio";
pub(super) const CLIP: &str = "org.rizzdaw.rack";

fn decode(value: &Value) -> Result<Rack, String> {
    // Serde also accepts positional arrays for structs. Require named fields
    // and check the gain before narrowing it to the engine's f32.
    let pads = value["pads"]
        .as_array()
        .ok_or("Expected a drum rack object")?;
    if !(4..=16).contains(&pads.len())
        || pads.iter().any(|p| {
            !p["gain_db"]
                .as_f64()
                .is_some_and(|v| (-60.0..=6.0).contains(&v))
        })
    {
        return Err("Expected 4–16 pad objects with gain_db from -60 to 6".into());
    }
    let rack = Rack::deserialize(value).map_err(|e| e.to_string())?;
    rack.validate()?;
    Ok(rack)
}

// Keep inspection and unrelated edits available even for protected drafts.
// Never echo arbitrary extension contents (e.g. sampler paths or patch state).
fn saved(data: &Value) -> Result<Option<Rack>, &'static str> {
    if !studio::supported(data) {
        return Err("Invalid or unsupported Studio draft; refusing to replace its rack");
    }
    data.get("rack")
        .map(decode)
        .transpose()
        .map_err(|_| "Invalid or unsupported saved rack; refusing to replace it")
}

pub(super) fn inspect(extensions: &Extensions, view: &mut Value) {
    view["rack"] = Value::Null;
    if let Some(data) = extensions.extensions.get(STUDIO) {
        match saved(data) {
            Ok(Some(rack)) => {
                view["rack_summary"] = super::overview::drums(&rack);
                view["rack"] = json!(rack);
            }
            Ok(None) => {}
            Err(message) => view["rack_error"] = json!(message),
        }
    }
}

pub(super) fn inspect_clip(value: &Value, item: &mut Value) {
    match decode(value) {
        Ok(rack) => {
            item["rack_summary"] = super::overview::drums(&rack);
            item["rack"] = json!(rack);
        }
        Err(_) => item["rack_error"] = json!("Invalid or unsupported clip rack"),
    }
}

pub(super) fn parse(value: &Value) -> Result<Rack, String> {
    match value.as_str() {
        Some(name) => Rack::preset(name),
        None => decode(value),
    }
}

pub(super) fn replace(extensions: &mut Extensions, value: &Value) -> Result<(), String> {
    let rack = parse(value)?;
    let data = extensions
        .extensions
        .entry(STUDIO)
        .or_insert_with(studio::defaults);
    if saved(data)?.as_ref() != Some(&rack) {
        data["rack"] = json!(rack);
    }
    Ok(())
}
