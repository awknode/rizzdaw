use rizz_dsp::forge::Seed;
use rizz_dsp::forge::osc::{Osc, OscParams, Oscillator, Warp};
use rizz_dsp::forge::recipes;
use rizz_dsp::forge::tables::{TableBank, Tables};
use serde_json::{Value, json};
use std::sync::Arc;

const SAMPLES: usize = 256;
const STEP: f64 = 1.0 / 256.0;

fn bank() -> Arc<Tables> {
    let recipe = recipes::find("Basic").expect("Basic recipe");
    Tables::build(&recipe.frames()).expect("Basic tables")
}

fn params(warp: Warp, amount: f32) -> OscParams {
    OscParams {
        pos: 0.0,
        warp,
        amount,
        unison: 1,
        detune_cents: 0.0,
        curve: 1.0,
        spread: 0.0,
        blend: 0.0,
        random: 0.0,
    }
}

fn render(bank: &Tables, warp: Warp, amount: f32, step: f64, samples: usize) -> Vec<f32> {
    let mut osc = Osc::default();
    osc.reset(Seed {
        note_tick: 960,
        key: 60,
    });
    let p = params(warp, amount);
    (0..samples).map(|_| osc.next(bank, step, p)[0]).collect()
}

fn render_with_random(bank: &Tables, random: f32, key: u8, samples: usize) -> Vec<f32> {
    let mut osc = Osc::default();
    osc.reset(Seed {
        note_tick: 960,
        key,
    });
    let mut p = params(Warp::None, 0.0);
    p.random = random;
    (0..samples).map(|_| osc.next(bank, STEP, p)[0]).collect()
}

fn render_pair(
    bank: &Tables,
    warp: Warp,
    amount: f32,
    step: f64,
    samples: usize,
) -> (Vec<f32>, Vec<f32>) {
    (
        render(bank, Warp::None, 0.0, step, samples),
        render(bank, warp, amount, step, samples),
    )
}

fn metrics(source: &[f32], post: &[f32]) -> Value {
    let mut identical = 0;
    let mut nonzero = 0;
    let mut max_abs = 0.0f32;
    let mut first_diff = None;
    for (i, (a, b)) in source.iter().zip(post).enumerate() {
        if a.to_bits() == b.to_bits() {
            identical += 1;
        } else {
            nonzero += 1;
            if first_diff.is_none() {
                first_diff = Some(i);
            }
        }
        max_abs = max_abs.max((a - b).abs());
    }
    json!({
        "sampleCount":source.len(),
        "identicalBitCount":identical,
        "differentBitCount":source.len()-identical,
        "nonzeroDifferenceCount":nonzero,
        "firstDifferentIndex":first_diff,
        "maxAbsDifference":max_abs,
        "postAllFinite":post.iter().all(|x| x.is_finite()),
        "postAllZero":post.iter().all(|x| *x==0.0),
        "postConstantBits":post.windows(2).all(|pair| pair[0].to_bits()==pair[1].to_bits()),
    })
}

fn mode_name(warp: Warp) -> &'static str {
    match warp {
        Warp::None => "none",
        Warp::Bend => "bend",
        Warp::Sync => "sync",
        Warp::Mirror => "mirror",
        Warp::PulseWidth => "pulse-width",
        Warp::SyncAa => "sync-aa",
        Warp::MirrorAa => "mirror-aa",
    }
}

fn warp_modes() -> [Warp; 6] {
    [
        Warp::Bend,
        Warp::Sync,
        Warp::Mirror,
        Warp::PulseWidth,
        Warp::SyncAa,
        Warp::MirrorAa,
    ]
}

fn pre_aa_read(mode: &str, x: f64, amount: f64) -> Option<f64> {
    match mode {
        "none" => Some(x),
        "bend" => Some(x + amount * x * (1.0 - x)),
        "sync" | "sync-aa" => Some(x * (1.0 + 7.0 * amount)),
        "mirror" | "mirror-aa" => Some(x + amount * (2.0 * x.min(1.0 - x) - x)),
        "pulse-width" => {
            let width = 0.5 - 0.49 * amount;
            Some(if x < width {
                0.5 * x / width
            } else {
                0.5 + 0.5 * (x - width) / (1.0 - width)
            })
        }
        _ => None,
    }
}

fn phase_rows(mode: &str, amount: f64) -> Vec<Value> {
    [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0]
        .into_iter()
        .map(|phase| {
            json!({
                "phase":phase,
                "read":pre_aa_read(mode,phase,amount),
                "wrappedRead":pre_aa_read(mode,phase,amount).map(|x| x.rem_euclid(1.0)),
            })
        })
        .collect()
}

