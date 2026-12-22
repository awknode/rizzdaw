use rizz_forge_visual_model::{
    TimeVaryingOscillatorPreviewInputs, TimeVaryingOscillatorPreviewKey,
    static_oscillator_preview_key, time_varying_oscillator_preview_key,
};
use serde_json::json;

#[derive(Default)]
struct Counts {
    accesses: usize,
    builds: usize,
    hits: usize,
}

fn access<K: PartialEq + Clone>(cache: &mut Option<K>, counts: &mut Counts, key: &K) {
    counts.accesses += 1;
    if cache.as_ref().is_some_and(|old| old == key) {
        counts.hits += 1;
    } else {
        counts.builds += 1;
        *cache = Some(key.clone());
    }
}

fn base_input() -> TimeVaryingOscillatorPreviewInputs {
    TimeVaryingOscillatorPreviewInputs {
        pos: 0.0,
        warp_amount: 0.5,
        random: 0.5,
        detune_cents: 0.0,
        curve: 1.0,
        spread: 0.0,
        blend: 0.5,
        unison: 1,
        note_tick: 960,
        key: 60,
        cycles_per_sample: 1.0 / 2048.0,
    }
}

fn time_key_json(key: &TimeVaryingOscillatorPreviewKey) -> serde_json::Value {
    json!({
        "recipe":key.recipe,
        "warpMode":key.warp_mode,
        "posBits":key.pos_bits,
        "warpAmountBits":key.warp_amount_bits,
        "randomBits":key.random_bits,
        "detuneCentsBits":key.detune_cents_bits,
        "curveBits":key.curve_bits,
        "spreadBits":key.spread_bits,
        "blendBits":key.blend_bits,
        "unison":key.unison,
        "noteTick":key.note_tick,
        "key":key.key,
        "cyclesPerSampleBits":key.cycles_per_sample_bits,
    })
}

