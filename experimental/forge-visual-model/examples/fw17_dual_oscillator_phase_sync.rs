use rizz_dsp::forge::Seed;
use rizz_dsp::forge::osc::{Osc, OscParams, Oscillator, Warp};
use rizz_dsp::forge::recipes;
use rizz_dsp::forge::tables::{TableBank, Tables};
use rizz_vm::forge::analysis::Frames;
use serde_json::{Value, json};
use std::sync::Arc;

const CYCLE: usize = 2048;
const CANONICAL_STEP: f64 = 1.0 / CYCLE as f64;
const MUSICAL_STEP: f64 = 440.0 / 48000.0;

fn bank() -> Arc<Tables> {
    let recipe = recipes::find("Basic").expect("Basic recipe");
    Tables::build(&recipe.frames()).expect("Basic tables")
}

fn params(pos: f32, warp: Warp, amount: f32, unison: u8, detune: f32, random: f32) -> OscParams {
    OscParams {
        pos,
        warp,
        amount,
        unison,
        detune_cents: detune,
        curve: 1.0,
        spread: 0.0,
        blend: 0.5,
        random,
    }
}

fn seed() -> Seed {
    Seed {
        note_tick: 960,
        key: 60,
    }
}

fn render(bank: &Tables, p: OscParams, step: f64, samples: usize, seed: Seed) -> Vec<f32> {
    let mut osc = Osc::default();
    osc.reset(seed);
    (0..samples).map(|_| osc.next(bank, step, p)[0]).collect()
}

fn series_metrics(reference: &[f32], actual: &[f32]) -> Value {
    let n = reference.len().min(actual.len());
    let mut bit_equal = 0;
    let mut first_diff = None;
    let mut max_abs_error = 0.0f32;
    let mut sum_sq = 0.0f64;
    let mut ref_energy = 0.0f64;
    let mut actual_energy = 0.0f64;
    let mut cross = 0.0f64;
    for i in 0..n {
        let (a, b) = (reference[i], actual[i]);
        if a.to_bits() == b.to_bits() {
            bit_equal += 1;
        } else if first_diff.is_none() {
            first_diff = Some(i);
        }
        let error = b - a;
        max_abs_error = max_abs_error.max(error.abs());
        sum_sq += f64::from(error * error);
        ref_energy += f64::from(a * a);
        actual_energy += f64::from(b * b);
        cross += f64::from(a * b);
    }
    json!({
        "sampleCount":n,
        "bitEqualCount":bit_equal,
        "bitEqualRatio":bit_equal as f64/n as f64,
        "firstDifferentIndex":first_diff,
        "maxAbsError":max_abs_error,
        "rmsError":(sum_sq/n as f64).sqrt(),
        "correlation":if ref_energy>0.0&&actual_energy>0.0 {Some(cross/(ref_energy.sqrt()*actual_energy.sqrt()))} else {None},
        "referenceMaxAbs":reference[..n].iter().copied().fold(0.0f32,|a,b|a.max(b.abs())),
        "actualMaxAbs":actual[..n].iter().copied().fold(0.0f32,|a,b|a.max(b.abs())),
    })
}

fn first_samples(samples: &[f32]) -> Vec<f32> {
    samples.iter().take(16).copied().collect()
}

fn linear_at(samples: &[f32], x: f64) -> f32 {
    let max = (samples.len() - 1) as f64;
    let x = x.clamp(0., max);
    let i = x.floor() as usize;
    let frac = (x - i as f64) as f32;
    let next = (i + 1).min(samples.len() - 1);
    samples[i] + frac * (samples[next] - samples[i])
}

