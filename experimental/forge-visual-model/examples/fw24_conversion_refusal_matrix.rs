use rizz_core::{
    Clip, ClipId, ConstantTempoMap, DeviceId, Document, MediaId, NativeInstrumentSlot, Passthrough,
    ProjectId, ProjectMeta, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_engine::forge_print::BoundSource;
use serde_json::{Value, json};
use std::sync::Arc;

fn clip(fields: Value) -> Clip {
    Clip::new(ClipId::new(), MediaId::new(), Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn synth_fields(extra: Value) -> Value {
    let mut pattern = json!({"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[]}});
    if let Some(object) = extra.as_object() {
        for (key, value) in object {
            pattern[key] = value.clone();
        }
    }
    json!({"org.rizzdaw.pattern":pattern})
}

fn synth_clip() -> Clip {
    clip(synth_fields(json!({})))
}

fn track(clips: Vec<Clip>, passthrough: Value, native: Option<NativeInstrumentSlot>) -> Track {
    let mut track = Track::new(TrackId::new(), "FW24", Rgb::new(1, 2, 3))
        .with_passthrough(Passthrough::from_json(passthrough.to_string()))
        .with_native_instrument(native);
    for clip in clips {
        track = track.with_clip(clip.into());
    }
    track
}

fn slot(enabled: bool) -> NativeInstrumentSlot {
    NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled,
        patch_json: r#"{"set":{},"version":1}"#.into(),
    }
}

fn conversion_precheck(track: &Track) -> Value {
    let fields: Value =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}")).unwrap();
    if track.native_instrument().is_some() || fields.get("org.rizzdaw.forge").is_some() {
        return json!({"status":"refuse","stage":"conversion-track","error":"Cannot replace an existing instrument"});
    }
    if !(1..=256).contains(&track.clips().len()) {
        return json!({"status":"refuse","stage":"print-shadow","error":"Expected 1–256 instrument clips"});
    }
    if let Err(error) = rizz_engine::freeze::ensure_editable(track) {
        return json!({"status":"refuse","stage":"print-shadow","error":error});
    }
    for clip in track.clips() {
        let fields: Value =
            serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}")).unwrap();
        if fields["org.rizzdaw.pattern"]["instrument"] != "synth"
            || fields.get("org.rizzdaw.freeze").is_some()
            || fields.get("org.rizzdaw.flow-freeze").is_some()
            || fields.get(rizz_engine::forge_score::KEY).is_some()
        {
            return json!({"status":"refuse","stage":"print-shadow","error":"Convert only editable synth clips on a dedicated track"});
        }
    }
    json!({"status":"structural-candidate","stage":"structural-preflight-only","error":null})
}

fn conversion_case(name: &str, track: Track) -> Value {
    let precheck = conversion_precheck(&track);
    json!({
        "name":name,
        "clipCount":track.clips().len(),
        "hasNativeInstrument":track.native_instrument().is_some(),
        "isFrozen":rizz_engine::freeze::is_frozen(&track),
        "precheck":precheck,
    })
}

fn many_synth_clips(count: usize) -> Vec<Clip> {
    (0..count).map(|_| synth_clip()).collect()
}

fn bind_probe(track: &Track, enabled: bool, patch_json: &str) -> Value {
    let mut slot = slot(enabled);
    slot.patch_json = patch_json.into();
    let mut banks = RecipeBanks::default();
    match BoundSource::for_project(track, &slot, &mut banks) {
        Ok(_) => json!({"accepted":true,"error":null}),
        Err(error) => {
            json!({"accepted":false,"error":error.to_string(),"errorKind":format!("{:?}",error.kind())})
        }
    }
}

fn stale_probe() -> Value {
    let valid_slot = slot(true);
    let original = track(
        vec![synth_clip()],
        json!({"org.rizzdaw.live-midi":1}),
        Some(valid_slot.clone()),
    );
    let meta = ProjectMeta::new(ProjectId::new(), "FW24", "2026-12-22T00:00:00Z", "0.0.0");
    let doc = Document::new(meta).with_tracks(vec![Arc::new(original.clone())]);
    let stale = original.with_name("changed after snapshot");
    let map = ConstantTempoMap::new(doc.tempo(), 48_000).unwrap();
    let mut banks = RecipeBanks::default();
    match BoundSource::live_midi(&doc, &stale, &valid_slot, &map, &mut banks) {
        Ok(_) => json!({"accepted":true,"error":null}),
        Err(error) => {
            json!({"accepted":false,"error":error.to_string(),"errorKind":format!("{:?}",error.kind())})
        }
    }
}

fn main() {
    let audio = json!({"vendor.audio":"keep"});
    let unknown_vendor = {
        let mut fields = synth_fields(json!({}));
        fields["vendor.unknown"] = json!({"nested":[1,2,3]});
        fields
    };
    let unknown_pattern_field = synth_fields(json!({"futurePatternField":{"x":1}}));
    let score_keyed = {
        let mut fields = synth_fields(json!({}));
        fields[rizz_engine::forge_score::KEY] = json!({"clips":[]});
        fields
    };
    let conversions = vec![
        conversion_case(
            "single-editable-synth",
            track(vec![synth_clip()], json!({}), None),
        ),
        conversion_case(
            "mixed-audio-plus-synth",
            track(vec![clip(audio), synth_clip()], json!({}), None),
        ),
        conversion_case(
            "unknown-vendor-clip-field",
            track(vec![clip(unknown_vendor)], json!({}), None),
        ),
        conversion_case(
            "unknown-pattern-field",
            track(vec![clip(unknown_pattern_field)], json!({}), None),
        ),
        conversion_case(
            "rendered-score-key",
            track(vec![clip(score_keyed)], json!({}), None),
        ),
        conversion_case(
            "two-editable-synth-clips",
            track(many_synth_clips(2), json!({}), None),
        ),
        conversion_case(
            "maximum-256-editable-synth-clips",
            track(many_synth_clips(256), json!({}), None),
        ),
        conversion_case(
            "excess-257-editable-synth-clips",
            track(many_synth_clips(257), json!({}), None),
        ),
        conversion_case("zero-clips", track(vec![], json!({}), None)),
    ];
    let plain = track(vec![synth_clip()], json!({}), None);
    let unknown_track = track(
        vec![synth_clip()],
        json!({"vendor.unknown":{"preserve":true}}),
        None,
    );
    let forge_prefixed = track(
        vec![synth_clip()],
        json!({"org.rizzdaw.forge-unknown":1}),
        None,
    );
    let patch_rows = vec![
        json!({"name":"enabled-valid-patch","enabled":true,"result":bind_probe(&plain,true,r#"{"set":{},"version":1}"#)}),
        json!({"name":"disabled-valid-patch","enabled":false,"result":bind_probe(&plain,false,r#"{"set":{},"version":1}"#),"staticPolicy":"BoundSource::for_project does not inspect enabled; ProjectForge::verify returns no Patch for disabled live MIDI, ProcessorFactory::forge_patch reports Disabled Forge slot, and stage_patch reports Select an enabled Forge instrument"}),
        json!({"name":"unknown-vendor-track-field","enabled":true,"result":bind_probe(&unknown_track,true,r#"{"set":{},"version":1}"#)}),
        json!({"name":"unresolved-forge-prefixed-field","enabled":true,"result":bind_probe(&forge_prefixed,true,r#"{"set":{},"version":1}"#)}),
        json!({"name":"missing-empty-patch","enabled":true,"result":bind_probe(&plain,true,"")}),
        json!({"name":"unknown-patch-field","enabled":true,"result":bind_probe(&plain,true,r#"{"set":{"future":1},"version":1}"#)}),
    ];
    let output = json!({
        "fixture":"fw24-conversion-refusal-matrix",
        "schema":1,
        "source":"synthetic open fixtures; exact conversion precheck ordering mirrored from apps/rizzdaw-cli/src/forge.rs; public BoundSource::for_project/live_midi predicates executed directly; CLI-only policy rows explicitly labeled static",
        "conversionRows":conversions,
        "patchAndInputRows":patch_rows,
        "staleTrackProbe":{
            "mutation":"same track id but changed track object/name after document snapshot",
            "actualBoundSourceLiveMidi":stale_probe(),
        },
        "safeConversionMatrix":{
            "mixedAudio":"refuse before any move/render; do not drop or reinterpret audio clips",
            "unknownVendorFields":"unrelated vendor/unknown passthrough fields do not themselves refuse structural conversion or patch binding and must be preserved",
            "unknownForgePrefixedFields":"org.rizzdaw.forge-* fields other than the two published automation/rack keys refuse as unresolved Forge inputs",
            "staleIdentity":"same-ID but nonidentical track snapshots refuse before MIDI/patch compilation",
            "disabledSlot":"disabled is not a patch-syntax failure; binding succeeds, but live use/patch edit policy refuses or yields no Patch according to the exact host path",
            "multipleClips":"1–256 editable synth clips are structural candidates; 0 or 257+ refuse before conversion",
        },
        "boundaries":[
            "structural candidate means only that conversion may proceed to actual print preflight; it is not permission to write media or mutate the document",
            "unknown pattern fields can pass this narrow structural mirror but may still fail real synth compilation/preflight",
            "CLI-only disabled-slot policy is source-inspected and labeled static because this lane does not add apps/rizzdaw-cli as a dependency",
            "no Studio behavior is changed and no user project is opened or modified"
        ]
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
}