fn phase_metadata() -> Vec<Value> {
    [
        ("none", "x", "1", false),
        ("bend", "x + a*x*(1-x)", "conservative mip multiplier 1+a", false),
        ("sync", "x*(1+7a)", "1+7a", false),
        ("mirror", "x + a*(2*min(x,1-x)-x); rising slope 1+a, falling slope 1-3a", "conservative mip multiplier 1+a", false),
        ("pulse-width", "width=.5-.49a; x<width maps .5*x/width, otherwise .5+.5*(x-width)/(1-width)", "first-segment slope .5/width", false),
        ("sync-aa", "same pre-AA read as sync, then stateless two-read junction smoothing and rate-dependent dry bypass/blend", "no single memoryless output phase curve", true),
        ("mirror-aa", "same pre-AA read as mirror, then stateless two-read junction smoothing and rate-dependent dry bypass/blend", "no single memoryless output phase curve", true),
    ]
    .into_iter()
    .map(|(mode, formula, rate_truth, aa_unavailable)| {
        json!({
            "mode":mode,
            "canonicalReadPhaseLaw":formula,
            "rateTruth":rate_truth,
            "singleMemorylessDisplayCurveUnavailable":aa_unavailable,
            "amount05PhaseRows":phase_rows(mode,0.5),
        })
    })
    .collect()
}

fn comparison_row(
    bank: &Tables,
    warp: Warp,
    amount: f32,
    step: f64,
    samples: usize,
    include_arrays: bool,
) -> Value {
    let (source, post) = render_pair(bank, warp, amount, step, samples);
    let mut row = json!({
        "mode":mode_name(warp),
        "amount":amount,
        "stepCyclesPerSample":step,
        "metrics":metrics(&source,&post),
    });
    if include_arrays {
        row["source"] = json!(source);
        row["postWarp"] = json!(post);
    }
    row
}

fn reverse_vector(bank: &Tables, warp: Warp) -> Value {
    let amount = 0.25;
    let mut forward = Osc::default();
    forward.reset(Seed {
        note_tick: 960,
        key: 60,
    });
    let p = params(warp, amount);
    let cycle: Vec<f32> = (0..128)
        .map(|_| forward.next(bank, 1.0 / 128.0, p)[0])
        .collect();
    let mut reverse = Osc::default();
    reverse.reset(Seed {
        note_tick: 960,
        key: 60,
    });
    let reverse_out: Vec<f32> = (0..128)
        .map(|_| reverse.next(bank, -1.0 / 128.0, p)[0])
        .collect();
    let mismatches = reverse_out
        .iter()
        .enumerate()
        .filter(|(i, value)| value.to_bits() != cycle[(128 - i) % 128].to_bits())
        .count();
    json!({
        "mode":mode_name(warp),
        "amount":amount,
        "forwardSamples":128,
        "reverseBitMismatches":mismatches,
        "firstForward8":cycle[..8],
        "firstReverse8":reverse_out[..8],
    })
}

