//! Discovery data doubles as the allowlist for action fields.

use std::sync::LazyLock;

use rizz_core::{BuiltinKind, PPQ, TempoBpm};
use rizzdaw_cli::clip_gain::ClipGain;
use serde_json::{Value, json};

use super::{ACTION_LIMIT, PROJECT_LIMIT, RECIPE_LIMIT};

mod motion;

pub(super) const LAST_TICK: i64 = 1_000_000_000;
pub(super) const WAV_LIMIT: u64 = 16 << 20;
pub(super) const AUDIO_LIMIT: u64 = 64 << 20;
static DEFINITIONS: LazyLock<Vec<Value>> = LazyLock::new(definitions);

fn builtin_types() -> Vec<&'static str> {
    rizz_dsp::available_builtins()
        .map(BuiltinKind::type_str)
        .collect()
}

fn parameters(kind: BuiltinKind) -> Value {
    let mut table = json!({});
    for p in rizz_dsp::builtin_params(kind) {
        if kind == BuiltinKind::Delay && p.key == "bpm" {
            continue;
        }
        table[p.key] = json!({"unit":format!("{:?}",p.unit),"minimum":p.min,
            "maximum":p.max,"default":p.default,"choices":p.choices});
    }
    table
}

fn number(min: f64, max: f64) -> Value {
    json!({"type":"number","minimum":min,"maximum":max})
}

fn action(description: &str, required: &[&str], fields: Value, example: Value) -> Value {
    json!({"op":example["op"],"description":description,"required":required,"fields":fields,"example":example})
}

