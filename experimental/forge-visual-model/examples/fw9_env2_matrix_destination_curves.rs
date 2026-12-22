use rizz_dsp::forge::env::{Adsr, Env, Envelope, Retrigger};
use rizz_dsp::forge::matrix::{Destination, Matrix, ModMatrix, Route, Source, TrackInput};
use rizz_dsp::forge::params::{Registry, Taper, V1};
use rizz_forge_visual_model::{
    AdsrControlValues, EnvelopeStage, inverse_stage_progress, segment_frame_count, shape,
};
use rizz_vm::forge::analysis::EnvelopeShape;
use rizz_vm::forge::modulation::destinations;
use rizz_vm::forge::{Draft, Target};
use serde_json::{Value, json};

const CANONICAL_PREVIEW_RATE: u32 = 1200;

fn target() -> Target {
    Target {
        track: rizz_core::TrackId::new(),
        slot: rizz_core::DeviceId::new(),
        revision: 1,
    }
}

fn empty_draft() -> Draft {
    Draft::new(target(), json!({"version":1,"set":{}})).expect("empty draft")
}

fn custom_draft() -> Draft {
    let mut draft = empty_draft();
    for (key, value) in [
        ("env2.attack", 0.5),
        ("env2.decay", 0.1),
        ("env2.sustain", 0.4),
        ("env2.release", 0.3),
        ("env2.attack_curve", 50.0),
        ("env2.decay_curve", -50.0),
        ("env2.release_curve", 25.0),
    ] {
        draft.set_plain(key, value).expect("custom env2 scalar");
    }
    draft
        .set("env2.retrigger", json!("legato"))
        .expect("custom env2 retrigger");
    draft
}

fn env_values(shape: &EnvelopeShape) -> Adsr {
    Adsr {
        attack_s: shape.attack_s,
        decay_s: shape.decay_s,
        sustain: shape.sustain,
        release_s: shape.release_s,
        curves: shape.curves,
    }
}

fn matrix_destination(key: &str, ramp_samples: u32) -> Destination {
    let descriptor = V1::get(key).expect("destination descriptor");
    Destination {
        id: V1.resolve(key).expect("destination id"),
        min: f64::from(descriptor.min),
        max: f64::from(descriptor.max),
        taper: descriptor.taper,
        ramp_samples,
    }
}

fn taper_name(taper: Taper) -> &'static str {
    match taper {
        Taper::Linear => "linear",
        Taper::Log => "log",
        Taper::Integer => "integer",
        Taper::Choice(_) => "choice",
    }
}

fn resolve_row(key: &str, sum: f64) -> Value {
    let descriptor = V1::get(key).expect("destination descriptor");
    let destination = matrix_destination(key, 0);
    let base = f64::from(descriptor.default);
    let target = Matrix::resolve(&destination, base, sum).expect("continuous target");
    json!({
        "sum":sum,
        "target":target,
        "normalizedOutput":descriptor.normalize(target),
    })
}

fn destination_rows() -> Vec<Value> {
    destinations()
        .iter()
        .map(|descriptor| {
            let curves = [-2.0, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0]
                .iter()
                .map(|sum| resolve_row(descriptor.key, *sum))
                .collect::<Vec<_>>();
            let dense_curve = (0..=64)
                .map(|i| resolve_row(descriptor.key, -1.0 + f64::from(i) / 32.0))
                .collect::<Vec<_>>();
            json!({
                "key":descriptor.key,
                "unit":descriptor.unit,
                "minimum":descriptor.min,
                "maximum":descriptor.max,
                "default":descriptor.default,
                "taper":taper_name(descriptor.taper),
                "smoothingMs":descriptor.smoothing_ms,
                "curves":curves,
                "denseCurve":{
                    "pointCount":65,
                    "domain":[-1.0,1.0],
                    "step":0.03125,
                    "rows":dense_curve,
                },
            })
        })
        .collect()
}

