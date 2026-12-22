use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::filter::{Filter, FilterParams, Mode, Zdf};
use rizz_vm::forge::analysis::Response;
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

const POINTS: usize = 128;
const MIN_HZ: f64 = 20.0;
const MAX_HZ: f64 = 20_000.0;
const RANGE_DB: f64 = 36.0;
const RATES: [u32; 3] = [44_100, 48_000, 96_000];
const MODES: [(&str, Mode); 8] = [
    ("low", Mode::Low),
    ("band", Mode::Band),
    ("high", Mode::High),
    ("notch", Mode::Notch),
    ("peak", Mode::Peak),
    ("ladder", Mode::Ladder),
    ("comb", Mode::Comb),
    ("formant", Mode::Formant),
];

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 19,
    }
}

fn frequency(index: usize) -> f64 {
    MIN_HZ * (MAX_HZ / MIN_HZ).powf(index as f64 / (POINTS - 1) as f64)
}

#[derive(Clone)]
struct Analysis {
    samples: Vec<f32>,
    peak_db: Option<f32>,
    peak_x: Option<f32>,
    positive_peak_clamped: bool,
}

fn analyze(params: FilterParams, sample_rate: u32) -> Analysis {
    let mut dsp = Zdf::prepare(sample_rate);
    let response: Vec<_> = (0..4096)
        .map(|i| f64::from(dsp.process(if i == 0 { 0.001 } else { 0.0 }, params)) * 1000.0)
        .collect();
    let mut peak_db = f64::NEG_INFINITY;
    let mut peak_index = 0;
    let samples = (0..POINTS)
        .map(|i| {
            let hz = frequency(i);
            let (s, c) = (std::f64::consts::TAU * hz / f64::from(sample_rate)).sin_cos();
            let (mut re, mut im) = (0.0, 0.0);
            for &v in &response {
                (re, im) = (v + re * c - im * s, re * s + im * c);
            }
            let db = 20.0 * re.hypot(im).max(1e-6).log10();
            if db > peak_db {
                peak_db = db;
                peak_index = i;
            }
            (db / RANGE_DB).clamp(-1.0, 1.0) as f32
        })
        .collect();
    let peak_db = peak_db.is_finite().then_some(peak_db as f32);
    Analysis {
        samples,
        peak_db,
        peak_x: peak_db.map(|_| peak_index as f32 / (POINTS - 1) as f32),
        positive_peak_clamped: peak_db.is_some_and(|peak| f64::from(peak) > RANGE_DB),
    }
}

fn analyze_scaled_impulse(params: FilterParams, sample_rate: u32, impulse: f32) -> Vec<f64> {
    let mut dsp = Zdf::prepare(sample_rate);
    let response: Vec<_> = (0..4096)
        .map(|i| {
            f64::from(dsp.process(if i == 0 { impulse } else { 0.0 }, params)) / f64::from(impulse)
        })
        .collect();
    (0..POINTS)
        .map(|i| {
            let hz = frequency(i);
            let (s, c) = (std::f64::consts::TAU * hz / f64::from(sample_rate)).sin_cos();
            let (mut re, mut im) = (0.0, 0.0);
            for &v in &response {
                (re, im) = (v + re * c - im * s, re * s + im * c);
            }
            20.0 * re.hypot(im).max(1e-6).log10()
        })
        .collect()
}

fn params(
    mode: Mode,
    cutoff_hz: f32,
    resonance: f32,
    cascade: bool,
    negative: bool,
    drive_db: f32,
    vowel: f32,
) -> FilterParams {
    FilterParams {
        mode,
        cascade,
        negative_feedback: negative,
        cutoff_hz,
        resonance,
        drive_db,
        vowel,
    }
}

struct CaseSpec<'a> {
    id: String,
    mode_name: &'a str,
    sample_rate: u32,
    cutoff_hz: f32,
    resonance: f32,
    cascade: bool,
    negative: bool,
    drive_db: f32,
    vowel: f32,
    family: &'a str,
}

