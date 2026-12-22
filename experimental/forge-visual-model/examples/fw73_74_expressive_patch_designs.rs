use rizz_core::{DeviceId, TrackId};
use rizz_vm::forge::browser::custom_preset_from_draft;
use rizz_vm::forge::modulation::RouteField;
use rizz_vm::forge::{Draft, Preset, Target};
use serde_json::json;
use std::path::Path;

fn target(n: u128) -> Target {
    Target {
        track: TrackId::from_u128(7300 + n),
        slot: DeviceId::from_u128(7400 + n),
        revision: 1,
    }
}

fn draft(name: &str, n: u128) -> Result<Draft, String> {
    Draft::new(
        target(n),
        json!({"version":1,"preset":name,"set":{"osc1.level":0.5},"route":[]}),
    )
}

fn choice(draft: &mut Draft, key: &str, value: &str) -> Result<(), String> {
    draft.set(key, json!(value))
}

fn route(
    draft: &mut Draft,
    slot: u64,
    source: &str,
    via: Option<&str>,
    dest: &str,
    depth: f64,
) -> Result<(), String> {
    draft.set_route_present(slot, true)?;
    draft.set_route_field(slot, RouteField::Source, Some(source))?;
    draft.set_route_field(slot, RouteField::Via, via)?;
    draft.set_route_field(slot, RouteField::Destination, Some(dest))?;
    draft.set_plain(&format!("matrix.{slot}.depth"), depth)
}

fn playable_bass() -> Result<Draft, String> {
    let mut d = draft("Velvet Anchor Bass", 1)?;
    choice(&mut d, "mode", "legato")?;
    d.set("polyphony", json!(8))?;
    d.set_plain("glide.time", 0.045)?;
    choice(&mut d, "glide.trigger", "legato")?;
    choice(&mut d, "glide.type", "time")?;
    choice(&mut d, "osc1.table", "Low Voltage")?;
    d.set_plain("osc1.pos", 0.24)?;
    d.set_plain("osc1.level", 0.58)?;
    d.set("osc1.unison", json!(2))?;
    d.set_plain("osc1.detune", 9.0)?;
    d.set_plain("osc1.spread", 0.28)?;
    d.set_plain("osc1.random", 0.12)?;
    choice(&mut d, "osc2.table", "Basic")?;
    d.set_plain("osc2.pos", 0.05)?;
    d.set_plain("osc2.level", 0.16)?;
    choice(&mut d, "filter1.mode", "low")?;
    d.set_plain("filter1.cutoff", 185.0)?;
    d.set_plain("filter1.resonance", 0.16)?;
    d.set_plain("filter1.drive", 5.5)?;
    d.set_plain("env1.attack", 0.003)?;
    d.set_plain("env1.decay", 0.16)?;
    d.set_plain("env1.sustain", 0.72)?;
    d.set_plain("env1.release", 0.09)?;
    choice(&mut d, "lfo1.shape", "triangle")?;
    choice(&mut d, "lfo1.origin", "note")?;
    choice(&mut d, "lfo1.sync", "1/8")?;
    d.set("lfo1.bipolar", json!(true))?;
    route(&mut d, 1, "velocity", None, "filter1.cutoff", 0.30)?;
    route(&mut d, 2, "velocity", None, "osc1.level", 0.16)?;
    route(&mut d, 3, "lfo1", None, "filter1.cutoff", 0.07)?;
    Ok(d)
}

fn velocity_keys() -> Result<Draft, String> {
    let mut d = draft("Glass Velocity Keys", 2)?;
    choice(&mut d, "mode", "poly")?;
    d.set("polyphony", json!(12))?;
    choice(&mut d, "osc1.table", "Gold Keys")?;
    d.set_plain("osc1.pos", 0.42)?;
    d.set_plain("osc1.level", 0.46)?;
    d.set("osc1.unison", json!(2))?;
    d.set_plain("osc1.detune", 6.0)?;
    d.set_plain("osc1.spread", 0.34)?;
    choice(&mut d, "osc2.table", "Wire Chime")?;
    d.set_plain("osc2.pos", 0.36)?;
    d.set_plain("osc2.level", 0.12)?;
    choice(&mut d, "filter1.mode", "low")?;
    d.set_plain("filter1.cutoff", 2900.0)?;
    d.set_plain("filter1.resonance", 0.13)?;
    d.set_plain("env1.attack", 0.002)?;
    d.set_plain("env1.decay", 0.68)?;
    d.set_plain("env1.sustain", 0.26)?;
    d.set_plain("env1.release", 0.34)?;
    d.set_plain("env2.attack", 0.001)?;
    d.set_plain("env2.decay", 0.42)?;
    d.set_plain("env2.sustain", 0.0)?;
    d.set_plain("env2.release", 0.12)?;
    route(&mut d, 1, "velocity", None, "filter1.cutoff", 0.44)?;
    route(&mut d, 2, "velocity", None, "osc2.level", 0.52)?;
    route(&mut d, 3, "env2", None, "filter1.cutoff", 0.22)?;
    route(&mut d, 4, "key", None, "filter1.cutoff", 0.16)?;
    Ok(d)
}