fn eval_route(key: &str, base: f64, source_value: f32, depth: f32, via_value: Option<f32>) -> f64 {
    let destination = matrix_destination(key, 0);
    let mut slots = [None; 16];
    slots[0] = Some(Route {
        source: Source::Lfo(1),
        via: via_value.map(|_| Source::Bend),
        dest: destination.id,
        depth,
    });
    Matrix::target_value(
        &destination,
        TrackInput {
            sample: 0,
            base_plain: base,
            offset: 0.0,
        },
        &slots,
        |source| match source {
            Source::Lfo(1) => source_value,
            Source::Bend => via_value.unwrap_or(1.0),
            _ => 0.0,
        },
    )
    .expect("route target")
}

fn eval_env_route(key: &str, base: f64, env_value: f32, bend_value: f32, depth: f32) -> f64 {
    let destination = matrix_destination(key, 0);
    let mut slots = [None; 16];
    slots[0] = Some(Route {
        source: Source::Env(2),
        via: Some(Source::Bend),
        dest: destination.id,
        depth,
    });
    Matrix::target_value(
        &destination,
        TrackInput {
            sample: 0,
            base_plain: base,
            offset: 0.0,
        },
        &slots,
        |source| match source {
            Source::Env(2) => env_value,
            Source::Bend => bend_value,
            _ => 0.0,
        },
    )
    .expect("env route target")
}

fn smoothing_vector() -> Value {
    let destination = matrix_destination("filter1.cutoff", 240);
    let mut matrix = Matrix::default();
    let empty = [None; 16];
    let input = |sample: i64, base_plain: f64| TrackInput {
        sample,
        base_plain,
        offset: 0.0,
    };
    let initial = matrix.evaluate(&destination, input(0, 1000.0), &empty, |_| 0.0);
    let mut ramp = Vec::new();
    for sample in 1..=241 {
        ramp.push(matrix.evaluate(&destination, input(sample, 2000.0), &empty, |_| 0.0));
    }
    let interrupted_first = matrix.evaluate(&destination, input(242, 500.0), &empty, |_| 0.0);
    json!({
        "sampleRate":48000,
        "rampSamples":240,
        "initialTargetImmediate":initial,
        "changeBase1000To2000":{
            "step1":ramp[0],
            "step2":ramp[1],
            "step120":ramp[119],
            "step239":ramp[238],
            "step240":ramp[239],
            "afterSettled":ramp[240],
        },
        "interruptedToward500FirstOutput":interrupted_first,
        "law":"initial target is immediate; later target changes linearly ramp from the previous output over ramp_samples, with interrupted ramps starting at the current output",
    })
}

fn canonical_max_reduce(raw: &[f32], points: usize) -> Vec<f32> {
    if points < 2 || raw.is_empty() {
        return Vec::new();
    }
    let last = raw.len() - 1;
    (0..points)
        .map(|i| {
            if i == points - 1 {
                return raw[last];
            }
            let start = i * last / (points - 1);
            let end = ((i + 1) * last / (points - 1)).max(start);
            raw[start..=end].iter().copied().fold(raw[start], f32::max)
        })
        .collect()
}

fn raw_preview(shape: &EnvelopeShape) -> Vec<f32> {
    let rate = CANONICAL_PREVIEW_RATE;
    let frames = |seconds: f32| (f64::from(seconds) * f64::from(rate)).round().max(0.0) as usize;
    let gate_off =
        frames(shape.attack_s) + frames(shape.decay_s) + frames(EnvelopeShape::PREVIEW_HOLD_S);
    let total = (gate_off + frames(shape.release_s)).max(2);
    let mut env = Env::default();
    env.gate_on(Retrigger::Restart);
    let params = env_values(shape);
    let mut raw = Vec::with_capacity(total);
    for frame in 0..total {
        if frame == gate_off {
            env.gate_off();
        }
        raw.push(env.next(params, rate));
    }
    raw
}

