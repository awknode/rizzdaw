use manifold_pack_synth::plucked_string::{DEFAULTS, PluckedString};
use rizz_manifold_instrument::{
    CONTROL_DESCRIPTORS, InstrumentEvent, PrepareConfig, PreparedInstrument, TimedEvent,
};

fn fnum(value: f64) -> String {
    format!("{value:?}")
}

fn kernel_render(
    overrides: &[(u32, f32)],
    pluck_velocity: Option<f32>,
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut kernel = PluckedString::new(48_000.0, DEFAULTS);
    assert!(kernel.set_parameter(0, 220.0));
    for (id, value) in overrides {
        assert!(kernel.set_parameter(*id, *value));
    }
    if let Some(velocity) = pluck_velocity {
        kernel.pluck(velocity);
    }
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    kernel.process_planar(None, None, [&mut left, &mut right]);
    (left, right)
}

fn hash_channels(channels: &(Vec<f32>, Vec<f32>)) -> String {
    let mut bytes = Vec::with_capacity((channels.0.len() + channels.1.len()) * 4);
    for sample in &channels.0 {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    for sample in &channels.1 {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    blake3::hash(&bytes).to_string()
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples
        .iter()
        .map(|sample| f64::from(*sample) * f64::from(*sample))
        .sum::<f64>()
        / samples.len() as f64)
        .sqrt()
}

fn dft_power(samples: &[f32], freq_hz: f64) -> f64 {
    let mut re = 0.0f64;
    let mut im = 0.0f64;
    let n = samples.len();
    for (index, sample) in samples.iter().enumerate() {
        let window = 0.5 * (1.0 - (std::f64::consts::TAU * index as f64 / n as f64).cos());
        let angle = std::f64::consts::TAU * freq_hz * index as f64 / 48_000.0;
        re += f64::from(*sample) * window * angle.cos();
        im -= f64::from(*sample) * window * angle.sin();
    }
    re * re + im * im
}

fn exact_half(a: &(Vec<f32>, Vec<f32>), b: &(Vec<f32>, Vec<f32>)) -> bool {
    a.0.iter().zip(&b.0).all(|(x, y)| *x * 0.5 == *y)
        && a.1.iter().zip(&b.1).all(|(x, y)| *x * 0.5 == *y)
}

fn adapter_render_level(level: f32) -> (Vec<f32>, Vec<f32>) {
    let mut instrument =
        PreparedInstrument::prepare(PrepareConfig::new(48_000.0, 1024).with_max_voices(1))
            .expect("valid prepare");
    instrument.set_control("level", level).expect("valid level");
    let mut left = vec![0.0; 1024];
    let mut right = vec![0.0; 1024];
    instrument
        .process_planar(
            &[TimedEvent::new(
                0,
                InstrumentEvent::NoteOn {
                    occurrence_id: 41,
                    pitch_midi: 57.0,
                    velocity: 0.8,
                },
            )],
            [&mut left, &mut right],
        )
        .expect("valid render");
    (left, right)
}

fn binding_law(key: &str) -> (&'static str, &'static str) {
    match key {
        "decay" => (
            "no direct exciter role",
            "cycles=max(1,f0*decay); targetGf0=10^(-3/cycles), clamped 0.5..0.9997; loop gain divides this target by measured lowpass magnitude at f0 and is clamped 0.5..0.9997",
        ),
        "brightness" => (
            "no direct exciter role",
            "base one-pole coefficient lpA=0.12+0.85*brightness^2, then raised if needed so |Hlp(w0)| >= sqrt(targetGf0); one-pole lowpass is inside the feedback loop",
        ),
        "pickPosition" => (
            "pluck burst is Hann-windowed noise scaled by velocity*1.35; excitation is rawNoise - 0.85*delayedPick, with delay round(period*pickPosition) clamped to 1..510 samples",
            "no feedback-loop decay role",
        ),
        "stiffness" => (
            "no direct exciter role",
            "allpass coefficient apC=0.72*stiffness; first-order allpass disperses loop signal and its computed phase delay is subtracted with LP delay from raw period before clamping loop delay",
        ),
        "bowPressure" => (
            "when pressure>0.001: ac=delayed-dcTracker; rosin=noise*0.018*pressure; bowGain=1+0.55*pressure; driven=tanh(ac*bowGain+rosin); excitation+=(driven-ac)*(0.45+0.55*pressure)",
            "continuous excitation only; no separate decay parameter role",
        ),
        "stereoWidth" => (
            "no exciter role",
            "secondary pickup tap delay=loopDelay*(0.18+0.3*width); right=(fb*(1-0.5*width))+(tap*0.5*width); left remains fb before common DC removal",
        ),
        "level" => (
            "no exciter role",
            "upstream output is linear multiplication of each DC-removed channel by level; adapter keeps kernel level at 1.0 and applies portable level in its voice mix to avoid kernel idle-cleanup erasure",
        ),
        _ => ("unmapped", "unmapped"),
    }
}

fn adapter_binding(key: &str) -> &'static str {
    match key {
        "decay" | "brightness" | "pickPosition" | "stiffness" | "stereoWidth" => {
            "direct same-value kernel parameter on active voices"
        }
        "bowPressure" => {
            "direct kernel parameter multiplied by occurrence velocity for BowNoteOn; scale 1.0 for plucked NoteOn"
        }
        "level" => {
            "portable level applied in adapter voice mix; kernel id 7 deliberately fixed at 1.0"
        }
        _ => "unmapped",
    }
}

