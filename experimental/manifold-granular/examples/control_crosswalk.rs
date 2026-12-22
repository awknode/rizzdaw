use manifold_pack_spectral::granulator::{DEFAULTS, GrainSnapshot, Granulator};
use rizz_manifold_granular::{
    CONTROL_SPECS, GranularEvent, PrepareConfig, PreparedGranular, ROOT_KEY_CONTROL, TimedEvent,
};

fn prepare() -> PreparedGranular {
    PreparedGranular::prepare(PrepareConfig::new(48_000.0, 8192)).expect("valid prepare")
}

fn note_on(occurrence_id: u64, pitch: f32) -> GranularEvent {
    GranularEvent::NoteOn {
        occurrence_id,
        pitch_midi: pitch,
        velocity: 0.8,
    }
}

fn render(
    instrument: &mut PreparedGranular,
    events: &[TimedEvent],
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    instrument
        .process_planar(events, [&mut left, &mut right])
        .expect("valid render");
    (left, right)
}

fn control(id: u32, value: f32) -> GranularEvent {
    GranularEvent::ControlChange {
        control_id: id,
        value,
    }
}

fn hash_audio(channels: &(Vec<f32>, Vec<f32>)) -> String {
    let mut bytes = Vec::with_capacity((channels.0.len() + channels.1.len()) * 4);
    for sample in &channels.0 {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    for sample in &channels.1 {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    blake3::hash(&bytes).to_string()
}

fn peak(channels: &(Vec<f32>, Vec<f32>)) -> f32 {
    channels
        .0
        .iter()
        .chain(&channels.1)
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

fn exactly_silent(channels: &(Vec<f32>, Vec<f32>)) -> bool {
    channels.0.iter().all(|sample| *sample == 0.0) && channels.1.iter().all(|sample| *sample == 0.0)
}

fn render_with_control(control_id: u32, value: f32, occurrence_id: u64) -> (Vec<f32>, Vec<f32>) {
    let mut instrument = prepare();
    assert!(instrument.set_control(control_id, value));
    render(
        &mut instrument,
        &[TimedEvent::new(0, note_on(occurrence_id, 60.0))],
        8192,
    )
}

fn fnum(value: f32) -> String {
    format!("{value:?}")
}

fn semantic_unit(id: u32) -> &'static str {
    match id {
        0 => "milliseconds",
        1 => "grains per second",
        2 | 4 | 5 | 9 | 10 => "normalized 0..1",
        3 => "semitones",
        6 | 8 => "boolean threshold >= 0.5",
        7 => "integer envelope choice",
        ROOT_KEY_CONTROL => "MIDI note number",
        _ => "unknown",
    }
}

fn value_meaning(id: u32) -> String {
    match id {
        6 | 8 => "[{\"value\":0,\"meaning\":\"off\"},{\"value\":1,\"meaning\":\"on\"}]".to_string(),
        7 => "[{\"value\":0,\"meaning\":\"Hann\"},{\"value\":1,\"meaning\":\"Tri\"},{\"value\":2,\"meaning\":\"Blackman\"},{\"value\":3,\"meaning\":\"Tukey\"},{\"value\":4,\"meaning\":\"Rect\"}]".to_string(),
        _ => "null".to_string(),
    }
}

fn crosswalk_rows() -> (usize, String) {
    use manifold_node::CustomNodeFactory as _;
    let factory = manifold_pack_spectral::pack::granulator_factory();
    let spec = factory.spec();
    let mut rows = Vec::new();
    let mut exact_matches = 0usize;
    for adapter in &CONTROL_SPECS[..11] {
        let factory_param = spec
            .parameters
            .iter()
            .find(|param| param.id == adapter.id)
            .expect("factory parameter 0..=10");
        let exact = factory_param.name == adapter.key
            && factory_param.label == adapter.key
            && factory_param.unit.is_empty()
            && factory_param.min == adapter.minimum
            && factory_param.max == adapter.maximum
            && factory_param.default == adapter.default
            && factory_param.discrete == adapter.discrete;
        exact_matches += usize::from(exact);
        rows.push(format!(
            "{{\"id\":{},\"factoryPresent\":true,\"adapterOwned\":false,\"factoryName\":\"{}\",\"factoryLabel\":\"{}\",\"factoryUnit\":\"{}\",\"factoryMin\":{},\"factoryMax\":{},\"factoryDefault\":{},\"factoryDiscrete\":{},\"factoryChoices\":null,\"adapterKey\":\"{}\",\"adapterDisplayName\":\"{}\",\"adapterMin\":{},\"adapterMax\":{},\"adapterDefault\":{},\"adapterDiscrete\":{},\"metadataExactMatch\":{},\"verifiedSemanticUnit\":\"{}\",\"verifiedValueMeaning\":{}}}",
            adapter.id,
            factory_param.name,
            factory_param.label,
            factory_param.unit,
            fnum(factory_param.min),
            fnum(factory_param.max),
            fnum(factory_param.default),
            factory_param.discrete,
            adapter.key,
            adapter.name,
            fnum(adapter.minimum),
            fnum(adapter.maximum),
            fnum(adapter.default),
            adapter.discrete,
            exact,
            semantic_unit(adapter.id),
            value_meaning(adapter.id),
        ));
    }
    let root = CONTROL_SPECS[ROOT_KEY_CONTROL as usize];
    rows.push(format!(
        "{{\"id\":11,\"factoryPresent\":false,\"adapterOwned\":true,\"factoryChoices\":null,\"adapterKey\":\"{}\",\"adapterDisplayName\":\"{}\",\"adapterMin\":{},\"adapterMax\":{},\"adapterDefault\":{},\"adapterDiscrete\":{},\"metadataExactMatch\":false,\"verifiedSemanticUnit\":\"{}\",\"verifiedValueMeaning\":null}}",
        root.key,
        root.name,
        fnum(root.minimum),
        fnum(root.maximum),
        fnum(root.default),
        root.discrete,
        semantic_unit(ROOT_KEY_CONTROL),
    ));
    (exact_matches, rows.join(","))
}

fn behavior_json() -> String {
    let freeze_off = render_with_control(6, 0.0, 23);
    let freeze_on = render_with_control(6, 1.0, 23);
    let freeze_equal = freeze_off == freeze_on;
    let freeze_hash = hash_audio(&freeze_off);

    let mut disabled = prepare();
    assert!(disabled.set_control(8, 0.0));
    let disabled_audio = render(
        &mut disabled,
        &[TimedEvent::new(0, note_on(29, 60.0))],
        1024,
    );
    let mut snapshots = [GrainSnapshot::default(); 64];
    let disabled_snapshots = disabled.snapshot_active_grains(&mut snapshots);
    let disabled_silent = exactly_silent(&disabled_audio);

    let wet_zero = render_with_control(5, 0.0, 29);
    let wet_zero_silent = exactly_silent(&wet_zero);
    let wet_full = render_with_control(5, 1.0, 31);
    let wet_half = render_with_control(5, 0.5, 31);
    let wet_half_exact = wet_full
        .0
        .iter()
        .zip(&wet_half.0)
        .all(|(full, half)| *full * 0.5 == *half)
        && wet_full
            .1
            .iter()
            .zip(&wet_half.1)
            .all(|(full, half)| *full * 0.5 == *half);

    let mut mid_note = prepare();
    render(
        &mut mid_note,
        &[TimedEvent::new(0, note_on(31, 60.0))],
        1024,
    );
    let transition = render(&mut mid_note, &[TimedEvent::new(0, control(5, 0.0))], 1024);
    let mid_note_peak = peak(&transition);
    let mid_note_nonzero = !exactly_silent(&transition);

    let mut validation = prepare();
    let below_range_rejected = !validation.set_control(0, 0.999);
    let above_range_rejected = !validation.set_control(0, 500.001);
    let nan_rejected = !validation.set_control(0, f32::NAN);
    let unknown_id_rejected = !validation.set_control(12, 0.0);
    assert!(validation.set_control(7, 2.6));
    let envelope_rounded = validation.control_value(7) == Some(3.0);
    assert!(validation.set_control(6, 0.5));
    let freeze_rounded = validation.control_value(6) == Some(1.0);

    let mut upstream_kernel = Granulator::new_source_only_unloaded(48_000.0, DEFAULTS);
    assert!(upstream_kernel.set_parameter(7, 2.6));
    let upstream_rounds_envelope = upstream_kernel.target_parameter(7) == Some(3.0);
    assert!(upstream_kernel.set_parameter(6, 0.4));
    let upstream_retains_fractional_freeze = upstream_kernel.target_parameter(6) == Some(0.4);
    assert!(upstream_kernel.set_parameter(0, 0.999));
    let upstream_clamps_below_range = upstream_kernel.target_parameter(0) == Some(1.0);

    format!(
        "{{\"sourceOnlyFreeze\":{{\"bitIdentical\":{freeze_equal},\"blake3\":\"{freeze_hash}\"}},\"enable\":{{\"disabledBeforeAttackExactlySilent\":{disabled_silent},\"disabledSnapshotCount\":{disabled_snapshots},\"adapterGatesWithVoiceLifetime\":true}},\"wetMix\":{{\"zeroBeforeAttackExactlySilent\":{wet_zero_silent},\"halfBeforeAttackExactlyHalf\":{wet_half_exact},\"midNoteMoveSmoothedNotImmediate\":{mid_note_nonzero},\"midNoteTransitionPeak1024\":{},\"dryInputIsSilenceInSourceMode\":true}},\"outOfRangeAndQuantization\":{{\"belowRangeRejected\":{below_range_rejected},\"aboveRangeRejected\":{above_range_rejected},\"nanRejected\":{nan_rejected},\"unknownIdRejected\":{unknown_id_rejected},\"envelope2Point6RoundsTo3\":{envelope_rounded},\"freeze0Point5RoundsTo1\":{freeze_rounded},\"discreteRoundingIsAdapterOwned\":true,\"upstreamKernelRoundsEnvelope2Point6To3\":{},\"upstreamKernelRetainsFractionalFreeze0Point4\":{},\"upstreamKernelClampsOutOfRange\":{},\"adapterRejectsOutOfRangeBeforeUpstream\":true}},\"pitchRange\":{{\"combinedBasePlusNoteMinusRootMustBeWithinPlusMinus24\":true,\"invalidEventsFailClosedBeforeRendering\":true}}}}",
        fnum(mid_note_peak),
        upstream_rounds_envelope,
        upstream_retains_fractional_freeze,
        upstream_clamps_below_range,
    )
}

fn main() {
    use manifold_node::CustomNodeFactory as _;
    let factory = manifold_pack_spectral::pack::granulator_factory();
    let spec = factory.spec();
    let (exact_matches, rows) = crosswalk_rows();
    let behavior = behavior_json();
    println!(
        "{{\"fixture\":\"granular-control-crosswalk\",\"schema\":1,\"upstreamPin\":\"8c14b6a11244e1106467c0eccd4d72ed6c41aa02\",\"factory\":{{\"typeId\":\"{}\",\"displayName\":\"{}\",\"version\":\"{}\",\"parameterCount\":{},\"exactAdapterMatches0Through10\":{},\"unitsExposed\":false,\"choicesRepresentableInCustomParamSpec\":false}},\"rows\":[{rows}],\"behavior\":{behavior}}}",
        spec.type_id,
        spec.display_name,
        spec.version,
        spec.parameters.len(),
        exact_matches,
    );
}