fn envelope_case(shape: EnvelopeShape) -> Value {
    let samples = shape.samples(192);
    let raw = raw_preview(&shape);
    let total_seconds = shape.preview_total_seconds();
    let peak = samples.iter().copied().fold(0.0f32, f32::max);
    let peak_index = samples
        .iter()
        .position(|sample| *sample == peak)
        .expect("peak index");
    json!({
        "attackS":shape.attack_s,
        "decayS":shape.decay_s,
        "sustain":shape.sustain,
        "releaseS":shape.release_s,
        "curves":shape.curves,
        "retrigger":match shape.retrigger {
            Retrigger::Restart=>"restart",
            Retrigger::Legato=>"legato",
            Retrigger::ResetToZero=>"reset-to-zero",
        },
        "previewRate":CANONICAL_PREVIEW_RATE,
        "previewHoldS":EnvelopeShape::PREVIEW_HOLD_S,
        "previewTotalSeconds":total_seconds,
        "sampleCount":samples.len(),
        "peak":peak,
        "peakIndex":peak_index,
        "samples":samples,
        "rawLandmarks":{
            "first":raw.first(),
            "attackEnd":raw.get(((shape.attack_s*CANONICAL_PREVIEW_RATE as f32).round().max(0.0) as usize).saturating_sub(1)),
            "gateOff":raw.get(((shape.attack_s+shape.decay_s+EnvelopeShape::PREVIEW_HOLD_S)*CANONICAL_PREVIEW_RATE as f32).round().max(0.0) as usize),
            "last":raw.last(),
        },
    })
}

fn curve_vector(curve: f32) -> Value {
    let params = Adsr {
        attack_s: 0.1,
        decay_s: 0.1,
        sustain: 0.8,
        release_s: 0.1,
        curves: [curve, 0.0, 0.0],
    };
    let mut env = Env::default();
    env.gate_on(Retrigger::Restart);
    let mut values = Vec::new();
    for _ in 0..3600 {
        values.push(env.next(params, 48_000));
    }
    json!({
        "attackCurvePercent":curve,
        "progress025":values[1199],
        "progress050":values[2399],
        "progress075":values[3599],
        "fw1Shape025":shape(0.25,curve),
        "fw1Shape050":shape(0.5,curve),
        "fw1Shape075":shape(0.75,curve),
    })
}

fn retrigger_vector(mode: Retrigger) -> Value {
    let params = Adsr {
        attack_s: 0.1,
        decay_s: 0.1,
        sustain: 0.5,
        release_s: 0.1,
        curves: [0.0, 0.0, 0.0],
    };
    let mut env = Env::default();
    env.gate_on(Retrigger::Restart);
    for _ in 0..1200 {
        env.next(params, 48_000);
    }
    let before = env.next(params, 48_000);
    env.gate_on(mode);
    let after = (0..6).map(|_| env.next(params, 48_000)).collect::<Vec<_>>();
    json!({
        "mode":match mode {
            Retrigger::Restart=>"restart",
            Retrigger::Legato=>"legato",
            Retrigger::ResetToZero=>"reset-to-zero",
        },
        "retriggerAtAttackFrame":1201,
        "beforeRetriggerNext":before,
        "afterRetriggerFirst6":after,
    })
}

fn early_release_vector() -> Value {
    let params = Adsr {
        attack_s: 0.1,
        decay_s: 0.1,
        sustain: 0.5,
        release_s: 0.1,
        curves: [0.0, 0.0, 0.0],
    };
    let mut env = Env::default();
    env.gate_on(Retrigger::Restart);
    let mut level = 0.0;
    for _ in 0..1200 {
        level = env.next(params, 48_000);
    }
    env.gate_off();
    let release = (0..6).map(|_| env.next(params, 48_000)).collect::<Vec<_>>();
    json!({
        "attackFrameBeforeGateOff":1200,
        "levelAtGateOff":level,
        "releaseFirst6":release,
        "law":"release starts multiplicatively from the current non-sustain level",
    })
}