fn rows_json() -> (usize, String) {
    use manifold_node::CustomNodeFactory as _;
    let factory = manifold_pack_synth::pack::plucked_string_factory();
    let spec = factory.spec();
    let mut exact = 0usize;
    let mut rows = Vec::new();
    for adapter in CONTROL_DESCRIPTORS {
        let factory_param = spec
            .parameters
            .iter()
            .find(|param| param.id == adapter.kernel_id)
            .expect("factory parameter");
        let metadata_exact = factory_param.name == adapter.key
            && factory_param.label == adapter.key
            && factory_param.unit.is_empty()
            && factory_param.min == adapter.minimum
            && factory_param.max == adapter.maximum
            && factory_param.default == adapter.default
            && !factory_param.discrete;
        exact += usize::from(metadata_exact);
        let (excitation_law, decay_law) = binding_law(adapter.key);
        rows.push(format!(
            "{{\"key\":\"{}\",\"kernelId\":{},\"factoryUnit\":\"{}\",\"factoryMin\":{},\"factoryMax\":{},\"factoryDefault\":{},\"adapterMin\":{},\"adapterMax\":{},\"adapterDefault\":{},\"metadataExactMatch\":{},\"adapterBinding\":\"{}\",\"upstreamExcitationLaw\":\"{}\",\"upstreamDecayOrOutputLaw\":\"{}\"}}",
            adapter.key,
            adapter.kernel_id,
            factory_param.unit,
            fnum(f64::from(factory_param.min)),
            fnum(f64::from(factory_param.max)),
            fnum(f64::from(factory_param.default)),
            fnum(f64::from(adapter.minimum)),
            fnum(f64::from(adapter.maximum)),
            fnum(f64::from(adapter.default)),
            metadata_exact,
            adapter_binding(adapter.key),
            excitation_law,
            decay_law,
        ));
    }
    (exact, rows.join(","))
}

