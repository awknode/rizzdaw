use rizz_dsp::forge::recipes;
use rizz_forge_visual_model::{
    CANONICAL_RECIPE_FRAME_COUNT, OSCILLATOR_CYCLE_SAMPLES, oscillator_frame_coordinate,
    oscillator_waveform_sample, summarize_oscillator_waveform,
};
use rizz_vm::forge::analysis::Frames;

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn dnum(value: f64) -> String {
    format!("{value:?}")
}

fn sample_array(values: &[f32]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| fnum(*value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn canonical_model_samples(
    recipe: &'static recipes::Recipe,
    frames: &[[f32; OSCILLATOR_CYCLE_SAMPLES]],
    position: f32,
) -> Vec<f32> {
    let canonical = Frames::build(recipe).samples(position);
    let model: Vec<f32> = (0..OSCILLATOR_CYCLE_SAMPLES)
        .map(|index| oscillator_waveform_sample(frames, position, index).expect("sample"))
        .collect();
    assert_eq!(
        model.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        canonical.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        "visual interpolation diverged from canonical Frames"
    );
    model
}

fn catalog_rows() -> String {
    recipes::ALL
        .iter()
        .map(|recipe| {
            let identity = recipe.identity();
            format!(
                "{{\"name\":\"{}\",\"family\":\"{:?}\",\"revision\":{},\"catalogVersion\":{}}}",
                recipe.name, identity.family, identity.revision, identity.catalog_version,
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn vector_rows() -> String {
    let mut rows = Vec::new();
    for name in ["Basic", "Quiet Nave", "Steam Tunnel"] {
        let recipe = recipes::find(name).expect("recipe");
        let frames = recipe.frames();
        assert_eq!(frames.len(), CANONICAL_RECIPE_FRAME_COUNT);
        for position in [0.0, 0.5, 0.6875, 1.0] {
            let samples = canonical_model_samples(recipe, &frames, position);
            let summary = summarize_oscillator_waveform(&frames, position).expect("summary");
            let coordinate = summary.coordinate;
            rows.push(format!(
                "{{\"recipe\":\"{}\",\"family\":\"{:?}\",\"revision\":{},\"catalogVersion\":{},\"position\":{},\"effectivePosition\":{},\"framePosition\":{},\"firstFrame\":{},\"secondFrame\":{},\"frameMix\":{},\"firstSample\":{},\"centerSample\":{},\"lastSample\":{},\"minSample\":{},\"maxSample\":{},\"meanSample\":{},\"allFinite\":{},\"samples\":{}}}",
                recipe.name,
                recipe.family,
                recipe.revision,
                recipe.identity().catalog_version,
                fnum(position),
                fnum(coordinate.effective_position),
                fnum(coordinate.frame_position),
                coordinate.first_frame,
                coordinate.second_frame,
                fnum(coordinate.frame_mix),
                fnum(summary.first_sample),
                fnum(summary.center_sample),
                fnum(summary.last_sample),
                fnum(summary.min_sample),
                fnum(summary.max_sample),
                dnum(summary.mean_sample),
                summary.all_finite,
                sample_array(&samples),
            ));
        }
    }
    rows.join(",")
}

fn clamp_rows() -> String {
    let recipe = recipes::find("Basic").expect("Basic");
    let frames = recipe.frames();
    let mut rows = Vec::new();
    for (position, expected_position) in [(-0.25, 0.0), (1.25, 1.0)] {
        let samples = canonical_model_samples(recipe, &frames, position);
        let expected = canonical_model_samples(recipe, &frames, expected_position);
        assert_eq!(
            samples.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            expected.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        let coordinate = oscillator_frame_coordinate(position, frames.len()).expect("coordinate");
        rows.push(format!(
            "{{\"recipe\":\"Basic\",\"position\":{},\"effectivePosition\":{},\"matchesPosition\":{},\"firstSample\":{},\"centerSample\":{},\"lastSample\":{}}}",
            fnum(position),
            fnum(coordinate.effective_position),
            fnum(expected_position),
            fnum(samples[0]),
            fnum(samples[OSCILLATOR_CYCLE_SAMPLES / 2]),
            fnum(samples[OSCILLATOR_CYCLE_SAMPLES - 1]),
        ));
    }
    rows.join(",")
}

fn main() {
    println!(
        "{{\"fixture\":\"fw2-oscillator-vectors\",\"schema\":1,\"source\":\"canonical rizz-dsp recipe frames plus rizz-vm forge analysis Frames::samples comparison oracle; visual crate owns interpolation geometry only\",\"descriptor\":{{\"keys\":[\"osc1.pos\",\"osc2.pos\"],\"unit\":\"r\",\"minimum\":0.0,\"maximum\":1.0,\"default\":0.0,\"taper\":\"Linear\",\"smoothingMs\":5.0}},\"frameLaw\":\"effectivePosition=clamp(position,0,1); framePosition=effectivePosition*(frameCount-1); first=floor(framePosition); second=min(first+1,last); output=a+fract(framePosition)*(b-a)\",\"canonicalRecipeFrameCount\":{},\"cycleSamples\":{},\"nonFinitePolicy\":\"strict visual model returns unavailable for non-finite positions; valid Forge descriptors are finite ratio-unit values\",\"catalogCount\":{},\"catalog\":[{}],\"vectors\":[{}],\"clampedCases\":[{}]}}",
        CANONICAL_RECIPE_FRAME_COUNT,
        OSCILLATOR_CYCLE_SAMPLES,
        recipes::ALL.len(),
        catalog_rows(),
        vector_rows(),
        clamp_rows(),
    );
}
