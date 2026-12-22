use rizz_core::{
    Clip, ClipId, DeviceId, MediaId, NativeInstrumentSlot, Passthrough, Rgb, Ticks, Track, TrackId,
};
use rizz_engine::forge_patch::RecipeBanks;
use rizz_engine::forge_print::BoundSource;
use serde_json::{Value, json};

fn clip(fields: Value) -> Clip {
    Clip::new(ClipId::new(), MediaId::new(), Ticks::ZERO, Ticks(3840))
        .unwrap()
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn pattern_clip() -> Clip {
    clip(
        json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[]}}}),
    )
}

fn track(clips: Vec<Clip>, passthrough: Value, native: Option<NativeInstrumentSlot>) -> Track {
    let mut track = Track::new(TrackId::new(), "FW23", Rgb::new(1, 2, 3))
        .with_passthrough(Passthrough::from_json(passthrough.to_string()))
        .with_native_instrument(native);
    for clip in clips {
        track = track.with_clip(clip.into());
    }
    track
}

fn slot(patch_json: &str) -> NativeInstrumentSlot {
    NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: patch_json.into(),
    }
}

fn conversion_precheck(track: &Track) -> Value {
    let fields: Value =
        serde_json::from_str(track.passthrough().as_json().unwrap_or("{}")).unwrap();
    if track.native_instrument().is_some() || fields.get("org.rizzdaw.forge").is_some() {
        return json!({
            "eligible":false,
            "stage":"conversion-track",
            "sourcePredicate":"track.native_instrument().is_some() || fields.get(\"org.rizzdaw.forge\").is_some()",
            "error":"Cannot replace an existing instrument",
        });
    }
    if !(1..=256).contains(&track.clips().len()) {
        return json!({
            "eligible":false,
            "stage":"print-shadow",
            "sourcePredicate":"!(1..=256).contains(&clips.len())",
            "error":"Expected 1–256 instrument clips",
        });
    }
    if let Err(error) = rizz_engine::freeze::ensure_editable(track) {
        return json!({
            "eligible":false,
            "stage":"print-shadow",
            "sourcePredicate":"rizz_engine::freeze::ensure_editable(track)",
            "error":error,
        });
    }
    for clip in track.clips() {
        let fields: Value =
            serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}")).unwrap();
        if fields["org.rizzdaw.pattern"]["instrument"] != "synth"
            || fields.get("org.rizzdaw.freeze").is_some()
            || fields.get("org.rizzdaw.flow-freeze").is_some()
            || fields.get(rizz_engine::forge_score::KEY).is_some()
        {
            return json!({
                "eligible":false,
                "stage":"print-shadow",
                "sourcePredicate":"pattern instrument != synth || org.rizzdaw.freeze || org.rizzdaw.flow-freeze || forge score key",
                "error":"Convert only editable synth clips on a dedicated track",
            });
        }
    }
    json!({
        "eligible":true,
        "stage":"structural-preflight-only",
        "sourcePredicate":"no existing native/opaque slot; 1–256 editable nonfrozen clips; every clip has pattern.instrument == synth and no freeze/flow-freeze/forge-score key",
        "error":null,
    })
}

fn clip_case(name: &str, fields: Value) -> (String, Track) {
    (name.into(), track(vec![clip(fields)], json!({}), None))
}

fn bind_probe(track: &Track, patch_json: &str) -> Value {
    let slot = slot(patch_json);
    let mut banks = RecipeBanks::default();
    match BoundSource::for_project(track, &slot, &mut banks) {
        Ok(_) => json!({"accepted":true,"errorKind":null,"error":null}),
        Err(error) => json!({
            "accepted":false,
            "errorKind":format!("{:?}",error.kind()),
            "error":error.to_string(),
        }),
    }
}

