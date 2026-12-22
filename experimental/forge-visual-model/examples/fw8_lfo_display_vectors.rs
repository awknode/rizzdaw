use rizz_core::{DeviceId, TrackId};
use rizz_dsp::forge::Seed;
use rizz_dsp::motion::division::{Division, Feel};
use rizz_dsp::motion::lfo::{
    Clock, Frame, Lfo, LfoParams, Modulator, Origin, PatternPhase, Rate, Shape,
};
use rizz_vm::forge::analysis::LfoShape;
use rizz_vm::forge::{Draft, Target};
use serde_json::json;

const POINTS: usize = 128;
const PPQ: f64 = 960.0;
const QUARTER_TICKS: f64 = 960.0;

fn target() -> Target {
    Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 19,
    }
}

fn base_params(shape: Shape) -> LfoParams {
    LfoParams {
        shape,
        rate: Rate::Sync("1/4".parse::<Division>().expect("1/4 division")),
        fine: 1.0,
        phase_deg: 0.0,
        origin: Origin::Transport,
        delay_bars: 0.0,
        fade_bars: 0.0,
        bipolar: true,
        width: 0.5,
        steps: [(0.0, 0.0); 32],
        count: 2,
    }
}

fn clock(tick: f64, bpm: f64) -> Clock {
    Clock {
        tick,
        frame: None,
        pattern: None,
        bpm,
        voice_start: 0,
        seed: Seed {
            note_tick: 0,
            key: 60,
        },
    }
}

fn value(params: &LfoParams, tick: f64, bpm: f64) -> f32 {
    Lfo::value(clock(tick, bpm), params)
}

fn curve(shape_name: &str, params: &LfoParams, family: &str) -> serde_json::Value {
    let ticks = (0..POINTS)
        .map(|i| QUARTER_TICKS * i as f64 / POINTS as f64)
        .collect::<Vec<_>>();
    let samples = ticks
        .iter()
        .map(|tick| value(params, *tick, 120.0))
        .collect::<Vec<_>>();
    json!({
        "id":format!("shape-{shape_name}"),
        "family":family,
        "shape":shape_name,
        "rate":"1/4",
        "periodTicks":QUARTER_TICKS,
        "bpm":120.0,
        "bipolar":params.bipolar,
        "width":params.width,
        "phaseDegrees":params.phase_deg,
        "origin":match params.origin {
            Origin::Transport => "transport",
            Origin::Note => "note",
            Origin::Free => "free",
        },
        "ticks":ticks,
        "samples":samples,
    })
}

fn probe(id: &str, params: &LfoParams, before_tick: f64, at_tick: f64) -> serde_json::Value {
    json!({
        "id":id,
        "beforeTick":before_tick,
        "atTick":at_tick,
        "beforeValue":value(params,before_tick,120.0),
        "atValue":value(params,at_tick,120.0),
    })
}

fn canonical_oracle() -> serde_json::Value {
    let draft = Draft::new(target(), json!({"version":1,"set":{}})).expect("draft");
    let shape = LfoShape::read(&draft, 1).expect("default lfo1");
    let canonical = shape.waveform(POINTS).expect("default waveform");
    let params = base_params(Shape::Sine);
    let span = 2.0 * 4.0 * PPQ;
    let ours = (0..POINTS)
        .map(|i| value(&params, span * i as f64 / (POINTS - 1) as f64, 120.0))
        .collect::<Vec<_>>();
    let bit_mismatches = canonical
        .iter()
        .zip(&ours)
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    if bit_mismatches != 0 {
        panic!("canonical LfoShape waveform mismatch: {bit_mismatches}");
    }
    json!({
        "case":"empty draft lfo1 default sine/1-4/transport/bipolar at 120 BPM, two-bar preview",
        "sampleBitsMismatched":bit_mismatches,
        "result":"bit-exact match to rizz-vm LfoShape::waveform"
    })
}

fn division_rows() -> Vec<serde_json::Value> {
    [
        "free", "1/1", "1/1D", "1/1T", "1/2", "1/2D", "1/2T", "1/4", "1/4D", "1/4T", "1/8",
        "1/8D", "1/8T", "1/16", "1/16D", "1/16T", "1/32", "1/32D", "1/32T", "1/64", "1/64D",
        "1/64T",
    ]
    .into_iter()
    .map(|wire| {
        if wire == "free" {
            json!({"wire":wire,"kind":"free-hz","rateHz":1.0,"periodTicksAt120Bpm":Rate::FreeHz(1.0).period_ticks(120.0)})
        } else {
            let division = wire.parse::<Division>().expect("canonical division");
            json!({
                "wire":wire,
                "kind":"synced-division",
                "denominator":division.denominator(),
                "feel":match division.feel() {
                    Feel::Straight => "straight",
                    Feel::Dotted => "dotted",
                    Feel::Triplet => "triplet",
                },
                "periodTicks":division.ticks(),
                "framesAt120Bpm48k":division.frames(120.0,48_000),
            })
        }
    })
    .collect()
}