fn evidence_json() -> String {
    let decay_short = kernel_render(&[(1, 0.2)], Some(0.8), 48_000);
    let decay_long = kernel_render(&[(1, 2.5)], Some(0.8), 48_000);
    let short_early = rms(&decay_short.0[1000..3000]);
    let short_late = rms(&decay_short.0[43_000..45_000]);
    let long_early = rms(&decay_long.0[1000..3000]);
    let long_late = rms(&decay_long.0[43_000..45_000]);

    let bright_low = kernel_render(&[(2, 0.0)], Some(0.8), 8192);
    let bright_high = kernel_render(&[(2, 1.0)], Some(0.8), 8192);
    let low_ratio =
        dft_power(&bright_low.0[1000..5000], 1100.0) / dft_power(&bright_low.0[1000..5000], 220.0);
    let high_ratio = dft_power(&bright_high.0[1000..5000], 1100.0)
        / dft_power(&bright_high.0[1000..5000], 220.0);

    let pick_near = kernel_render(&[(3, 0.05)], Some(0.8), 8192);
    let pick_far = kernel_render(&[(3, 0.95)], Some(0.8), 8192);
    let stiffness_low = kernel_render(&[(4, 0.0)], Some(0.8), 8192);
    let stiffness_high = kernel_render(&[(4, 0.95)], Some(0.8), 8192);

    let bow_off = kernel_render(&[(5, 0.0)], None, 24_000);
    let bow_on = kernel_render(&[(5, 0.75)], None, 24_000);
    let bow_off_peak = bow_off
        .0
        .iter()
        .chain(&bow_off.1)
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    let bow_tail_rms = rms(&bow_on.0[16_000..]);

    let width_zero = kernel_render(&[(6, 0.0)], Some(0.8), 8192);
    let width_one = kernel_render(&[(6, 1.0)], Some(0.8), 8192);
    let width_left_identical = width_zero.0 == width_one.0;
    let width_right_distinct = width_zero.1 != width_one.1;

    let kernel_level_full = kernel_render(&[(7, 1.0)], Some(0.8), 4096);
    let kernel_level_half = kernel_render(&[(7, 0.5)], Some(0.8), 4096);
    let kernel_half_exact = exact_half(&kernel_level_full, &kernel_level_half);
    let adapter_full = adapter_render_level(1.0);
    let adapter_half = adapter_render_level(0.5);
    let adapter_half_exact = exact_half(&adapter_full, &adapter_half);

    format!(
        "{{\"decay\":{{\"shortSeconds\":0.2,\"longSeconds\":2.5,\"shortEarlyRms\":{},\"shortLateRms\":{},\"longEarlyRms\":{},\"longLateRms\":{},\"longLateGreater\":{}}},\"brightness\":{{\"fifthToFundamentalPowerAt0\":{},\"fifthToFundamentalPowerAt1\":{},\"higherAt1\":{}}},\"pickPosition\":{{\"nearHash\":\"{}\",\"farHash\":\"{}\",\"attackHashesDistinct\":{}}},\"stiffness\":{{\"zeroHash\":\"{}\",\"highHash\":\"{}\",\"hashesDistinct\":{}}},\"bowPressure\":{{\"offNoPluckPeak\":{},\"onTailRmsAfter333ms\":{},\"onSustainedWithoutPluck\":{}}},\"stereoWidth\":{{\"leftBitIdenticalAcrossWidth\":{},\"rightDistinctAcrossWidth\":{}}},\"level\":{{\"kernelHalfExact\":{},\"adapterHalfExact\":{}}}}}",
        fnum(short_early),
        fnum(short_late),
        fnum(long_early),
        fnum(long_late),
        long_late > short_late,
        fnum(low_ratio),
        fnum(high_ratio),
        high_ratio > low_ratio,
        hash_channels(&pick_near),
        hash_channels(&pick_far),
        pick_near != pick_far,
        hash_channels(&stiffness_low),
        hash_channels(&stiffness_high),
        stiffness_low != stiffness_high,
        fnum(f64::from(bow_off_peak)),
        fnum(bow_tail_rms),
        bow_tail_rms > 0.0,
        width_left_identical,
        width_right_distinct,
        kernel_half_exact,
        adapter_half_exact,
    )
}

fn main() {
    use manifold_node::CustomNodeFactory as _;
    let factory = manifold_pack_synth::pack::plucked_string_factory();
    let spec = factory.spec();
    let (exact, rows) = rows_json();
    let evidence = evidence_json();
    println!(
        "{{\"fixture\":\"strings-binding-crosswalk\",\"schema\":1,\"upstreamPin\":\"cc42fb663b94811eea403b369a63cc8c53659d03\",\"sampleRate\":48000,\"measurementContext\":{{\"frequencyHz\":220.0,\"pluckVelocity\":0.8,\"defaultsExceptOverrides\":true,\"brightnessWindow\":\"1000..5000\",\"decayEarlyWindow\":\"1000..3000\",\"decayLateWindow\":\"43000..45000\",\"bowTailWindow\":\"16000..24000\"}},\"factory\":{{\"typeId\":\"{}\",\"displayName\":\"{}\",\"version\":\"{}\",\"parameterCount\":{},\"exactAdapterMatchesSevenKeys\":{},\"unitsExposed\":false}},\"voiceDriverOwnedFactoryIds\":[{{\"id\":0,\"key\":\"freqHz\",\"reason\":\"note pitch plus bend driver\"}},{{\"id\":8,\"key\":\"trigger\",\"reason\":\"adapter calls pluck(velocity) directly; no saved trigger control\"}}],\"rows\":[{rows}],\"evidence\":{evidence}}}",
        spec.type_id,
        spec.display_name,
        spec.version,
        spec.parameters.len(),
        exact,
    );
}