fn main() {
    let valid_patch = r#"{"set":{},"version":1}"#;
    let native_track = track(vec![pattern_clip()], json!({}), Some(slot(valid_patch)));
    let opaque_slot_track = track(
        vec![pattern_clip()],
        json!({"org.rizzdaw.forge":{"id":"opaque","enabled":true,"patch":valid_patch}}),
        None,
    );
    let mut rendered = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[]}}});
    rendered[rizz_engine::forge_score::KEY] = json!({"clips":[]});
    let frozen = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth"},"org.rizzdaw.freeze":{"version":1,"instrument":"synth"}});
    let cases = [
        clip_case(
            "editable-synth-candidate",
            json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[]}}}),
        ),
        ("real-native-slot".into(), native_track),
        ("opaque-rendered-native-slot".into(), opaque_slot_track),
        clip_case("rendered-synth-recipe-print", rendered),
        clip_case(
            "mixed-audio-or-missing-pattern",
            json!({"vendor.audio":"keep"}),
        ),
        clip_case("frozen-editable-synth", frozen),
        clip_case("empty-clip-metadata", json!({})),
    ];
    let conversion_cases = cases.iter().map(|(name, track)| {
        let precheck = conversion_precheck(track);
        json!({
            "name":name,
            "clipCount":track.clips().len(),
            "hasNativeInstrument":track.native_instrument().is_some(),
            "isFrozen":rizz_engine::freeze::is_frozen(track),
            "precheck":precheck,
            "nonDestructiveGuidance":if precheck["eligible"].as_bool().unwrap() {
                "eligible only for off-thread conversion preflight; original clips/media/track identities remain unchanged until host verification and one atomic revision-checked edit"
            } else {
                "do not convert, move, overwrite or delete source data; surface the exact refusal and preserve the original track/clip/passthrough"
            },
        })
    }).collect::<Vec<_>>();

    let empty_track = track(vec![pattern_clip()], json!({}), None);
    let forge_extension_track = track(
        vec![pattern_clip()],
        json!({"org.rizzdaw.forge-custom":{"x":1}}),
        None,
    );
    let bind_cases = [
        ("missing-empty-patch", &empty_track, ""),
        ("malformed-patch-json", &empty_track, "{"),
        ("noncanonical-patch-json-whitespace", &empty_track, "{ \"version\": 1, \"set\": {} }"),
        ("unknown-patch-control", &empty_track, r#"{"set":{"not-a-control":1},"version":1}"#),
        ("valid-canonical-empty-set", &empty_track, valid_patch),
        ("unresolved-forge-input-extension", &forge_extension_track, valid_patch),
    ].into_iter().map(|(name, track, patch)| {
        json!({"name":name,"patchJson":patch,"actualBoundSourceForProject":bind_probe(track, patch)})
    }).collect::<Vec<_>>();

    let output = json!({
        "fixture":"fw23-slot-recipe-patch-eligibility",
        "schema":1,
        "source":"static inspection of apps/rizzdaw-cli/src/forge.rs conversion_track/print_shadow ordering plus direct execution of public rizz-engine BoundSource::for_project patch/input predicates on synthetic open fixtures",
        "conversionCases":conversion_cases,
        "patchBindingCases":bind_cases,
        "integrationGuidance":[
            "treat an existing typed native slot or passthrough org.rizzdaw.forge as already-owned by Forge; never layer a second conversion",
            "treat a clip carrying the canonical Forge score key as a rendered compatibility print, not an editable synth recipe",
            "treat missing/malformed/noncanonical patch JSON as a patch-binding refusal before print planning; do not substitute Basic or a factory preset",
            "conversion eligibility is only structural preflight: actual conversion still requires print preflight/render, verification, rollback ownership and one same-revision atomic host edit",
        ],
        "boundaries":[
            "this oracle inspects exact conversion predicates and directly exercises public patch binding; it does not write media, render a print or mutate a document",
            "conversion_precheck mirrors the ordering in apps/rizzdaw-cli/src/forge.rs because the CLI crate is outside this lane's pinned dev dependency surface",
            "a positive structural result is not permission to convert: unresolved inputs, invalid validation, print budget/media failures or stale host revisions can still refuse",
            "no Studio behavior is changed and no user project is opened or modified"
        ]
    });
    println!("{}", serde_json::to_string_pretty(&output).unwrap());
}