fn case_json(spec: CaseSpec<'_>) -> serde_json::Value {
    if spec.mode_name == "off" {
        return json!({
            "id":spec.id,
            "family":spec.family,
            "mode":"off",
            "sampleRate":spec.sample_rate,
            "cutoffHz":spec.cutoff_hz,
            "resonance":spec.resonance,
            "cascade":spec.cascade,
            "negativeFeedback":spec.negative,
            "driveDb":spec.drive_db,
            "vowel":spec.vowel,
            "peakDb":null,
            "peakX":null,
            "positivePeakClamped":false,
            "samples":vec![0.0f32; POINTS],
        });
    }
    let mode = MODES
        .iter()
        .find_map(|(name, mode)| (*name == spec.mode_name).then_some(*mode))
        .expect("active mode");
    let analysis = analyze(
        params(
            mode,
            spec.cutoff_hz,
            spec.resonance,
            spec.cascade,
            spec.negative,
            spec.drive_db,
            spec.vowel,
        ),
        spec.sample_rate,
    );
    json!({
        "id":spec.id,
        "family":spec.family,
        "mode":spec.mode_name,
        "sampleRate":spec.sample_rate,
        "cutoffHz":spec.cutoff_hz,
        "resonance":spec.resonance,
        "cascade":spec.cascade,
        "negativeFeedback":spec.negative,
        "driveDb":spec.drive_db,
        "vowel":spec.vowel,
        "peakDb":analysis.peak_db,
        "peakX":analysis.peak_x,
        "positivePeakClamped":analysis.positive_peak_clamped,
        "samples":analysis.samples,
    })
}

fn canonical_oracle() -> serde_json::Value {
    let draft = Draft::new(target(), json!({"version":1,"set":{}})).expect("draft");
    let canonical = Response::read(&draft, 1).curve_analysis();
    let ours = analyze(
        params(Mode::Low, 1000.0, 0.0, false, false, 0.0, 0.0),
        48_000,
    );
    let bit_mismatches = canonical
        .samples
        .iter()
        .zip(&ours.samples)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    let peak_bit_equal = canonical.peak_db.map(f32::to_bits) == ours.peak_db.map(f32::to_bits)
        && canonical.peak_x.map(f32::to_bits) == ours.peak_x.map(f32::to_bits);
    if bit_mismatches != 0 || !peak_bit_equal {
        panic!(
            "48 kHz canonical filter oracle mismatch: samples {bit_mismatches}, peak equal {peak_bit_equal}"
        );
    }
    json!({
        "case":"empty draft filter1 default low/1000 Hz/resonance 0 at 48 kHz",
        "sampleBitsMismatched":bit_mismatches,
        "peakBitsEqual":peak_bit_equal,
        "result":"bit-exact match to rizz-vm Response::curve_analysis"
    })
}

fn nonlinear_witness() -> serde_json::Value {
    let p = params(Mode::Low, 1000.0, 0.5, false, false, 36.0, 0.0);
    let small = analyze_scaled_impulse(p, 48_000, 0.001);
    let large = analyze_scaled_impulse(p, 48_000, 0.01);
    let max_abs_db_difference = small
        .iter()
        .zip(&large)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f64, f64::max);
    let small_peak = small.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let large_peak = large.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    json!({
        "case":"low mode cutoff 1000 Hz resonance 0.5 drive +36 dB at 48 kHz, normalized impulse amplitudes 0.001 versus 0.01",
        "maxAbsDbDifference":max_abs_db_difference,
        "smallImpulsePeakDb":small_peak,
        "largeImpulsePeakDb":large_peak,
        "conclusion":"nonzero drive/saturation is amplitude-dependent; no single memoryless linear response curve is truthful"
    })
}