fn main() {
    let bank = bank();
    let source_a = render(&bank, Warp::None, 0.0, STEP, SAMPLES);
    let source_b = render(&bank, Warp::None, 0.0, STEP, SAMPLES);
    let source_repeat_mismatches = source_a
        .iter()
        .zip(&source_b)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();

    let amount_zero = warp_modes()
        .into_iter()
        .map(|warp| {
            let row = comparison_row(&bank, warp, 0.0, STEP, SAMPLES, false);
            json!({
                "mode":row["mode"],
                "identicalBitCount":row["metrics"]["identicalBitCount"],
                "differentBitCount":row["metrics"]["differentBitCount"],
                "truth":"zero amount is exact identity, not a flattened waveform",
            })
        })
        .collect::<Vec<_>>();

    let active = warp_modes()
        .into_iter()
        .map(|warp| comparison_row(&bank, warp, 0.5, STEP, SAMPLES, true))
        .collect::<Vec<_>>();

    let mut amount_sweeps = Vec::new();
    for warp in warp_modes() {
        for amount in [0.0, 0.25, 0.5, 1.0] {
            amount_sweeps.push(comparison_row(&bank, warp, amount, STEP, SAMPLES, false));
        }
    }

    let aa_high_rate = [Warp::SyncAa, Warp::MirrorAa]
        .into_iter()
        .map(|warp| {
            let mut row = comparison_row(&bank, warp, 1.0, 0.25, 128, false);
            row["truth"] = json!("canonical AA bypasses to the dry carrier when fastest warped rate reaches 0.5; bit equality here is dry bypass, not a flat warp curve");
            row
        })
        .collect::<Vec<_>>();

    let aa_mid_rate = [Warp::SyncAa, Warp::MirrorAa]
        .into_iter()
        .map(|warp| {
            let mut row = comparison_row(&bank, warp, 1.0, 0.06, 128, false);
            row["truth"] = json!("sync-aa fastest .48 enters the documented 0.4..0.5 dry crossfade; mirror-aa fastest .12 remains outside that dry crossfade");
            row
        })
        .collect::<Vec<_>>();

    let mut position_sweeps = Vec::new();
    for warp in warp_modes() {
        for pos in [0.0, 0.5, 1.0] {
            let mut source_params = params(Warp::None, 0.0);
            source_params.pos = pos;
            let mut warp_params = params(warp, 0.5);
            warp_params.pos = pos;
            let mut source_osc = Osc::default();
            let mut warp_osc = Osc::default();
            let seed = Seed {
                note_tick: 960,
                key: 60,
            };
            source_osc.reset(seed);
            warp_osc.reset(seed);
            let source: Vec<f32> = (0..SAMPLES)
                .map(|_| source_osc.next(&bank, STEP, source_params)[0])
                .collect();
            let post: Vec<f32> = (0..SAMPLES)
                .map(|_| warp_osc.next(&bank, STEP, warp_params)[0])
                .collect();
            position_sweeps.push(json!({
                "mode":mode_name(warp),
                "amount":0.5,
                "position":pos,
                "metrics":metrics(&source,&post),
            }));
        }
    }

    let random_phase_vectors = [0.0, 0.5, 1.0]
        .into_iter()
        .map(|random| {
            json!({
                "random":random,
                "key60First8":render_with_random(&bank,random,60,8),
                "key61First8":render_with_random(&bank,random,61,8),
            })
        })
        .collect::<Vec<_>>();

    let output = json!({
        "fixture":"fw10-oscillator-warp-comparison",
        "schema":1,
        "source":"canonical rizz-dsp Basic recipe tables and Osc processor; visual crate records exact warp/phase metadata and comparison geometry but does not implement oscillator DSP",
        "canonicalOracle":{
            "sourceRepeatBitsMismatched":source_repeat_mismatches,
            "amountZeroIdentity":amount_zero,
            "comparisonMethod":"two independent canonical Osc instances reset with the same seed, random=0, pos=0, unison=1 and identical step stream; Warp::None is the source lane",
        },
        "metadata":{
            "warpModeOrder":["none","bend","sync","mirror","pulse-width","sync-aa","mirror-aa"],
            "amountDescriptor":{"keySuffix":"warp.amount","unit":"r","minimum":0.0,"maximum":1.0,"default":0.0,"taper":"linear"},
            "positionDescriptor":{"keySuffix":"pos","unit":"r","minimum":0.0,"maximum":1.0,"default":0.0,"truth":"table morph position, not oscillator phase"},
            "phaseMetadata":{
                "phaseOffsetControl":null,
                "randomScatterTruth":"oscN.random scales seeded initial phases once at voice start; it is voice randomization, not a deterministic phase-offset display parameter",
                "seededPhaseTruth":"initial lane phases are note-seeded; random=0 pins them to zero for these comparison vectors",
            },
            "readPhaseMappings":phase_metadata(),
        },
        "cycle":{
            "recipe":"Basic",
            "position":0.0,
            "seed":{"noteTick":960,"key":60},
            "stepCyclesPerSample":STEP,
            "samples":SAMPLES,
            "modes":active,
        },
        "amountSweeps":amount_sweeps,
        "positionSweeps":position_sweeps,
        "randomPhaseVectors":random_phase_vectors,
        "aaRateVectors":{
            "highRate025":aa_high_rate,
            "midRate006":aa_mid_rate,
        },
        "reverseVectors":[reverse_vector(&bank,Warp::SyncAa),reverse_vector(&bank,Warp::MirrorAa)],
        "unavailable":[
            {"case":"single memoryless post-warp phase/output curve for sync-aa or mirror-aa","reason":"AA modes combine a primary read with a second junction read and rate-dependent dry crossfade/bypass; a flat or identical curve must not be mislabeled as warp truth"},
            {"case":"deterministic host-visible oscillator phase offset","reason":"Forge exposes no phase-offset parameter; seeded phase and random scatter are voice state"},
            {"case":"single post-warp waveform for unison greater than one","reason":"lanes have independent seeded phases/detune rates plus stereo normalization and coherence history"},
            {"case":"unwarped source truth inferred by reversing post-warp audio","reason":"warp read mapping and table interpolation are not invertible after clamping, wrapping, AA blending or mip selection"},
            {"case":"private warp phase internals as stable API","reason":"the comparison pins canonical behavior for display, but does not expose or create a host ABI"},
        ],
    });
    println!("{}", serde_json::to_string_pretty(&output).expect("json"));
}