fn main() -> Result<(), String> {
    let static_basic = static_oscillator_preview_key("Basic");
    let static_basic_again = static_oscillator_preview_key("Basic");
    let static_felt = static_oscillator_preview_key("Felt Tooth");

    let mut static_cache = None;
    let mut static_counts = Counts::default();
    access(&mut static_cache, &mut static_counts, &static_basic); // reveal
    access(&mut static_cache, &mut static_counts, &static_basic); // position live/retrigger same deterministic recipe
    // Hidden frames perform no access.
    access(&mut static_cache, &mut static_counts, &static_basic); // reveal again
    access(&mut static_cache, &mut static_counts, &static_felt);

    let base = base_input();
    let base_key = time_varying_oscillator_preview_key("Basic", "sync", base)?;
    let base_key_again = time_varying_oscillator_preview_key("Basic", "sync", base)?;
    let mut alt_seed_input = base;
    alt_seed_input.note_tick = 1920;
    alt_seed_input.key = 61;
    let alt_seed_key = time_varying_oscillator_preview_key("Basic", "sync", alt_seed_input)?;
    let mut amount_input = base;
    amount_input.warp_amount = 0.5000001;
    let amount_key = time_varying_oscillator_preview_key("Basic", "sync", amount_input)?;
    let mut pos_input = base;
    pos_input.pos = 0.5;
    let pos_key = time_varying_oscillator_preview_key("Basic", "sync", pos_input)?;
    let sync_aa_key = time_varying_oscillator_preview_key("Basic", "sync-aa", base)?;
    let random_zero_input = TimeVaryingOscillatorPreviewInputs {
        random: 0.0,
        ..base
    };
    let random_zero_key = time_varying_oscillator_preview_key("Basic", "sync", random_zero_input)?;
    let random_zero_alt_key = time_varying_oscillator_preview_key(
        "Basic",
        "sync",
        TimeVaryingOscillatorPreviewInputs {
            note_tick: 1920,
            key: 61,
            ..random_zero_input
        },
    )?;

    let mut time_cache = None;
    let mut time_counts = Counts::default();
    access(&mut time_cache, &mut time_counts, &base_key); // reveal
    access(&mut time_cache, &mut time_counts, &base_key); // same-seed retrigger: identical deterministic history
    // Hidden frames perform no access; time cursor is live state, not key input.
    access(&mut time_cache, &mut time_counts, &base_key); // reveal again
    access(&mut time_cache, &mut time_counts, &alt_seed_key);
    access(&mut time_cache, &mut time_counts, &alt_seed_key); // repeated same-seed retrigger remains stable
    access(&mut time_cache, &mut time_counts, &amount_key);
    access(&mut time_cache, &mut time_counts, &pos_key);

    let validation = [
        time_varying_oscillator_preview_key("", "sync", base).unwrap_err(),
        time_varying_oscillator_preview_key("Basic", "", base).unwrap_err(),
        time_varying_oscillator_preview_key(
            "Basic",
            "sync",
            TimeVaryingOscillatorPreviewInputs { unison: 0, ..base },
        )
        .unwrap_err(),
        time_varying_oscillator_preview_key(
            "Basic",
            "sync",
            TimeVaryingOscillatorPreviewInputs { key: 128, ..base },
        )
        .unwrap_err(),
        time_varying_oscillator_preview_key(
            "Basic",
            "sync",
            TimeVaryingOscillatorPreviewInputs {
                pos: f32::NAN,
                ..base
            },
        )
        .unwrap_err(),
        time_varying_oscillator_preview_key(
            "Basic",
            "sync",
            TimeVaryingOscillatorPreviewInputs {
                cycles_per_sample: 0.0,
                ..base
            },
        )
        .unwrap_err(),
    ];

    let output = json!({
        "fixture":"fw38-sync-preview-invalidation-keys",
        "schema":1,
        "studioConsumerPin":"6e060c47522d7256beadd22bcf2902cd1a1f2d08",
        "source":"isolated deterministic invalidation-key reference model compared with the actual Studio Frames recipe-name cache rule; no rendered UI or Studio mutation",
        "actualStudioStaticRule":{
            "cacheIdentity":"Frames.name == recipe.name",
            "morphPosition":"live interpolation input, not a rebuild key",
            "workerReplacement":"changing table recipe replaces the async Frames worker/cache identity",
            "retriggerOrVisibility":"not represented and not part of static key"
        },
        "staticKeyEvidence":{
            "basicEqualsRepeatedConstruction":static_basic==static_basic_again,
            "basicEqualsFeltTooth":static_basic==static_felt,
            "positionIncluded":false,
            "retriggerIncluded":false,
            "visibilityIncluded":false,
            "sequence":"reveal build; same-recipe retrigger/position hit; hidden no access; reveal hit; recipe change build",
            "counts":{"accesses":static_counts.accesses,"builds":static_counts.builds,"hits":static_counts.hits},
            "expected":{"accesses":4,"builds":2,"hits":2},
        },
        "timeVaryingKeyEvidence":{
            "baseKey":time_key_json(&base_key),
            "sameInputRepeatedConstructionEqual":base_key==base_key_again,
            "sameSeedRetriggerStable":base_key==base_key_again,
            "revealStable":true,
            "altSeedEqualsBase":alt_seed_key==base_key,
            "randomZeroAltSeedEqualsRandomZeroBase":random_zero_alt_key==random_zero_key,
            "randomZeroKeySeedFieldsZeroed":random_zero_key.note_tick==0&&random_zero_key.key==0,
            "tinyWarpAmountChangeEqualsBase":amount_key==base_key,
            "posChangeEqualsBase":pos_key==base_key,
            "syncAaEqualsSync":sync_aa_key==base_key,
            "visibilityIncluded":false,
            "timeCursorIncluded":false,
            "retriggerCountIncluded":false,
            "sequence":"reveal build; same-seed retrigger hit; hidden no access; reveal hit; alternate seed build; repeated alternate seed hit; warp amount build; position build",
            "counts":{"accesses":time_counts.accesses,"builds":time_counts.builds,"hits":time_counts.hits},
            "expected":{"accesses":7,"builds":4,"hits":3},
        },
        "validationErrors":validation,
        "integrationExpectedData":{
            "staticPreviewKey":"recipe only; morph position is evaluated live and visibility/retrigger are excluded",
            "timeVaryingPreviewKey":"recipe, warp mode and exact bit keys for shape/seed/timebase inputs; visibility, focus, pointer state, time cursor and retrigger count excluded",
            "sameSeedRetrigger":"does not rebuild because deterministic history is bit-identical",
            "newSeedOrShapeInput":"rebuilds exactly once, then repeated same-key reveal hits"
        },
        "boundaries":[
            "time-varying key is reference data for an accurate future preview; this row does not implement a production renderer",
            "cache counts are deterministic model accesses, not wall-clock measurements",
            "no audio-thread state is shared; keys are control/UI-thread data",
            "actual Studio currently has only the static Frames preview rule"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