fn main() {
    let empty = empty_draft();
    let env2_default = EnvelopeShape::read(&empty, 2);
    let default_preview = env2_default.samples(192);
    let independent_preview = canonical_max_reduce(&raw_preview(&env2_default), 192);
    let canonical_bits = default_preview
        .iter()
        .zip(independent_preview.iter())
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    let matrix_base_bits_mismatched = destinations()
        .iter()
        .filter(|descriptor| {
            let destination = matrix_destination(descriptor.key, 0);
            Matrix::resolve(&destination, f64::from(descriptor.default), 0.0).map(f64::to_bits)
                != Some(f64::from(descriptor.default).to_bits())
        })
        .count();
    let descriptor_roundtrip_at_zero = destinations()
        .iter()
        .map(|descriptor| {
            let destination = matrix_destination(descriptor.key, 0);
            let base = f64::from(descriptor.default);
            let matrix = Matrix::resolve(&destination, base, 0.0).expect("matrix zero target");
            let normalized = descriptor.normalize(base).expect("default normalized");
            let direct = descriptor
                .denormalize(normalized)
                .expect("descriptor roundtrip");
            json!({
                "key":descriptor.key,
                "matrixTarget":matrix,
                "descriptorRoundtrip":direct,
                "signedDelta":matrix-direct,
                "bitExact":matrix.to_bits()==direct.to_bits(),
            })
        })
        .collect::<Vec<_>>();

    let custom = custom_draft();
    let env2_custom = EnvelopeShape::read(&custom, 2);

    let frame_rows = [44_100, 48_000, 96_000]
        .into_iter()
        .map(|rate| {
            json!({
                "sampleRate":rate,
                "attackFrames":segment_frame_count(EnvelopeStage::Attack,0.005,rate),
                "decayFrames":segment_frame_count(EnvelopeStage::Decay,0.2,rate),
                "releaseFrames":segment_frame_count(EnvelopeStage::Release,0.2,rate),
                "matrixRampSamples":(rate+100)/200,
            })
        })
        .collect::<Vec<_>>();

    let inverse = inverse_stage_progress(
        EnvelopeStage::Attack,
        AdsrControlValues {
            attack_curve_percent: 50.0,
            ..AdsrControlValues::default()
        },
        0.0,
        shape(0.25, 50.0) as f32,
    );

    let curve_vectors = [-100.0, 0.0, 100.0]
        .into_iter()
        .map(curve_vector)
        .collect::<Vec<_>>();
    let retrigger_vectors = [
        Retrigger::Restart,
        Retrigger::Legato,
        Retrigger::ResetToZero,
    ]
    .into_iter()
    .map(retrigger_vector)
    .collect::<Vec<_>>();

    let output = json!({
        "fixture":"fw9-env2-matrix-destination-curves",
        "schema":1,
        "source":"canonical rizz-vm EnvelopeShape preview plus rizz-dsp Env and Matrix target/smoothing processors; visual crate reuses FW1 shape math and FW3 source-domain travel without implementing DSP",
        "canonicalOracle":{
            "env2DefaultPreview":"canonical rizz-vm EnvelopeShape::samples compared bit-exactly with an independent canonical-Env raw render passed through the documented max-bin reduction law",
            "sampleBitsMismatched":canonical_bits,
            "matrixDestinationCount":destinations().len(),
            "matrixBaseBitsMismatched":matrix_base_bits_mismatched,
            "matrixZeroSumExactBaseBits":matrix_base_bits_mismatched==0,
            "descriptorRoundtripAtZero":descriptor_roundtrip_at_zero,
        },
        "env2":{
            "sourceDomain":[0.0,1.0],
            "default":envelope_case(env2_default),
            "customCurved":envelope_case(env2_custom),
            "previewRetriggerTruth":"canonical EnvelopeShape preview starts one initial gate with Retrigger::Restart regardless of patch mode; restart/legato/reset-to-zero differences apply to later gates and are pinned separately in retriggerVectors",
            "frameRows":frame_rows,
            "curveVectors":curve_vectors,
            "retriggerVectors":retrigger_vectors,
            "earlyRelease":early_release_vector(),
            "fw1InverseWitness":{
                "case":"attack curve +50 percent, start 0, level equal to exact shape at progress .25",
                "progress":inverse,
            },
        },
        "matrix":{
            "destinationOrder":destinations().iter().map(|d| d.key).collect::<Vec<_>>(),
            "destinations":destination_rows(),
            "sourceDomains":[
                {"source":"lfo1..lfo4 bipolar true","conservativeDisplayDomain":[-1.0,1.0],"truth":"shape-dependent bipolar LFO output"},
                {"source":"lfo1..lfo4 bipolar false","conservativeDisplayDomain":[0.0,1.0],"truth":"shape-dependent unipolar LFO output"},
                {"source":"env1..env3","conservativeDisplayDomain":[0.0,1.0],"exactDomain":[0.0,1.0]},
                {"source":"macro1..macro8","conservativeDisplayDomain":[0.0,1.0],"exactManualDescriptorDomain":[0.0,1.0]},
                {"source":"velocity","conservativeDisplayDomain":[0.0,1.0],"exactHostEventDomain":[0.0,1.0],"note":"zero velocity conventionally means key-up in host event streams"},
                {"source":"wheel/pressure","conservativeDisplayDomain":[0.0,1.0],"exactHostEventDomain":[0.0,1.0]},
                {"source":"bend","conservativeDisplayDomain":[-1.0,1.0],"exactHostEventDomain":[-1.0,1.0],"pitchLaw":"±2 semitones"},
                {"source":"key","conservativeDisplayDomain":[-1.0,1.0],"exactMidiPitchDomain":[-0.6075949367088608,1.0],"formula":"(key - 48) / 79 for host key 0..127"},
                {"source":"random","conservativeDisplayDomain":[-1.0,1.0],"exactSeededDiscreteDomain":[-1.0,0.9999998807907104],"truth":"note-seeded SplitMix64 high 24 bits divided by 8388608 minus 1"},
                {"source":"constant","conservativeDisplayDomain":[1.0,1.0],"exactDomain":[1.0,1.0]},
            ],
            "routeWitnesses":{
                "cutoffLfoPositiveDepthSourceMinus1":eval_route("filter1.cutoff",1000.0,-1.0,0.5,None),
                "cutoffLfoPositiveDepthSourceZero":eval_route("filter1.cutoff",1000.0,0.0,0.5,None),
                "cutoffLfoPositiveDepthSourcePlus1":eval_route("filter1.cutoff",1000.0,1.0,0.5,None),
                "cutoffLfoNegativeDepthSourceMinus1":eval_route("filter1.cutoff",1000.0,-1.0,-0.5,None),
                "cutoffLfoNegativeDepthSourcePlus1":eval_route("filter1.cutoff",1000.0,1.0,-0.5,None),
                "env2ViaBendCorners":[
                    {"env":0.0,"bend":-1.0,"target":eval_env_route("filter1.cutoff",1000.0,0.0,-1.0,0.3)},
                    {"env":0.0,"bend":1.0,"target":eval_env_route("filter1.cutoff",1000.0,0.0,1.0,0.3)},
                    {"env":1.0,"bend":-1.0,"target":eval_env_route("filter1.cutoff",1000.0,1.0,-1.0,0.3)},
                    {"env":1.0,"bend":1.0,"target":eval_env_route("filter1.cutoff",1000.0,1.0,1.0,0.3)},
                ],
                "bipolarRangeTruth":"positive and negative depths reverse endpoint order before summation; via multiplication uses the exact instantaneous product, while FW3 travel is the conservative rectangular endpoint hull",
            },
            "smoothing":smoothing_vector(),
        },
        "unavailable":[
            {"case":"discrete destination filter1.mode","reason":"not a continuous linear/log matrix destination","canonicalDestination":V1::destination("filter1.mode").is_some()},
            {"case":"continuous but non-V8 destination env1.attack","reason":"outside first seven live matrix destination IDs","canonicalDestination":V1::destination("env1.attack").is_some()},
            {"case":"destination with no routes","reason":"FW3 modulation_travel intentionally returns null rather than a flat decorative overlay"},
            {"case":"live time-varying destination output as one static curve","reason":"depends on voice gate, host performance input, smoothing history and audio-time control inputs"},
            {"case":"inverse physical-unit modulation depth from a clipped output","reason":"destination clamp and multi-route summation are not uniquely invertible"},
        ],
    });
    println!("{}", serde_json::to_string_pretty(&output).expect("json"));
}
