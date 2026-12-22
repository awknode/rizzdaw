use rizz_forge_visual_model::{
    FW4B_DAMP_HZ, FW4B_FOLDS, FW4B_MIX, FW4B_SAMPLE_RATE_HZ, FW4B_SYMMETRY,
    MOUNT_CURVE_DEFAULT_DRIVE, MOUNT_CURVE_DEFAULT_SYMMETRY, TRANSFER_PLOT_SAMPLE_COUNT,
    measure_wavefolder_transfer_vector,
};

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn array65(values: &[f32; TRANSFER_PLOT_SAMPLE_COUNT]) -> String {
    format!(
        "[{}]",
        values
            .iter()
            .map(|value| fnum(*value))
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn topology_rows() -> String {
    let names = ["buchla", "serge", "chebyshev", "asymmetric"];
    let mut rows = Vec::new();
    for (topology, name) in names.iter().enumerate() {
        let vector = measure_wavefolder_transfer_vector(topology).expect("transfer vector");
        rows.push(format!(
            "{{\"topology\":{},\"topologyName\":\"{}\",\"input\":{},\"uiDefaultOutput\":{},\"stepOutput\":{},\"rampOutput\":{},\"maxAbsUiStepDelta\":{},\"uiStepSignMismatchCount\":{},\"maxAbsStepRampDelta\":{},\"pathDependentSampleCount\":{},\"rawStaticTransferAvailable\":{}}}",
            topology,
            name,
            array65(&vector.input),
            array65(&vector.ui_default_output),
            array65(&vector.step_output),
            array65(&vector.ramp_output),
            fnum(vector.max_abs_ui_step_delta),
            vector.ui_step_sign_mismatch_count,
            fnum(vector.max_abs_step_ramp_delta),
            vector.path_dependent_sample_count,
            vector.raw_static_transfer_available,
        ));
    }
    rows.join(",")
}

fn main() {
    println!(
        "{{\"fixture\":\"fw4b-wavefolder-transfer\",\"schema\":1,\"upstreamPin\":\"8c14b6a11244e1106467c0eccd4d72ed6c41aa02\",\"scenario\":\"65-point mountCurve input grid over [-1,1]; real upstream Wavefolder kernel, folds {}, symmetry {}, dampHz {}, mix {}, sampleRate {}; step probe captures second output after 0-to-x transition; ramp probe captures final output after a 64-frame linear 0-to-x ramp\",\"uiDefault\":\"upstream mountCurve mathematical default sampler, drive {}, symmetry {}; generic shaper comparison only, not a wavefolder model\",\"rawStaticAvailability\":\"unavailable: upstream fold_raw is private/unexposed and the complete real processor is stateful/path-dependent, so no honest memoryless raw transfer plot can be produced at this pin without forking DSP\",\"sampleCount\":{},\"topologies\":[{}]}}",
        fnum(FW4B_FOLDS),
        fnum(FW4B_SYMMETRY),
        fnum(FW4B_DAMP_HZ),
        fnum(FW4B_MIX),
        FW4B_SAMPLE_RATE_HZ,
        fnum(MOUNT_CURVE_DEFAULT_DRIVE),
        fnum(MOUNT_CURVE_DEFAULT_SYMMETRY),
        TRANSFER_PLOT_SAMPLE_COUNT,
        topology_rows(),
    );
}