fn evolving_pad() -> Result<Draft, String> {
    let mut d = draft("Slow Horizon Pad", 3)?;
    choice(&mut d, "mode", "poly")?;
    d.set("polyphony", json!(8))?;
    choice(&mut d, "osc1.table", "Underpass Choir")?;
    d.set_plain("osc1.pos", 0.18)?;
    d.set_plain("osc1.level", 0.38)?;
    d.set("osc1.unison", json!(5))?;
    d.set_plain("osc1.detune", 17.0)?;
    d.set_plain("osc1.spread", 0.76)?;
    d.set_plain("osc1.random", 0.32)?;
    choice(&mut d, "osc2.table", "Slow Braid")?;
    d.set_plain("osc2.pos", 0.62)?;
    d.set_plain("osc2.level", 0.28)?;
    d.set("osc2.unison", json!(3))?;
    d.set_plain("osc2.detune", 13.0)?;
    d.set_plain("osc2.spread", 0.68)?;
    choice(&mut d, "filter1.mode", "low")?;
    d.set_plain("filter1.cutoff", 920.0)?;
    d.set_plain("filter1.resonance", 0.18)?;
    d.set_plain("env1.attack", 1.8)?;
    d.set_plain("env1.decay", 4.2)?;
    d.set_plain("env1.sustain", 0.76)?;
    d.set_plain("env1.release", 3.2)?;
    d.set_plain("env2.attack", 2.6)?;
    d.set_plain("env2.decay", 5.0)?;
    d.set_plain("env2.sustain", 1.0)?;
    d.set_plain("env2.release", 3.0)?;
    choice(&mut d, "lfo1.shape", "triangle")?;
    choice(&mut d, "lfo1.origin", "transport")?;
    choice(&mut d, "lfo1.sync", "1/1")?;
    d.set("lfo1.global", json!(true))?;
    d.set("lfo1.bipolar", json!(true))?;
    choice(&mut d, "lfo2.shape", "sine")?;
    choice(&mut d, "lfo2.origin", "transport")?;
    choice(&mut d, "lfo2.sync", "1/2")?;
    d.set("lfo2.global", json!(true))?;
    d.set("lfo2.bipolar", json!(true))?;
    route(&mut d, 1, "lfo1", None, "filter1.cutoff", 0.28)?;
    route(&mut d, 2, "lfo2", None, "osc1.pos", 0.18)?;
    route(&mut d, 3, "env2", None, "filter1.cutoff", 0.24)?;
    route(&mut d, 4, "velocity", None, "filter1.cutoff", 0.12)?;
    Ok(d)
}

fn preset(draft: &Draft) -> Result<Preset, String> {
    custom_preset_from_draft(draft.name(), draft, &[], &[])
}

fn main() -> Result<(), String> {
    let designs = [
        (
            "velvet-anchor-bass.patch.json",
            playable_bass()?,
            "playable bass",
            "legato mono bass; velocity opens cutoff and level; note-synced triangle adds small movement",
        ),
        (
            "glass-velocity-keys.patch.json",
            velocity_keys()?,
            "velocity-sensitive keys",
            "bright metallic keys; velocity opens cutoff and chime level while key tracking follows register",
        ),
        (
            "slow-horizon-pad.patch.json",
            evolving_pad()?,
            "evolving pad",
            "wide unison pad; transport LFOs and slow envelope sweep cutoff and table position",
        ),
    ];
    let write = std::env::var("WRITE_EXPRESSIVE_PATCHES").as_deref() == Ok("1");
    let mut rows = Vec::new();
    for (file, draft, category, intent) in designs {
        let preset = preset(&draft)?;
        let text = serde_json::to_string_pretty(&preset.patch).map_err(|e| e.to_string())? + "\n";
        let path = Path::new("expressive-patches").join(file);
        if write {
            std::fs::write(&path, &text).map_err(|e| format!("write {}: {e}", path.display()))?;
        }
        let disk = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "read {} (run with WRITE_EXPRESSIVE_PATCHES=1 first): {e}",
                path.display()
            )
        })?;
        let parsed: serde_json::Value = serde_json::from_str(&disk).map_err(|e| e.to_string())?;
        let round_draft = Draft::new(target(100 + rows.len() as u128), parsed.clone())?;
        let exact = disk == text;
        rows.push(json!({
            "file":format!("experimental/forge-visual-model/expressive-patches/{file}"),
            "name":preset.name,
            "category":category,
            "intent":intent,
            "bytes":disk.len(),
            "deterministicGeneratorOutput":exact,
            "validatesInDraft":true,
            "editRevision":round_draft.edit_revision(),
            "presetToken":parsed["preset"],
            "routeCount":parsed["route"].as_array().map_or(0,Vec::len),
            "tables":[parsed["set"]["osc1.table"],parsed["set"]["osc2.table"]],
            "modes":{"mode":parsed["set"]["mode"],"filter1":parsed["set"]["filter1.mode"]},
            "modulationRoutes":parsed["route"],
            "matrixDepthWireOverrides":{
                "1":parsed["set"]["matrix.1.depth"],
                "2":parsed["set"]["matrix.2.depth"],
                "3":parsed["set"]["matrix.3.depth"],
                "4":parsed["set"]["matrix.4.depth"]
            }
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "example":"fw73-74-expressive-patch-designs",
            "schema":1,
            "writeMode":write,
            "construction":"canonical Draft::set/set_plain choice and route APIs; custom_preset_from_draft validates token and preserves actual overrides",
            "patches":rows,
            "boundaries":[
                "three original user preset data files; factory bank unchanged",
                "patch JSON is self-contained v1 data and does not look up factory names during playback",
                "text data only: no assets, DSP changes, publication or listening claims"
            ]
        }))
        .map_err(|e| e.to_string())?
    );
    Ok(())
}