fn main() {
    let deterministic_shapes = [
        ("sine", Shape::Sine),
        ("triangle", Shape::Triangle),
        ("saw-up", Shape::SawUp),
        ("saw-down", Shape::SawDown),
        ("square", Shape::Square),
        ("pulse", Shape::Pulse),
    ];
    let mut curves = deterministic_shapes
        .iter()
        .map(|(name, shape)| curve(name, &base_params(*shape), "deterministic shape cycle"))
        .collect::<Vec<_>>();

    let mut steps = [(0.0, 0.0); 32];
    steps[0] = (-1.0, 0.0);
    steps[1] = (-0.25, 0.5);
    steps[2] = (0.25, 0.0);
    steps[3] = (1.0, 0.25);
    let mut step_params = base_params(Shape::Steps);
    step_params.count = 4;
    step_params.steps = steps;
    curves.push(curve(
        "steps-custom-4",
        &step_params,
        "deterministic custom step cycle",
    ));

    for width in [0.25, 0.5, 0.75] {
        let mut p = base_params(Shape::Pulse);
        p.width = width;
        curves.push(curve(
            &format!("pulse-width-{width}"),
            &p,
            "pulse width comparison",
        ));
    }
    let mut unipolar = base_params(Shape::Sine);
    unipolar.bipolar = false;
    curves.push(curve(
        "sine-unipolar",
        &unipolar,
        "bipolar mapping comparison",
    ));

    let discontinuities = vec![
        probe(
            "saw-up-cycle-edge",
            &base_params(Shape::SawUp),
            959.999999,
            960.0,
        ),
        probe(
            "saw-down-cycle-edge",
            &base_params(Shape::SawDown),
            959.999999,
            960.0,
        ),
        probe(
            "square-half-edge",
            &base_params(Shape::Square),
            479.999999,
            480.0,
        ),
        probe(
            "square-cycle-edge",
            &base_params(Shape::Square),
            959.999999,
            960.0,
        ),
        probe(
            "pulse-width-025-edge",
            &{
                let mut p = base_params(Shape::Pulse);
                p.width = 0.25;
                p
            },
            239.999999,
            240.0,
        ),
        probe(
            "steps-custom-step0-to-step1",
            &step_params,
            239.999999,
            240.0,
        ),
    ];

    let phase_vectors = [0.0, 90.0, 180.0, 270.0, 360.0, 720.0, -10.0]
        .into_iter()
        .map(|phase| {
            let mut p = base_params(Shape::Sine);
            p.phase_deg = phase;
            json!({
                "inputPhaseDegrees":phase,
                "tick0Value":value(&p,0.0,120.0),
                "quarterTickValue":value(&p,240.0,120.0),
            })
        })
        .collect::<Vec<_>>();

    let origin_vectors = ["transport", "note", "free"]
        .into_iter()
        .map(|name| {
            let mut p = base_params(Shape::Sine);
            let anchor = match name {
                "transport" => {
                    p.origin = Origin::Transport;
                    0.0
                }
                "note" => {
                    p.origin = Origin::Note;
                    960.0
                }
                _ => {
                    p.origin = Origin::Free;
                    1920.0
                }
            };
            let mut anchor_time = clock(anchor, 120.0);
            anchor_time.seed.note_tick = 960;
            anchor_time.voice_start = 1920;
            let mut plus_time = clock(anchor + 240.0, 120.0);
            plus_time.seed.note_tick = 960;
            plus_time.voice_start = 1920;
            json!({
                "origin":name,
                "anchorTick":anchor,
                "anchorValue":Lfo::value(anchor_time,&p),
                "anchorPlus240Value":Lfo::value(plus_time,&p),
            })
        })
        .collect::<Vec<_>>();

    let mut pattern_time = clock(12345.0, 120.0);
    pattern_time.pattern = Some(PatternPhase {
        cycle: 3,
        fraction: 0.25,
    });
    let pattern_quarter = Lfo::value(pattern_time, &base_params(Shape::Square));
    pattern_time.pattern = Some(PatternPhase {
        cycle: 3,
        fraction: 0.75,
    });
    let pattern_three_quarter = Lfo::value(pattern_time, &base_params(Shape::Square));

    let tempo_vectors = [60.0, 120.0, 240.0]
        .into_iter()
        .map(|bpm| {
            let sync_square = value(&base_params(Shape::Square), 480.0, bpm);
            let free_sine = {
                let mut p = base_params(Shape::Sine);
                p.rate = Rate::FreeHz(1.0);
                value(&p, 480.0, bpm)
            };
            json!({
                "bpm":bpm,
                "syncedSquareAtTick480":sync_square,
                "free1HzSineAtTick480":free_sine,
                "free1HzPeriodTicks":Rate::FreeHz(1.0).period_ticks(bpm),
                "free2HzPeriodTicks":Rate::FreeHz(2.0).period_ticks(bpm),
            })
        })
        .collect::<Vec<_>>();

    let frame_edge_vectors = [3428_i64, 3429, 6856, 6857]
        .into_iter()
        .map(|absolute| {
            let mut p = base_params(Shape::Square);
            p.rate = Rate::Sync("1/8T".parse::<Division>().expect("1/8T division"));
            let time = Clock {
                tick: absolute as f64 * 140.0 * 960.0 / (60.0 * 48000.0),
                frame: Some(Frame {
                    absolute,
                    sample_rate: 48_000,
                }),
                pattern: None,
                bpm: 140.0,
                voice_start: 0,
                seed: Seed {
                    note_tick: 0,
                    key: 60,
                },
            };
            json!({"absoluteFrame":absolute,"value":Lfo::value(time,&p)})
        })
        .collect::<Vec<_>>();

    let mut gate_params = base_params(Shape::Square);
    gate_params.delay_bars = 0.5;
    gate_params.fade_bars = 1.0;
    let gate_vectors = [1919.999999, 1920.0, 2880.0, 3840.0, 5760.0]
        .into_iter()
        .map(|tick| {
            json!({
                "tick":tick,
                "depth":Lfo::depth_gate(clock(tick,120.0),&gate_params,0.0,120.0),
                "output":value(&gate_params,tick,120.0),
            })
        })
        .collect::<Vec<_>>();

    let stochastic = ["hold", "smooth-random"]
        .into_iter()
        .map(|name| {
            let shape = if name == "hold" {
                Shape::Hold
            } else {
                Shape::SmoothRandom
            };
            let p = base_params(shape);
            let cycle_starts = (0..8)
                .map(|cycle| value(&p, cycle as f64 * QUARTER_TICKS, 120.0))
                .collect::<Vec<_>>();
            let key61 = (0..4)
                .map(|cycle| {
                    let mut time = clock(cycle as f64 * QUARTER_TICKS, 120.0);
                    time.seed.key = 61;
                    Lfo::value(time, &p)
                })
                .collect::<Vec<_>>();
            json!({
                "shape":name,
                "class":"stochastic-seeded-cycle-stream",
                "seed":{"noteTick":0,"key":60},
                "cycleStartValues":cycle_starts,
                "key61CycleStartValues":key61,
                "midCycleValue":value(&p,480.0,120.0),
                "truth":"deterministic only for an exact seed/cycle stream; excluded from deterministic shape curves"
            })
        })
        .collect::<Vec<_>>();

    let fixture = json!({
        "fixture":"fw8-lfo-display-vectors",
        "schema":1,
        "source":"canonical rizz-dsp motion::lfo Lfo/Rate/Division and rizz-vm LfoShape oracle; visual crate owns no LFO DSP",
        "canonicalPreviewBoundary":"rizz-vm LfoShape::waveform is a fixed two-bar 120 BPM analysis preview, shortened to at most eight cycles; active rate patterns are hidden rather than approximated",
        "phaseLaw":"phaseDeg clamps to 0..360 then contributes phaseDeg/360 cycles; origin anchors transport at tick 0, note at seed.note_tick and free at voice_start; resolved PatternPhase overrides current tick/rate phase",
        "pointsPerCurve":POINTS,
        "canonicalOracle":canonical_oracle(),
        "shapeOrder":["sine","triangle","saw-up","saw-down","square","pulse","hold","smooth-random","steps"],
        "deterministicCurveShapes":["sine","triangle","saw-up","saw-down","square","pulse","steps"],
        "stochasticShapes":["hold","smooth-random"],
        "curves":curves,
        "discontinuities":discontinuities,
        "phaseVectors":phase_vectors,
        "originVectors":origin_vectors,
        "patternPhaseVector":{"tick":12345.0,"cycle":3,"fraction025Value":pattern_quarter,"fraction075Value":pattern_three_quarter},
        "divisionRows":division_rows(),
        "tempoVectors":tempo_vectors,
        "frameEdgeVectors":frame_edge_vectors,
        "gateVectors":gate_vectors,
        "stochastic":stochastic,
        "unavailable":[
            {"case":"deterministic canonical curve for hold or smooth-random without exact seed/cycle identity","result":null,"reason":"these are seeded stochastic cycle streams, not deterministic waveform laws"},
            {"case":"waveform preview while a structural rate pattern is active","result":null,"reason":"canonical LfoShape hides pattern-active waveform rather than approximating phase"},
            {"case":"tempo-independent free-rate musical phase","result":null,"reason":"free Hz preserves seconds, so its tick period necessarily changes with BPM"},
            {"case":"audio-rate or per-sample noise truth","result":null,"reason":"vectors are musical-time modulation display truth only"}
        ]
    });
    println!("{}", serde_json::to_string(&fixture).expect("fixture json"));
}