fn rack_field() -> Value {
    let mut sounds = vec!["kick", "snare", "hat", "clap", "perc"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    sounds.extend((1..=16).map(|n| format!("slice:{n}")));
    let pad = json!({"type":"object","additionalProperties":false,
    "required":["sound","gain_db","steps"],"properties":{
        "sound":{"enum":sounds,"description":"Slices require a sample chosen manually in Studio."},
        "gain_db":number(-60.,6.),
        "steps":{"type":"array","minItems":16,"maxItems":16,
            "items":{"type":"integer","minimum":0,"maximum":127},
            "description":"Sixteenth-note velocities; 0 is a rest."}
    }});
    let mut extended = pad.clone();
    let p = extended["properties"].as_object_mut().unwrap();
    let page = |lo: i32, hi: i32| json!({"type":"array","minItems":16,"maxItems":16,"items":{"type":"integer","minimum":lo,"maximum":hi}});
    p.insert(
        "extra".into(),
        json!({"type":"array","minItems":3,"maxItems":3,"items":page(0,127)}),
    );
    p.insert("expression".into(),json!({"type":"array","minItems":4,"maxItems":4,"items":{"type":"object","additionalProperties":false,"properties":{"probability":page(0,100),"ratchets":page(1,4),"shift":page(-45,45),"pitch":page(-12,12),"pan":page(-100,100)}}}));
    for (key, lo, hi) in [
        ("cycle", 0, 64),
        ("pitch", -12, 12),
        ("pan", -100, 100),
        ("attack_ms", 0, 200),
        ("decay_ms", 0, 2000),
    ] {
        p.insert(
            key.into(),
            json!({"type":"integer","minimum":lo,"maximum":hi}),
        );
    }
    for key in ["mute", "solo"] {
        p.insert(key.into(), json!({"type":"boolean"}));
    }
    json!({"type":["string","object"],"oneOf":[
        {"type":"string","enum":["pulse","breaks","house","empty"]},
        {"type":"object","additionalProperties":false,"required":["version","swing","pads"],
            "properties":{"version":{"type":"integer","const":1},
                "swing":{"type":"integer","minimum":0,"maximum":60,
                    "description":"Delay odd zero-based steps by this percentage of a sixteenth."},
                "pads":{"type":"array","minItems":4,"maxItems":4,"items":pad}}},
        {"type":"object","additionalProperties":false,"required":["version","length","swing","pads"],
        "properties":{"version":{"const":2},"length":{"enum":[16,32,64]},"swing":{"type":"integer","minimum":0,"maximum":60},
        "humanize":{"type":"integer","minimum":0,"maximum":100},"seed":{"type":"integer","minimum":0,"maximum":4294967295u64},
        "groove":{"enum":["straight","shuffle","push","pocket"]},
        "pads":{"type":"array","minItems":4,"maxItems":16,"items":extended}}}
    ]})
}

fn definitions() -> Vec<Value> {
    let track = json!({"type":"string","description":"Track UUID or exact unique name"});
    let route = json!({"type":["string","null"],"description":"Track UUID or exact unique name; null disconnects"});
    let tap =
        json!({"enum":["pre","post"],"description":"Before or after the source fader and mute"});
    let name = json!({"type":"string","minLength":1,"maxLength":128});
    let tick = json!({"type":"integer","minimum":0,"maximum":LAST_TICK});
    let clip = json!({"type":"string","description":"Clip UUID or exact unique name within track"});
    let length = json!({"type":"integer","minimum":1,"maximum":LAST_TICK});
    let shape = json!({"enum":["equal_power","linear"]});
    let boolean = json!({"type":"boolean"});
    let db = number(-120., 6.);
    let chain = json!({"type":["string","null"],"description":"Track UUID or exact unique name; null for Final Mix"});
    let params = json!({"type":"object","description":"See builtins. Plain numbers or exact choice tokens (also accepts choice indices)."});
    vec![
        action(
            "Start a new Forge FX rise at a one-based bar. Sweep cutoff and level to the drop. Snare roll adds a separate four- or eight-bar K8 build.",
            &["at_bar", "bars", "style"],
            json!({"at_bar":{"type":"integer","minimum":1,"maximum":LAST_TICK/3840},
                "bars":{"type":"integer","minimum":1,"maximum":64},"style":{"enum":["noise","pitch","both"]},
                "to":{"enum":["drop"]},"snare_roll":boolean}),
            json!({"op":"riser","at_bar":25,"bars":8,"style":"both","to":"drop"}),
        ),
        action(
            "Add a transport-synced wobble to a Forge instrument or a local Auto Filter. Bar range is one-based and inclusive. Omit bars for the whole timeline.",
            &["track", "pattern"],
            json!({"track":track,"pattern":{"type":"array","minItems":1,"maxItems":32,"items":{"oneOf":[motion::division(),{"const":"hold"}]},"contains":motion::division(),"description":"At least one synced division such as 1/8T; hold freezes phase"},
                "step":{"allOf":[motion::division()],"type":"string","default":"1/4"},"depth":{"type":"number","exclusiveMinimum":0,"maximum":1,"default":0.7},"vowel":boolean,
                "bars":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":LAST_TICK/3840}}}),
            json!({"op":"wobble","track":"Bass","pattern":["1/4","1/8","1/8T","1/16"],"step":"1/4","depth":0.7,"vowel":false,"bars":[33,48]}),
        ),
        action(
            "Create an editable direct Forge MIDI track and one empty pattern named after the track at tick 0. Supply exactly one of preset or patch. Use midi_clip for more sections, notes or compose for music, and forge for sound. Apply generates a silent backing WAV within the recipe audio budget.",
            &["name"],
            json!({"name":name,
                "bars":{"type":"integer","minimum":1,"maximum":rizz_engine::music::MAX_PATTERN_BARS,"default":8},
                "preset":{"type":"string","description":"Exact factory name from forge_presets"},
                "patch":{"type":"object","description":"Self-contained Forge v1 patch. Optional preset is an original label, never a factory lookup.",
                    "required":["version","set"],"additionalProperties":false,
                    "properties":{"version":{"const":1},"set":{"type":"object"},"route":{"type":"array","maxItems":16},"preset":{"type":"string"}}}}),
            json!({"op":"live_forge","name":"Bass","preset":"Deep Diction"}),
        ),
        {
            let mut spec = action(
                "Add a MIDI section to an enabled live Forge track at a one-based project bar or zero-based project tick. Use bars for an empty pattern OR replace bars with copy_from for an independent copy of an existing clip on this track. Gaps and adjacent clips are allowed; overlaps are rejected. Choose a unique non-UUID name for later notes or compose edits. Apply generates a fresh silent WAV within the recipe audio budget.",
                &["track", "name", "at_bar", "bars"],
                json!({"track":track,"name":name,"copy_from":clip,
                    "at_tick":tick,
                    "at_bar":{"type":"integer","minimum":1,"maximum":LAST_TICK/rizz_core::time::TICKS_PER_BAR},
                    "bars":{"type":"integer","minimum":1,"maximum":rizz_engine::music::MAX_PATTERN_BARS}}),
                json!({"op":"midi_clip","track":"Bass","name":"Chorus","at_bar":9,"bars":8}),
            );
            // Keep the original empty-clip signature for existing readers.
            spec["copy_form"] = json!({
                "required":["track","name","at_bar","copy_from"],"forbidden":["bars"],
                "example":{"op":"midi_clip","track":"Bass","name":"Reprise","at_bar":9,"copy_from":"Bass"}
            });
            spec["tick_form"] = json!({
                "required":["track","name","at_tick","bars"],"forbidden":["at_bar","copy_from"],
                "example":{"op":"midi_clip","track":"Bass","name":"Pickup","at_tick":8160,"bars":1}
            });
            spec["tick_copy_form"] = json!({
                "required":["track","name","at_tick","copy_from"],"forbidden":["at_bar","bars"],
                "example":{"op":"midi_clip","track":"Bass","name":"Echo","at_tick":12480,"copy_from":"Pickup"}
            });
            spec
        },
        action(
            "Convert an editable synth track to Forge or edit a supported saved score. Direct Forge MIDI tracks keep their editable clips without a print. Plan validates the score without saving; apply writes one print per compatibility track, up to 64 MiB beside the new project.",
            &["track"],
            json!({"track":track,"preset":{"type":"string","description":"Exact name from forge_presets; replaces the patch before set and route"},
                "macros":{"type":"object","minProperties":1,"additionalProperties":false,
                    "description":"With a Wobble or Bass preset only. M1 replaces rate patterns. M3 also sets the one enabled local Shaper, if present.",
                    "properties":{"M1":number(0.,1.),"M2":number(0.,1.),"M3":number(0.,1.),"M4":number(0.,1.)}},
                "set":{"type":"object","description":"Exact Forge keys; continuous values normalized to 0..1"},
                "route":{"type":"array","maxItems":16,"description":"Replace the full matrix. Depth is signed, from -1 to 1."}}),
            json!({"op":"forge","track":"Bass","preset":"Wobble 1/8T"}),
        ),
        action(
            "Map Rizz Rack macros to Forge controls on a converted track. Use plain endpoints. A macro and a direct lane cannot own the same control.",
            &["track"],
            json!({"track":track,"values":{"type":"array","minItems":8,"maxItems":8,"items":number(0.,1.)},
                "mappings":{"type":"array","maxItems":7,"description":"Replace all mappings. Each has macro (1–8), target (forge.<key>), start and end. [] clears."}}),
            json!({"op":"forge_rack","track":"Bass","mappings":[{"macro":1,"target":"forge.filter1.cutoff","start":200,"end":8000}]}),
        ),
        action(
            "Insert editable parts at a one-based bar, preserving project tempo and master. Minimal requires synth media. Dubstep generates its own racks and Forge scores. For a 32-bar Drop at 140 BPM, set tempo then apply roles kick,snare,hats,bass together, and sub separately (64 MiB audio limit per recipe). Use route to duck sub from kick across recipes.",
            &["style", "section", "bars", "at_bar"],
            json!({"style":name,"section":name,"bars":{"type":"integer","minimum":1,"maximum":64},"at_bar":{"type":"integer","minimum":1,"maximum":LAST_TICK/3840},"seed":{"type":"integer","minimum":0},"key":name,
                "roles":{"type":"array","uniqueItems":true,"minItems":1,"maxItems":8,"items":{"enum":["kick","snare","hats","perc","sub","bass","fx","lead"]},"description":"Optional subset of active dubstep roles. Automatic routes connect only parts included together."}}),
            json!({"op":"style","style":"dubstep","section":"Drop","bars":32,"at_bar":1,"seed":7,"roles":["kick","snare","hats","bass"]}),
        ),
        action(
            "Change one or more channel controls",
            &["track"],
            json!({"track":track,"name":name,"color":{"type":"string","format":"#RRGGBB"},
                "mute":boolean,"solo":boolean,"volume_db":db,"pan":number(-1.,1.)}),
            json!({"op":"mix","track":"Lead","volume_db":-4,"pan":-0.25}),
        ),
        action(
            "Append a uniquely named bus",
            &["name", "role"],
            json!({"name":name,"role":{"enum":["group","echo","room"]}}),
            json!({"op":"bus","name":"Space","role":"room"}),
        ),
        action(
            "Patch output, sends, duck or insert keys. Arrays replace the list; [] clears. No cycles.",
            &["track"],
            json!({"track":track,"output":route,"send":route,"duck_from":route,
                "send_db":number(-60.,0.),"duck_db":number(0.,24.),
                "sends":{"type":"array","maxItems":8,"items":{"type":"object","additionalProperties":false,
                    "required":["to","db","tap"],"properties":{"to":track,"db":number(-60.,6.),"tap":tap}}},
                "duck":{"type":["object","null"],"additionalProperties":false,"required":["from","db","tap"],
                    "properties":{"from":track,"db":number(0.,24.),"attack_ms":number(0.1,50.),"release_ms":number(10.,1000.),"tap":tap}},
                "key":{"type":"array","items":{"type":"object","additionalProperties":false,
                    "required":["device","from","tap"],"properties":{"device":{"type":"string","description":"Local insert UUID or unique name"},"from":track,"tap":tap}}}}),
            json!({"op":"route","track":"Lead","send":"Space","send_db":-9}),
        ),
        action(
            "Append a named Return, optionally with a native insert",
            &["name", "effect"],
            json!({"name":name,"effect":{"enum":["reverb","delay","none"]}}),
            json!({"op":"add_return","name":"Verb","effect":"reverb"}),
        ),
        action(
            "Wire selected tracks as a group, parallel return or duck. For ducks put the kick first, then the targets. Ghost mutes that trigger; supply a dedicated kick pattern.",
            &["name", "tracks"],
            json!({"name":{"enum":rizz_engine::mix::recipes::ALL.iter().map(|r| r.name).collect::<Vec<_>>()},
                "tracks":{"type":"array","minItems":1,"maxItems":rizz_engine::mix::recipes::MAX_TRACKS,"uniqueItems":true,"items":track}}),
            json!({"op":"routing_recipe","name":"kick_bass_duck","tracks":["Kick","Bass"]}),
        ),
        action(
            "Append a track modulator. Use a local insert UUID or unique name. For a Forge draft use local LFO or steps with forge: parameters and omit device.",
            &["track", "source", "targets"],
            json!({"track":track,
                "source":motion::source(&track),
                "targets":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","additionalProperties":false,
                    "required":["param","depth"],"properties":{"device":{"type":"string"},"param":{"type":"string"},"depth":number(-1.,1.),"polarity":{"enum":["unipolar","bipolar"]}},
                    "oneOf":[{"required":["device"],"properties":{"param":{"not":{"pattern":"^forge:"}}}},
                        {"properties":{"device":false,"param":{"enum":["forge:filter1.cutoff","forge:filter2.cutoff","forge:osc1.pos","forge:osc2.pos","forge:osc1.level","forge:osc2.level","forge:glide.time"]}}}]}}}),
            json!({"op":"modulate","track":"Bass","source":{"type":"lfo","shape":"sine","sync":"1/8T","retrigger":"transport"},"targets":[{"device":"Filter","param":"freq_hz","depth":0.7}]}),
        ),
        motion::alternatives(action(
            "Replace a curve. Use lane + points for volume/pan offsets or cutoff in Hz. For a device or mapped rack macro use target and either points or a generator. [] clears.",
            &["track"],
            json!({"track":track,"lane":{"enum":["volume","pan","cutoff"]},
                "target":{"type":"string","description":"device:Filter/freq_hz (local insert UUID or unique name), rack:macro.1 through rack:macro.8 (normalized 0 to 1), or after forge: forge:filter1.cutoff / filter2.cutoff in Hz, osc1.pos / osc2.pos / osc1.level / osc2.level in 0..1, glide.time in seconds. Occupied forge:matrix.1.depth through forge:matrix.16.depth: signed -1..1; clear with points:[] before replacing a route."},
                "generator":motion::generator(&tick),
                "points":{"type":"array","maxItems":1024,"items":{"type":"object","additionalProperties":false,"required":["tick","value"],
                    "properties":{"tick":tick,"value":{"type":"number","ranges":{"volume":[-60,12],"pan":[-1,1],"cutoff":[20,20000]}}}}}}),
            json!({"op":"automate","track":"Lead","lane":"cutoff","points":[{"tick":0,"value":300},{"tick":3840,"value":8000}]}),
        )),
        action(
            "Set constant tempo (does not stretch audio)",
            &["bpm"],
            json!({"bpm":number(TempoBpm::MIN,TempoBpm::MAX)}),
            json!({"op":"tempo","bpm":124}),
        ),
        action(
            "Set Final Mix level",
            &["volume_db"],
            json!({"volume_db":db}),
            json!({"op":"master","volume_db":-3}),
        ),
        action(
            "Toggle looping. Supply both endpoints [start,end) or retain the previous range.",
            &["enabled"],
            json!({"enabled":boolean,"start_ticks":tick,"end_ticks":tick}),
            json!({"op":"loop","enabled":true,"start_ticks":0,"end_ticks":3840}),
        ),
        action(
            "Replace the saved project's editable Studio drum draft. Inspect returns rack (null if absent). No audio or track is added; use audio to attach a printed WAV.",
            &["rack"],
            json!({"rack":rack_field()}),
            json!({"op":"rack","rack":"breaks"}),
        ),
        action(
            "Reference a sibling WAV on a new uniquely named track. Repeat the whole file at its nearest tick length (set tempo first). Keep the file beside the project. Optional rack associates a drum recipe with each clip without changing the Studio draft or rendering audio.",
            &["file", "name"],
            json!({"file":{"type":"string","description":"Bare .wav filename only; no paths or links. Mono/stereo PCM or float32, 8000–192000 Hz, max 16 MiB per file and 64 MiB per recipe."},
                "name":name,"start_ticks":{"type":"integer","minimum":0,"maximum":LAST_TICK,"default":0},
                "repeat":{"type":"integer","minimum":1,"maximum":16,"default":1},"rack":rack_field()}),
            json!({"op":"audio","file":"beat.wav","name":"Beat","start_ticks":0,"repeat":4}),
        ),
        action(
            "Move, resize, rename or adjust a clip. Moves preserve source offset. Moves and resizes must end by tick 1000000000. Fades together must fit the new length. Audio overlaps allowed. Live Forge MIDI accepts only name (unique), color and start_ticks (no overlaps). Automation stays at project ticks.",
            &["track", "clip"],
            json!({"track":track,"clip":clip,"name":name,"start_ticks":tick,"length_ticks":length,
                "source_offset_frames":{"type":"integer","minimum":0,"description":"Exact first frame at the media's native rate; must be inside the source."},
                "gain_db":{"type":["number","string"],"minimum":ClipGain::MIN_DB,"maximum":ClipGain::MAX_DB,
                    "oneOf":[{"type":"number"},{"const":ClipGain::SILENCE}],
                    "description":format!("Absolute clip {} or {} for silence", ClipGain::UNIT, ClipGain::SILENCE)},
                "fade_in_ticks":tick,"fade_out_ticks":tick,"fade_shape":shape,"color":{"type":["string","null"],"format":"#RRGGBB"}}),
            json!({"op":"clip","track":"Lead","clip":"Hook","gain_db":-2.375,"fade_in_ticks":60,"fade_out_ticks":120,"fade_shape":"linear"}),
        ),
        action(
            "Trim one edge by signed ticks (positive = later). Start also adjusts the native-frame source offset; short trims reduce fades from the edited edge first.",
            &["track", "clip", "edge", "delta_ticks"],
            json!({"track":track,"clip":clip,"edge":{"enum":["start","end"]},
                "delta_ticks":{"type":"integer","minimum":-LAST_TICK,"maximum":LAST_TICK}}),
            json!({"op":"trim","track":"Lead","clip":"Hook","edge":"start","delta_ticks":120}),
        ),
        action(
            "Link consecutive, isolated audio clips for an equal-power crossfade. Supply length_ticks to move the right clip to the requested overlap, or omit to use an existing overlap. Individual fades remain in effect.",
            &["track", "left", "right"],
            json!({"track":track,"left":clip,"right":clip,"length_ticks":length}),
            json!({"op":"crossfade","track":"Beat","left":"Beat 1","right":"Beat 2","length_ticks":120}),
        ),
        action(
            "Remove the incoming crossfade link from this clip, preserving positions and individual fades.",
            &["track", "clip"],
            json!({"track":track,"clip":clip}),
            json!({"op":"uncrossfade","track":"Beat","clip":"Beat 2"}),
        ),
        action(
            "Append a built-in device to the chain",
            &["track", "type"],
            json!({"track":chain,"type":{"enum":builtin_types()},"enabled":boolean,"params":params}),
            json!({"op":"insert","track":"Lead","type":"builtin.filter","params":{"mode":"high_pass","freq_hz":80}}),
        ),
        action(
            "Enable or bypass any slot; patch built-in parameters only",
            &["track", "device"],
            json!({"track":chain,"device":{"type":"string","description":"Slot UUID or unique built-in type within chain"},"enabled":boolean,"params":params}),
            json!({"op":"device","track":"Lead","device":"builtin.filter","params":{"freq_hz":100}}),
        ),
    ]
}

fn forge_parameters() -> Value {
    use rizz_dsp::forge::params::{DESCRIPTORS, RATE_PATTERNS, Taper, V1};
    let mut controls = json!({});
    for d in &DESCRIPTORS {
        let mut entry = match d.taper {
            Taper::Choice(_) if d.is_boolean() => {
                json!({"type":"boolean","default":d.default != 0.})
            }
            Taper::Choice(values) => {
                json!({"enum":values,"default":values.get(d.default as usize)})
            }
            Taper::Integer => {
                json!({"type":"integer","minimum":d.min as i32,"maximum":d.max as i32,"default":d.default as i32})
            }
            Taper::Log | Taper::Linear => json!({"type":"number","minimum":0,"maximum":1,
                "default":d.normalize(f64::from(d.default)), "unit":d.unit,
                "plain":[d.min,d.max],"taper":if d.taper==Taper::Log {"log"} else {"linear"}}),
        };
        entry["description"] = json!(d.help);
        if V1::destination(d.key).is_some() {
            entry["target"] = json!(format!("forge:{}", d.key));
        } else if let Some(slot) =
            rizz_engine::forge_node::lanes::depth_slot(&format!("forge.{}", d.key))
        {
            // Do not advertise a conditional depth lane as a modulation destination.
            entry["depth_target"] = json!(format!("forge:{}", d.key));
            entry["requires_route"] = json!(slot);
        }
        controls[d.key] = entry;
    }
    for pattern in RATE_PATTERNS {
        controls[pattern] = json!({"type":["object","null"],"description":"Synced LFO rate pattern; steps select length and rate. Use null to remove an inherited pattern."});
    }
    controls
}

pub(super) fn describe() -> Value {
    use rizz_dsp::forge::presets::{ALL, MACROS, RATES};
    let presets: Vec<_> = ALL
        .iter()
        .map(|p| {
            json!({
                "name":p.name,"bank":p.bank,"genre":p.genre,"character":p.character,
                "tags":p.tags,"key_range":p.key_range,"rates":p.rates,"macros":p.has_macros()
            })
        })
        .collect();
    let mut actions = DEFINITIONS.clone();
    actions.extend(crate::studio::catalog());
    let mut builtins = json!({});
    for kind in rizz_dsp::available_builtins() {
        builtins[kind.type_str()] = parameters(kind);
    }
    json!({
        "actions":actions,"ppq":PPQ,"builtins":builtins,"forge":forge_parameters(),
        "forge_presets":presets,
        "forge_macros":{
            "M1":{"name":MACROS[0],"divisions":RATES,"starts":[0,0.25,0.5,0.75]},
            "M2":{"name":MACROS[1],"cutoff_depth":[0,0.5]},
            "M3":{"name":MACROS[2],"filter_drive_db":[0,18],"shaper_drive_db":[0,36]},
            "M4":{"name":MACROS[3],"osc1.pos":[0,1]}
        },
        "recipe":{"version":1,"actions":[{"op":"master","volume_db":-3}]},
        "revision":"Optional recipe field: BLAKE3 of original project bytes from inspect",
        "selectors":"Track and clip UUIDs must match an ID and cannot also name another item. Use non-UUID names.",
        "limits":{"project_bytes":PROJECT_LIMIT,"recipe_bytes":RECIPE_LIMIT,"actions":ACTION_LIMIT,
            "wav_bytes":WAV_LIMIT,"recipe_audio_bytes":AUDIO_LIMIT},
        "usage":"overview <project> summarizes arrangement and patterns; inspect <project> includes full notes and rack steps. plan <project> <recipe|-> previews; apply <project> <recipe|-> <new-project> writes a sibling. New IDs in plans are provisional.",
        "semantics":"Actions run in order, all or nothing. Include op and required fields. Omit unchanged fields. Unknown keys rejected. Errors on stderr with zero-based error.index."
    })
}

pub(super) fn check(op: &str, value: &Value) -> Result<(), String> {
    let spec = DEFINITIONS
        .iter()
        .find(|s| s["op"] == op)
        .ok_or_else(|| format!("unknown op {op:?}; see actions"))?;
    let fields = value.as_object().ok_or("expected an action object")?;
    if op == "automate" {
        if fields.contains_key("target") {
            if fields.contains_key("lane")
                || fields.contains_key("points") == fields.contains_key("generator")
            {
                return Err(
                    "automate: target requires exactly one of points or generator, without lane"
                        .into(),
                );
            }
        } else {
            for key in ["lane", "points"] {
                if !fields.contains_key(key) {
                    return Err(format!("automate: missing field {key}"));
                }
            }
            if fields.contains_key("generator") {
                return Err("automate: generator requires target".into());
            }
        }
    }
    let form = if op == "midi_clip" {
        let copy = fields.contains_key("copy_from");
        let tick = fields.contains_key("at_tick");
        if copy && fields.contains_key("bars") {
            return Err("midi_clip: omit bars when using copy_from".into());
        }
        if tick && fields.contains_key("at_bar") {
            return Err("midi_clip: use at_bar or at_tick, not both".into());
        }
        match (tick, copy) {
            (true, true) => &spec["tick_copy_form"],
            (true, false) => &spec["tick_form"],
            (false, true) => &spec["copy_form"],
            (false, false) => spec,
        }
    } else {
        spec
    };
    let required = form["required"].as_array().ok_or("invalid catalog")?;
    for key in required {
        if !fields.contains_key(key.as_str().ok_or("invalid field")?) {
            return Err(format!("{op}: missing field {key}"));
        }
    }
    for (key, value) in fields {
        if key == "op" {
            continue;
        }
        let desc = spec["fields"]
            .get(key)
            .ok_or_else(|| format!("{op}: unknown field {key:?}"))?;
        if let Some(choices) = desc["enum"].as_array() {
            if !choices.contains(value) {
                return Err(format!("{key}: expected one of {}", desc["enum"]));
            }
            continue;
        }
        let valid = match desc["type"].as_str() {
            Some("number") => in_range(value, desc),
            Some("integer") => value.as_i64().is_some_and(|n| {
                desc["minimum"].as_i64().is_none_or(|min| n >= min)
                    && desc["maximum"].as_i64().is_none_or(|max| n <= max)
            }),
            Some("boolean") => value.is_boolean(),
            Some("string") => value.is_string(),
            Some("array") => value.is_array(),
            Some("object") => value.is_object(),
            None => desc["type"].as_array().is_some_and(|types| {
                types.iter().any(|kind| match kind.as_str() {
                    Some("number") => in_range(value, desc),
                    Some("string") if key == "gain_db" => value == ClipGain::SILENCE,
                    Some("string") => value.is_string(),
                    Some("null") => value.is_null(),
                    Some("object") => value.is_object(),
                    _ => false,
                })
            }),
            _ => false,
        };
        if !valid {
            return Err(format!("{key}: expected {desc}"));
        }
    }
    Ok(())
}

fn in_range(value: &Value, desc: &Value) -> bool {
    value.as_f64().is_some_and(|n| {
        desc["minimum"].as_f64().is_none_or(|min| n >= min)
            && desc["maximum"].as_f64().is_none_or(|max| n <= max)
    })
}