fn main() {
    let frequencies = (0..POINTS).map(frequency).collect::<Vec<_>>();
    let mut cases = Vec::new();
    let mut push = |id: String,
                    family: &str,
                    mode_name: &str,
                    rate: u32,
                    cutoff: f32,
                    resonance: f32,
                    cascade: bool,
                    negative: bool,
                    drive: f32,
                    vowel: f32| {
        cases.push(case_json(CaseSpec {
            id,
            mode_name,
            sample_rate: rate,
            cutoff_hz: cutoff,
            resonance,
            cascade,
            negative,
            drive_db: drive,
            vowel,
            family,
        }));
    };

    for (mode_name, _) in MODES {
        for resonance in [0.0, 0.5, 0.9] {
            push(
                format!("mode-{mode_name}-resonance-{resonance}"),
                "mode-resonance matrix",
                mode_name,
                48_000,
                1000.0,
                resonance,
                false,
                false,
                0.0,
                0.0,
            );
        }
    }
    for (mode_name, _) in MODES {
        for cutoff in [20.0, 1000.0, 20_000.0] {
            push(
                format!("cutoff-{mode_name}-{cutoff}hz"),
                "mode-cutoff matrix",
                mode_name,
                48_000,
                cutoff,
                0.5,
                false,
                false,
                0.0,
                0.0,
            );
        }
    }
    for (mode_name, _) in MODES {
        for rate in RATES {
            push(
                format!("rate-{mode_name}-{rate}"),
                "mode-rate matrix",
                mode_name,
                rate,
                1000.0,
                0.5,
                false,
                false,
                0.0,
                0.0,
            );
        }
    }
    for (mode_name, _) in MODES[..5].iter().copied() {
        for cascade in [false, true] {
            push(
                format!("cascade-{mode_name}-{cascade}"),
                "svf cascade matrix",
                mode_name,
                48_000,
                1000.0,
                0.5,
                cascade,
                false,
                0.0,
                0.0,
            );
        }
    }
    for negative in [false, true] {
        push(
            format!("comb-negative-{negative}"),
            "comb negative-feedback matrix",
            "comb",
            48_000,
            1000.0,
            0.9,
            false,
            negative,
            0.0,
            0.0,
        );
    }
    for vowel in [0.0, 0.5, 1.0] {
        push(
            format!("formant-vowel-{vowel}"),
            "formant vowel matrix",
            "formant",
            48_000,
            1000.0,
            0.5,
            false,
            false,
            0.0,
            vowel,
        );
    }
    for rate in RATES {
        push(
            format!("off-{rate}"),
            "off flat bypass matrix",
            "off",
            rate,
            1000.0,
            0.0,
            false,
            false,
            0.0,
            0.0,
        );
    }

    let fixture = json!({
        "fixture":"fw7-filter-response-curves",
        "schema":1,
        "source":"canonical rizz-dsp Zdf processor measured by the same small-signal impulse/Goertzel response law as rizz-vm Response::curve_analysis; visual crate owns no filter DSP",
        "canonicalPreviewBoundary":"rizz-vm host preview is fixed at 48 kHz; 44.1/96 kHz rows are extended analysis vectors through the same law, not the shipped canonical preview rate",
        "analysisLaw":"4096-sample impulse response, input impulse 0.001 scaled by 1000; 128 log-spaced frequencies 20 Hz..20 kHz; normalized samples clamp to +/-36 dB while peakDb remains unclamped",
        "axis":{"points":POINTS,"minHz":MIN_HZ,"maxHz":MAX_HZ,"rangeDb":RANGE_DB,"frequenciesHz":frequencies},
        "modes":["off","low","band","high","notch","peak","ladder","comb","formant"],
        "rates":RATES,
        "caseCount":cases.len(),
        "canonical48Oracle":canonical_oracle(),
        "nonlinearityWitness":nonlinear_witness(),
        "cases":cases,
        "unavailable":[
            {"case":"canonical host preview natively at 44.1 or 96 kHz","result":null,"reason":"rizz-vm Response::RATE is fixed at 48000"},
            {"case":"single memoryless linear response with nonzero drive/saturation","result":null,"reason":"tanh saturation makes response amplitude-dependent; see nonlinearityWitness"},
            {"case":"cascade effect in ladder/comb/formant","result":"not applicable: canonical DSP ignores cascade outside SVF low/band/high/notch/peak modes"},
            {"case":"negative-feedback effect outside comb","result":"not applicable: canonical DSP uses negative feedback only for comb polarity"},
            {"case":"comb cutoff above 5000 Hz","result":"clamped: canonical comb period uses min(cutoffHz,5000), so 20 kHz rows do not represent a 20 kHz comb period"},
            {"case":"live time-varying modulation response","result":null,"reason":"vectors are static small-signal analysis, not modulation playback"}
        ]
    });
    println!("{}", serde_json::to_string(&fixture).expect("fixture json"));
}