fn main() -> Result<(), String> {
    let bank = bank();
    let recipe = recipes::find("Basic").expect("Basic recipe");
    let frames = Frames::build(recipe);
    let preview0 = frames.samples(0.0);
    let preview_half = frames.samples(0.5);
    let seed = seed();

    let base_params = params(0.0, Warp::None, 0.0, 1, 0.0, 0.0);
    let canonical_actual = render(&bank, base_params, CANONICAL_STEP, CYCLE, seed);
    let canonical_metrics = series_metrics(&preview0, &canonical_actual);

    let musical_len = (1.0 / MUSICAL_STEP).ceil() as usize + 2;
    let musical_actual = render(&bank, base_params, MUSICAL_STEP, musical_len, seed);
    let resampled: Vec<f32> = (0..CYCLE)
        .map(|i| linear_at(&musical_actual, i as f64 / CYCLE as f64 / MUSICAL_STEP))
        .collect();
    let musical_metrics = series_metrics(&preview0, &resampled);
    let direct_timebase_metrics = series_metrics(&preview0, &musical_actual);

    let same_a = render(&bank, base_params, CANONICAL_STEP, CYCLE, seed);
    let same_b = render(&bank, base_params, CANONICAL_STEP, CYCLE, seed);
    let same_metrics = series_metrics(&same_a, &same_b);

    let alt_seed = Seed {
        note_tick: 1920,
        key: 61,
    };
    let random0_alt = render(&bank, base_params, CANONICAL_STEP, CYCLE, alt_seed);
    let random0_seed_independent = series_metrics(&same_a, &random0_alt);

    let mut random_half_params = base_params;
    random_half_params.random = 0.5;
    let random_half = render(&bank, random_half_params, CANONICAL_STEP, CYCLE, seed);
    let random_half_metrics = series_metrics(&same_a, &random_half);
    let random_half_alt = render(&bank, random_half_params, CANONICAL_STEP, CYCLE, alt_seed);
    let random_half_seed_metrics = series_metrics(&random_half, &random_half_alt);

    let mut latch_osc = Osc::default();
    latch_osc.reset(seed);
    let mut latched = Vec::new();
    for _ in 0..64 {
        latched.push(latch_osc.next(&bank, CANONICAL_STEP, random_half_params)[0]);
    }
    let mut zero_after_start = random_half_params;
    zero_after_start.random = 0.0;
    for _ in 64..CYCLE {
        latched.push(latch_osc.next(&bank, CANONICAL_STEP, zero_after_start)[0]);
    }
    let random_latch_metrics = series_metrics(&random_half, &latched);

    let pos_half_params = params(0.5, Warp::None, 0.0, 1, 0.0, 0.0);
    let osc1 = render(&bank, base_params, CANONICAL_STEP, CYCLE, seed);
    let osc2 = render(&bank, pos_half_params, CANONICAL_STEP, CYCLE, seed);
    let level1 = 0.5f32;
    let level2 = 0.25f32;
    let actual_mix: Vec<f32> = osc1
        .iter()
        .zip(&osc2)
        .map(|(a, b)| level1 * a + level2 * b)
        .collect();
    let preview_mix: Vec<f32> = preview0
        .iter()
        .zip(&preview_half)
        .map(|(a, b)| level1 * a + level2 * b)
        .collect();
    let coherent_mix_metrics = series_metrics(&preview_mix, &actual_mix);

    let sync_params = params(0.0, Warp::Sync, 0.5, 1, 0.0, 0.0);
    let sync = render(&bank, sync_params, CANONICAL_STEP, CYCLE, seed);
    let sync_vs_source = series_metrics(&canonical_actual, &sync);
    let sync_aa = render(
        &bank,
        params(0.0, Warp::SyncAa, 0.5, 1, 0.0, 0.0),
        CANONICAL_STEP,
        CYCLE,
        seed,
    );
    let sync_aa_vs_pre_aa = series_metrics(&sync, &sync_aa);
    let sync_amount_zero = render(
        &bank,
        params(0.0, Warp::Sync, 0.0, 1, 0.0, 0.0),
        CANONICAL_STEP,
        CYCLE,
        seed,
    );
    let sync_zero_identity = series_metrics(&canonical_actual, &sync_amount_zero);

    let detune0 = render(
        &bank,
        params(0.0, Warp::None, 0.0, 1, 0.0, 0.0),
        CANONICAL_STEP,
        CYCLE,
        seed,
    );
    let detune100_unison1 = render(
        &bank,
        params(0.0, Warp::None, 0.0, 1, 100.0, 0.0),
        CANONICAL_STEP,
        CYCLE,
        seed,
    );
    let detune_unison1_identity = series_metrics(&detune0, &detune100_unison1);
    let unison4 = render(
        &bank,
        params(0.0, Warp::None, 0.0, 4, 50.0, 0.0),
        CANONICAL_STEP,
        CYCLE,
        seed,
    );
    let unison4_vs_preview = series_metrics(&preview0, &unison4);

    let output = json!({
        "fixture":"fw17-dual-oscillator-phase-sync",
        "schema":1,
        "source":"canonical rizz-dsp Osc oracle plus rizz-vm canonical Frames preview; measurement oracle only, no production DSP/UI implementation",
        "measurementSetup":{
            "table":"Basic",
            "canonicalStepCyclesPerSample":CANONICAL_STEP,
            "musicalStepCyclesPerSample":MUSICAL_STEP,
            "musicalPitchHzAt48k":440.0,
            "cycleSamples":CYCLE,
            "seed":{"noteTick":960,"key":60},
            "randomZeroPhaseLaw":"voice-start seeded phases are multiplied by oscN.random once; random0 therefore aligns every lane at phase zero for the first sample",
        },
        "singleOscillatorPreviewFidelity":{
            "canonicalTimebaseMetrics":canonical_metrics,
            "canonicalFirst16":first_samples(&canonical_actual),
            "previewFirst16":first_samples(&preview0),
            "musicalRateResampledMetrics":musical_metrics,
            "musicalRateDirectIndexComparisonMetrics":direct_timebase_metrics,
            "directComparisonBoundary":"direct index comparison is intentionally a negative control: canonical previews are normalized cycle shapes, not sample-rate timebases",
        },
        "dualOscillatorPhase":{
            "sameParamsSameSeedMetrics":same_metrics,
            "randomZeroDifferentSeedMetrics":random0_seed_independent,
            "randomHalfSameSeedVsZeroMetrics":random_half_metrics,
            "randomHalfDifferentSeedMetrics":random_half_seed_metrics,
            "randomLatchAfterStartMetrics":random_latch_metrics,
            "coherentWeightedMixMetrics":coherent_mix_metrics,
            "mixLevels":{"osc1":level1,"osc2":level2},
            "boundary":"both table oscillators are reset from the same voice seed and receive the same pitch cycle rate; Forge exposes no deterministic oscN phase-offset control, and oscN.pos is table morph position rather than phase",
        },
        "syncWarp":{
            "mode":"sync",
            "amount":0.5,
            "preAaReadLaw":"readPhase=carrierPhase*(1+7*amount), so amount0.5 multiplies read phase by4.5; it is self-warp phase scaling, not oscillator-to-oscillator slave sync",
            "syncVsUnwarpedMetrics":sync_vs_source,
            "syncAaVsPreAaMetrics":sync_aa_vs_pre_aa,
            "amountZeroIdentityMetrics":sync_zero_identity,
            "syncFirst16":first_samples(&sync),
            "crossOscillatorSlaveSync":"unavailable: no oscillator reset/master-phase input or dual-oscillator sync contract exists",
        },
        "unisonDetuneLimits":{
            "unison1Detune100VsDetune0Metrics":detune_unison1_identity,
            "unison4Detune50VsSinglePreviewMetrics":unison4_vs_preview,
            "boundary":"detune affects lanes inside a unison stack, not relative pitch between osc1 and osc2; at unison1 it is inert, and unison stacks include phase scatter/coherence normalization not represented by the single-frame source preview",
        },
        "firstSamples":{
            "randomHalf":first_samples(&random_half),
            "randomHalfDifferentSeed":first_samples(&random_half_alt),
            "weightedPreviewMix":first_samples(&preview_mix),
            "weightedActualMix":first_samples(&actual_mix),
            "unison4":first_samples(&unison4),
        },
        "unavailable":[
            "a truthful dual-oscillator phase/beat preview cannot be derived from the two independent normalized frame thumbnails when random phase, unison scatter, levels, stereo pan or warp state matter",
            "classic slave sync between osc1 and osc2 is unavailable; sync/sync-aa warp is self phase multiplication only",
            "no deterministic user phase-offset or phase-reset control exists in the Forge descriptor set",
            "these oracle measurements are not a combined-waveform UI contract and do not implement one"
        ]
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|e| e.to_string())?
    );
    Ok(())
}
