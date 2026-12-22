use super::*;

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-7, "{actual} != {expected}");
}

#[test]
fn descriptors_match_stable_envelope_catalog_rows() {
    for envelope in EnvelopeId::ALL {
        let rows = envelope.control_descriptors();
        assert_eq!(rows[0].key, format!("{}.attack", envelope.stem()));
        assert_eq!(rows[0].unit, "s");
        assert_eq!(
            (rows[0].minimum, rows[0].maximum, rows[0].default),
            (0.0, 10.0, 0.005)
        );
        assert_eq!(rows[1].key, format!("{}.decay", envelope.stem()));
        assert_eq!(
            (rows[1].minimum, rows[1].maximum, rows[1].default),
            (0.001, 20.0, 0.2)
        );
        assert_eq!(rows[2].key, format!("{}.sustain", envelope.stem()));
        assert_eq!(
            (rows[2].minimum, rows[2].maximum, rows[2].default),
            (0.0, 1.0, 0.8)
        );
        assert_eq!(rows[3].key, format!("{}.release", envelope.stem()));
        assert_eq!(
            (rows[3].minimum, rows[3].maximum, rows[3].default),
            (0.001, 20.0, 0.2)
        );
        for row in &rows[4..7] {
            assert_eq!(row.unit, "%");
            assert_eq!(
                (row.minimum, row.maximum, row.default),
                (-100.0, 100.0, 0.0)
            );
        }
        assert_eq!(rows[7].key, format!("{}.retrigger", envelope.stem()));
    }
    assert_eq!(
        EnvelopeId::Env2.control_key(ControlField::AttackCurve),
        "env2.attack_curve"
    );
}

#[test]
fn shape_matches_exact_rational_boundary_vectors() {
    near(shape(0.5, 0.0), 0.5);
    near(shape(0.5, 100.0), 0.2);
    near(shape(0.5, -100.0), 0.8);
    near(shape(0.25, 100.0), 1.0 / 13.0);
    near(shape(0.25, -100.0), 4.0 / 7.0);
    assert_eq!(shape(0.0, -100.0), 0.0);
    assert_eq!(shape(1.0, 100.0), 1.0);
}

#[test]
fn shape_inverse_round_trips_interior_points() {
    for curve in [-100.0, -50.0, 0.0, 50.0, 100.0] {
        for progress in [0.0, 0.1, 0.5, 0.9, 1.0] {
            near(shape_inverse(shape(progress, curve), curve), progress);
        }
    }
}

#[test]
fn frame_counts_round_and_clamp_like_forge() {
    assert_eq!(
        segment_frame_count(EnvelopeStage::Attack, 0.005, 48_000),
        240
    );
    assert_eq!(segment_frame_count(EnvelopeStage::Attack, 0.0, 48_000), 0);
    assert_eq!(
        segment_frame_count(EnvelopeStage::Decay, 0.0004, 48_000),
        48
    );
    assert_eq!(
        segment_frame_count(EnvelopeStage::Release, 30.0, 48_000),
        960_000
    );
    assert_eq!(
        segment_frame_count(EnvelopeStage::Release, f32::NAN, 48_000),
        48
    );
}

#[test]
fn shaped_points_use_rounded_frame_time_and_exact_endpoint_laws() {
    let values = AdsrControlValues {
        attack_s: 0.5,
        decay_s: 0.25,
        sustain: 0.4,
        release_s: 0.5,
        ..AdsrControlValues::default()
    };
    let attack = shaped_level_point(EnvelopeStage::Attack, values, 0.2, 0.5, 48_000).unwrap();
    near(attack.time_s, 0.25);
    near(f64::from(attack.level), 0.6);
    let decay = shaped_level_point(EnvelopeStage::Decay, values, 1.0, 0.5, 48_000).unwrap();
    near(f64::from(decay.level), 0.7);
    let release = shaped_level_point(EnvelopeStage::Release, values, 0.8, 0.5, 48_000).unwrap();
    near(f64::from(release.level), 0.4);
    assert!(shaped_level_point(EnvelopeStage::Attack, values, 0.0, 0.5, 0).is_none());
    assert!(shaped_level_point(EnvelopeStage::Attack, values, 0.0, 1.1, 48_000).is_none());
}

#[test]
fn geometry_separates_note_on_and_gate_off_timelines() {
    let values = AdsrControlValues {
        attack_s: 0.5,
        decay_s: 0.25,
        sustain: 0.4,
        release_s: 0.5,
        ..AdsrControlValues::default()
    };
    let geometry = envelope_geometry(values, 48_000, 0.7).unwrap();
    near(geometry.attack_end.time_s, 0.5);
    assert_eq!(geometry.attack_end.level, 1.0);
    near(geometry.decay_end.time_s, 0.75);
    assert_eq!(geometry.decay_end.level, 0.4);
    assert_eq!(geometry.release_start.time_s, 0.0);
    assert_eq!(geometry.release_start.level, 0.7);
    near(geometry.release_end.time_s, 0.5);
    assert_eq!(geometry.release_end.level, 0.0);
}

#[test]
fn inverse_time_gesture_is_strict_and_reports_rounded_frames() {
    let gesture = inverse_time_gesture(EnvelopeStage::Attack, 0.5, 1.0, 48_000).unwrap();
    near(gesture.requested_s, 0.5);
    assert_eq!(gesture.frames, 24_000);
    near(gesture.effective_time_s, 0.5);
    assert!(inverse_time_gesture(EnvelopeStage::Attack, 1.1, 1.0, 48_000).is_none());
    assert!(inverse_time_gesture(EnvelopeStage::Decay, 0.1, 0.005, 48_000).is_none());
    assert!(inverse_time_gesture(EnvelopeStage::Decay, 1.0, 21.0, 48_000).is_none());
    assert!(inverse_time_gesture(EnvelopeStage::Attack, f64::NAN, 1.0, 48_000).is_none());
}

#[test]
fn inverse_unit_level_is_strictly_normalized() {
    assert_eq!(inverse_unit_level(0.25), Some(0.25));
    assert_eq!(inverse_unit_level(-0.001), None);
    assert_eq!(inverse_unit_level(1.001), None);
    assert_eq!(inverse_unit_level(f64::INFINITY), None);
}

#[test]
fn inverse_stage_progress_round_trips_all_three_segment_laws() {
    let values = AdsrControlValues {
        sustain: 0.4,
        attack_curve_percent: 50.0,
        decay_curve_percent: -50.0,
        release_curve_percent: 100.0,
        ..AdsrControlValues::default()
    };
    for progress in [0.1, 0.5, 0.9] {
        let attack_level = segment_level(EnvelopeStage::Attack, values, 0.2, progress);
        near(
            inverse_stage_progress(EnvelopeStage::Attack, values, 0.2, attack_level).unwrap(),
            progress,
        );
        let decay_level = segment_level(EnvelopeStage::Decay, values, 1.0, progress);
        near(
            inverse_stage_progress(EnvelopeStage::Decay, values, 1.0, decay_level).unwrap(),
            progress,
        );
        let release_level = segment_level(EnvelopeStage::Release, values, 0.8, progress);
        near(
            inverse_stage_progress(EnvelopeStage::Release, values, 0.8, release_level).unwrap(),
            progress,
        );
    }
}

#[test]
fn inverse_stage_progress_is_unavailable_for_flat_or_outside_requests() {
    let values = AdsrControlValues {
        sustain: 1.0,
        ..AdsrControlValues::default()
    };
    assert_eq!(
        inverse_stage_progress(EnvelopeStage::Attack, values, 1.0, 1.0),
        None
    );
    assert_eq!(
        inverse_stage_progress(EnvelopeStage::Decay, values, 1.0, 1.0),
        None
    );
    assert_eq!(
        inverse_stage_progress(EnvelopeStage::Release, values, 0.0, 0.0),
        None
    );
    assert_eq!(
        inverse_stage_progress(EnvelopeStage::Attack, values, 0.2, 1.1),
        None
    );
    assert_eq!(
        inverse_stage_progress(EnvelopeStage::Release, values, 0.8, 0.9),
        None
    );
}

#[test]
fn inverse_curve_percent_recovers_exact_curve_at_fixed_interior_progress() {
    for curve in [-100.0, -75.0, -25.0, 0.0, 25.0, 75.0, 100.0] {
        for progress in [0.2, 0.5, 0.8] {
            let output = shape(progress, curve);
            let recovered = inverse_curve_percent(progress, output).unwrap();
            assert!(
                (recovered - curve).abs() < 0.00001,
                "{recovered} != {curve}"
            );
        }
    }
    assert_eq!(inverse_curve_percent(0.0, 0.0), None);
    assert_eq!(inverse_curve_percent(1.0, 1.0), None);
    assert_eq!(inverse_curve_percent(0.5, -0.1), None);
    assert_eq!(inverse_curve_percent(0.5, 1.1), None);
}

#[test]
fn retrigger_model_matches_gate_start_and_legato_inverse_law() {
    let restart = retrigger_visual_state(RetriggerMode::Restart, 0.6, 0.5, 0.0, 48_000);
    assert_eq!(restart.start_level, 0.6);
    assert_eq!(restart.legato_initial_frame, None);
    let reset = retrigger_visual_state(RetriggerMode::ResetToZero, 0.6, 0.5, 0.0, 48_000);
    assert_eq!(reset.start_level, 0.0);
    let legato = retrigger_visual_state(RetriggerMode::Legato, 0.5, 0.5, 100.0, 48_000);
    assert_eq!(legato.start_level, 0.0);
    let expected = (shape_inverse(0.5, 100.0) * 24_000.0).round() as u64;
    assert_eq!(legato.legato_initial_frame, Some(expected));
}

#[test]
fn eq8_meter_frequency_map_is_64_log_bins_20hz_to_20khz() {
    assert_eq!(EQ8_RESPONSE_BINS, 64);
    assert_eq!(eq8_meter_frequency_hz(0), Some(20.0));
    assert_eq!(eq8_meter_frequency_hz(63), Some(20_000.0));
    assert_eq!(eq8_meter_frequency_hz(64), None);
    let expected_ratio = 1000.0f32.powf(1.0 / 63.0);
    for band in 1..64 {
        let ratio =
            eq8_meter_frequency_hz(band).unwrap() / eq8_meter_frequency_hz(band - 1).unwrap();
        assert!(
            (ratio - expected_ratio).abs() < 0.00001,
            "band {band} ratio {ratio}"
        );
    }
}

#[test]
fn eq8_factory_meter_matches_direct_db_response_at_required_rates() {
    for rate in FW4A_SAMPLE_RATES {
        let vector = measure_eq8_meter_vector(rate).expect("EQ8 vector");
        assert!(vector.all_finite);
        assert!(vector.meter_at_bin_count_unavailable);
        assert_eq!(vector.max_abs_direct_delta, 0.0);
        assert_eq!(vector.first_frequency_hz, 20.0);
        assert_eq!(vector.last_frequency_hz, 20_000.0);
        assert!(vector.min_log_ratio > 1.0);
        assert!((vector.max_log_ratio - vector.min_log_ratio).abs() < 0.00001);
        assert!(vector.meter_db[0] > 0.0, "low-shelf boost is positive dB");
        assert!(vector.meter_db[0] > vector.meter_db[63]);
    }
}

#[test]
fn multiband_dynamics_meter_signs_are_upward_positive_and_downward_negative() {
    for rate in FW4A_SAMPLE_RATES {
        let vector = measure_dynamics_meter_vector(rate).expect("dynamics vector");
        assert!(
            vector.quiet_mid_positive,
            "quiet mid signs {:?}",
            vector.quiet_db
        );
        assert!(
            vector.loud_mid_negative,
            "loud mid signs {:?}",
            vector.loud_db
        );
        assert_eq!(vector.quiet_signs[1], 1);
        assert_eq!(vector.loud_signs[1], -1);
        assert!(vector.meter_band3_unavailable);
    }
}

#[test]
fn transfer_plot_input_grid_matches_mount_curve_contract() {
    assert_eq!(TRANSFER_PLOT_SAMPLE_COUNT, 65);
    assert_eq!(transfer_plot_input(0), Some(-1.0));
    assert_eq!(transfer_plot_input(32), Some(0.0));
    assert_eq!(transfer_plot_input(64), Some(1.0));
    assert_eq!(transfer_plot_input(65), None);
    for index in 0..64 {
        let delta = transfer_plot_input(index + 1).unwrap() - transfer_plot_input(index).unwrap();
        assert!((delta - 0.03125).abs() < 0.000001, "delta {delta}");
    }
    let negative = mount_curve_default_sample(
        -1.0,
        MOUNT_CURVE_DEFAULT_DRIVE,
        MOUNT_CURVE_DEFAULT_SYMMETRY,
    );
    let center =
        mount_curve_default_sample(0.0, MOUNT_CURVE_DEFAULT_DRIVE, MOUNT_CURVE_DEFAULT_SYMMETRY);
    let positive =
        mount_curve_default_sample(1.0, MOUNT_CURVE_DEFAULT_DRIVE, MOUNT_CURVE_DEFAULT_SYMMETRY);
    assert!((negative + 1.0).abs() < 0.000001);
    assert_eq!(center, 0.0);
    assert!((positive - 1.0).abs() < 0.000001);
}

#[test]
fn wavefolder_real_processor_transfer_is_path_dependent_and_not_ui_default() {
    for topology in 0..manifold_pack_fx::wavefolder::NUM_TOPOLOGIES {
        let vector = measure_wavefolder_transfer_vector(topology).expect("transfer vector");
        assert_eq!(vector.input[0], -1.0);
        assert_eq!(vector.input[32], 0.0);
        assert_eq!(vector.input[64], 1.0);
        assert!(vector.step_output.iter().all(|value| value.is_finite()));
        assert!(vector.ramp_output.iter().all(|value| value.is_finite()));
        assert!(!vector.raw_static_transfer_available);
        assert!(
            vector.max_abs_ui_step_delta > 0.1,
            "topology {topology} generic UI delta {}",
            vector.max_abs_ui_step_delta
        );
        assert!(
            vector.max_abs_step_ramp_delta > 0.1,
            "topology {topology} path delta {}",
            vector.max_abs_step_ramp_delta
        );
        assert!(
            vector.path_dependent_sample_count > 0,
            "topology {topology} should exhibit input-path dependence"
        );
    }
    assert_eq!(measure_wavefolder_transfer_vector(4), None);
    let asymmetric = measure_wavefolder_transfer_vector(3).expect("asymmetric vector");
    assert!(
        asymmetric.ui_step_sign_mismatch_count > 0,
        "rectified asymmetric folding must not follow the odd generic shaper signs"
    );
}

#[test]
fn oscillator_frame_coordinate_uses_ratio_domain_and_adjacent_frame_law() {
    assert_eq!(OSCILLATOR_CYCLE_SAMPLES, rizz_dsp::forge::tables::CYCLE);
    let zero = oscillator_frame_coordinate(0.0, CANONICAL_RECIPE_FRAME_COUNT).unwrap();
    assert_eq!(zero.effective_position, 0.0);
    assert_eq!(
        (zero.first_frame, zero.second_frame, zero.frame_mix),
        (0, 1, 0.0)
    );
    let half = oscillator_frame_coordinate(0.5, CANONICAL_RECIPE_FRAME_COUNT).unwrap();
    assert_eq!(
        (half.first_frame, half.second_frame, half.frame_mix),
        (4, 5, 0.0)
    );
    let fractional = oscillator_frame_coordinate(0.6875, CANONICAL_RECIPE_FRAME_COUNT).unwrap();
    assert_eq!(fractional.frame_position, 5.5);
    assert_eq!(
        (
            fractional.first_frame,
            fractional.second_frame,
            fractional.frame_mix
        ),
        (5, 6, 0.5)
    );
    let below = oscillator_frame_coordinate(-0.25, CANONICAL_RECIPE_FRAME_COUNT).unwrap();
    assert_eq!(below.effective_position, 0.0);
    let above = oscillator_frame_coordinate(1.25, CANONICAL_RECIPE_FRAME_COUNT).unwrap();
    assert_eq!(above.effective_position, 1.0);
    assert_eq!((above.first_frame, above.second_frame), (8, 8));
    assert_eq!(
        oscillator_frame_coordinate(f32::NAN, CANONICAL_RECIPE_FRAME_COUNT),
        None
    );
    assert_eq!(oscillator_frame_coordinate(0.5, 0), None);
}

#[test]
fn oscillator_waveform_geometry_matches_canonical_frames_bit_exactly() {
    use rizz_dsp::forge::recipes;
    use rizz_vm::forge::analysis::Frames;

    for name in ["Basic", "Quiet Nave", "Steam Tunnel"] {
        let recipe = recipes::find(name).expect("recipe");
        assert_eq!(recipe.revision, 1);
        assert_eq!(recipe.identity().catalog_version, 1);
        let frames = recipe.frames();
        assert_eq!(frames.len(), CANONICAL_RECIPE_FRAME_COUNT);
        let canonical = Frames::build(recipe);
        assert_eq!(canonical.frame_count(), CANONICAL_RECIPE_FRAME_COUNT);
        for position in [0.0, 0.125, 0.5, 0.625, 0.9375, 1.0] {
            let expected = canonical.samples(position);
            assert_eq!(expected.len(), OSCILLATOR_CYCLE_SAMPLES);
            for (index, expected_sample) in expected.iter().enumerate() {
                let actual =
                    oscillator_waveform_sample(&frames, position, index).expect("waveform sample");
                assert_eq!(
                    actual.to_bits(),
                    expected_sample.to_bits(),
                    "{name} position {position} sample {index}"
                );
            }
            let summary = summarize_oscillator_waveform(&frames, position).expect("summary");
            assert!(summary.all_finite);
            assert_eq!(summary.first_sample.to_bits(), expected[0].to_bits());
            assert_eq!(summary.center_sample.to_bits(), expected[1024].to_bits());
            assert_eq!(summary.last_sample.to_bits(), expected[2047].to_bits());
        }
    }
}

fn fw3_draft(patch: serde_json::Value) -> rizz_vm::forge::Draft {
    rizz_vm::forge::Draft::new(
        rizz_vm::forge::Target {
            track: rizz_core::TrackId::new(),
            slot: rizz_core::DeviceId::new(),
            revision: 1,
        },
        patch,
    )
    .expect("draft")
}

#[test]
fn modulation_travel_matches_canonical_source_via_sum_and_override_vectors() {
    use serde_json::json;

    let d = fw3_draft(json!({
        "version":1,
        "set":{"filter1.cutoff":0.5,"lfo1.bipolar":false},
        "route":[
            {"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":-0.4},
            {"slot":2,"source":"constant","dest":"filter1.cutoff","depth":0.1}
        ]
    }));
    let travel = d.modulation_travel("filter1.cutoff").expect("travel");
    assert_eq!(travel.base, 0.5);
    assert!((travel.low - 0.2).abs() < 1e-12);
    assert!((travel.high - 0.6).abs() < 1e-12);
    let routes = d.routes_to("filter1.cutoff");
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].slot, 1);
    assert_eq!(routes[0].source, "lfo1");
    assert_eq!(routes[0].depth, -0.4);
    assert_eq!(routes[1].slot, 2);
    assert_eq!(routes[1].source, "constant");

    let d = fw3_draft(json!({
        "version":1,
        "set":{"filter1.cutoff":0.5},
        "route":[{"slot":1,"source":"env1","via":"bend","dest":"filter1.cutoff","depth":0.3}]
    }));
    let travel = d.modulation_travel("filter1.cutoff").expect("via travel");
    assert!((travel.low - 0.2).abs() < 1e-12);
    assert!((travel.high - 0.8).abs() < 1e-12);

    let d = fw3_draft(json!({
        "version":1,
        "set":{"filter1.cutoff":0.5,"matrix.1.depth":0.9},
        "route":[{"slot":1,"source":"lfo1","dest":"filter1.cutoff","depth":0.2}]
    }));
    let travel = d
        .modulation_travel("filter1.cutoff")
        .expect("override travel");
    assert_eq!((travel.low, travel.base, travel.high), (0.0, 0.5, 1.0));
    let routes = d.routes_to("filter1.cutoff");
    assert_eq!(routes[0].base_depth, 0.2);
    assert_eq!(routes[0].depth, 0.8);
    assert!(routes[0].depth_overridden);
    assert!(d.modulation_travel("filter1.mode").is_none());
    assert!(d.modulation_travel("osc1.pos").is_none());
}

#[test]
fn rotary_modulation_overlay_uses_canonical_angles_and_strict_ranges() {
    let center = LogicalPoint { x: 64.0, y: 72.0 };
    let overlay = rotary_modulation_overlay(center, 24.0, 0.2, 0.5, 0.8).expect("overlay");
    let expected = |x: f32| FORGE_ROTARY_START_ANGLE + FORGE_ROTARY_SWEEP_ANGLE * x;
    assert_eq!(overlay.low_angle, expected(0.2));
    assert_eq!(overlay.base_angle, expected(0.5));
    assert_eq!(overlay.high_angle, expected(0.8));
    assert_eq!(overlay.range_start_angle, overlay.low_angle);
    assert_eq!(overlay.range_end_angle, overlay.high_angle);
    let sweep = overlay.range_end_angle - overlay.range_start_angle;
    let segments = (sweep.abs() / MODULATION_ARC_SEGMENT_RADIANS)
        .ceil()
        .max(2.0) as usize;
    assert_eq!(overlay.range_points.len(), segments + 1);
    let first = overlay.range_points[0];
    assert!((first.x - overlay.low_angle.cos().mul_add(24.0, 64.0)).abs() < 1e-5);
    assert!((first.y - overlay.low_angle.sin().mul_add(24.0, 72.0)).abs() < 1e-5);
    assert!(rotary_modulation_overlay(center, 24.0, 1.0, 0.35, 1.0).is_some());
    assert_eq!(rotary_modulation_overlay(center, 24.0, 0.8, 0.5, 0.2), None);
    assert_eq!(
        rotary_modulation_overlay(center, 24.0, -0.1, 0.5, 0.8),
        None
    );
    assert_eq!(rotary_modulation_overlay(center, 24.0, 0.2, 0.5, 1.1), None);
    assert_eq!(rotary_modulation_overlay(center, 0.0, 0.2, 0.5, 0.8), None);
    assert_eq!(
        rotary_modulation_overlay(
            LogicalPoint {
                x: f32::NAN,
                y: 72.0
            },
            24.0,
            0.2,
            0.5,
            0.8
        ),
        None
    );
}

fn fw5_on(sample: u32, channel: u8, pitch: u8, note_id: i32, velocity: f32) -> MidiInputEvent {
    MidiInputEvent::NoteOn {
        sample,
        channel,
        pitch,
        note_id,
        velocity,
    }
}

fn fw5_off(sample: u32, channel: u8, pitch: u8, note_id: i32) -> MidiInputEvent {
    MidiInputEvent::NoteOff {
        sample,
        channel,
        pitch,
        note_id,
    }
}

#[test]
fn midi_indicator_basic_activity_zero_velocity_and_performance_semantics() {
    let mut model = MidiVoiceIndicatorModel::default();
    let out = model
        .process_batch(&[
            fw5_on(0, 0, 60, 1, 0.5),
            MidiInputEvent::Wheel {
                sample: 2,
                value: 0.75,
            },
            fw5_off(4, 0, 60, 1),
        ])
        .expect("batch");
    assert_eq!(out.len(), 3);
    assert_eq!(
        out[0].gates,
        vec![MidiVisualGate::NoteOn {
            lane: 0,
            pitch: 60,
            velocity: 0.5
        }]
    );
    assert!(out[0].snapshot.activity_edge);
    assert_eq!(out[0].snapshot.occupied_lane_count, 1);
    assert_eq!(out[1].gates, vec![]);
    assert!(out[1].snapshot.activity_edge);
    assert_eq!(out[2].gates, vec![MidiVisualGate::NoteOff { lane: 0 }]);
    assert_eq!(out[2].snapshot.occupied_lane_count, 0);
    assert!(model.process_batch(&[]).expect("empty").is_empty());

    let out = model
        .process_batch(&[fw5_on(0, 0, 61, 2, 0.8), fw5_on(1, 0, 61, 2, 0.0)])
        .expect("zero velocity batch");
    assert_eq!(out[1].gates, vec![MidiVisualGate::NoteOff { lane: 0 }]);
    assert_eq!(model.snapshot(false).occupied_lane_count, 0);
}

#[test]
fn midi_indicator_channel_pitch_and_note_id_own_independent_lanes() {
    let mut model = MidiVoiceIndicatorModel::default();
    let out = model
        .process_batch(&[
            fw5_on(0, 1, 60, 7, 0.5),
            fw5_on(1, 1, 60, 8, 0.8),
            fw5_on(2, 2, 60, 7, 1.0),
            fw5_on(3, 1, 60, 8, 1.0),
            fw5_off(4, 1, 60, 8),
        ])
        .expect("batch");
    assert_eq!(out[0].snapshot.occupied_lane_count, 1);
    assert_eq!(out[1].snapshot.occupied_lane_count, 2);
    assert_eq!(out[2].snapshot.occupied_lane_count, 3);
    assert_eq!(
        out[3].gates,
        vec![
            MidiVisualGate::NoteOff { lane: 1 },
            MidiVisualGate::NoteOn {
                lane: 1,
                pitch: 60,
                velocity: 1.0
            }
        ]
    );
    assert_eq!(out[4].gates, vec![MidiVisualGate::NoteOff { lane: 1 }]);
    let snapshot = model.snapshot(false);
    assert_eq!(snapshot.occupied_lane_count, 2);
    assert_eq!(snapshot.occupied_lanes[0].lane, 0);
    assert_eq!(snapshot.occupied_lanes[0].note_id, 7);
    assert_eq!(snapshot.occupied_lanes[1].lane, 2);
}

#[test]
fn midi_indicator_sustain_defers_release_and_retrigger_is_independent() {
    let mut model = MidiVoiceIndicatorModel::default();
    let out = model
        .process_batch(&[
            fw5_on(0, 0, 60, 3, 1.0),
            MidiInputEvent::Sustain {
                sample: 4,
                on: true,
            },
            fw5_off(8, 0, 60, 3),
            fw5_on(9, 0, 60, 3, 0.7),
            MidiInputEvent::Sustain {
                sample: 12,
                on: false,
            },
        ])
        .expect("batch");
    assert_eq!(out[2].gates, vec![]);
    assert_eq!(out[2].snapshot.occupied_lane_count, 1);
    assert_eq!(out[2].snapshot.active_held_count, 0);
    assert_eq!(out[2].snapshot.sustained_count, 1);
    assert_eq!(
        out[3].gates,
        vec![MidiVisualGate::NoteOn {
            lane: 1,
            pitch: 60,
            velocity: 0.7
        }]
    );
    assert_eq!(out[3].snapshot.occupied_lane_count, 2);
    assert_eq!(out[4].gates, vec![MidiVisualGate::NoteOff { lane: 0 }]);
    assert_eq!(out[4].snapshot.occupied_lane_count, 1);
    assert_eq!(out[4].snapshot.active_held_count, 1);
    assert_eq!(out[4].snapshot.sustained_count, 0);
}

#[test]
fn midi_indicator_all_notes_off_respects_pedal_and_panic_clears_input_state() {
    let mut model = MidiVoiceIndicatorModel::default();
    model
        .process_batch(&[
            fw5_on(0, 0, 60, 1, 1.0),
            fw5_on(0, 0, 61, 2, 1.0),
            MidiInputEvent::Sustain {
                sample: 1,
                on: true,
            },
            MidiInputEvent::AllNotesOff { sample: 2 },
        ])
        .expect("batch");
    let snapshot = model.snapshot(false);
    assert_eq!(snapshot.occupied_lane_count, 2);
    assert_eq!(snapshot.sustained_count, 2);
    assert_eq!(snapshot.active_held_count, 0);

    let out = model
        .process_batch(&[MidiInputEvent::Sustain {
            sample: 0,
            on: false,
        }])
        .expect("pedal up");
    assert_eq!(
        out[0].gates,
        vec![
            MidiVisualGate::NoteOff { lane: 0 },
            MidiVisualGate::NoteOff { lane: 1 }
        ]
    );
    assert_eq!(model.snapshot(false).occupied_lane_count, 0);

    model
        .process_batch(&[
            fw5_on(0, 0, 60, 1, 1.0),
            MidiInputEvent::Panic { sample: 1 },
        ])
        .expect("panic batch");
    assert_eq!(model.snapshot(false).occupied_lane_count, 0);
    assert!(!model.snapshot(false).sustain_pedal);
}

#[test]
fn midi_indicator_lane_overflow_steals_oldest_input_lane() {
    let mut model = MidiVoiceIndicatorModel::default();
    let events: Vec<_> = (0..33)
        .map(|index| fw5_on(index as u32, 0, index as u8, index, 1.0))
        .collect();
    let out = model.process_batch(&events).expect("33 notes");
    assert_eq!(out[31].snapshot.occupied_lane_count, 32);
    assert_eq!(
        out[32].gates,
        vec![
            MidiVisualGate::NoteOff { lane: 0 },
            MidiVisualGate::NoteOn {
                lane: 0,
                pitch: 32,
                velocity: 1.0
            }
        ]
    );
    let snapshot = model.snapshot(false);
    assert_eq!(snapshot.occupied_lane_count, 32);
    assert_eq!(snapshot.lane_capacity, 32);
    let lane0 = snapshot
        .occupied_lanes
        .iter()
        .find(|lane| lane.lane == 0)
        .expect("lane0");
    assert_eq!(lane0.note_id, 32);
}

#[test]
fn midi_indicator_malformed_or_unordered_batch_panics_without_prefix() {
    let mut model = MidiVoiceIndicatorModel::default();
    model
        .process_batch(&[fw5_on(0, 0, 60, 1, 1.0)])
        .expect("valid");
    assert_eq!(
        model.process_batch(&[fw5_on(0, 0, 61, 2, f32::NAN)]),
        Err(MidiInputError::InvalidEvent)
    );
    assert_eq!(model.snapshot(false).occupied_lane_count, 0);

    model
        .process_batch(&[fw5_on(0, 0, 60, 1, 1.0)])
        .expect("valid again");
    assert_eq!(
        model.process_batch(&[fw5_off(2, 0, 60, 1), fw5_off(1, 0, 60, 1)]),
        Err(MidiInputError::NonMonotonicSamples)
    );
    assert_eq!(model.snapshot(false).occupied_lane_count, 0);

    let overflow =
        vec![MidiInputEvent::AllNotesOff { sample: 0 }; FORGE_MAX_HOST_EVENTS_PER_BLOCK + 1];
    assert_eq!(
        model.process_batch(&overflow),
        Err(MidiInputError::TooManyEvents)
    );
}

#[test]
fn midi_lane_allocation_matches_canonical_forge_live_lane_oracle() {
    let mut canonical = rizz_engine::forge_live::Lanes::new();
    let mut visual = MidiVoiceIndicatorModel::default();
    assert_eq!(
        rizz_engine::forge_live::Lanes::key(15, 127),
        MidiVoiceIndicatorModel::key(15, 127)
    );
    assert_eq!(
        rizz_engine::forge_live::Lanes::key(1, 60),
        MidiVoiceIndicatorModel::key(1, 60)
    );
    for index in 0..33u8 {
        let key = rizz_engine::forge_live::Lanes::key(0, index);
        let (canonical_lane, _) = canonical.allocate(key, i32::from(index));
        let out = visual
            .process_batch(&[fw5_on(u32::from(index), 0, index, i32::from(index), 1.0)])
            .expect("note");
        let visual_lane = match out[0].gates.last() {
            Some(MidiVisualGate::NoteOn { lane, .. }) => *lane,
            other => panic!("expected note-on gate, got {other:?}"),
        };
        assert_eq!(
            visual_lane, canonical_lane,
            "allocation divergence at {index}"
        );
    }
    assert_eq!(visual.snapshot(false).occupied_lane_count, 32);
}

#[test]
fn invalidating_geometry_cache_hits_only_exact_input_keys() {
    let mut cache = InvalidatingGeometryCache::<u32, usize>::default();
    let mut calls = 0;
    for _ in 0..5 {
        let value = cache.get_or_build(7, || {
            calls += 1;
            42
        });
        assert_eq!(*value, 42);
    }
    assert_eq!(calls, 1);
    assert_eq!(
        cache.counters(),
        InvalidationCounters { hits: 4, builds: 1 }
    );
    cache.get_or_build(8, || {
        calls += 1;
        43
    });
    assert_eq!(calls, 2);
    assert_eq!(
        cache.counters(),
        InvalidationCounters { hits: 4, builds: 2 }
    );
    cache.invalidate();
    cache.get_or_build(8, || {
        calls += 1;
        44
    });
    assert_eq!(calls, 3);
    assert_eq!(cache.counters().builds, 3);

    assert_ne!(f32_input_bits(0.0), f32_input_bits(-0.0));
    let plain_nan = f32_input_bits(f32::NAN);
    let payload_nan = f32_input_bits(f32::from_bits(f32::NAN.to_bits() | 1));
    assert_ne!(plain_nan, payload_nan);
    let mut nan_cache = InvalidatingGeometryCache::<u32, usize>::default();
    nan_cache.get_or_build(plain_nan, || 1);
    nan_cache.get_or_build(payload_nan, || 2);
    assert_eq!(nan_cache.counters().builds, 2);
    assert_eq!(nan_cache.counters().hits, 0);
    assert_eq!(f64_input_bits(0.5), 0.5f64.to_bits());
}

#[test]
fn fwa_fixture_preserves_macro_default_unit_golden_vectors() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fwa-macro-default-unit-vectors.json"
    ))
    .expect("valid FW fallback A fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["descriptorCatalog"]["count"], 394);
    assert_eq!(
        fixture["descriptorCatalog"]["rows"]
            .as_array()
            .unwrap()
            .len(),
        394
    );
    let macro_rows = fixture["macroGolden"]["rows"].as_array().unwrap();
    assert_eq!(macro_rows.len(), 8);
    for (index, row) in macro_rows.iter().enumerate() {
        assert_eq!(row["key"], format!("macro{}", index + 1));
        assert_eq!(row["unit"], "r");
        assert_eq!(row["minimum"], 0.0);
        assert_eq!(row["maximum"], 1.0);
        assert_eq!(row["default"], 0.0);
        assert_eq!(row["defaultNormalized"], 0.0);
        assert_eq!(row["defaultRoundtrip"], 0.0);
        assert_eq!(row["continuous"], true);
    }
    let strip = &fixture["macroGolden"]["strip"];
    assert_eq!(strip["compact_required_height"], 578.0);
    assert_eq!(strip["expanded_required_height"], 286.0);
    assert_eq!(strip["empty_unmapped_count"], 8);
    assert_eq!(strip["macro1_normalized"], 0.625);
    assert_eq!(strip["macro1_first_start_normalized"], 0.5);
    assert_eq!(strip["macro1_first_end_normalized"], 0.9);
    assert_eq!(strip["macro1_second_reversed"], true);
    assert_eq!(strip["macro1_second_end_normalized"], 0.04999999999999999);
    assert_eq!(strip["macro2_via_scaled_endpoint_min"], 0.5);
    assert_eq!(strip["macro2_via_scaled_endpoint_max"], 1.0);
    assert_eq!(strip["typed_macro_normalized"], 0.75);
    assert_eq!(strip["keyboard_macro_step_normalized"], 0.76);
    assert_eq!(strip["reset_macro_normalized"], 0.0);
    assert_eq!(strip["malformed_macro_entry_nonmutating"], true);
    assert_eq!(strip["macro_cancel_restored_opening_patch"], true);
    assert_eq!(strip["committed_macro_edit_reverted_by_draft_cancel"], true);
}

#[test]
fn fwa_canonical_macro_strip_oracle_matches_golden_vectors() {
    let target = rizz_vm::forge::Target {
        track: rizz_core::TrackId::new(),
        slot: rizz_core::DeviceId::new(),
        revision: 19,
    };
    let report = rizz_vm::forge::vectors::validate_macro_strip_vectors(target)
        .expect("canonical macro strip vectors");
    assert_eq!(report.focus_keys.len(), 8);
    assert_eq!(report.empty_unmapped_count, 8);
    assert!((report.macro1_normalized - 0.625).abs() < 1e-12);
    assert_eq!(report.macro1_first_destination, "filter1.cutoff");
    assert!((report.macro1_first_start_normalized - 0.5).abs() < 1e-12);
    assert!((report.macro1_first_end_normalized - 0.9).abs() < 1e-12);
    assert!(report.macro1_second_reversed);
    assert!((report.macro1_second_end_normalized - 0.05).abs() < 1e-12);
    assert!((report.macro2_via_scaled_endpoint_min - 0.5).abs() < 1e-12);
    assert_eq!(report.macro2_via_scaled_endpoint_max, 1.0);
    assert_eq!(report.macro2_via_use_count, 1);
    assert!(report.macro3_unmapped);
    assert!(report.macro3_unmapped_help_visible);
    assert_eq!(report.typed_macro_normalized, 0.75);
    assert!((report.keyboard_macro_step_normalized - 0.76).abs() < 1e-12);
    assert!(report.malformed_macro_entry_nonmutating);
    assert!(report.macro_cancel_restored_opening_patch);
    assert!(report.committed_macro_edit_reverted_by_draft_cancel);
    assert_eq!(report.reset_macro_normalized, 0.0);
    assert!(report.compact_hit_geometry_valid);
    assert!(report.expanded_hit_geometry_valid);

    for (index, key) in report.focus_keys.iter().enumerate() {
        let descriptor = rizz_dsp::forge::params::V1::get(key).expect("macro descriptor");
        assert_eq!(key, &format!("macro{}", index + 1));
        assert_eq!(descriptor.unit, "r");
        assert_eq!(
            (descriptor.min, descriptor.max, descriptor.default),
            (0.0, 1.0, 0.0)
        );
        assert_eq!(descriptor.normalize(0.0), Some(0.0));
    }
}

#[test]
fn fw7_fixture_preserves_filter_response_curves_and_boundaries() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw7-filter-response-curves.json"))
            .expect("valid FW7 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["caseCount"], 90);
    assert_eq!(fixture["cases"].as_array().unwrap().len(), 90);
    assert_eq!(fixture["axis"]["points"], 128);
    assert_eq!(fixture["axis"]["minHz"], 20.0);
    assert_eq!(fixture["axis"]["maxHz"], 20_000.0);
    assert_eq!(fixture["axis"]["rangeDb"], 36.0);
    let frequencies = fixture["axis"]["frequenciesHz"].as_array().unwrap();
    assert_eq!(frequencies.len(), 128);
    assert_eq!(frequencies[0], 20.0);
    assert_eq!(frequencies[127], 20_000.0);
    assert_eq!(fixture["canonical48Oracle"]["sampleBitsMismatched"], 0);
    assert_eq!(fixture["canonical48Oracle"]["peakBitsEqual"], true);

    let cases = fixture["cases"].as_array().unwrap();
    let case = |id: &str| {
        cases
            .iter()
            .find(|case| case["id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    assert_eq!(case("mode-low-resonance-0.9")["peakDb"], 13.718639373779297);
    assert_eq!(case("mode-high-resonance-0.5")["peakDb"], 3.229649305343628);
    assert_eq!(case("mode-peak-resonance-0.5")["peakDb"], 8.606639862060547);
    assert_eq!(
        case("mode-comb-resonance-0.9")["peakDb"],
        18.562171936035156
    );
    assert_eq!(
        case("mode-formant-resonance-0.5")["peakDb"],
        0.2212839275598526
    );
    assert_eq!(case("cutoff-low-20hz")["peakX"], 0.0);
    assert_eq!(case("cutoff-low-20000hz")["peakX"], 0.9921259880065918);
    assert_eq!(case("cascade-low-false")["peakDb"], 3.2304346561431885);
    assert_eq!(case("cascade-low-true")["peakDb"], 6.460874080657959);
    assert_eq!(case("comb-negative-false")["peakX"], 1.0);
    assert_eq!(case("comb-negative-true")["peakX"], 0.4645669162273407);
    assert_ne!(
        case("formant-vowel-0")["samples"],
        case("formant-vowel-1")["samples"]
    );
    assert_ne!(
        case("rate-low-44100")["samples"],
        case("rate-low-96000")["samples"]
    );
    assert_eq!(case("off-48000")["peakDb"], serde_json::Value::Null);
    assert!(
        case("off-48000")["samples"]
            .as_array()
            .unwrap()
            .iter()
            .all(|sample| *sample == 0.0)
    );

    let witness = &fixture["nonlinearityWitness"];
    assert_eq!(witness["maxAbsDbDifference"], 1.0447939531438877);
    assert_eq!(witness["smallImpulsePeakDb"], 39.21891962894523);
    assert_eq!(witness["largeImpulsePeakDb"], 38.17418506227615);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 6);
}

#[test]
fn fw8_fixture_preserves_lfo_display_vectors_and_stochastic_boundary() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw8-lfo-display-vectors.json"))
            .expect("valid FW8 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["pointsPerCurve"], 128);
    assert_eq!(fixture["canonicalOracle"]["sampleBitsMismatched"], 0);
    assert_eq!(fixture["curves"].as_array().unwrap().len(), 11);
    assert_eq!(fixture["discontinuities"].as_array().unwrap().len(), 6);
    assert_eq!(fixture["shapeOrder"].as_array().unwrap().len(), 9);
    assert_eq!(
        fixture["deterministicCurveShapes"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(fixture["stochasticShapes"].as_array().unwrap().len(), 2);

    let curve = |id: &str| {
        fixture["curves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|curve| curve["id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    assert_eq!(curve("shape-sine")["samples"][0], 0.0);
    assert_eq!(curve("shape-sine")["samples"][32], 1.0);
    assert_eq!(curve("shape-triangle")["samples"][0], -1.0);
    assert_eq!(curve("shape-triangle")["samples"][64], 1.0);
    assert_eq!(curve("shape-saw-up")["samples"][0], -1.0);
    assert_eq!(curve("shape-saw-down")["samples"][0], 1.0);
    assert_eq!(curve("shape-square")["samples"][0], 1.0);
    assert_eq!(curve("shape-square")["samples"][64], -1.0);
    assert_eq!(curve("shape-sine-unipolar")["samples"][0], 0.5);
    assert_eq!(curve("shape-sine-unipolar")["samples"][32], 1.0);

    let probe = |id: &str| {
        fixture["discontinuities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|probe| probe["id"] == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };
    assert_eq!(probe("saw-up-cycle-edge")["atValue"], -1.0);
    assert_eq!(probe("saw-down-cycle-edge")["atValue"], 1.0);
    assert_eq!(probe("square-half-edge")["atValue"], -1.0);
    assert_eq!(probe("pulse-width-025-edge")["atValue"], -1.0);
    assert_eq!(probe("steps-custom-step0-to-step1")["atValue"], -0.25);

    let phases = fixture["phaseVectors"].as_array().unwrap();
    assert_eq!(phases[1]["tick0Value"], 1.0);
    assert_eq!(phases[2]["tick0Value"], 1.2246468525851679e-16);
    assert_eq!(phases[4]["tick0Value"], 0.0);
    assert_eq!(phases[5]["tick0Value"], 0.0);
    assert_eq!(phases[6]["tick0Value"], 0.0);
    let origins = fixture["originVectors"].as_array().unwrap();
    assert_eq!(origins[0]["anchorTick"], 0.0);
    assert_eq!(origins[1]["anchorTick"], 960.0);
    assert_eq!(origins[2]["anchorTick"], 1920.0);
    assert!(origins.iter().all(|row| row["anchorPlus240Value"] == 1.0));
    assert_eq!(fixture["patternPhaseVector"]["fraction025Value"], 1.0);
    assert_eq!(fixture["patternPhaseVector"]["fraction075Value"], -1.0);

    let divisions = fixture["divisionRows"].as_array().unwrap();
    assert_eq!(divisions.len(), 22);
    assert_eq!(divisions[0]["periodTicksAt120Bpm"], 1920.0);
    assert_eq!(divisions[12]["wire"], "1/8T");
    assert_eq!(divisions[12]["periodTicks"], 320);
    assert_eq!(divisions[12]["framesAt120Bpm48k"], 8000);
    let tempo = fixture["tempoVectors"].as_array().unwrap();
    assert_eq!(tempo[0]["free1HzPeriodTicks"], 960.0);
    assert_eq!(tempo[1]["free1HzPeriodTicks"], 1920.0);
    assert_eq!(tempo[2]["free1HzPeriodTicks"], 3840.0);
    assert!(tempo.iter().all(|row| row["syncedSquareAtTick480"] == -1.0));
    assert_eq!(tempo[1]["free1HzSineAtTick480"], 1.0);
    assert_eq!(tempo[2]["free1HzSineAtTick480"], 0.7071067690849304);

    let frames = fixture["frameEdgeVectors"].as_array().unwrap();
    assert_eq!(frames[0]["value"], 1.0);
    assert_eq!(frames[1]["value"], -1.0);
    assert_eq!(frames[2]["value"], -1.0);
    assert_eq!(frames[3]["value"], 1.0);
    let gate = fixture["gateVectors"].as_array().unwrap();
    assert_eq!(gate[2]["depth"], 0.25);
    assert_eq!(gate[2]["output"], 0.25);
    assert_eq!(gate[4]["depth"], 1.0);
    assert_eq!(gate[4]["output"], 1.0);

    let stochastic = fixture["stochastic"].as_array().unwrap();
    assert_eq!(stochastic.len(), 2);
    assert_eq!(stochastic[0]["shape"], "hold");
    assert_eq!(stochastic[0]["cycleStartValues"][0], 0.6966078281402588);
    assert_eq!(stochastic[0]["midCycleValue"], 0.6966078281402588);
    assert_eq!(stochastic[1]["shape"], "smooth-random");
    assert_eq!(stochastic[1]["cycleStartValues"][0], 0.888155460357666);
    assert_eq!(stochastic[1]["midCycleValue"], 0.023862004280090332);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw9_fixture_preserves_env2_and_matrix_destination_truth() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw9-env2-matrix-destination-curves.json"
    ))
    .expect("valid FW9 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["canonicalOracle"]["sampleBitsMismatched"], 0);
    assert_eq!(fixture["canonicalOracle"]["matrixBaseBitsMismatched"], 0);
    assert_eq!(fixture["canonicalOracle"]["matrixDestinationCount"], 7);
    assert_eq!(
        fixture["canonicalOracle"]["matrixZeroSumExactBaseBits"],
        true
    );

    let default = &fixture["env2"]["default"];
    assert_eq!(default["attackS"], 0.004999999888241291);
    assert_eq!(default["decayS"], 0.20000000298023224);
    assert_eq!(default["sustain"], 0.800000011920929);
    assert_eq!(default["releaseS"], 0.20000000298023224);
    assert_eq!(default["previewTotalSeconds"], 0.6549999713897705);
    assert_eq!(default["sampleCount"], 192);
    assert_eq!(default["peak"], 1.0);
    assert_eq!(default["peakIndex"], 1);
    assert_eq!(default["rawLandmarks"]["first"], 0.1666666716337204);
    assert_eq!(default["rawLandmarks"]["attackEnd"], 1.0);
    assert_eq!(default["rawLandmarks"]["gateOff"], 0.79666668176651);
    assert_eq!(default["rawLandmarks"]["last"], 0.0);
    assert_eq!(fixture["env2"]["customCurved"]["retrigger"], "legato");
    assert!(
        fixture["env2"]["previewRetriggerTruth"]
            .as_str()
            .unwrap()
            .contains("Retrigger::Restart")
    );

    let frames = fixture["env2"]["frameRows"].as_array().unwrap();
    assert_eq!(frames[0]["attackFrames"], 220);
    assert_eq!(frames[0]["matrixRampSamples"], 221);
    assert_eq!(frames[1]["attackFrames"], 240);
    assert_eq!(frames[1]["matrixRampSamples"], 240);
    assert_eq!(frames[2]["attackFrames"], 480);
    assert_eq!(frames[2]["matrixRampSamples"], 480);

    let curves = fixture["env2"]["curveVectors"].as_array().unwrap();
    assert_eq!(curves[0]["fw1Shape025"], 0.5714285714285714);
    assert_eq!(curves[0]["progress025"], 0.5714285969734192);
    assert_eq!(curves[1]["progress050"], 0.5);
    assert_eq!(curves[2]["fw1Shape025"], 0.07692307692307693);
    assert_eq!(curves[2]["progress025"], 0.07692307978868484);

    let retriggers = fixture["env2"]["retriggerVectors"].as_array().unwrap();
    assert_eq!(retriggers[0]["afterRetriggerFirst6"][0], 0.2503645420074463);
    assert_eq!(
        retriggers[1]["afterRetriggerFirst6"][0],
        0.25041666626930237
    );
    assert_eq!(
        retriggers[2]["afterRetriggerFirst6"][0],
        0.00020833333837799728
    );
    assert_eq!(fixture["env2"]["earlyRelease"]["levelAtGateOff"], 0.25);
    assert_eq!(
        fixture["env2"]["earlyRelease"]["releaseFirst6"][0],
        0.2499479204416275
    );
    assert_eq!(
        fixture["env2"]["fw1InverseWitness"]["progress"],
        0.2500000007916242
    );

    assert_eq!(
        fixture["matrix"]["destinationOrder"],
        serde_json::json!([
            "filter1.cutoff",
            "filter2.cutoff",
            "osc1.pos",
            "osc2.pos",
            "osc1.level",
            "osc2.level",
            "glide.time"
        ])
    );
    let destinations = fixture["matrix"]["destinations"].as_array().unwrap();
    assert_eq!(destinations.len(), 7);
    let cutoff = &destinations[0];
    assert_eq!(cutoff["curves"][1]["target"], 20.0);
    assert_eq!(cutoff["curves"][2]["target"], 31.62277660168379);
    assert_eq!(cutoff["curves"][3]["target"], 1000.0);
    assert_eq!(cutoff["curves"][4]["target"], 20000.0);
    assert_eq!(cutoff["denseCurve"]["pointCount"], 65);
    assert_eq!(cutoff["denseCurve"]["step"], 0.03125);
    assert_eq!(cutoff["denseCurve"]["rows"].as_array().unwrap().len(), 65);
    assert_eq!(cutoff["denseCurve"]["rows"][16]["sum"], -0.5);
    assert_eq!(
        cutoff["denseCurve"]["rows"][16]["target"],
        31.62277660168379
    );
    assert_eq!(cutoff["denseCurve"]["rows"][32]["sum"], 0.0);
    assert_eq!(cutoff["denseCurve"]["rows"][32]["target"], 1000.0);
    assert_eq!(cutoff["denseCurve"]["rows"][48]["sum"], 0.5);
    assert_eq!(cutoff["denseCurve"]["rows"][48]["target"], 20000.0);
    let osc_level = &destinations[4];
    assert_eq!(osc_level["curves"][3]["target"], 0.5);
    assert_eq!(osc_level["curves"][4]["target"], 1.0);
    let glide = &destinations[6];
    assert_eq!(glide["curves"][5]["target"], 2.0);

    let roundtrips = fixture["canonicalOracle"]["descriptorRoundtripAtZero"]
        .as_array()
        .unwrap();
    assert_eq!(roundtrips[0]["matrixTarget"], 1000.0);
    assert!(
        include_str!("../fixtures/fw9-env2-matrix-destination-curves.json")
            .contains("\"descriptorRoundtrip\": 999.9999999999999")
    );
    assert!(
        include_str!("../fixtures/fw9-env2-matrix-destination-curves.json")
            .contains("\"signedDelta\": 1.1368683772161603e-13")
    );
    assert_eq!(roundtrips[0]["bitExact"], false);
    assert_eq!(roundtrips[4]["bitExact"], true);

    let sources = fixture["matrix"]["sourceDomains"].as_array().unwrap();
    assert_eq!(sources.len(), 10);
    assert_eq!(sources[7]["exactMidiPitchDomain"][0], -0.6075949367088608);
    assert_eq!(sources[7]["exactMidiPitchDomain"][1], 1.0);
    assert_eq!(
        sources[8]["exactSeededDiscreteDomain"][1],
        0.9999998807907104
    );

    let witnesses = &fixture["matrix"]["routeWitnesses"];
    assert_eq!(
        witnesses["cutoffLfoPositiveDepthSourceMinus1"],
        31.62277660168379
    );
    assert_eq!(witnesses["cutoffLfoPositiveDepthSourceZero"], 1000.0);
    assert_eq!(witnesses["cutoffLfoPositiveDepthSourcePlus1"], 20000.0);
    assert_eq!(witnesses["cutoffLfoNegativeDepthSourceMinus1"], 20000.0);
    assert_eq!(
        witnesses["cutoffLfoNegativeDepthSourcePlus1"],
        31.62277660168379
    );
    let corners = witnesses["env2ViaBendCorners"].as_array().unwrap();
    assert_eq!(corners[0]["target"], 1000.0);
    assert_eq!(corners[2]["target"], 125.89253081256167);
    assert_eq!(corners[3]["target"], 7943.283001347199);

    let smoothing = &fixture["matrix"]["smoothing"];
    assert_eq!(smoothing["rampSamples"], 240);
    assert_eq!(smoothing["initialTargetImmediate"], 1000.0);
    assert_eq!(
        smoothing["changeBase1000To2000"]["step1"],
        1004.1666666666666
    );
    assert_eq!(smoothing["changeBase1000To2000"]["step120"], 1500.0);
    assert_eq!(smoothing["changeBase1000To2000"]["step240"], 2000.0);
    assert_eq!(smoothing["interruptedToward500FirstOutput"], 1993.75);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 5);
}

#[test]
fn fw10_fixture_preserves_warp_comparison_and_unavailable_boundary() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw10-oscillator-warp-comparison.json"
    ))
    .expect("valid FW10 fixture");
    assert_eq!(fixture["schema"], 1);
    let close = |value: &serde_json::Value, expected: f64| {
        (value.as_f64().unwrap() - expected).abs() <= 1e-6
    };
    assert_eq!(fixture["canonicalOracle"]["sourceRepeatBitsMismatched"], 0);
    let zero = fixture["canonicalOracle"]["amountZeroIdentity"]
        .as_array()
        .unwrap();
    assert_eq!(zero.len(), 6);
    assert!(zero.iter().all(|row| row["identicalBitCount"] == 256));
    assert!(zero.iter().all(|row| row["differentBitCount"] == 0));

    assert_eq!(
        fixture["metadata"]["warpModeOrder"],
        serde_json::json!([
            "none",
            "bend",
            "sync",
            "mirror",
            "pulse-width",
            "sync-aa",
            "mirror-aa"
        ])
    );
    assert_eq!(
        fixture["metadata"]["phaseMetadata"]["phaseOffsetControl"],
        serde_json::Value::Null
    );
    let mappings = fixture["metadata"]["readPhaseMappings"].as_array().unwrap();
    assert_eq!(mappings.len(), 7);
    let mapping = |mode: &str| mappings.iter().find(|row| row["mode"] == mode).unwrap();
    assert_eq!(mapping("sync")["amount05PhaseRows"][6]["read"], 3.375);
    assert_eq!(
        mapping("sync")["amount05PhaseRows"][6]["wrappedRead"],
        0.375
    );
    assert_eq!(mapping("mirror")["amount05PhaseRows"][6]["read"], 0.625);
    assert!(
        include_str!("../fixtures/fw10-oscillator-warp-comparison.json")
            .contains("\"read\": 0.49019607843137253")
    );
    assert_eq!(
        mapping("pulse-width")["amount05PhaseRows"][8]["wrappedRead"],
        0.0
    );
    assert_eq!(
        mapping("sync-aa")["singleMemorylessDisplayCurveUnavailable"],
        true
    );
    assert_eq!(
        mapping("mirror-aa")["singleMemorylessDisplayCurveUnavailable"],
        true
    );

    let modes = fixture["cycle"]["modes"].as_array().unwrap();
    assert_eq!(modes.len(), 6);
    let mode = |name: &str| modes.iter().find(|row| row["mode"] == name).unwrap();
    assert!(close(&mode("bend")["source"][0], -1.31075622200304e-16));
    assert!(close(&mode("bend")["postWarp"][1], 0.03675931692123413));
    assert!(close(&mode("sync")["postWarp"][1], 0.11022220551967621));
    assert_eq!(
        mode("sync")["metrics"]["maxAbsDifference"],
        1.9852023124694824
    );
    assert!(close(&mode("mirror")["postWarp"][1], 0.03680722415447235));
    assert!(close(
        &mode("pulse-width")["postWarp"][32],
        0.9995258450508118
    ));
    assert_eq!(mode("sync-aa")["postWarp"][0], 0.0);
    assert!(close(&mode("sync-aa")["postWarp"][1], 0.08164607733488083));
    assert!(close(
        &mode("mirror-aa")["postWarp"][1],
        0.03362667188048363
    ));
    assert!(
        modes
            .iter()
            .all(|row| row["metrics"]["postAllFinite"] == true)
    );
    assert!(
        modes
            .iter()
            .all(|row| row["metrics"]["postAllZero"] == false)
    );
    assert!(
        modes
            .iter()
            .all(|row| row["metrics"]["postConstantBits"] == false)
    );

    let sweeps = fixture["amountSweeps"].as_array().unwrap();
    assert_eq!(sweeps.len(), 24);
    assert!(
        sweeps
            .iter()
            .filter(|row| row["amount"] == 0.0)
            .all(|row| row["metrics"]["identicalBitCount"] == 256)
    );
    let sync_one = sweeps
        .iter()
        .find(|row| row["mode"] == "sync" && row["amount"] == 1.0)
        .unwrap();
    assert!(close(
        &sync_one["metrics"]["maxAbsDifference"],
        1.9807852506637573
    ));

    assert_eq!(fixture["positionSweeps"].as_array().unwrap().len(), 18);
    let pos_sync = fixture["positionSweeps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["mode"] == "sync" && row["position"] == 0.5)
        .unwrap();
    assert!(close(
        &pos_sync["metrics"]["maxAbsDifference"],
        1.5560519695281982
    ));
    let random = fixture["randomPhaseVectors"].as_array().unwrap();
    assert!(close(&random[0]["key60First8"][0], -1.31075622200304e-16));
    assert_eq!(random[0]["key60First8"], random[0]["key61First8"]);
    assert!(close(&random[1]["key60First8"][0], 0.7708803415298462));
    assert!(close(&random[1]["key61First8"][0], 0.4503440260887146));
    assert!(close(&random[2]["key60First8"][0], 0.9820707440376282));
    assert!(close(&random[2]["key61First8"][0], 0.8041839599609375));

    let high = fixture["aaRateVectors"]["highRate025"].as_array().unwrap();
    assert_eq!(high.len(), 2);
    assert!(
        high.iter()
            .all(|row| row["metrics"]["identicalBitCount"] == 128)
    );
    assert!(
        high.iter()
            .all(|row| row["metrics"]["differentBitCount"] == 0)
    );
    let mid = fixture["aaRateVectors"]["midRate006"].as_array().unwrap();
    assert!(close(
        &mid[0]["metrics"]["maxAbsDifference"],
        0.20595258474349976
    ));
    assert!(close(
        &mid[1]["metrics"]["maxAbsDifference"],
        1.7496066093444824
    ));

    let reverse = fixture["reverseVectors"].as_array().unwrap();
    assert_eq!(reverse.len(), 2);
    assert_eq!(reverse[0]["reverseBitMismatches"], 0);
    assert_eq!(reverse[1]["reverseBitMismatches"], 0);
    assert_eq!(reverse[0]["firstForward8"][0], -0.5);
    assert!(close(&reverse[0]["firstReverse8"][1], -0.8798978924751282));
    assert!(close(&reverse[1]["firstForward8"][1], -0.07624810934066772));
    assert!(close(&reverse[1]["firstReverse8"][1], -0.8782538175582886));
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 5);
}

#[test]
fn fw11_fixture_preserves_compare_slot_targeting_and_cancellation() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw11-patch-compare-slot-invariants.json"
    ))
    .expect("valid FW11 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["contract"]["compareInspectionOnly"], true);
    assert_eq!(fixture["contract"]["compareNeverMutatesDraft"], true);
    assert_eq!(fixture["contract"]["restoreOnlyExitsInspection"], true);
    assert_eq!(fixture["contract"]["explicitApplyIsOnlyPublication"], true);
    assert_eq!(fixture["contract"]["cancelIsLocalAndNeverPublishes"], true);
    assert_eq!(
        fixture["contract"]["targetIdentityUsesExactTrackSlotAndRevision"],
        true
    );
    assert_eq!(
        fixture["contract"]["draftPreviewSerializedLimitBytes"],
        65_536
    );

    let compare = &fixture["compareInteraction"];
    assert_eq!(compare["cleanCompareRejected"], true);
    assert_eq!(compare["compareEntered"], true);
    assert_eq!(compare["compareRevisionAfterBegin"], 1);
    assert_eq!(compare["repeatedCompareRevisionUnchanged"], true);
    assert_eq!(compare["loadedPreviewMatchesOpening"], true);
    assert_eq!(compare["boundedPreviewLen"], 133);
    assert_eq!(compare["previewTargetMatches"], true);
    assert_eq!(compare["compareDidNotMutatePatch"], true);
    assert_eq!(compare["compareDidNotMutateRevision"], true);
    assert_eq!(compare["restoreExited"], true);
    assert_eq!(compare["restorePreservedEdit"], true);
    assert_eq!(compare["restoreWhenAlreadyDraftReturnedFalse"], true);
    assert_eq!(compare["compareRevisionAfterRestore"], 2);
    assert_eq!(compare["editDuringCompareExits"], true);
    assert_eq!(compare["newerEditPreserved"], true);
    assert_eq!(compare["editRevisionAfterNewerEdit"], 2);
    let view = &compare["view"];
    assert_eq!(view["phase"], "LoadedPatch");
    assert_eq!(view["compare_label"], "Loaded patch");
    assert_eq!(view["restore_label"], "Back to draft");
    assert_eq!(view["restore_focus_order"], 1);
    assert_eq!(view["scalar_change_count"], 1);
    assert_eq!(view["route_change_count"], 0);
    assert_eq!(view["rate_pattern_change_count"], 0);
    assert_eq!(view["omitted_change_count"], 0);
    assert_eq!(view["changes"][0]["key"], "filter1.cutoff");
    assert_eq!(view["changes"][0]["loaded"], "112.47 Hz");
    assert_eq!(view["changes"][0]["draft"], "8.800 kHz");
    assert_eq!(
        view["status_text"],
        "Inspecting loaded patch · 1 scalar and 0 routes changed"
    );
    assert!(
        view["accessibility_text"]
            .as_str()
            .unwrap()
            .contains("without changing, canceling or applying")
    );

    let canonical = &fixture["canonicalReports"]["draftCompare"];
    assert_eq!(canonical["clean_compare_rejected"], true);
    assert_eq!(canonical["compare_entered"], true);
    assert_eq!(canonical["repeated_compare_idempotent"], true);
    assert_eq!(canonical["phase_after_begin"], "LoadedPatch");
    assert_eq!(canonical["scalar_change_count"], 1);
    assert_eq!(canonical["first_changed_key"], "filter1.cutoff");
    assert_eq!(canonical["loaded_readout"], "112.47 Hz");
    assert_eq!(canonical["draft_readout"], "8.800 kHz");
    assert_eq!(canonical["preview_is_loaded_patch"], true);
    assert_eq!(canonical["bounded_preview_len"], 133);
    assert_eq!(canonical["patch_unchanged_by_compare"], true);
    assert_eq!(canonical["revision_unchanged_by_compare"], true);
    assert_eq!(canonical["restore_exits_without_patch_mutation"], true);
    assert_eq!(canonical["dirty_after_restore"], true);
    assert_eq!(canonical["edit_during_compare_exits"], true);
    assert_eq!(canonical["newer_edit_preserved"], true);
    assert_eq!(canonical["revision_rebind_exits_compare"], true);
    assert_eq!(canonical["compare_after_revision_rebind"], true);
    assert_eq!(canonical["cross_target_rejected"], true);
    assert_eq!(canonical["topology_route_change_count"], 2);
    assert_eq!(canonical["topology_preset_identity_changed"], true);
    assert_eq!(canonical["topology_scalar_change_count"], 2);
    assert_eq!(canonical["topology_rate_pattern_change_count"], 1);
    assert_eq!(canonical["rate_pattern_status_visible"], true);
    assert_eq!(canonical["equivalent_reset_not_counted"], true);
    assert_eq!(canonical["compare_revision_after_round_trip"], 7);

    let workflow = &fixture["canonicalReports"]["sessionWorkflow"];
    assert_eq!(workflow["opening_name"], "Wobble 1/8T");
    assert_eq!(workflow["opening_status"], "Wobble 1/8T · saved patch");
    assert_eq!(
        workflow["opening_factory_status"],
        "Wobble 1/8T · factory unmodified"
    );
    assert_eq!(workflow["edited_scalar_normalized"], 0.75);
    assert_eq!(workflow["edited_status"], "Wobble 1/8T · local changes");
    assert_eq!(workflow["switched_name"], "Deep Diction");
    assert_eq!(workflow["switched_status"], "Deep Diction · local changes");
    assert_eq!(
        workflow["switched_factory_status"],
        "Deep Diction · factory unmodified"
    );
    assert_eq!(workflow["cancel_restored_opening_patch"], true);
    assert_eq!(workflow["canceled_status"], "Wobble 1/8T · saved patch");
    assert_eq!(workflow["apply_replaced_patch"], true);
    assert_eq!(workflow["apply_preset_token"], "Deep Diction");
    assert_eq!(workflow["apply_scalar_normalized"], 0.625);
    assert_eq!(workflow["reopened_revision"], 42);
    assert_eq!(workflow["reopened_status"], "Deep Diction · saved patch");
    assert_eq!(
        workflow["reopened_factory_status"],
        "Deep Diction · modified from factory"
    );
    assert_eq!(workflow["stale_editor_apply_rejected"], true);

    let stale = &fixture["canonicalReports"]["staleApplyFixture"];
    assert!(
        stale["stale_revision_error"]
            .as_str()
            .unwrap()
            .contains("revision")
    );
    assert!(
        stale["foreign_patch_error"]
            .as_str()
            .unwrap()
            .contains("patch changed")
    );
    assert_eq!(stale["dirty_preserved"], true);
    assert_ne!(stale["opening_patch"], stale["edited_patch"]);

    let slot = &fixture["slotTargeting"];
    assert_eq!(slot["openCleanApplyNone"], true);
    assert_eq!(slot["openEditRevision"], 0);
    assert_eq!(slot["editRevisionAfterThreeScalars"], 3);
    assert_eq!(slot["validApplySome"], true);
    assert_eq!(slot["validApplyTargetMatches"], true);
    assert_eq!(slot["validApplyKeys"], true);
    assert_eq!(slot["cancelRestoredOpeningPatch"], true);
    assert_eq!(slot["cancelCleanApplyNone"], true);
    assert_eq!(slot["cancelEditRevision"], 4);
    assert_eq!(slot["cancelIsOrdinaryRevision"], true);
    assert_eq!(
        slot["wrongTrackError"],
        "Forge editor target track mismatch"
    );
    assert_eq!(
        slot["staleRevisionError"],
        "Forge editor target revision is stale"
    );
    assert_eq!(slot["wrongSlotError"], "Forge editor target slot mismatch");
    assert_eq!(
        slot["foreignPatchError"],
        "Forge instrument patch changed outside the editor"
    );
    assert_eq!(slot["staleRejectionsPreservedDirtyDraft"], true);
    assert_eq!(
        slot["missingInstrumentOpenError"],
        "Forge instrument is missing"
    );
    assert_eq!(
        slot["disabledInstrumentOpenError"],
        "Forge instrument is disabled"
    );
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw12_reduction_functions_preserve_extrema_and_boundaries() {
    use crate::{
        finite_min_max, reduce_extrema_pairs, reduce_uniform_samples, uniform_sample_indexes,
    };
    let samples = [0.0f32, 0.5, -1.0, 0.25, 1.0, -0.25, 0.75, 0.0];
    assert_eq!(finite_min_max(&samples), Some((-1.0, 1.0)));
    assert_eq!(
        reduce_extrema_pairs(&samples, 4),
        Some(vec![(0.0, 0.5), (-1.0, 0.25), (-0.25, 1.0), (0.0, 0.75)])
    );
    assert_eq!(
        reduce_uniform_samples(&samples, 4),
        Some(vec![0.0, -1.0, 1.0, 0.0])
    );
    assert_eq!(uniform_sample_indexes(8, 4), Some(vec![0, 2, 4, 7]));
    assert_eq!(reduce_uniform_samples(&samples, 1), Some(vec![0.0]));
    assert_eq!(reduce_extrema_pairs(&samples, 0), None);
    assert_eq!(reduce_uniform_samples(&samples, 0), None);
    assert_eq!(uniform_sample_indexes(8, 0), None);
    assert_eq!(reduce_extrema_pairs(&samples, 9), None);
    assert_eq!(reduce_uniform_samples(&samples, 9), None);
    assert_eq!(finite_min_max(&[]), None);
    assert_eq!(finite_min_max(&[0.0, f32::NAN]), None);
}

#[test]
fn fw12_fixture_preserves_reduction_peaks_and_cache_invalidation() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw12-geometry-reduction-experiments.json"
    ))
    .expect("valid FW12 fixture");
    assert_eq!(fixture["schema"], 1);
    let close = |value: &serde_json::Value, expected: f64| {
        (value.as_f64().unwrap() - expected).abs() <= 1e-6
    };
    let rows = fixture["canonicalWaveforms"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row = |name: &str| rows.iter().find(|row| row["recipe"] == name).unwrap();

    let basic = row("Basic");
    assert_eq!(basic["positionBits"], 1_056_964_608);
    assert_eq!(basic["sourceSampleCount"], 2048);
    assert_eq!(basic["sourceMin"], -1.0);
    assert_eq!(basic["sourceMax"], 1.0);
    assert_eq!(basic["firstSample"], 0.0);
    assert_eq!(basic["centerSample"], 0.0);
    assert!(close(&basic["lastSample"], -0.3142562806606293));
    let widths = basic["widths"].as_array().unwrap();
    assert_eq!(widths.len(), 4);
    assert!(
        widths
            .iter()
            .all(|width| width["extrema"]["exactSourceMin"] == true)
    );
    assert!(
        widths
            .iter()
            .all(|width| width["extrema"]["exactSourceMax"] == true)
    );
    assert!(
        widths
            .iter()
            .all(|width| width["extrema"]["peakAbsShortfall"] == 0.0)
    );
    assert!(
        widths
            .iter()
            .all(|width| width["extrema"]["contiguousNonOverlappingCoverage"] == true)
    );
    assert!(
        widths
            .iter()
            .all(|width| width["extrema"]["everyBinNonEmpty"] == true)
    );
    assert_eq!(widths[0]["sourceRanges"][0], serde_json::json!([0, 128]));
    assert_eq!(
        widths[0]["sourceRanges"][15],
        serde_json::json!([1920, 2048])
    );
    assert_eq!(
        widths[0]["extrema"]["pairs"][0],
        serde_json::json!([0.0, 1.0])
    );
    assert!(close(
        &widths[0]["extrema"]["pairs"][1][0],
        0.638038694858551
    ));
    assert!(close(
        &widths[0]["extrema"]["pairs"][1][1],
        0.75043785572052
    ));
    assert_eq!(
        widths[0]["uniform"]["indexes"].as_array().unwrap()[0..8],
        serde_json::json!([0, 136, 272, 409, 545, 682, 818, 955])
            .as_array()
            .unwrap()[..]
    );
    assert!(close(
        &widths[0]["uniform"]["samples"][1],
        0.7396323084831238
    ));
    assert!(close(
        &widths[0]["uniform"]["peakAbsShortfall"],
        0.2603676915168762
    ));
    assert!(close(
        &widths[1]["uniform"]["peakAbsShortfall"],
        0.19197887182235718
    ));
    assert!(close(
        &widths[2]["uniform"]["peakAbsShortfall"],
        0.1841878890991211
    ));
    assert!(close(
        &widths[3]["uniform"]["peakAbsShortfall"],
        0.10236591100692749
    ));
    assert!(
        widths
            .iter()
            .all(|width| width["uniform"]["uniqueIndexCount"] == width["columns"])
    );
    assert!(
        widths
            .iter()
            .all(|width| width["uniform"]["binsMissingOneOrBothExtrema"] == width["columns"])
    );
    assert_eq!(widths[0]["uniform"]["binsMissingPositiveExtrema"], 14);
    assert_eq!(widths[0]["uniform"]["binsMissingNegativeExtrema"], 15);
    assert_eq!(widths[0]["uniform"]["binsMissingBothExtrema"], 13);
    assert_eq!(widths[3]["uniform"]["binsMissingPositiveExtrema"], 118);
    assert_eq!(widths[3]["uniform"]["binsMissingNegativeExtrema"], 125);
    assert_eq!(widths[3]["uniform"]["binsMissingBothExtrema"], 115);

    let quiet = row("Quiet Nave");
    assert_eq!(quiet["positionBits"], 1_060_110_336);
    assert!(close(
        &quiet["widths"][0]["uniform"]["peakAbsShortfall"],
        0.029150784015655518
    ));
    assert!(close(
        &quiet["widths"][1]["uniform"]["peakAbsShortfall"],
        0.014907002449035645
    ));
    assert!(close(
        &quiet["widths"][2]["uniform"]["peakAbsShortfall"],
        0.005720376968383789
    ));
    assert_eq!(quiet["widths"][3]["uniform"]["peakAbsShortfall"], 0.0);
    assert_eq!(quiet["widths"][3]["uniform"]["exactSourceMax"], false);
    assert_eq!(
        quiet["widths"][2]["uniform"]["binsMissingPositiveExtrema"],
        63
    );
    assert_eq!(
        quiet["widths"][2]["uniform"]["binsMissingNegativeExtrema"],
        60
    );
    assert_eq!(quiet["widths"][2]["uniform"]["binsMissingBothExtrema"], 59);

    let steam = row("Steam Tunnel");
    assert!(close(&steam["sourceMin"], -0.9991425275802612));
    assert!(close(&steam["sourceMax"], 0.9421087503433228));
    assert!(close(
        &steam["widths"][0]["uniform"]["peakAbsShortfall"],
        0.0824127197265625
    ));
    assert!(close(
        &steam["widths"][1]["uniform"]["peakAbsShortfall"],
        0.3174040913581848
    ));
    assert!(close(
        &steam["widths"][2]["uniform"]["peakAbsShortfall"],
        0.2887270450592041
    ));
    assert!(close(
        &steam["widths"][3]["uniform"]["peakAbsShortfall"],
        0.1521310806274414
    ));
    assert!(steam["widths"].as_array().unwrap().iter().all(|width| {
        width["extrema"]["exactSourceMin"] == true && width["extrema"]["exactSourceMax"] == true
    }));
    assert_eq!(
        steam["widths"][1]["uniform"]["binsMissingPositiveExtrema"],
        32
    );
    assert_eq!(
        steam["widths"][1]["uniform"]["binsMissingNegativeExtrema"],
        31
    );
    assert_eq!(steam["widths"][1]["uniform"]["binsMissingBothExtrema"], 31);

    let cache = &fixture["cacheScenarios"];
    assert_eq!(cache["widthReuseThenNarrowTabSwitch"]["requests"], 5);
    assert_eq!(cache["widthReuseThenNarrowTabSwitch"]["builds"], 3);
    assert_eq!(cache["widthReuseThenNarrowTabSwitch"]["hits"], 2);
    assert_eq!(cache["explicitInvalidation"]["requests"], 3);
    assert_eq!(cache["explicitInvalidation"]["builds"], 2);
    assert_eq!(cache["explicitInvalidation"]["hits"], 1);
    assert_eq!(cache["continuousMorphBitChanges"]["requests"], 8);
    assert_eq!(cache["continuousMorphBitChanges"]["builds"], 8);
    assert_eq!(cache["continuousMorphBitChanges"]["hits"], 0);
    assert_eq!(cache["algorithmKeySeparation"]["builds"], 2);
    assert_eq!(cache["algorithmKeySeparation"]["hits"], 0);

    let boundary = &fixture["boundaryWitnesses"];
    assert_eq!(boundary["zeroColumnsExtremaUnavailable"], true);
    assert_eq!(boundary["zeroColumnsUniformUnavailable"], true);
    assert_eq!(boundary["columnsAboveSourceUnavailable"], true);
    assert_eq!(boundary["nonFiniteExtremaUnavailable"], true);
    assert_eq!(boundary["nonFiniteUniformUnavailable"], true);
    assert_eq!(boundary["singleColumnUniformUsesFirstSample"], true);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw13_fixture_preserves_envelope_fit_tiers_and_breakpoint_geometry() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw13-envelope-fit-tiers.json"))
            .expect("valid FW13 fixture");
    assert_eq!(fixture["schema"], 1);
    let constants = &fixture["publishedConstants"];
    assert_eq!(constants["minimumWidth"], 280.0);
    assert_eq!(constants["compactBreakpointWidth"], 560.0);
    assert_eq!(constants["compactRequiredHeight"], 390.0);
    assert_eq!(constants["expandedRequiredHeight"], 454.0);
    assert_eq!(constants["compactPreviewHeight"], 96.0);
    assert_eq!(constants["expandedPreviewHeight"], 128.0);
    assert_eq!(constants["previewPoints"], 192);
    assert_eq!(constants["rotaryMinimumSize"]["width"], 56.0);
    assert_eq!(constants["rotaryMinimumSize"]["height"], 90.0);
    assert_eq!(constants["rotaryCompactSize"]["width"], 60.0);
    assert_eq!(constants["rotaryCompactSize"]["height"], 94.0);
    assert_eq!(constants["rotaryExpandedSize"]["width"], 76.0);
    assert_eq!(constants["rotaryExpandedSize"]["height"], 110.0);
    assert_eq!(constants["compactControlMarginAboveMinimum"]["width"], 4.0);
    assert_eq!(constants["compactControlMarginAboveMinimum"]["height"], 4.0);
    assert_eq!(
        constants["expandedControlMarginAboveMinimum"]["width"],
        20.0
    );
    assert_eq!(
        constants["expandedControlMarginAboveMinimum"]["height"],
        20.0
    );
    assert_eq!(constants["embeddingPreferredLogicalSize"]["width"], 1280.0);
    assert_eq!(constants["embeddingMinimumLogicalSize"]["width"], 420.0);

    let probes = fixture["widthProbes"].as_array().unwrap();
    assert_eq!(probes.len(), 7);
    assert_eq!(probes[0]["width"], 279.0);
    assert_eq!(probes[0]["accepted"], false);
    assert!(
        probes[0]["error"]
            .as_str()
            .unwrap()
            .contains("at least 280")
    );
    assert_eq!(probes[1]["width"], 280.0);
    assert_eq!(probes[1]["mode"], "compact");
    assert_eq!(probes[1]["requiredHeight"], 390.0);
    assert_eq!(probes[1]["adsrRowRight"], 264.0);
    assert_eq!(probes[1]["adsrRowWidthSlack"], 16.0);
    assert_eq!(probes[1]["curveRowRight"], 212.0);
    assert_eq!(probes[1]["curveRowWidthSlack"], 68.0);
    assert_eq!(probes[1]["retriggerResetRight"], 278.0);
    assert_eq!(probes[1]["retriggerResetWidthSlack"], 2.0);
    assert_eq!(probes[1]["adsrRowBottom"], 244.0);
    assert_eq!(probes[1]["curveRowBottom"], 350.0);
    assert_eq!(probes[1]["curveBottomToRequiredBottomGap"], 40.0);
    assert_eq!(probes[1]["retriggerResetBottom"], 390.0);
    assert_eq!(probes[1]["controlWidth"], 60.0);
    assert_eq!(probes[1]["controlHeight"], 94.0);
    assert_eq!(
        probes[1]["adsrXs"],
        serde_json::json!([0.0, 68.0, 136.0, 204.0])
    );
    assert_eq!(probes[1]["curveXs"], serde_json::json!([0.0, 76.0, 152.0]));
    assert_eq!(probes[2]["width"], 559.0);
    assert_eq!(probes[2]["mode"], "compact");
    assert_eq!(probes[2]["requiredHeight"], 390.0);
    assert_eq!(probes[3]["width"], 560.0);
    assert_eq!(probes[3]["mode"], "expanded");
    assert_eq!(probes[3]["requiredHeight"], 454.0);
    assert_eq!(probes[3]["previewHeight"], 128.0);
    assert_eq!(probes[3]["controlWidth"], 76.0);
    assert_eq!(probes[3]["controlHeight"], 110.0);
    assert_eq!(probes[3]["adsrRowRight"], 328.0);
    assert_eq!(probes[3]["adsrRowWidthSlack"], 232.0);
    assert_eq!(probes[3]["curveRowRight"], 260.0);
    assert_eq!(probes[3]["retriggerResetWidthSlack"], 282.0);
    assert_eq!(probes[3]["adsrRowBottom"], 292.0);
    assert_eq!(probes[3]["curveRowBottom"], 414.0);
    assert_eq!(probes[3]["curveBottomToRequiredBottomGap"], 40.0);
    assert_eq!(probes[3]["retriggerResetBottom"], 454.0);

    let heights = fixture["heightProbes"].as_array().unwrap();
    assert_eq!(heights.len(), 5);
    assert_eq!(heights[0]["accepted"], false);
    assert_eq!(
        heights[0]["error"],
        "Forge envelope ADSR height must be at least 390 logical points"
    );
    assert_eq!(heights[1]["accepted"], true);
    assert_eq!(heights[1]["mode"], "compact");
    assert_eq!(heights[3]["accepted"], false);
    assert_eq!(
        heights[3]["error"],
        "Forge envelope ADSR height must be at least 454 logical points"
    );
    assert_eq!(heights[4]["accepted"], true);
    assert_eq!(heights[4]["mode"], "expanded");

    let scenarios = fixture["split1080pScaleScenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 4);
    let expected = [
        (1.0, 960.0, 1080.0, "expanded", "expanded-full", 454.0),
        (1.25, 768.0, 864.0, "expanded", "expanded-full", 454.0),
        (1.5, 640.0, 720.0, "expanded", "expanded-full", 454.0),
        (2.0, 480.0, 540.0, "compact", "compact-full", 390.0),
    ];
    for (row, (scale, width, height, mode, tier, required)) in scenarios.iter().zip(expected) {
        assert_eq!(row["scaleFactor"], scale);
        assert_eq!(row["logicalWidth"], width);
        assert_eq!(row["logicalHeight"], height);
        assert_eq!(row["mode"], mode);
        assert_eq!(row["fitTier"], tier);
        assert_eq!(row["requiredHeight"], required);
    }

    let examples = fixture["fitTierExamples"].as_array().unwrap();
    assert_eq!(examples[3]["fitTier"], "compact-scroll");
    assert_eq!(examples[4]["fitTier"], "expanded-scroll");
    assert_eq!(examples[5]["fitTier"], "unsupported-narrow");
    assert_eq!(examples[5]["requiredHeight"], serde_json::Value::Null);

    let sections = fixture["envSectionWitnesses"].as_array().unwrap();
    assert_eq!(sections.len(), 4);
    assert_eq!(sections[0]["title"], "ENV 1 / ADSR");
    assert_eq!(sections[1]["title"], "ENV 1 / ADSR");
    assert_eq!(sections[2]["title"], "ENV 2 / ADSR");
    assert_eq!(sections[3]["title"], "ENV 2 / ADSR");
    assert_eq!(sections[0]["compact"], true);
    assert_eq!(sections[1]["compact"], false);
    assert_eq!(sections[0]["previewPointCount"], 192);
    assert_eq!(sections[0]["previewHandleCount"], 3);
    assert_eq!(sections[0]["adsrControls"][0]["key"], "env1.attack");
    assert_eq!(sections[0]["adsrControls"][0]["focusOrder"], 1);
    assert_eq!(sections[0]["adsrControls"][0]["bounds"]["x"], 0.0);
    assert_eq!(sections[0]["adsrControls"][0]["bounds"]["y"], 150.0);
    assert_eq!(sections[0]["adsrControls"][0]["bounds"]["width"], 60.0);
    assert_eq!(sections[0]["adsrControls"][0]["bounds"]["height"], 94.0);
    assert_eq!(sections[0]["adsrControls"][3]["key"], "env1.release");
    assert_eq!(sections[0]["adsrControls"][3]["bounds"]["x"], 204.0);
    assert_eq!(sections[0]["curveControls"][2]["key"], "env1.release_curve");
    assert_eq!(sections[0]["curveControls"][2]["focusOrder"], 7);
    assert_eq!(sections[0]["curveControls"][2]["bounds"]["x"], 152.0);
    assert_eq!(sections[0]["retrigger"]["key"], "env1.retrigger");
    assert_eq!(sections[0]["retrigger"]["focusOrder"], 8);
    assert_eq!(sections[0]["retrigger"]["bounds"]["y"], 362.0);
    assert_eq!(sections[0]["reset"]["focusOrder"], 9);
    assert_eq!(sections[0]["reset"]["bounds"]["x"], 186.0);
    assert_eq!(sections[1]["adsrControls"][0]["bounds"]["y"], 182.0);
    assert_eq!(sections[1]["adsrControls"][0]["bounds"]["width"], 76.0);
    assert_eq!(sections[1]["curveControls"][2]["bounds"]["x"], 184.0);
    assert_eq!(sections[1]["retrigger"]["bounds"]["y"], 426.0);
    assert_eq!(sections[2]["adsrControls"][0]["key"], "env2.attack");
    assert_eq!(sections[2]["curveControls"][0]["key"], "env2.attack_curve");
    assert_eq!(sections[2]["retrigger"]["key"], "env2.retrigger");
    assert!(
        sections
            .iter()
            .all(|section| section["retrigger"]["choices"]
                == serde_json::json!(["restart", "legato", "reset-to-zero"]))
    );
    assert_eq!(fixture["proposedFitTiers"].as_array().unwrap().len(), 6);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw14_fixture_preserves_dense_route_label_geometry_and_overflow_boundary() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw14-route-label-overflow.json"))
            .expect("valid FW14 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["denseFixture"]["routeCount"], 16);
    assert_eq!(fixture["denseFixture"]["slotOrder"], "1..16 ascending");

    let inventory = &fixture["canonicalLabelInventory"];
    assert_eq!(inventory["sourceLongest"]["chars"], 8);
    assert_eq!(
        inventory["sourceLongestTieLabels"],
        serde_json::json!(["velocity", "pressure", "constant"])
    );
    assert_eq!(
        inventory["viaLongestTieLabels"],
        serde_json::json!(["velocity", "pressure", "constant"])
    );
    assert_eq!(
        inventory["destinationLongestTieLabels"],
        serde_json::json!(["filter1.cutoff", "filter2.cutoff"])
    );
    assert_eq!(inventory["destinationLongest"]["chars"], 14);
    assert_eq!(inventory["viaNoneValue"], "none");
    assert_eq!(inventory["viaNoneLabel"], "None");
    assert_eq!(inventory["addRouteLabel"], "Add route");
    assert_eq!(inventory["removeRouteLabel"], "Remove route");

    let widths = fixture["widthRows"].as_array().unwrap();
    assert_eq!(widths.len(), 6);
    let width_row = |width: f64| {
        widths
            .iter()
            .find(|row| row["width"].as_f64().unwrap() == width)
            .unwrap()
    };
    fn probe_at(probe: &serde_json::Value, points: f64) -> &serde_json::Value {
        probe["referenceWidths"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["logicalPointsPerChar"].as_f64().unwrap() == points)
            .unwrap()
    }

    let compact = width_row(280.0);
    assert_eq!(compact["compact"], true);
    assert_eq!(compact["requiredHeight"], 2794.0);
    assert_eq!(compact["rowHeight"], 166.0);
    assert_eq!(compact["rowCount"], 16);
    assert_eq!(compact["full"], true);
    assert_eq!(
        compact["statusText"],
        "16 of 16 modulation routes · matrix full"
    );
    assert_eq!(compact["addRoutePresent"], false);
    assert_eq!(compact["firstRowLaneWidths"]["source"], 244.0);
    assert_eq!(compact["firstRowLaneWidths"]["via"], 118.0);
    assert_eq!(compact["firstRowLaneWidths"]["destination"], 118.0);
    assert_eq!(compact["firstRowLaneWidths"]["depth"], 60.0);
    assert_eq!(compact["firstRowLaneWidths"]["remove"], 96.0);
    assert_eq!(compact["firstRowLaneXs"]["source"], 36.0);
    assert_eq!(compact["firstRowLaneXs"]["destination"], 162.0);
    assert_eq!(compact["firstRowLaneXs"]["depth"], 0.0);
    assert_eq!(compact["firstRowLaneXs"]["remove"], 68.0);
    let longest_dest = &compact["longestChoiceLabels"]["destination"];
    assert_eq!(longest_dest["chars"], 14);
    assert_eq!(
        probe_at(&longest_dest["probe"], 8.0)["estimatedWidth"],
        112.0
    );
    assert_eq!(
        probe_at(&longest_dest["probe"], 8.0)["fitsLaneBounds"],
        true
    );
    assert_eq!(
        probe_at(&longest_dest["probe"], 9.0)["estimatedWidth"],
        126.0
    );
    assert_eq!(
        probe_at(&longest_dest["probe"], 9.0)["fitsLaneBounds"],
        false
    );
    assert_eq!(
        probe_at(&longest_dest["probe"], 9.0)["overflowPastLaneBounds"],
        8.0
    );
    let remove_probe = &compact["longestChoiceLabels"]["removeButton"]["probe"];
    assert_eq!(probe_at(remove_probe, 8.0)["estimatedWidth"], 96.0);
    assert_eq!(probe_at(remove_probe, 8.0)["fitsLaneBounds"], true);
    assert_eq!(probe_at(remove_probe, 9.0)["overflowPastLaneBounds"], 12.0);

    let first = &compact["rows"][0];
    assert_eq!(first["slot"], 1);
    assert_eq!(first["sourceValue"], "lfo1");
    assert_eq!(first["viaValue"], serde_json::Value::Null);
    assert_eq!(first["destinationValue"], "filter1.cutoff");
    assert_eq!(first["focusOrders"]["source"], 1);
    assert_eq!(first["focusOrders"]["via"], 2);
    assert_eq!(first["focusOrders"]["destination"], 3);
    assert_eq!(first["focusOrders"]["depth"], 4);
    assert_eq!(first["focusOrders"]["remove"], 5);
    let second = &compact["rows"][1];
    assert_eq!(second["slot"], 2);
    assert_eq!(second["sourceValue"], "lfo2");
    assert_eq!(second["viaValue"], "wheel");
    assert_eq!(second["destinationValue"], "filter2.cutoff");
    assert_eq!(second["focusOrders"]["source"], 6);
    let last = &compact["rows"][15];
    assert_eq!(last["slot"], 16);
    assert_eq!(last["sourceValue"], "macro2");
    assert_eq!(last["viaValue"], "lfo2");
    assert_eq!(last["destinationValue"], "filter2.cutoff");
    assert_eq!(last["focusOrders"]["remove"], 80);

    let value_probe = &first["selectedLabels"]["destination"]["valueProbe"];
    assert_eq!(value_probe["text"], "filter1.cutoff");
    assert_eq!(value_probe["chars"], 14);
    assert_eq!(probe_at(value_probe, 8.0)["fitsLaneBounds"], true);
    assert_eq!(probe_at(value_probe, 9.0)["overflowPastLaneBounds"], 8.0);
    let caption_probe = &first["selectedLabels"]["destination"]["captionSpaceValueProbe"];
    assert_eq!(caption_probe["text"], "Destination filter1.cutoff");
    assert_eq!(caption_probe["chars"], 26);
    assert_eq!(probe_at(caption_probe, 6.0)["overflowPastLaneBounds"], 38.0);
    assert_eq!(probe_at(caption_probe, 7.0)["overflowPastLaneBounds"], 64.0);
    assert_eq!(probe_at(caption_probe, 8.0)["overflowPastLaneBounds"], 90.0);
    assert_eq!(
        probe_at(caption_probe, 9.0)["overflowPastLaneBounds"],
        116.0
    );

    let breakpoint = width_row(620.0);
    assert_eq!(breakpoint["compact"], false);
    assert_eq!(breakpoint["requiredHeight"], 1898.0);
    assert_eq!(breakpoint["rowHeight"], 110.0);
    assert_eq!(breakpoint["firstRowLaneWidths"]["source"], 114.0);
    assert_eq!(breakpoint["firstRowLaneWidths"]["via"], 98.0);
    assert_eq!(breakpoint["firstRowLaneWidths"]["destination"], 168.0);
    assert_eq!(breakpoint["firstRowLaneWidths"]["depth"], 76.0);
    assert_eq!(breakpoint["firstRowLaneWidths"]["remove"], 96.0);
    assert_eq!(breakpoint["firstRowLaneXs"]["depth"], 440.0);
    assert_eq!(breakpoint["firstRowLaneXs"]["remove"], 524.0);
    let expanded_caption =
        &breakpoint["rows"][0]["selectedLabels"]["destination"]["captionSpaceValueProbe"];
    assert_eq!(probe_at(expanded_caption, 6.0)["fitsLaneBounds"], true);
    assert_eq!(
        probe_at(expanded_caption, 7.0)["overflowPastLaneBounds"],
        14.0
    );
    assert_eq!(
        probe_at(expanded_caption, 8.0)["overflowPastLaneBounds"],
        40.0
    );
    assert_eq!(
        probe_at(expanded_caption, 9.0)["overflowPastLaneBounds"],
        66.0
    );

    let before_breakpoint = width_row(619.0);
    assert_eq!(before_breakpoint["compact"], true);
    assert_eq!(before_breakpoint["firstRowLaneWidths"]["via"], 287.5);
    assert_eq!(
        before_breakpoint["firstRowLaneWidths"]["destination"],
        287.5
    );
    assert_eq!(width_row(960.0)["firstRowLaneWidths"]["destination"], 317.0);
    assert!(
        widths
            .iter()
            .all(|row| row["rows"].as_array().unwrap().len() == 16)
    );
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw15_fixture_preserves_retrigger_and_bipolar_bend_invariants() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw15-retrigger-bend-invariants.json"
    ))
    .expect("valid FW15 fixture");
    assert_eq!(fixture["schema"], 1);
    let retrigger = &fixture["retrigger"];
    assert_eq!(
        retrigger["canonicalChoices"],
        serde_json::json!(["restart", "legato", "reset-to-zero"])
    );
    assert_eq!(retrigger["choiceKeyboardStep"], 0.5);
    assert_eq!(
        retrigger["fineMode"],
        "ignored for discrete choice input; one step remains one item"
    );
    assert_eq!(retrigger["initialImplicit"]["wire"], "restart");
    assert_eq!(retrigger["initialImplicit"]["normalized"], 0.0);
    assert_eq!(retrigger["initialImplicit"]["explicitWirePresent"], false);

    let steps = &retrigger["stepSequence"];
    assert_eq!(steps["firstCoarseChanged"], true);
    assert_eq!(steps["afterFirstCoarse"]["wire"], "legato");
    assert_eq!(steps["afterFirstCoarse"]["normalized"], 0.5);
    assert_eq!(steps["secondCoarseChanged"], true);
    assert_eq!(steps["afterSecondCoarse"]["wire"], "reset-to-zero");
    assert_eq!(steps["afterSecondCoarse"]["normalized"], 1.0);
    assert_eq!(steps["topOutwardChanged"], false);
    assert_eq!(steps["afterTopOutward"]["wire"], "reset-to-zero");
    assert_eq!(steps["reverseChanged"], true);
    assert_eq!(steps["afterReverse"]["wire"], "legato");
    assert_eq!(steps["fineChanged"], true);
    assert_eq!(steps["afterFine"]["wire"], "reset-to-zero");
    assert_eq!(steps["resetChanged"], true);
    assert_eq!(steps["afterReset"]["wire"], "restart");
    assert_eq!(steps["afterReset"]["normalized"], 0.0);

    assert_eq!(
        retrigger["cancel"]["end"],
        serde_json::json!({"Cancel":{"restored":true}})
    );
    assert_eq!(retrigger["cancel"]["exactOpeningPatchRestored"], true);
    assert_eq!(retrigger["cancel"]["after"]["explicitWirePresent"], false);
    assert_eq!(
        retrigger["invalidType"]["error"],
        "Choose a listed value for env1.retrigger"
    );
    assert_eq!(retrigger["invalidType"]["nonmutating"], true);
    assert_eq!(
        retrigger["env2IndependentWitness"]["env2AfterOneCoarseStep"]["wire"],
        "legato"
    );
    assert_eq!(
        retrigger["env2IndependentWitness"]["env1Unchanged"]["wire"],
        "restart"
    );
    assert_eq!(
        retrigger["env2IndependentWitness"]["env1Unchanged"]["explicitWirePresent"],
        false
    );

    let feedback = retrigger["feedback"].as_array().unwrap();
    assert_eq!(feedback.len(), 3);
    assert_eq!(feedback[0]["mode"], "restart");
    assert_eq!(feedback[0]["explicitWirePresent"], false);
    assert_eq!(feedback[0]["previewMode"], "restart");
    assert_eq!(
        feedback[0]["retriggerText"],
        "Retrigger restart · new gates attack again from the current level without a click"
    );
    assert_eq!(feedback[1]["mode"], "legato");
    assert_eq!(feedback[1]["explicitWirePresent"], true);
    assert_eq!(
        feedback[1]["retriggerText"],
        "Retrigger legato · new gates continue attack progress from the current level"
    );
    assert_eq!(feedback[2]["mode"], "reset-to-zero");
    assert_eq!(
        feedback[2]["retriggerText"],
        "Retrigger reset-to-zero · new gates snap to zero before attacking"
    );
    assert!(feedback.iter().all(|row| row["previewSampleCount"] == 192));
    assert!(feedback.iter().all(|row| row["previewPeak"] == 1.0));

    let bend = &fixture["bipolarBend"];
    let inventory = bend["descriptorInventory"].as_array().unwrap();
    assert_eq!(inventory.len(), 9);
    assert_eq!(inventory[0]["key"], "env1.attack_curve");
    assert_eq!(inventory[0]["minimum"], -100.0);
    assert_eq!(inventory[0]["maximum"], 100.0);
    assert_eq!(inventory[0]["defaultPhysical"], 0.0);
    assert_eq!(inventory[0]["initialNormalized"], 0.5);
    assert_eq!(inventory[0]["keyboardStep"], 0.01);
    assert_eq!(inventory[0]["keyboardFineStep"], 0.001);
    assert!(
        inventory
            .iter()
            .all(|row| row["initialReadout"] == "0.00 %")
    );
    assert!(inventory.iter().any(|row| row["key"] == "env2.decay_curve"));
    assert!(
        inventory
            .iter()
            .any(|row| row["key"] == "env3.release_curve")
    );

    assert_eq!(bend["initial"]["normalized"], 0.5);
    assert_eq!(bend["initial"]["physical"], 0.0);
    assert_eq!(bend["initial"]["readout"], "0.00 %");
    assert_eq!(bend["initial"]["explicitWirePresent"], false);
    assert_eq!(bend["coarseKeyboard"]["changed"], true);
    assert_eq!(bend["coarseKeyboard"]["after"]["wire"], 0.51);
    assert_eq!(bend["coarseKeyboard"]["after"]["physical"], 2.0);
    assert_eq!(bend["coarseKeyboard"]["after"]["readout"], "2.00 %");
    assert_eq!(bend["coarseKeyboard"]["scalarResetChanged"], true);
    assert_eq!(bend["coarseKeyboard"]["afterScalarReset"]["wire"], 0.5);
    assert_eq!(
        bend["coarseKeyboard"]["afterScalarReset"]["explicitWirePresent"],
        true
    );
    assert_eq!(bend["fineKeyboard"]["after"]["wire"], 0.501);
    assert_eq!(bend["fineKeyboard"]["after"]["readout"], "0.20 %");

    assert_eq!(bend["negativeBoundary"]["atNegative100"]["wire"], 0.0);
    assert_eq!(bend["negativeBoundary"]["outwardChanged"], false);
    assert_eq!(bend["negativeBoundary"]["afterOutward"]["physical"], -100.0);
    assert_eq!(bend["negativeBoundary"]["reverseChanged"], true);
    assert_eq!(bend["negativeBoundary"]["afterReverse"]["wire"], 0.01);
    assert_eq!(bend["negativeBoundary"]["afterReverse"]["physical"], -98.0);
    assert_eq!(bend["positiveBoundary"]["atPositive100"]["wire"], 1.0);
    assert_eq!(bend["positiveBoundary"]["outwardChanged"], false);
    assert_eq!(bend["positiveBoundary"]["afterOutward"]["physical"], 100.0);
    assert_eq!(bend["positiveBoundary"]["reverseChanged"], true);
    assert_eq!(bend["positiveBoundary"]["afterReverse"]["wire"], 0.99);
    assert_eq!(bend["positiveBoundary"]["afterReverse"]["physical"], 98.0);

    assert_eq!(
        bend["cancel"]["end"],
        serde_json::json!({"Cancel":{"restored":true}})
    );
    assert_eq!(bend["cancel"]["exactOpeningPatchRestored"], true);
    assert_eq!(bend["cancel"]["after"]["explicitWirePresent"], false);

    let reset = &bend["scopedEnvelopeReset"];
    assert_eq!(reset["changed"], true);
    assert_eq!(reset["revisionDelta"], 1);
    assert_eq!(reset["beforeChangedControlCount"], 3);
    assert_eq!(reset["changedControlCount"], 0);
    assert_eq!(reset["resetEnabled"], false);
    assert_eq!(reset["secondResetChanged"], false);
    assert_eq!(reset["secondResetRevisionDelta"], 0);
    assert_eq!(reset["env1AttackExplicitAfter"], false);
    assert_eq!(reset["env1AttackCurveExplicitAfter"], false);
    assert_eq!(reset["env1RetriggerExplicitAfter"], false);
    assert_eq!(reset["env1AttackCurveAfter"]["wire"], 0.5);
    assert_eq!(reset["env1RetriggerAfter"]["wire"], "restart");
    assert_eq!(reset["env2AttackCurveAfter"]["wire"], 0.4);
    assert_eq!(reset["env2AttackCurveAfter"]["physical"], -20.0);
    assert_eq!(reset["routePreserved"], true);
    assert_eq!(
        reset["routeAfter"],
        serde_json::json!([{"depth":0.3,"dest":"filter1.cutoff","slot":1,"source":"env1"}])
    );
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 3);
}

#[test]
fn fw16_fixture_preserves_precision_roundtrip_automation_and_locale_bounds() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw16-precision-text-roundtrip.json"
    ))
    .expect("valid FW16 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["descriptorCount"], 394);
    assert_eq!(fixture["roundtripRows"].as_array().unwrap().len(), 394);

    let summary = &fixture["roundtripSummary"];
    assert_eq!(summary["parseAccepted"], 394);
    assert_eq!(summary["parseRejected"], 0);
    assert_eq!(summary["exactWireRoundtrip"], 382);
    assert_eq!(summary["inexactWireRoundtrip"], 12);
    assert_eq!(summary["taperCounts"]["linear"]["count"], 332);
    assert_eq!(summary["taperCounts"]["linear"]["exactWireRoundtrip"], 326);
    assert_eq!(summary["taperCounts"]["log"]["count"], 18);
    assert_eq!(summary["taperCounts"]["log"]["exactWireRoundtrip"], 12);
    assert_eq!(summary["taperCounts"]["integer"]["exactWireRoundtrip"], 7);
    assert_eq!(summary["taperCounts"]["choice"]["exactWireRoundtrip"], 37);
    let worst = summary["worstInexactContinuous"].as_array().unwrap();
    assert_eq!(worst.len(), 12);
    assert_eq!(worst[0]["key"], "env1.sustain");
    assert_eq!(worst[0]["readout"], "0.800");
    assert_eq!(worst[0]["normalizedError"], 1.1920928910669204e-8);
    assert_eq!(worst[3]["key"], "env1.decay");
    assert_eq!(worst[3]["readout"], "200.0 ms");
    assert_eq!(worst[9]["key"], "env1.attack");
    assert_eq!(worst[9]["readout"], "5.0 ms");

    let rows = fixture["roundtripRows"].as_array().unwrap();
    assert_eq!(rows[0]["key"], "filter1.cutoff");
    assert_eq!(rows[0]["readout"], "1.000 kHz");
    assert_eq!(rows[0]["exactWireRoundtrip"], true);
    assert_eq!(rows[8]["key"], "polyphony");
    assert_eq!(rows[8]["readout"], "32");
    assert_eq!(rows[8]["exactWireRoundtrip"], true);

    let automation = &fixture["automationVisibilityBoundary"];
    assert_eq!(automation["exposedLiveDestinationCount"], 7);
    assert_eq!(automation["editingDiscoveryOnlyCount"], 387);
    assert_eq!(
        automation["liveV1DestinationKeys"],
        serde_json::json!([
            "filter1.cutoff",
            "filter2.cutoff",
            "osc1.pos",
            "osc2.pos",
            "osc1.level",
            "osc2.level",
            "glide.time"
        ])
    );
    let live_rows = automation["liveV1DestinationRows"].as_array().unwrap();
    assert_eq!(live_rows.len(), 7);
    for (index, row) in live_rows.iter().enumerate() {
        assert_eq!(row["descriptorIndex"], index);
        assert_eq!(row["liveDestination"], true);
    }
    assert!(automation["boundary"].as_str().unwrap().contains("hidden"));

    let probes = fixture["textProbes"].as_array().unwrap();
    let probe = |key: &str, text: &str| {
        probes
            .iter()
            .find(|row| row["key"] == key && row["text"] == text)
            .unwrap()
    };
    assert_eq!(probe("osc1.pos", "0,5")["accepted"], true);
    assert_eq!(probe("osc1.pos", "0,5")["wire"], 0.5);
    assert_eq!(probe("osc1.pos", "0,625")["wire"], 0.625);
    assert_eq!(probe("filter1.cutoff", "112,47 Hz")["accepted"], true);
    assert_eq!(
        probe("filter1.cutoff", "8,800 Hz")["wire"],
        0.8811508921620624
    );
    assert_eq!(probe("filter1.cutoff", "20,000 Hz")["accepted"], false);
    assert_eq!(
        probe("filter1.cutoff", "20,000 Hz")["error"],
        "Ambiguous comma grouping for filter1.cutoff; use a decimal point or remove grouping"
    );
    assert_eq!(probe("filter1.cutoff", "1.234,56 Hz")["accepted"], false);
    assert_eq!(probe("filter1.cutoff", "1,2,3 Hz")["accepted"], false);
    assert_eq!(
        probe("filter1.cutoff", "8.8 kHz")["wire"],
        0.8811508921620624
    );
    assert_eq!(probe("filter1.cutoff", "8.8k")["wire"], 0.8811508921620624);
    assert_eq!(
        probe("filter1.cutoff", "8800 Hz")["wire"],
        0.8811508921620624
    );
    assert_eq!(probe("env1.attack", "250 ms")["wire"], 0.025);
    assert_eq!(probe("env1.attack", "0.25 s")["wire"], 0.025);
    assert_eq!(probe("env1.attack_curve", "−20 %")["wire"], 0.4);
    assert_eq!(probe("env1.attack_curve", "-20 %")["wire"], 0.4);
    assert_eq!(probe("filter1.cutoff", "20000 Hz")["wire"], 1.0);
    assert_eq!(probe("filter1.cutoff", "20000.001 Hz")["accepted"], true);
    assert_eq!(probe("filter1.cutoff", "20000.001 Hz")["wire"], 1.0);
    assert_eq!(probe("filter1.cutoff", "20000.01 Hz")["accepted"], false);
    assert_eq!(probe("filter1.cutoff", "20 Hz")["wire"], 0.0);
    assert_eq!(probe("filter1.cutoff", "19.999999 Hz")["wire"], 0.0);
    assert_eq!(probe("filter1.cutoff", "19.99999 Hz")["accepted"], false);
    assert_eq!(probe("filter1.cutoff", "19.9 Hz")["accepted"], false);
    assert_eq!(probe("filter1.cutoff", "NaN Hz")["accepted"], false);
    assert_eq!(probe("filter1.cutoff", "inf Hz")["accepted"], false);
    assert_eq!(probe("polyphony", "16")["wire"], 16);
    assert_eq!(probe("polyphony", "16.0")["accepted"], false);
    assert_eq!(probe("polyphony", "17")["wire"], 17);
    assert_eq!(probe("polyphony", "33")["accepted"], false);
    assert_eq!(probe("mode", "poly")["wire"], "poly");
    assert_eq!(probe("mode", "Poly")["accepted"], false);
    assert_eq!(probe("lfo1.sync", "1/8T")["wire"], "1/8T");
    assert_eq!(probe("lfo1.bipolar", "On")["wire"], true);
    assert_eq!(probe("lfo1.bipolar", "off")["wire"], false);
    assert_eq!(probe("lfo1.bipolar", "2")["accepted"], false);

    let stress = fixture["displayPrecisionStress"].as_array().unwrap();
    assert_eq!(stress.len(), 6);
    assert_eq!(stress[0]["displayText"], "0.123");
    assert_eq!(stress[0]["exactWireRoundtrip"], false);
    assert_eq!(stress[0]["normalizedError"], 0.0004559999999999981);
    assert_eq!(stress[1]["displayText"], "0.333");
    assert_eq!(stress[1]["normalizedError"], 0.0003329999999999722);
    assert_eq!(stress[2]["displayText"], "1.235 kHz");
    assert_eq!(stress[2]["physicalError"], 0.4399999999998272);
    assert_eq!(stress[3]["displayText"], "123.5 ms");
    assert_eq!(stress[3]["physicalError"], 4.400000000000237e-5);
    assert_eq!(stress[4]["displayText"], "12.34 %");
    assert_eq!(stress[4]["exactWireRoundtrip"], true);
    assert_eq!(stress[5]["displayText"], "1.23 s");
    assert_eq!(stress[5]["physicalError"], 0.0045600000000001195);
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 3);
}

#[test]
fn fw17_fixture_preserves_dual_oscillator_phase_sync_fidelity_limits() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw17-dual-oscillator-phase-sync.json"
    ))
    .expect("valid FW17 fixture");
    assert_eq!(fixture["schema"], 1);
    fn close(value: &serde_json::Value, expected: f64, tolerance: f64) {
        assert!(
            (value.as_f64().unwrap() - expected).abs() <= tolerance,
            "{value} != {expected}"
        );
    }
    assert_eq!(fixture["measurementSetup"]["table"], "Basic");
    assert_eq!(fixture["measurementSetup"]["cycleSamples"], 2048);
    assert_eq!(
        fixture["measurementSetup"]["canonicalStepCyclesPerSample"],
        1.0 / 2048.0
    );
    assert!(
        (fixture["measurementSetup"]["musicalStepCyclesPerSample"]
            .as_f64()
            .unwrap()
            - 440.0 / 48000.0)
            .abs()
            < 1e-17
    );

    let single = &fixture["singleOscillatorPreviewFidelity"];
    let canonical = &single["canonicalTimebaseMetrics"];
    assert_eq!(canonical["sampleCount"], 2048);
    assert_eq!(canonical["bitEqualCount"], 2026);
    assert_eq!(canonical["firstDifferentIndex"], 0);
    close(&canonical["maxAbsError"], 5.960464477539063e-8, 1e-13);
    close(&canonical["rmsError"], 4.562762243870463e-9, 1e-14);
    assert_eq!(single["musicalRateResampledMetrics"]["bitEqualCount"], 0);
    close(
        &single["musicalRateResampledMetrics"]["maxAbsError"],
        0.0004145503044128418,
        1e-12,
    );
    close(
        &single["musicalRateResampledMetrics"]["correlation"],
        0.9999999927820198,
        1e-12,
    );
    assert_eq!(
        single["musicalRateDirectIndexComparisonMetrics"]["sampleCount"],
        112
    );
    close(
        &single["musicalRateDirectIndexComparisonMetrics"]["correlation"],
        -0.3720599256612446,
        1e-12,
    );
    assert_eq!(single["canonicalFirst16"].as_array().unwrap().len(), 16);
    assert_eq!(single["previewFirst16"].as_array().unwrap().len(), 16);

    let dual = &fixture["dualOscillatorPhase"];
    assert_eq!(dual["sameParamsSameSeedMetrics"]["bitEqualCount"], 2048);
    assert_eq!(dual["sameParamsSameSeedMetrics"]["maxAbsError"], 0.0);
    assert_eq!(
        dual["randomZeroDifferentSeedMetrics"]["bitEqualCount"],
        2048
    );
    assert_eq!(dual["randomHalfSameSeedVsZeroMetrics"]["bitEqualCount"], 0);
    close(
        &dual["randomHalfSameSeedVsZeroMetrics"]["correlation"],
        0.6369801038241811,
        1e-12,
    );
    close(
        &dual["randomHalfSameSeedVsZeroMetrics"]["maxAbsError"],
        0.8520787954330444,
        1e-9,
    );
    assert_eq!(dual["randomHalfDifferentSeedMetrics"]["bitEqualCount"], 0);
    close(
        &dual["randomHalfDifferentSeedMetrics"]["correlation"],
        0.9441541949585367,
        1e-12,
    );
    assert_eq!(dual["randomLatchAfterStartMetrics"]["bitEqualCount"], 2048);
    assert_eq!(dual["randomLatchAfterStartMetrics"]["maxAbsError"], 0.0);
    assert_eq!(dual["coherentWeightedMixMetrics"]["bitEqualCount"], 2028);
    close(
        &dual["coherentWeightedMixMetrics"]["maxAbsError"],
        5.960464477539063e-8,
        1e-13,
    );
    assert_eq!(dual["mixLevels"]["osc1"], 0.5);
    assert_eq!(dual["mixLevels"]["osc2"], 0.25);
    assert!(
        dual["boundary"]
            .as_str()
            .unwrap()
            .contains("no deterministic oscN phase-offset")
    );

    let sync = &fixture["syncWarp"];
    assert_eq!(sync["mode"], "sync");
    assert_eq!(sync["amount"], 0.5);
    assert!(sync["preAaReadLaw"].as_str().unwrap().contains("4.5"));
    assert_eq!(sync["syncVsUnwarpedMetrics"]["bitEqualCount"], 0);
    close(
        &sync["syncVsUnwarpedMetrics"]["correlation"],
        -4.6128434655510134e-11,
        1e-12,
    );
    close(
        &sync["syncVsUnwarpedMetrics"]["maxAbsError"],
        1.9855128526687622,
        1e-9,
    );
    assert_eq!(sync["syncAaVsPreAaMetrics"]["bitEqualCount"], 2043);
    close(
        &sync["syncAaVsPreAaMetrics"]["maxAbsError"],
        0.003579174168407917,
        1e-10,
    );
    assert_eq!(sync["amountZeroIdentityMetrics"]["bitEqualCount"], 2048);
    assert_eq!(sync["amountZeroIdentityMetrics"]["maxAbsError"], 0.0);
    assert!(
        sync["crossOscillatorSlaveSync"]
            .as_str()
            .unwrap()
            .contains("unavailable")
    );

    let unison = &fixture["unisonDetuneLimits"];
    assert_eq!(
        unison["unison1Detune100VsDetune0Metrics"]["bitEqualCount"],
        2048
    );
    assert_eq!(
        unison["unison1Detune100VsDetune0Metrics"]["maxAbsError"],
        0.0
    );
    assert_eq!(
        unison["unison4Detune50VsSinglePreviewMetrics"]["bitEqualCount"],
        0
    );
    close(
        &unison["unison4Detune50VsSinglePreviewMetrics"]["correlation"],
        0.9999973963855464,
        1e-12,
    );
    close(
        &unison["unison4Detune50VsSinglePreviewMetrics"]["maxAbsError"],
        0.004853427410125732,
        1e-10,
    );
    assert!(
        unison["boundary"]
            .as_str()
            .unwrap()
            .contains("not relative pitch")
    );
    assert_eq!(
        fixture["firstSamples"]["randomHalf"]
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert_eq!(fixture["unavailable"].as_array().unwrap().len(), 4);
}

#[test]
fn fw18_fixture_preserves_pan_spread_unison_bounds() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw18-pan-spread-unison-bounds.json"
    ))
    .expect("valid FW18 fixture");
    fn close(value: &serde_json::Value, expected: f64, tolerance: f64) {
        assert!(
            (value.as_f64().unwrap() - expected).abs() <= tolerance,
            "{value} != {expected}"
        );
    }
    fn case<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["measuredCases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["descriptorDomains"]["unison"]["minimum"], 1.0);
    assert_eq!(fixture["descriptorDomains"]["unison"]["maximum"], 16.0);
    assert_eq!(fixture["descriptorDomains"]["detune"]["maximum"], 100.0);
    assert_eq!(fixture["descriptorDomains"]["curve"]["minimum"], 0.25);
    assert_eq!(fixture["descriptorDomains"]["curve"]["maximum"], 4.0);
    assert!(
        fixture["presentationLaw"]
            .as_str()
            .unwrap()
            .contains("positive tuning moves upward")
    );

    let geometry = fixture["geometryCases"].as_array().unwrap();
    assert_eq!(geometry.len(), 6);
    assert_eq!(geometry[0]["accepted"], false);
    assert!(
        geometry[0]["error"]
            .as_str()
            .unwrap()
            .contains("at least 280")
    );
    assert_eq!(geometry[1]["accepted"], true);
    assert_eq!(geometry[1]["compact"], true);
    assert_eq!(geometry[1]["requiredHeight"], 564.0);
    assert_eq!(geometry[1]["plotBounds"]["width"], 260.0);
    assert_eq!(geometry[1]["plotBounds"]["height"], 27.0);
    assert_eq!(geometry[2]["accepted"], false);
    assert!(
        geometry[2]["error"]
            .as_str()
            .unwrap()
            .contains("at least 564")
    );
    assert_eq!(geometry[3]["compact"], true);
    assert_eq!(geometry[3]["width"], 519.0);
    assert_eq!(geometry[4]["compact"], false);
    assert_eq!(geometry[4]["width"], 520.0);
    assert_eq!(geometry[4]["requiredHeight"], 416.0);
    assert_eq!(geometry[4]["plotBounds"]["height"], 85.0);

    assert_eq!(
        fixture["operatorIndependence"]["distinctLaneCounts"],
        serde_json::json!([4, 3])
    );
    assert_eq!(
        fixture["operatorIndependence"]["independentStatePreserved"],
        true
    );
    assert_eq!(fixture["identicalSettingsLaneModelEquality"], true);

    let default = case(&fixture, "default-unison1");
    assert_eq!(default["laneCount"], 1);
    assert_eq!(default["laneCountText"], "1 lane");
    assert_eq!(default["centerXRange"], serde_json::json!([140.0, 140.0]));
    assert_eq!(default["centerYRange"], serde_json::json!([546.5, 546.5]));
    assert_eq!(default["lanes"][0]["detuneCents"], 0.0);
    assert_eq!(default["lanes"][0]["pan"], 0.0);
    assert_eq!(default["lanes"][0]["gain"], 1.0);
    assert_eq!(default["lanes"][0]["radius"], 5.0);
    assert_eq!(default["allCirclesInsidePlot"], true);

    let two = case(&fixture, "unison2-endpoints");
    assert_eq!(two["laneCount"], 2);
    assert_eq!(two["centerXRange"], serde_json::json!([15.0, 265.0]));
    assert_eq!(two["centerYRange"], serde_json::json!([538.0, 555.0]));
    assert_eq!(two["lanes"][0]["detuneCents"], -100.0);
    assert_eq!(two["lanes"][0]["pan"], -1.0);
    assert_eq!(two["lanes"][0]["centre"], true);
    assert_eq!(two["lanes"][1]["detuneCents"], 100.0);
    assert_eq!(two["lanes"][1]["pan"], 1.0);
    assert_eq!(two["lanes"][1]["centre"], false);
    assert_eq!(two["lanes"][0]["panText"], "L 100%");
    assert_eq!(two["lanes"][1]["panText"], "R 100%");
    assert_eq!(two["lanes"][0]["tuningText"], "-100.00 ct");
    assert_eq!(two["lanes"][1]["tuningText"], "+100.00 ct");

    let flat = case(&fixture, "unison3-flat-center");
    assert_eq!(flat["centerXRange"], serde_json::json!([140.0, 140.0]));
    assert_eq!(flat["centerYRange"], serde_json::json!([546.5, 546.5]));
    assert!(
        flat["lanes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|lane| lane["panText"] == "centre")
    );
    assert_eq!(flat["lanes"][1]["centre"], true);

    let four = case(&fixture, "unison4-full");
    assert_eq!(four["laneCount"], 4);
    close(&four["lanes"][1]["detuneCents"], -33.333335876464844, 1e-9);
    close(&four["lanes"][1]["pan"], -0.3333333432674408, 1e-9);
    assert_eq!(four["lanes"][1]["centre"], true);
    assert_eq!(four["lanes"][2]["centre"], true);

    let quarter = case(&fixture, "unison16-quarter-curve");
    close(&quarter["lanes"][1]["detuneCents"], -96.4857177734375, 1e-9);
    close(&quarter["lanes"][1]["pan"], -0.8666666746139526, 1e-9);
    let fourth = case(&fixture, "unison16-fourth-curve");
    close(&fourth["lanes"][1]["detuneCents"], -56.41679000854492, 1e-9);
    assert!(
        quarter["lanes"][1]["detuneCents"].as_f64().unwrap().abs()
            > fourth["lanes"][1]["detuneCents"].as_f64().unwrap().abs()
    );

    let blend_zero = case(&fixture, "blend-zero");
    assert_eq!(blend_zero["lanes"][0]["gain"], 0.0);
    assert_eq!(blend_zero["lanes"][2]["gain"], 1.0);
    assert_eq!(blend_zero["lanes"][0]["radius"], 3.5);
    assert_eq!(blend_zero["lanes"][2]["radius"], 5.0);
    let blend_one = case(&fixture, "blend-one");
    assert_eq!(blend_one["lanes"][0]["gain"], 1.0);
    assert_eq!(blend_one["lanes"][2]["gain"], 0.0);

    let expanded = case(&fixture, "expanded-unison4");
    assert_eq!(expanded["frame"]["compact"], false);
    assert_eq!(expanded["plotBounds"]["x"], 262.0);
    assert_eq!(expanded["centerXRange"], serde_json::json!([267.0, 545.0]));
    assert_eq!(expanded["centerYRange"], serde_json::json!([210.0, 285.0]));
    assert!(
        fixture["measuredCases"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["allCirclesInsidePlot"] == true)
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 6);
}

#[test]
fn fw19_fixture_preserves_macro_assignment_range_intersection_reversal() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw19-macro-assignment-ranges.json"
    ))
    .expect("valid FW19 fixture");
    fn close(value: &serde_json::Value, expected: f64, tolerance: f64) {
        assert!(
            (value.as_f64().unwrap() - expected).abs() <= tolerance,
            "{value} != {expected}"
        );
    }
    assert_eq!(fixture["schema"], 1);
    assert!(
        fixture["semantics"]
            .as_str()
            .unwrap()
            .contains("isolated hypothetical full macro-sweep")
    );

    let opening = &fixture["openingLivePatch"];
    close(&opening["filter1CutoffBaseNormalized"], 0.5, 1e-15);
    close(&opening["macro1Normalized"], 0.625, 1e-15);
    close(&opening["macro2Normalized"], 0.25, 1e-15);
    let open_m1 = &opening["cutoffMacro1Routes"][0];
    assert_eq!(open_m1["slot"], 1);
    close(&open_m1["effectiveDepth"], 0.4, 1e-15);
    close(&open_m1["orderedLow"], 0.5, 1e-15);
    close(&open_m1["orderedHigh"], 0.9, 1e-15);
    assert_eq!(open_m1["reversed"], false);
    assert_eq!(open_m1["endpointClamped"], false);
    let open_m2 = &opening["cutoffMacro2Routes"][0];
    assert_eq!(open_m2["slot"], 2);
    close(&open_m2["effectiveDepth"], -0.45, 1e-15);
    close(&open_m2["orderedLow"], 0.04999999999999999, 1e-15);
    close(&open_m2["orderedHigh"], 0.5, 1e-15);
    assert_eq!(open_m2["reversed"], true);
    assert_eq!(opening["sameDestinationIntersection"]["kind"], "point");
    close(&opening["sameDestinationIntersection"]["low"], 0.5, 1e-15);
    close(&opening["sameDestinationIntersection"]["width"], 0.0, 1e-15);
    close(
        &opening["aggregateCutoffTravel"]["low"],
        0.04999999999999999,
        1e-15,
    );
    close(&opening["aggregateCutoffTravel"]["high"], 0.9, 1e-15);
    assert_eq!(
        opening["canonicalMacroStrip"]["macro2Cutoff"]["summary"],
        "Cutoff · filter1.cutoff -0.45 · 0.50→0.05"
    );
    assert_eq!(
        opening["canonicalMacroStrip"]["macro1Osc1Pos"]["reversed"],
        true
    );

    let edited = &fixture["editedDraft"];
    assert_eq!(edited["revisionChanged"], true);
    assert_eq!(edited["requestReplace"], false);
    assert_eq!(edited["requestLastTouched"], "filter1.cutoff");
    assert_eq!(edited["requestBodySet"]["matrix.2.depth"], 0.75);
    close(
        &edited["snapshot"]["filter1CutoffBaseNormalized"],
        0.8,
        1e-15,
    );
    let edit_m1 = &edited["snapshot"]["cutoffMacro1Routes"][0];
    close(&edit_m1["rawEndNormalized"], 1.2000000000000002, 1e-15);
    close(&edit_m1["endNormalized"], 1.0, 1e-15);
    assert_eq!(edit_m1["endpointClamped"], true);
    close(&edit_m1["width"], 0.19999999999999996, 1e-15);
    let edit_m2 = &edited["snapshot"]["cutoffMacro2Routes"][0];
    assert_eq!(edit_m2["depthOverridden"], true);
    close(&edit_m2["baseDepth"], -0.45, 1e-15);
    close(&edit_m2["effectiveDepth"], 0.5, 1e-15);
    assert_eq!(edit_m2["reversed"], false);
    assert_eq!(
        edited["snapshot"]["sameDestinationIntersection"]["kind"],
        "interval"
    );
    close(
        &edited["snapshot"]["sameDestinationIntersection"]["low"],
        0.8,
        1e-15,
    );
    close(
        &edited["snapshot"]["sameDestinationIntersection"]["high"],
        1.0,
        1e-15,
    );
    assert_eq!(
        edited["snapshot"]["canonicalMacroStrip"]["macro2Cutoff"]["compactSummary"],
        "F1 Cut +0.50 · 0.80→1.00"
    );

    assert_eq!(
        fixture["macroValueOnlyDraft"]["endpointIntervalsUnchangedFromOpening"],
        true
    );
    close(
        &fixture["macroValueOnlyDraft"]["snapshot"]["macro1Normalized"],
        0.2,
        1e-15,
    );
    close(
        &fixture["macroValueOnlyDraft"]["snapshot"]["macro2Normalized"],
        0.9,
        1e-15,
    );
    close(
        &fixture["macroValueOnlyDraft"]["snapshot"]["cutoffMacro1Routes"][0]["orderedHigh"],
        0.9,
        1e-15,
    );
    close(
        &fixture["macroValueOnlyDraft"]["snapshot"]["cutoffMacro2Routes"][0]["orderedLow"],
        0.04999999999999999,
        1e-15,
    );

    let zero = &fixture["zeroDepthDraft"]["snapshot"]["cutoffMacro1Routes"][0];
    assert_eq!(zero["depthOverridden"], true);
    close(&zero["effectiveDepth"], 0.0, 1e-15);
    assert_eq!(zero["zeroWidth"], true);
    close(&zero["width"], 0.0, 1e-15);
    assert_eq!(zero["reversed"], false);

    let measured = &fixture["measuredComparisons"];
    for key in [
        "draftCutoffBaseMoved",
        "draftMacro2DepthReversedToPositive",
        "openingMacro2Reversed",
        "openingIntersectionIsPointAtBase",
        "editedIntersectionIsWide",
        "zeroDepthRouteIsZeroWidth",
        "macroValuesDoNotDefineSweepEndpoints",
    ] {
        assert_eq!(measured[key], true, "{key}");
    }
    assert_eq!(measured["editedMacro2Reversed"], false);
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 6);
}

#[test]
fn fw20_fixture_preserves_preset_bank_search_selection_identity() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw20-preset-bank-identity.json"))
            .expect("valid FW20 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["libraryCounts"]["fullFactory"], 128);
    assert_eq!(fixture["libraryCounts"]["wobblePartial"], 24);
    assert_eq!(fixture["libraryCounts"]["wobbleBassPartial"], 48);
    assert_eq!(fixture["libraryCounts"]["leadPartial"], 16);
    assert_eq!(fixture["libraryCounts"]["progressiveWobbleBassLead"], 64);

    let identity = &fixture["identity"];
    assert_eq!(identity["copperKiteFullLibraryIndex"], 48);
    assert_eq!(identity["copperKiteLeadPartialLibraryIndex"], 0);
    assert_eq!(identity["copperKiteProgressiveLibraryIndex"], 48);
    assert_eq!(identity["wobbleFirstFullLibraryIndex"], 0);
    assert_eq!(identity["fullPatchEqualsLeadPartialPatch"], true);
    assert_eq!(identity["fullMappingsEqualLeadPartialMappings"], true);
    assert_eq!(identity["wobbleFullPatchEqualsWobblePartialPatch"], true);
    assert_eq!(
        identity["wobbleFullMappingsEqualWobblePartialMappings"],
        true
    );
    assert_eq!(identity["wobblePartialMappingCount"], 4);

    let queries = fixture["queryMeasurements"].as_array().unwrap();
    let query = |text: &str| queries.iter().find(|row| row["query"] == text).unwrap();
    assert_eq!(query("")["count"], 128);
    assert_eq!(query("copper")["count"], 1);
    assert_eq!(query("copper")["firstNames"][0], "Copper Kite");
    assert_eq!(query("bank:\"Wobble\"")["count"], 24);
    assert_eq!(query("bank:wobble")["count"], 24);
    assert_eq!(query("genre:dubstep")["count"], 8);
    assert_eq!(query("character:\"wide sweep\"")["count"], 1);
    assert_eq!(query("dubstep wide sweep")["count"], 1);

    let progression = &fixture["partialImportProgression"];
    assert_eq!(progression["beforeLeadImportCount"], 0);
    assert_eq!(progression["afterLeadImportCount"], 1);
    assert_eq!(progression["afterLeadImportNames"][0], "Copper Kite");
    assert_eq!(progression["matchIndexAfterImport"], 0);

    let stale = &fixture["staleRowAfterPartialRemoval"];
    assert_eq!(stale["error"], "Stale Forge preset browser row");
    assert_eq!(stale["cursorBefore"], 0);
    assert_eq!(stale["cursorPreserved"], 0);
    assert_eq!(stale["queryPreserved"], "copper");
    assert_eq!(stale["draftPatchUnchanged"], true);
    assert_eq!(stale["draftNameUnchanged"], true);

    let reorder = &fixture["staleRowAfterLibraryReorder"];
    assert_eq!(reorder["error"], "Stale Forge preset browser row");
    assert_eq!(reorder["firstReorderedMatches"][0], "Night Crane");
    assert_eq!(reorder["draftPatchUnchanged"], true);
    assert_eq!(reorder["queryPreserved"], "bank:\"Wobble\"");
    assert!(reorder["cursorPreserved"].is_null());

    let valid = &fixture["validSelection"];
    assert_eq!(valid["selectedName"], "Copper Kite");
    assert_eq!(valid["draftName"], "Copper Kite");
    assert_eq!(valid["draftPatchEqualsLibraryEntry"], true);
    assert_eq!(valid["draftMappingsEqualLibraryEntry"], true);
    assert_eq!(valid["queryAfterSuccess"], "");
    assert!(valid["cursorAfterSuccess"].is_null());
    assert_eq!(valid["selectionLibraryIndexUsed"], 0);
    assert_eq!(valid["selectionMatchIndexUsed"], 0);

    let invalid = &fixture["failedImportValidation"];
    assert_eq!(invalid["error"], "Unsupported Forge value: osc1.pos");
    assert_eq!(invalid["invalidEntryPatch"]["set"]["osc1.pos"], 2.0);
    assert_eq!(invalid["validReferencePatch"]["set"]["osc1.pos"], 0.51);
    assert_eq!(
        invalid["validReferencePatch"]["set"]["osc1.table"],
        "Side Lit"
    );
    assert_eq!(invalid["draftPatchUnchanged"], true);
    assert_eq!(invalid["draftNameUnchanged"], true);
    assert_eq!(invalid["queryPreserved"], "copper");
    assert_eq!(invalid["cursorPreserved"], 0);
    assert_eq!(invalid["selectionDidNotClearQuery"], true);

    let clear = &fixture["clearRestore"];
    assert_eq!(clear["presentSelectionRestoreMatchIndex"], 48);
    assert_eq!(clear["presentRestoredRowName"], "Copper Kite");
    assert!(clear["absentSelectionRestoreMatchIndex"].is_null());
    assert_eq!(clear["queriesCleared"], serde_json::json!([true, true]));

    let browser = &fixture["browserAfterValidSelection"];
    assert_eq!(browser["rowCount"], 16);
    assert_eq!(browser["groupTitles"], serde_json::json!(["Lead"]));
    assert_eq!(browser["groupRowCounts"], serde_json::json!([16]));
    assert_eq!(browser["firstRows"][0]["name"], "Copper Kite");
    assert_eq!(browser["firstRows"][0]["libraryIndex"], 0);
    assert_eq!(browser["firstRows"][0]["selected"], true);
    assert_eq!(
        browser["firstRows"][0]["metadataSummary"],
        "Lead · pop · brass"
    );
    assert_eq!(
        browser["selectedRowNames"],
        serde_json::json!(["Copper Kite"])
    );
    assert_eq!(browser["statusText"], "16 / 16");
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 6);
}

#[test]
fn fw21_fixture_preserves_dynamic_cache_invalidation_measurements() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw21-dynamic-cache-invalidation.json"
    ))
    .expect("valid FW21 fixture");
    fn workload<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["reductionWorkloads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    fn table_workload<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["tableFrameWorkloads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    fn timing_ordered(row: &serde_json::Value) {
        let timing = &row["timing"];
        assert_eq!(timing["count"], 2048);
        let min = timing["minNs"].as_u64().unwrap();
        let median = timing["medianNs"].as_u64().unwrap();
        let p95 = timing["p95Ns"].as_u64().unwrap();
        let p99 = timing["p99Ns"].as_u64().unwrap();
        let max = timing["maxNs"].as_u64().unwrap();
        assert!(min <= median, "{row:?}");
        assert!(median <= p95, "{row:?}");
        assert!(p95 <= p99, "{row:?}");
        assert!(p99 <= max, "{row:?}");
    }
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["measurementMethod"]["requestsPerWorkload"], 2048);
    assert_eq!(fixture["measurementMethod"]["warmupRequests"], 32);
    assert!(
        fixture["measurementMethod"]["volatility"]
            .as_str()
            .unwrap()
            .contains("not bit-reproducible")
    );
    assert!(
        fixture["cacheLaw"]
            .as_str()
            .unwrap()
            .contains("single-current-entry")
    );

    let continuous = workload(&fixture, "continuous-morph");
    assert_eq!(continuous["requests"], 2048);
    assert_eq!(continuous["distinctPositionBitCount"], 2048);
    assert_eq!(continuous["counters"]["builds"], 2048);
    assert_eq!(continuous["counters"]["hits"], 0);
    timing_ordered(continuous);

    let static_morph = workload(&fixture, "static-morph");
    assert_eq!(static_morph["distinctPositionBitCount"], 1);
    assert_eq!(static_morph["counters"]["builds"], 1);
    assert_eq!(static_morph["counters"]["hits"], 2047);
    timing_ordered(static_morph);
    assert!(
        continuous["timing"]["medianNs"].as_u64().unwrap()
            > static_morph["timing"]["medianNs"].as_u64().unwrap()
    );

    let alternating_width = workload(&fixture, "alternating-width-tabs");
    assert_eq!(alternating_width["distinctPositionBitCount"], 1);
    assert_eq!(alternating_width["counters"]["builds"], 2048);
    assert_eq!(alternating_width["counters"]["hits"], 0);
    timing_ordered(alternating_width);
    assert!(
        alternating_width["truth"]
            .as_str()
            .unwrap()
            .contains("every switch rebuilds")
    );

    let static_width = workload(&fixture, "static-width-tab");
    assert_eq!(static_width["counters"]["builds"], 1);
    assert_eq!(static_width["counters"]["hits"], 2047);
    timing_ordered(static_width);
    assert!(
        alternating_width["timing"]["medianNs"].as_u64().unwrap()
            > static_width["timing"]["medianNs"].as_u64().unwrap()
    );

    let alternating_table = table_workload(&fixture, "alternating-table-tabs");
    assert_eq!(alternating_table["counters"]["builds"], 2048);
    assert_eq!(alternating_table["counters"]["hits"], 0);
    timing_ordered(alternating_table);
    let static_table = table_workload(&fixture, "static-table-tab");
    assert_eq!(static_table["counters"]["builds"], 1);
    assert_eq!(static_table["counters"]["hits"], 2047);
    timing_ordered(static_table);
    assert!(
        alternating_table["timing"]["medianNs"].as_u64().unwrap()
            > static_table["timing"]["medianNs"].as_u64().unwrap()
    );

    assert!(continuous["timing"]["medianNs"].as_u64().unwrap() >= 1000);
    assert!(static_morph["timing"]["medianNs"].as_u64().unwrap() <= 1000);
    assert!(alternating_table["timing"]["medianNs"].as_u64().unwrap() >= 10000);
    assert!(static_table["timing"]["medianNs"].as_u64().unwrap() <= 1000);
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 5);
}

#[test]
fn fw22_fixture_preserves_mixed_polyphony_reference_trace() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw22-mixed-polyphony-trace.json"))
            .expect("valid FW22 fixture");
    fn case(fixture: &serde_json::Value, polyphony: u64) -> &serde_json::Value {
        fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["polyphony"] == polyphony)
            .unwrap()
    }
    fn close(value: &serde_json::Value, expected: f64, tolerance: f64) {
        assert!(
            (value.as_f64().unwrap() - expected).abs() <= tolerance,
            "{value} != {expected}"
        );
    }
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["measurementSetup"]["sampleRate"], 48000);
    assert_eq!(fixture["measurementSetup"]["frames"], 320);
    let notes = fixture["measurementSetup"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 4);
    assert_eq!(notes[0]["start"], 0);
    assert_eq!(notes[0]["off"], 100);
    assert_eq!(notes[0]["lane"], 0);
    assert_eq!(notes[0]["key"], 60);
    assert_eq!(notes[3]["start"], 60);
    assert_eq!(notes[3]["off"], 160);
    assert_eq!(notes[3]["lane"], 3);
    assert_eq!(notes[3]["key"], 72);

    let poly2 = case(&fixture, 2);
    assert_eq!(poly2["allocatorInstalled"], true);
    assert_eq!(poly2["renderAllocationCalls"], 0);
    assert_eq!(poly2["traceCount"], 6);
    assert_eq!(poly2["traceRetained"], 6);
    assert_eq!(poly2["traceOverflowed"], false);
    assert!(poly2["firstMissed"].is_null());
    assert_eq!(poly2["voiceCounts"]["starts"], 4);
    assert_eq!(poly2["voiceCounts"]["releases"], 2);
    assert_eq!(poly2["voiceCounts"]["retargets"], 0);
    assert_eq!(poly2["voiceCounts"]["steals"], 2);
    let rows = poly2["trace"].as_array().unwrap();
    assert_eq!(rows[0]["frame"], 0);
    assert_eq!(rows[0]["kind"], "start");
    assert_eq!(rows[0]["slot"], 0);
    assert_eq!(rows[0]["generation"], 1);
    assert_eq!(rows[0]["lane"], 0);
    assert_eq!(rows[0]["key"], 60);
    close(&rows[0]["velocity"], 100.0 / 127.0, 1e-7);
    assert_eq!(rows[1]["frame"], 20);
    assert_eq!(rows[1]["slot"], 1);
    assert_eq!(rows[1]["generation"], 2);
    assert_eq!(rows[2]["frame"], 40);
    assert_eq!(rows[2]["slot"], 1);
    assert_eq!(rows[2]["generation"], 3);
    assert_eq!(rows[2]["stolen"]["slot"], 1);
    assert_eq!(rows[2]["stolen"]["generation"], 2);
    assert_eq!(rows[3]["frame"], 60);
    assert_eq!(rows[3]["slot"], 1);
    assert_eq!(rows[3]["generation"], 4);
    assert_eq!(rows[3]["stolen"]["slot"], 1);
    assert_eq!(rows[3]["stolen"]["generation"], 3);
    assert_eq!(rows[4]["frame"], 100);
    assert_eq!(rows[4]["kind"], "release");
    assert_eq!(rows[4]["slot"], 0);
    assert_eq!(rows[4]["generation"], 1);
    assert_eq!(rows[5]["frame"], 160);
    assert_eq!(rows[5]["slot"], 1);
    assert_eq!(rows[5]["generation"], 4);
    assert_eq!(poly2["audio"]["allFinite"], true);
    assert_eq!(poly2["audio"]["firstNonzeroInterleavedIndex"], 0);
    assert_eq!(poly2["audio"]["fnv1a64Bits"], "47813f923a7ec529");
    close(&poly2["audio"]["maxAbs"], 0.03424472734332085, 1e-9);

    let poly3 = case(&fixture, 3);
    assert_eq!(poly3["renderAllocationCalls"], 0);
    assert_eq!(poly3["traceCount"], 7);
    assert_eq!(poly3["voiceCounts"]["starts"], 4);
    assert_eq!(poly3["voiceCounts"]["releases"], 3);
    assert_eq!(poly3["voiceCounts"]["steals"], 1);
    let rows = poly3["trace"].as_array().unwrap();
    assert_eq!(rows[2]["slot"], 2);
    assert_eq!(rows[2]["generation"], 3);
    assert!(rows[2]["stolen"].is_null());
    assert_eq!(rows[3]["slot"], 2);
    assert_eq!(rows[3]["generation"], 4);
    assert_eq!(rows[3]["stolen"]["slot"], 2);
    assert_eq!(rows[3]["stolen"]["generation"], 3);
    assert_eq!(rows[4]["frame"], 100);
    assert_eq!(rows[5]["frame"], 120);
    assert_eq!(rows[6]["frame"], 160);
    assert_eq!(poly3["audio"]["fnv1a64Bits"], "2059b96ccded7435");
    close(&poly3["audio"]["maxAbs"], 0.053864337503910065, 1e-9);

    let poly4 = case(&fixture, 4);
    assert_eq!(poly4["renderAllocationCalls"], 0);
    assert_eq!(poly4["traceCount"], 8);
    assert_eq!(poly4["voiceCounts"]["starts"], 4);
    assert_eq!(poly4["voiceCounts"]["releases"], 4);
    assert_eq!(poly4["voiceCounts"]["steals"], 0);
    let rows = poly4["trace"].as_array().unwrap();
    for (index, slot) in [0u64, 1, 2, 3].into_iter().enumerate() {
        assert_eq!(rows[index]["kind"], "start");
        assert_eq!(rows[index]["slot"], slot);
        assert_eq!(rows[index]["generation"], slot + 1);
        assert!(rows[index]["stolen"].is_null());
    }
    assert_eq!(rows[4]["frame"], 100);
    assert_eq!(rows[5]["frame"], 120);
    assert_eq!(rows[6]["frame"], 140);
    assert_eq!(rows[7]["frame"], 160);
    assert_eq!(poly4["audio"]["fnv1a64Bits"], "279e8574b3f54fd1");
    close(&poly4["audio"]["maxAbs"], 0.07148012518882751, 1e-9);
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 5);
}

#[test]
fn fw23_fixture_preserves_slot_recipe_patch_eligibility() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw23-slot-recipe-patch-eligibility.json"
    ))
    .expect("valid FW23 fixture");
    fn conversion<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["conversionCases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    fn patch<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["patchBindingCases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    assert_eq!(fixture["schema"], 1);
    assert!(
        fixture["source"]
            .as_str()
            .unwrap()
            .contains("BoundSource::for_project")
    );

    let eligible = conversion(&fixture, "editable-synth-candidate");
    assert_eq!(eligible["clipCount"], 1);
    assert_eq!(eligible["hasNativeInstrument"], false);
    assert_eq!(eligible["isFrozen"], false);
    assert_eq!(eligible["precheck"]["eligible"], true);
    assert_eq!(eligible["precheck"]["stage"], "structural-preflight-only");
    assert!(eligible["precheck"]["error"].is_null());
    assert!(
        eligible["nonDestructiveGuidance"]
            .as_str()
            .unwrap()
            .contains("original clips/media/track identities remain unchanged")
    );

    for name in ["real-native-slot", "opaque-rendered-native-slot"] {
        let row = conversion(&fixture, name);
        assert_eq!(row["precheck"]["eligible"], false);
        assert_eq!(row["precheck"]["stage"], "conversion-track");
        assert_eq!(
            row["precheck"]["error"],
            "Cannot replace an existing instrument"
        );
        assert!(
            row["precheck"]["sourcePredicate"]
                .as_str()
                .unwrap()
                .contains("native_instrument")
        );
    }
    assert_eq!(
        conversion(&fixture, "real-native-slot")["hasNativeInstrument"],
        true
    );
    assert_eq!(
        conversion(&fixture, "opaque-rendered-native-slot")["hasNativeInstrument"],
        false
    );

    for name in [
        "rendered-synth-recipe-print",
        "mixed-audio-or-missing-pattern",
        "empty-clip-metadata",
    ] {
        let row = conversion(&fixture, name);
        assert_eq!(row["precheck"]["eligible"], false);
        assert_eq!(row["precheck"]["stage"], "print-shadow");
        assert_eq!(
            row["precheck"]["error"],
            "Convert only editable synth clips on a dedicated track"
        );
    }
    let frozen = conversion(&fixture, "frozen-editable-synth");
    assert_eq!(frozen["isFrozen"], true);
    assert_eq!(frozen["precheck"]["eligible"], false);
    assert_eq!(
        frozen["precheck"]["error"],
        "Frozen track · Unfreeze track in Studio before editing clips or instruments."
    );

    let missing = patch(&fixture, "missing-empty-patch");
    assert_eq!(missing["actualBoundSourceForProject"]["accepted"], false);
    assert_eq!(
        missing["actualBoundSourceForProject"]["errorKind"],
        "UnexpectedEof"
    );
    assert_eq!(
        missing["actualBoundSourceForProject"]["error"],
        "EOF while parsing a value at line 1 column 0"
    );

    let malformed = patch(&fixture, "malformed-patch-json");
    assert_eq!(malformed["actualBoundSourceForProject"]["accepted"], false);
    assert_eq!(
        malformed["actualBoundSourceForProject"]["error"],
        "EOF while parsing an object at line 1 column 1"
    );

    let noncanonical = patch(&fixture, "noncanonical-patch-json-whitespace");
    assert_eq!(
        noncanonical["actualBoundSourceForProject"]["accepted"],
        false
    );
    assert_eq!(
        noncanonical["actualBoundSourceForProject"]["errorKind"],
        "InvalidData"
    );
    assert_eq!(
        noncanonical["actualBoundSourceForProject"]["error"],
        "Use canonical saved patch JSON"
    );

    let unknown = patch(&fixture, "unknown-patch-control");
    assert_eq!(
        unknown["patchJson"],
        r#"{"set":{"not-a-control":1},"version":1}"#
    );
    assert_eq!(unknown["actualBoundSourceForProject"]["accepted"], false);
    assert_eq!(
        unknown["actualBoundSourceForProject"]["error"],
        "set.not-a-control: unsupported parameter or value"
    );

    let valid = patch(&fixture, "valid-canonical-empty-set");
    assert_eq!(valid["patchJson"], r#"{"set":{},"version":1}"#);
    assert_eq!(valid["actualBoundSourceForProject"]["accepted"], true);
    assert!(valid["actualBoundSourceForProject"]["error"].is_null());

    let unresolved = patch(&fixture, "unresolved-forge-input-extension");
    assert_eq!(unresolved["actualBoundSourceForProject"]["accepted"], false);
    assert_eq!(
        unresolved["actualBoundSourceForProject"]["error"],
        "Unresolved Forge inputs"
    );
    assert_eq!(fixture["integrationGuidance"].as_array().unwrap().len(), 4);
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw24_fixture_preserves_conversion_refusal_matrix() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw24-conversion-refusal-matrix.json"
    ))
    .expect("valid FW24 fixture");
    fn conversion<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["conversionRows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    fn patch<'a>(fixture: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
        fixture["patchAndInputRows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap()
    }
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        conversion(&fixture, "single-editable-synth")["precheck"]["status"],
        "structural-candidate"
    );
    assert_eq!(
        conversion(&fixture, "mixed-audio-plus-synth")["clipCount"],
        2
    );
    assert_eq!(
        conversion(&fixture, "mixed-audio-plus-synth")["precheck"]["error"],
        "Convert only editable synth clips on a dedicated track"
    );
    assert_eq!(
        conversion(&fixture, "unknown-vendor-clip-field")["precheck"]["status"],
        "structural-candidate"
    );
    assert_eq!(
        conversion(&fixture, "unknown-pattern-field")["precheck"]["status"],
        "structural-candidate"
    );
    assert_eq!(
        conversion(&fixture, "rendered-score-key")["precheck"]["error"],
        "Convert only editable synth clips on a dedicated track"
    );
    assert_eq!(
        conversion(&fixture, "two-editable-synth-clips")["precheck"]["status"],
        "structural-candidate"
    );
    assert_eq!(
        conversion(&fixture, "maximum-256-editable-synth-clips")["precheck"]["status"],
        "structural-candidate"
    );
    assert_eq!(
        conversion(&fixture, "excess-257-editable-synth-clips")["precheck"]["error"],
        "Expected 1–256 instrument clips"
    );
    assert_eq!(
        conversion(&fixture, "zero-clips")["precheck"]["error"],
        "Expected 1–256 instrument clips"
    );
    assert_eq!(
        patch(&fixture, "enabled-valid-patch")["result"]["accepted"],
        true
    );
    assert_eq!(
        patch(&fixture, "disabled-valid-patch")["result"]["accepted"],
        true
    );
    assert!(
        patch(&fixture, "disabled-valid-patch")["staticPolicy"]
            .as_str()
            .unwrap()
            .contains("Disabled Forge slot")
    );
    assert_eq!(
        patch(&fixture, "unknown-vendor-track-field")["result"]["accepted"],
        true
    );
    assert_eq!(
        patch(&fixture, "unresolved-forge-prefixed-field")["result"]["error"],
        "Unresolved Forge inputs"
    );
    assert_eq!(
        patch(&fixture, "missing-empty-patch")["result"]["errorKind"],
        "UnexpectedEof"
    );
    assert_eq!(
        patch(&fixture, "unknown-patch-field")["result"]["error"],
        "set.future: unsupported parameter or value"
    );
    assert_eq!(
        fixture["staleTrackProbe"]["actualBoundSourceLiveMidi"]["accepted"],
        false
    );
    assert_eq!(
        fixture["staleTrackProbe"]["actualBoundSourceLiveMidi"]["error"],
        "Stale Forge MIDI track or clock"
    );
    assert_eq!(
        fixture["safeConversionMatrix"]["multipleClips"],
        "1–256 editable synth clips are structural candidates; 0 or 257+ refuse before conversion"
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw25_fixture_preserves_patch_identity_rebase_evidence() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw25-patch-identity-rebase.json"))
            .expect("valid FW25 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["opening"]["hostRevision"], 10);
    assert_eq!(fixture["opening"]["patchJson"], r#"{"set":{},"version":1}"#);
    assert_eq!(fixture["opening"]["editedPatchDiffers"], true);

    let moved = &fixture["midiOnlyMove"];
    assert_eq!(moved["documentChanged"], true);
    assert_eq!(moved["clipStartTicks"], 960);
    assert_eq!(moved["sameDeviceId"], true);
    assert_eq!(moved["patchJsonBitEqual"], true);
    assert_eq!(moved["patchValueEqual"], true);
    assert_eq!(moved["oldEditorAtNewRevision11"]["accepted"], false);
    assert_eq!(
        moved["oldEditorAtNewRevision11"]["error"],
        "Forge editor target revision is stale"
    );
    assert_eq!(
        moved["oldEditorIfHostIncorrectlyReusesRevision10"]["accepted"],
        true
    );
    assert_eq!(moved["rebaseApiAvailable"], false);
    assert!(
        moved["integrationConclusion"]
            .as_str()
            .unwrap()
            .contains("no draft rebase API")
    );

    let undo = &fixture["undoToIdentical"];
    assert_eq!(undo["documentExactlyEqualToOpening"], true);
    assert_eq!(undo["patchJsonBitEqual"], true);
    assert_eq!(undo["clipStartTicks"], 0);
    assert_eq!(undo["oldEditorAtOriginalRevision10"]["accepted"], true);
    assert!(
        undo["integrationConclusion"]
            .as_str()
            .unwrap()
            .contains("revision generation is host-owned")
    );

    let replacement = &fixture["actualSlotReplacementSameId"];
    assert_eq!(replacement["commandAccepted"], true);
    assert_eq!(replacement["sameDeviceId"], true);
    assert_eq!(
        replacement["patchJson"],
        r#"{"set":{"osc1.pos":0.25},"version":1}"#
    );
    assert_eq!(replacement["patchDiffersFromOpening"], true);
    assert_eq!(
        replacement["oldEditorAtOriginalRevision10"]["accepted"],
        false
    );
    assert_eq!(
        replacement["oldEditorAtOriginalRevision10"]["error"],
        "Forge instrument patch changed outside the editor"
    );
    assert_eq!(
        replacement["oldEditorAtNewRevision12"]["error"],
        "Forge editor target revision is stale"
    );
    assert_eq!(replacement["reopenedRevision12OpeningDiffers"], true);

    let different = &fixture["actualSlotReplacementDifferentId"];
    assert_eq!(different["commandAccepted"], false);
    assert_eq!(
        different["errorPrefix"],
        "native instrument edit must retain device id "
    );
    assert_eq!(different["errorEndsWithOriginalDeviceId"], true);
    assert_eq!(different["openingDocumentUnchangedByFailedCommand"], true);
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw26_fixture_preserves_studio_env1_compact_comparison() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw26-studio-env1-compact-comparison.json"
    ))
    .expect("valid FW26 fixture");
    assert_eq!(fixture["schema"], 1);
    for row in fixture["scalarComparisons"].as_array().unwrap() {
        assert!(matches!(
            row["key"].as_str().unwrap(),
            "env1.attack_curve" | "env1.decay_curve" | "env1.release_curve"
        ));
        assert_eq!(row["coarse1"]["bitEqualFinal"], false);
        assert_eq!(row["coarse1"]["firstBitDifferenceStep"], 1);
        assert_eq!(row["coarse1"]["canonicalFinal"], 0.51);
        assert_eq!(row["coarse1"]["studioFinal"], 0.5099999904632568);
        assert_eq!(row["coarse1"]["maxAbsDifference"], 9.536743172944284e-9);
        assert_eq!(row["coarse10"]["bitEqualFinal"], false);
        assert_eq!(row["coarse10"]["canonicalFinal"], 0.6000000000000001);
        assert_eq!(row["coarse10"]["studioFinal"], 0.5999999046325684);
        assert_eq!(row["resetAfterThreeSteps"]["bitEqual"], true);
        assert_eq!(row["resetAfterThreeSteps"]["canonicalWire"], 0.5);
        assert_eq!(row["resetAfterThreeSteps"]["studioWire"], 0.5);
    }
    let attack = &fixture["scalarComparisons"][0];
    assert_eq!(attack["typed"]["canonicalWire"], 0.6);
    assert_eq!(attack["typed"]["studioWire"], 0.6000000238418579);
    assert_eq!(attack["typed"]["bitEqual"], false);
    let decay = &fixture["scalarComparisons"][1];
    assert_eq!(decay["typed"]["canonicalWire"], 0.4);
    assert_eq!(decay["typed"]["studioWire"], 0.4000000059604645);

    let retrig = &fixture["retriggerComparison"];
    assert_eq!(retrig["canonicalOneCoarseStepWire"], "legato");
    assert_eq!(retrig["studioDirectComboBoxLegatoWire"], "legato");
    assert_eq!(retrig["finalWireEqual"], true);
    assert_eq!(retrig["canonicalResetAfterStepWire"], "restart");
    assert!(
        retrig["capabilityDrift"]["keyboardStep"]
            .as_str()
            .unwrap()
            .contains("no canonical keyboard step")
    );
    assert!(
        retrig["capabilityDrift"]["reset"]
            .as_str()
            .unwrap()
            .contains("no reset input")
    );
    assert!(
        retrig["capabilityDrift"]["cancel"]
            .as_str()
            .unwrap()
            .contains("no local cancel")
    );

    let layout = &fixture["compactLayoutComparison"];
    assert_eq!(
        layout["driftByKey"]["layoutBreakpoint"],
        "canonical env-specific 560 vs Studio page-wide 1080 columns/horizontal wrapping"
    );
    assert!(
        layout["actualStudioControlGeometry"]
            .as_str()
            .unwrap()
            .contains("diameter68")
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw27_fixture_preserves_studio_osc_phase_sync_comparison() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw27-studio-osc-phase-sync-comparison.json"
    ))
    .expect("valid FW27 fixture");
    assert_eq!(fixture["schema"], 1);
    let scalar = fixture["scalarComparisons"].as_array().unwrap();
    assert_eq!(scalar.len(), 4);
    assert_eq!(scalar[0]["key"], "osc1.pos");
    assert_eq!(scalar[1]["key"], "osc1.warp.amount");
    assert_eq!(scalar[2]["key"], "osc1.random");
    assert_eq!(scalar[3]["key"], "osc1.detune");
    for row in scalar.iter().take(3) {
        assert_eq!(row["coarse1"]["canonicalWire"], 0.01);
        assert_eq!(row["coarse1"]["studioWire"], 0.009999999776482582);
        assert_eq!(row["coarse1"]["bitEqual"], false);
        assert_eq!(row["coarse10"]["bitEqual"], false);
        assert_eq!(row["coarse10"]["studioWire"], 0.09999998658895493);
        assert_eq!(row["typed"]["bitEqual"], true);
    }
    assert_eq!(scalar[3]["coarse1"]["canonicalWire"], 0.11);
    assert!(
        (scalar[3]["coarse1"]["studioWire"].as_f64().unwrap() - 0.10999999940395355).abs() < 1e-15
    );
    assert_eq!(scalar[3]["coarse10"]["bitEqual"], false);
    assert!(
        (scalar[3]["coarse10"]["studioWire"].as_f64().unwrap() - 0.20000003278255463).abs() < 1e-15
    );
    assert_eq!(scalar[3]["typed"]["canonicalWire"], 0.5);
    assert_eq!(scalar[3]["typed"]["bitEqual"], true);

    let oracle = &fixture["actualOscillatorOracle"];
    assert_eq!(oracle["unwarpedVsPreviewPos0"]["bitEqualCount"], 2026);
    assert!(
        (oracle["unwarpedVsPreviewPos0"]["maxAbsError"]
            .as_f64()
            .unwrap()
            - 5.960464477539063e-8)
            .abs()
            < 1e-15
    );
    assert_eq!(
        oracle["posHalfActualVsPreviewPosHalf"]["bitEqualCount"],
        2020
    );
    assert_eq!(oracle["syncAmountZeroVsUnwarped"]["bitEqualCount"], 2048);
    assert_eq!(oracle["syncAmountZeroVsUnwarped"]["maxAbsError"], 0.0);
    assert_eq!(
        oracle["syncAmountHalfVsStaticPreviewPos0"]["bitEqualCount"],
        0
    );
    assert!(
        (oracle["syncAmountHalfVsStaticPreviewPos0"]["maxAbsError"]
            .as_f64()
            .unwrap()
            - 1.9855128526687622)
            .abs()
            < 1e-12
    );
    assert_eq!(oracle["randomHalfVsUnwarped"]["bitEqualCount"], 0);
    assert!(
        (oracle["randomHalfVsUnwarped"]["maxAbsError"]
            .as_f64()
            .unwrap()
            - 0.8520787954330444)
            .abs()
            < 1e-12
    );
    assert_eq!(oracle["unison4Detune50VsStaticPreview"]["bitEqualCount"], 0);
    assert!(
        (oracle["unison4Detune50VsStaticPreview"]["maxAbsError"]
            .as_f64()
            .unwrap()
            - 0.004853427410125732)
            .abs()
            < 1e-12
    );

    assert!(
        fixture["previewSelectionComparison"]["previewIgnores"]
            .as_str()
            .unwrap()
            .contains("warp.mode")
    );
    assert!(
        fixture["actualOscillatorOracle"]["syncLawBoundary"]
            .as_str()
            .unwrap()
            .contains("not oscillator-to-oscillator slave sync")
    );
    assert!(
        fixture["choiceAndDiscreteTransformComparison"]["osc1.unison"]
            .as_str()
            .unwrap()
            .contains("does not use ScalarControl")
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw28_fixture_preserves_keyboard_paging_descriptor_bounds() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw28-keyboard-paging-descriptor-bounds.json"
    ))
    .expect("valid FW28 fixture");
    assert_eq!(fixture["schema"], 1);
    let empty_matrix = fixture["emptyRouteDescriptorMatrix"].as_array().unwrap();
    assert_eq!(empty_matrix.len(), 16);
    for row in empty_matrix {
        assert_eq!(row["descriptorExists"], true);
        assert_eq!(row["controlBindableWhenRouteEmpty"], false);
        assert_eq!(row["descriptorRange"]["min"], -1.0);
        assert_eq!(row["descriptorRange"]["max"], 1.0);
        assert_eq!(row["descriptorRange"]["default"], 0.0);
        assert_eq!(row["descriptorRange"]["unit"], "r");
        assert_eq!(
            row["setPlainWhenRouteEmptyError"],
            "Choose a populated matrix slot for depth"
        );
    }
    assert_eq!(empty_matrix[0]["key"], "matrix.1.depth");
    assert_eq!(empty_matrix[15]["key"], "matrix.16.depth");

    let sections = &fixture["canonicalSections"];
    assert_eq!(sections["empty"]["rowCount"], 0);
    assert_eq!(sections["empty"]["addRoute"]["slot"], 1);
    assert_eq!(sections["empty"]["addRoute"]["focusOrder"], 1);
    assert_eq!(
        sections["empty"]["statusText"],
        "No modulation routes · 16 slots available"
    );

    let sparse_rows = sections["sparseSlots1And16"]["rows"].as_array().unwrap();
    assert_eq!(sparse_rows.len(), 2);
    assert_eq!(sparse_rows[0]["slot"], 1);
    assert_eq!(sparse_rows[0]["sourceFocusOrder"], 1);
    assert_eq!(sparse_rows[0]["removeFocusOrder"], 5);
    assert_eq!(sparse_rows[1]["slot"], 16);
    assert_eq!(sparse_rows[1]["sourceFocusOrder"], 6);
    assert_eq!(sparse_rows[1]["removeFocusOrder"], 10);
    for row in sparse_rows {
        assert_eq!(row["depth"]["physicalValue"], 0.0);
        assert_eq!(row["depth"]["normalized"], 0.5);
        assert_eq!(row["depth"]["keyboardStep"], 0.01);
        assert_eq!(row["depth"]["keyboardFineStep"], 0.001);
        assert_eq!(row["choiceCounts"]["source"], 22);
        assert_eq!(row["choiceCounts"]["via"], 23);
        assert_eq!(row["choiceCounts"]["destination"], 7);
    }

    let full_rows = sections["full1Through16"]["rows"].as_array().unwrap();
    assert_eq!(full_rows.len(), 16);
    assert_eq!(full_rows[15]["slot"], 16);
    assert_eq!(full_rows[15]["sourceFocusOrder"], 76);
    assert_eq!(full_rows[15]["removeFocusOrder"], 80);
    assert!(sections["full1Through16"]["addRoute"].is_null());
    assert_eq!(
        fixture["keyboardPagingFindings"]["pagingBoundary"],
        "neither canonical matrix_section_view nor actual Studio matrix() implements PageUp/PageDown route paging; keyboard paging here means focus traversal across row controls"
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw29_fixture_preserves_gold_finch_automation_serialization() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw29-gold-finch-automation-serialization.json"
    ))
    .expect("valid FW29 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["factoryIdentity"]["name"], "Gold Finch");
    assert_eq!(fixture["factoryIdentity"]["bank"], "Lead");
    assert_eq!(fixture["factoryIdentity"]["genre"], "folk");
    assert_eq!(fixture["factoryIdentity"]["character"], "flute");
    assert_eq!(
        fixture["factoryIdentity"]["hasFactoryPerformanceMacros"],
        false
    );
    assert_eq!(
        fixture["factoryIdentity"]["canonicalMappings"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert!(
        fixture["factoryIdentity"]["rawPatchJson"]
            .as_str()
            .unwrap()
            .contains("\"preset\":\"Gold Finch\"")
    );

    let chooser = &fixture["chooserCreation"];
    assert_eq!(chooser["matchingIndices"].as_array().unwrap().len(), 1);
    assert_eq!(chooser["matchingIndices"][0], 0);
    assert_eq!(chooser["chosenName"], "Gold Finch");
    assert_eq!(chooser["draftName"], "Gold Finch");
    assert_eq!(chooser["browserQueryAfterChoose"], "");
    assert!(chooser["browserCursorAfterChoose"].is_null());
    assert_eq!(chooser["chosenPatchEqualsFactoryPatch"], true);
    assert_eq!(
        chooser["chosenPatchSerializedEqualsFactorySerialized"],
        true
    );
    assert_eq!(
        chooser["chosenSerializedPatch"],
        chooser["factorySerializedPatch"]
    );
    assert_eq!(
        chooser["initialStatus"]["compactText"],
        "Gold Finch · Factory · Local changes"
    );

    let automation = &fixture["automationLikeEditSerialization"];
    assert_eq!(automation["replace"], true);
    assert_eq!(automation["lastTouched"], "filter1.cutoff");
    assert_eq!(automation["serializeStable"], true);
    assert_eq!(automation["reparseEqualsBody"], true);
    assert_eq!(automation["serializedA"], automation["serializedB"]);
    assert_eq!(automation["finalValues"]["osc1PosWire"], 0.75);
    assert_eq!(automation["finalValues"]["osc1PosPhysical"], 0.75);
    assert_eq!(automation["finalValues"]["filter1CutoffPhysical"], 800.0);
    assert!(
        (automation["finalValues"]["filter1CutoffWire"]
            .as_f64()
            .unwrap()
            - 0.5340199971093208)
            .abs()
            < 1e-15
    );
    assert_eq!(automation["body"]["preset"], "Gold Finch");
    assert_eq!(automation["body"]["set"]["osc1.pos"], 0.75);
    assert_eq!(
        automation["editedStatus"]["compactText"],
        "Gold Finch · Modified · Local changes"
    );

    let round = &fixture["roundTrip"];
    assert_eq!(round["reconstructedAccepted"], true);
    assert_eq!(round["reconstructedPatchEqualsRequestBody"], true);
    assert_eq!(round["reconstructedName"], "Gold Finch");
    assert_eq!(round["presetFieldRoundTrip"], "Gold Finch");
    assert_eq!(round["mappingsEmptyAfterFactoryRoundTrip"], true);
    assert_eq!(
        round["reconstructedStatus"]["compactText"],
        "Gold Finch · Modified · Saved patch"
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw30_fixture_preserves_gold_finch_display_label_roundtrip() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw30-gold-finch-display-label-roundtrip.json"
    ))
    .expect("valid FW30 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["stockIdentity"]["name"], "Gold Finch");
    assert_eq!(fixture["stockIdentity"]["patchPresetLabel"], "Gold Finch");
    assert_eq!(
        fixture["stockIdentity"]["metadataSummary"],
        "Lead · folk · flute"
    );
    assert_eq!(fixture["stockIdentity"]["scopedBankQuery"], "bank:\"Lead\"");
    assert_eq!(fixture["stockIdentity"]["factoryLookupSameName"], true);

    let saved = &fixture["savedStockRoundTrip"];
    assert_eq!(
        saved["initialStatus"]["compactText"],
        "Gold Finch · Factory · Saved patch"
    );
    assert_eq!(
        saved["initialStatus"]["accessibilityText"],
        "Gold Finch · factory unmodified · saved patch"
    );
    assert_eq!(saved["serializeStable"], true);
    assert_eq!(saved["serializedA"], saved["serializedB"]);
    assert_eq!(saved["reparsedEqualsPatch"], true);
    assert_eq!(saved["reparsedDraftName"], "Gold Finch");
    assert_eq!(
        saved["reparsedStatus"]["compactText"],
        "Gold Finch · Factory · Saved patch"
    );
    assert_eq!(saved["labelPreservedExactly"], true);

    let chooser = &fixture["chooserCreatedDisplay"];
    assert_eq!(chooser["selectedLabel"], "Gold Finch");
    assert_eq!(chooser["selectionDoesNotRewriteLabel"], true);
    assert_eq!(
        chooser["selectedStatusBeforePublish"]["compactText"],
        "Gold Finch · Factory · Local changes"
    );

    let browser = &fixture["browserSelectionRoundTrip"];
    assert_eq!(browser["scopedMatches"].as_array().unwrap().len(), 1);
    assert_eq!(browser["restoredCursor"], 0);
    assert_eq!(browser["clearQueryCursor"], 0);
    assert_eq!(browser["clearQueryAfterClear"], "");

    let edited = &fixture["editedPatchLabelRoundTrip"];
    assert_eq!(
        edited["editedStatus"]["compactText"],
        "Gold Finch · Modified · Local changes"
    );
    assert!(edited["requestPresetLabel"].is_null());
    assert_eq!(edited["requestReparsedEqualsBody"], true);
    assert_eq!(edited["requestDraftName"], "Custom patch");
    assert_eq!(
        edited["requestDraftStatus"]["compactText"],
        "Custom patch · Custom · Saved patch"
    );
    assert_eq!(edited["labelPreservedWhileModified"], false);

    let variants = fixture["labelBoundaryProbes"].as_array().unwrap();
    assert_eq!(variants.len(), 5);
    assert_eq!(variants[0]["accepted"], true);
    assert_eq!(variants[0]["draftName"], "Custom patch");
    assert_eq!(variants[1]["accepted"], true);
    assert_eq!(variants[1]["draftName"], "Not A Factory Preset");
    assert_eq!(variants[1]["status"]["factoryModification"], "Custom");
    assert_eq!(variants[2]["accepted"], true);
    assert_eq!(variants[2]["draftName"], "");
    assert_eq!(variants[3]["accepted"], false);
    assert_eq!(variants[3]["error"], "Expected Forge v1");
    assert_eq!(variants[4]["accepted"], false);
    assert_eq!(variants[4]["error"], "Expected Forge v1");
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw31_fixture_preserves_cache_churn_display_bounds() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw31-cache-churn-display-bounds.json"
    ))
    .expect("valid FW31 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(fixture["studioSizeFixture"]["width"], 1280.0);
    assert_eq!(fixture["studioSizeFixture"]["height"], 720.0);
    assert_eq!(fixture["studioSizeFixture"]["editFrames"], 120);
    assert_eq!(fixture["studioSizeFixture"]["staticFrames"], 60);

    let scenarios = fixture["scenarios"].as_array().unwrap();
    assert_eq!(scenarios.len(), 4);
    let env = &scenarios[0];
    assert_eq!(
        env["env1"],
        serde_json::json!({"accesses":181,"hits":60,"builds":121})
    );
    assert_eq!(
        env["env2Inactive"],
        serde_json::json!({"accesses":0,"hits":0,"builds":0})
    );
    assert_eq!(
        env["env3Inactive"],
        serde_json::json!({"accesses":0,"hits":0,"builds":0})
    );
    assert_eq!(env["samplesPerBuild"], 192);

    let inactive = &scenarios[1];
    assert_eq!(
        inactive["env1BeforeRedisplay"],
        serde_json::json!({"accesses":0,"hits":0,"builds":0})
    );
    assert_eq!(
        inactive["env1AfterRedisplayAndStatic"],
        serde_json::json!({"accesses":61,"hits":60,"builds":1})
    );
    assert_eq!(
        inactive["env2Displayed"],
        serde_json::json!({"accesses":121,"hits":120,"builds":1})
    );
    assert_eq!(inactive["inactiveEditBuilds"], 0);
    assert_eq!(inactive["redisplayCatchupBuilds"], 1);

    let filter = &scenarios[2];
    assert_eq!(
        filter["filter1EditedDisplayed"],
        serde_json::json!({"accesses":181,"hits":60,"builds":121})
    );
    assert_eq!(
        filter["filter2UneditedDisplayed"],
        serde_json::json!({"accesses":181,"hits":180,"builds":1})
    );
    assert_eq!(filter["samplesPerBuild"], 128);

    let osc = &scenarios[3];
    assert_eq!(
        osc["osc1Displayed"],
        serde_json::json!({"accesses":181,"hits":180,"builds":1})
    );
    assert_eq!(
        osc["osc2DisplayedUnedited"],
        serde_json::json!({"accesses":1,"hits":0,"builds":1})
    );
    assert_eq!(osc["samplesPerDraw"], 2048);
    assert_eq!(
        osc["inactivePageAccesses"][0],
        serde_json::json!({"accesses":0,"hits":0,"builds":0})
    );
    assert!(
        osc["asyncBoundary"]
            .as_str()
            .unwrap()
            .contains("Preparing table")
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw32_fixture_preserves_real_drift_repro_consolidation() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw32-real-drift-repro-consolidation.json"
    ))
    .expect("valid FW32 fixture");
    assert_eq!(fixture["schema"], 1);
    let repros = fixture["realExecutableDriftRepros"].as_array().unwrap();
    assert_eq!(repros.len(), 4);

    let env = &repros[0];
    assert_eq!(env["id"], "DRIFT-F32-STEP-ENV1-ATTACK-CURVE");
    assert_eq!(env["canonicalWire"], 0.51);
    assert_eq!(env["studioWire"], 0.5099999904632568);
    assert_eq!(env["bitEqual"], false);
    assert!((env["absDifference"].as_f64().unwrap() - 9.536743172944284e-9).abs() < 1e-15);

    let osc = &repros[1];
    assert_eq!(osc["id"], "DRIFT-F32-STEP-OSC1-POS");
    assert_eq!(osc["canonicalWire"], 0.01);
    assert_eq!(osc["studioWire"], 0.009999999776482582);
    assert_eq!(osc["bitEqual"], false);

    let sync = &repros[2];
    assert_eq!(sync["id"], "DRIFT-VISUAL-SYNC-STATIC-PREVIEW");
    assert_eq!(sync["minimalInput"]["osc1.warp.mode"], "sync");
    assert_eq!(sync["minimalInput"]["osc1.warp.amount"], 0.5);
    assert_eq!(sync["actualObserved"]["bitEqualCount"], 0);
    assert_eq!(sync["actualObserved"]["firstDifferentIndex"], 0);
    assert_eq!(sync["actualObserved"]["sampleCount"], 2048);
    assert_eq!(
        sync["actualObserved"]["previewFirst16"]
            .as_array()
            .unwrap()
            .len(),
        16
    );
    assert_eq!(
        sync["actualObserved"]["actualFirst16"]
            .as_array()
            .unwrap()
            .len(),
        16
    );

    let label = &repros[3];
    assert_eq!(label["id"], "DRIFT-METADATA-STOCK-LABEL-LOSS");
    assert_eq!(label["patchPresetBefore"], "Gold Finch");
    assert_eq!(label["localNameBeforeRequest"], "Gold Finch");
    assert!(label["requestPreset"].is_null());
    assert_eq!(label["requestSetOsc1Pos"], 0.75);
    assert_eq!(label["reconstructedName"], "Custom patch");
    assert_eq!(
        label["expectedIntegrationData"]["requestPresetShouldRemain"],
        "Gold Finch"
    );
    assert_eq!(label["actualObserved"]["requestPresetIsMissing"], true);

    let capabilities = fixture["structuralCapabilityRepros"].as_array().unwrap();
    assert_eq!(capabilities.len(), 2);
    assert_eq!(
        capabilities[0]["id"],
        "DRIFT-CAPABILITY-RETRIGGER-TRANSACTION-GAP"
    );
    assert_eq!(
        capabilities[0]["finalValueWhenDirectlySelectingLegato"],
        "matches canonical legato"
    );
    assert_eq!(
        capabilities[1]["id"],
        "DRIFT-CAPABILITY-UNISON-TRANSACTION-GAP"
    );

    let not_drift = fixture["notClassifiedAsProductDrift"].as_array().unwrap();
    assert_eq!(not_drift.len(), 4);
    assert!(
        not_drift
            .iter()
            .any(|row| row["case"].as_str().unwrap().contains("focus_order"))
    );
    let priority = fixture["integrationPriority"].as_array().unwrap();
    assert_eq!(priority[0]["id"], "DRIFT-METADATA-STOCK-LABEL-LOSS");
    assert_eq!(priority[1]["id"], "DRIFT-F32-STEP-ENV1-ATTACK-CURVE");
    assert_eq!(priority[2]["id"], "DRIFT-F32-STEP-OSC1-POS");
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw33_fixture_preserves_stock_label_identity_decisions() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw33-stock-label-preservation.json"
    ))
    .expect("valid FW33 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["studioConsumerPin"],
        "6e060c47522d7256beadd22bcf2902cd1a1f2d08"
    );
    assert_eq!(fixture["helper"]["trackNameIsInput"], false);

    let direct = &fixture["directSavedStockEdit"];
    assert_eq!(direct["trackName"], "User renamed lead track");
    assert_eq!(direct["displayedBeforeApply"], "Gold Finch");
    assert_eq!(direct["actualRequestOmitsPreset"], true);
    assert_eq!(direct["actualUncorrectedReopenName"], "Custom patch");
    assert_eq!(direct["decisionAction"], "restore-opening-patch-token");
    assert_eq!(direct["correctedRequestPreset"], "Gold Finch");
    assert_eq!(direct["correctedReopenName"], "Gold Finch");
    assert_eq!(direct["labelPreserved"], true);

    let selected = &fixture["presetSelectThenEdit"];
    assert_eq!(selected["actualRequestPreset"], "Gold Finch");
    assert_eq!(selected["decisionAction"], "keep-request-token");
    assert_eq!(selected["correctedEqualsActualRequest"], true);
    assert_eq!(selected["labelPreserved"], true);

    let renamed = &fixture["userRenamedTrackDiscrimination"];
    assert_eq!(renamed["customPatchTrackName"], "Gold Finch");
    assert_eq!(renamed["decisionAction"], "no-preset-token");
    assert_eq!(renamed["correctedRequestHasPresetToken"], false);
    assert_eq!(renamed["reopenName"], "Custom patch");
    assert_eq!(renamed["trackTitleDidNotMintFactoryIdentity"], true);

    let metadata = &fixture["metadataTokenBoundaries"];
    assert_eq!(metadata["unknownCustomLabelPreserved"], true);
    assert_eq!(metadata["explicitEmptyLabelPreservedExactly"], true);
    assert_eq!(
        fixture["displayedBehaviorVsMirror"]["mirrorMismatchOnly"],
        false
    );
    assert_eq!(fixture["boundaries"].as_array().unwrap().len(), 4);
}

#[test]
fn fw34_fixture_preserves_stock_label_across_slot_save_reopen() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw34-stock-label-save-reopen.json"
    ))
    .expect("valid FW34 fixture");
    assert_eq!(fixture["schema"], 1);

    let first = &fixture["firstStockSaveReopen"];
    assert_eq!(first["rawRequestOmitsPreset"], true);
    assert_eq!(first["decisionAction"], "restore-opening-patch-token");
    assert_eq!(first["correctedPreset"], "Gold Finch");
    assert_eq!(first["serializationStable"], true);
    assert_eq!(first["reparseEqualsCorrected"], true);
    assert_eq!(first["reopenName"], "Gold Finch");
    assert_eq!(first["labelSurvivesTrackRename"], true);

    let second = &fixture["secondGenerationSaveReopen"];
    assert_eq!(second["rawRequestOmitsPreset"], true);
    assert_eq!(second["decisionAction"], "restore-opening-patch-token");
    assert_eq!(second["correctedPreset"], "Gold Finch");
    assert_eq!(second["serializationStable"], true);
    assert_eq!(second["identityPreservedAcrossTwoGenerations"], true);

    let selection = &fixture["intentionalPresetSelectionReplacement"];
    assert_eq!(selection["rawRequestPreset"], "Wobble 1/8T");
    assert_eq!(selection["decisionAction"], "keep-request-token");
    assert_eq!(selection["correctedEqualsRawRequest"], true);
    assert_eq!(selection["reopenName"], "Wobble 1/8T");
    assert_eq!(selection["selectionIntentionallyReplacesIdentity"], true);

    let custom = &fixture["customPatchAndTrackRenameBoundary"];
    assert_eq!(custom["trackName"], "Gold Finch");
    assert_eq!(custom["decisionAction"], "no-preset-token");
    assert_eq!(custom["correctedHasPresetToken"], false);
    assert_eq!(custom["trackRenameDidNotPersistFactoryIdentity"], true);

    let label = &fixture["customLabelMetadata"];
    assert_eq!(label["decisionAction"], "restore-opening-patch-token");
    assert_eq!(label["customLabelPreservedExactly"], true);
    assert_eq!(
        fixture["integrationExpectedData"]["doNotUse"],
        "track title, browser query, factory lookup by track title, or audio state"
    );
}

#[test]
fn request_preset_token_decision_is_track_name_independent() {
    use crate::{RequestPresetTokenDecision, decide_request_preset_token};
    assert_eq!(
        decide_request_preset_token(Some("Gold Finch"), Some("Wobble 1/8T")),
        RequestPresetTokenDecision::KeepRequestToken("Wobble 1/8T".into())
    );
    assert_eq!(
        decide_request_preset_token(Some("Gold Finch"), None),
        RequestPresetTokenDecision::RestoreOpeningPatchToken("Gold Finch".into())
    );
    assert_eq!(
        decide_request_preset_token(Some(""), None).token(),
        Some("")
    );
    assert_eq!(
        decide_request_preset_token(None, None),
        RequestPresetTokenDecision::NoPresetToken
    );
}

#[test]
fn fw35_fixture_preserves_canonical_step_conversion() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw35-canonical-step-conversion.json"
    ))
    .expect("valid FW35 fixture");
    assert_eq!(fixture["schema"], 1);
    for key in ["env1AttackCurve", "osc1Pos"] {
        let row = &fixture[key];
        assert_eq!(row["helperEqualsCanonicalStep"], true);
        assert_eq!(row["automationEqualsHelperStep"], true);
        assert_eq!(row["publicPrecision"]["directInputPreservedExactly"], true);
        assert_eq!(row["legacyStudioF32Mirror"]["equalsCanonicalStep"], false);
    }
    let env = &fixture["env1AttackCurve"];
    assert_eq!(env["canonicalStepWire"], 0.51);
    assert_eq!(env["helperWire"], 0.51);
    assert_eq!(
        env["legacyStudioF32Mirror"]["wireAfterApply"],
        0.5099999904632568
    );
    assert!(
        (env["legacyStudioF32Mirror"]["absDifferenceFromCanonical"]
            .as_f64()
            .unwrap()
            - 9.536743172944284e-9)
            .abs()
            < 1e-15
    );
    let osc = &fixture["osc1Pos"];
    assert_eq!(osc["canonicalStepWire"], 0.01);
    assert_eq!(osc["helperWire"], 0.01);
    assert_eq!(
        osc["legacyStudioF32Mirror"]["wireAfterApply"],
        0.009999999776482582
    );
    assert_eq!(
        fixture["integrationExpectedData"]["publicPrecision"],
        "do not round direct continuous input to 1% or 0.1% step grid"
    );
}

#[test]
fn fw36_fixture_preserves_step_conversion_edges() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw36-step-conversion-edges.json"))
            .expect("valid FW36 fixture");
    assert_eq!(fixture["schema"], 1);
    for key in ["env1AttackCurve", "osc1Pos"] {
        let cases = &fixture[key];
        assert_eq!(
            cases["reverseNeutral"]["reverseRestoredInitialExactly"],
            true
        );
        assert_eq!(cases["fineReverse"]["reverseRestoredInitialExactly"], true);
        assert_eq!(
            cases["arbitraryPrecisionNoGridSnap"]["reverseRestoredInitialExactly"],
            true
        );

        let upper = &cases["upperEndStop"]["steps"];
        assert_eq!(upper[0]["canonicalWire"], 1.0);
        assert_eq!(upper[0]["clamp"], "Upper");
        assert_eq!(upper[1]["canonicalWire"], 1.0);
        assert_eq!(upper[2]["canonicalWire"], 0.99);
        assert_eq!(upper[2]["legacyEqualsCanonical"], false);

        let lower = &cases["lowerEndStop"]["steps"];
        assert_eq!(lower[0]["canonicalWire"], 0.0);
        assert_eq!(lower[0]["clamp"], "Lower");
        assert_eq!(lower[1]["canonicalWire"], 0.0);
        assert_eq!(lower[2]["canonicalWire"], 0.01);
        assert_eq!(lower[2]["legacyEqualsCanonical"], false);

        for case in [
            "reverseNeutral",
            "upperEndStop",
            "lowerEndStop",
            "fineReverse",
            "arbitraryPrecisionNoGridSnap",
        ] {
            for row in cases[case]["steps"].as_array().unwrap() {
                assert_eq!(row["automationEquivalentToCanonicalStep"], true);
            }
        }
    }
    let osc_reverse = &fixture["osc1Pos"]["reverseNeutral"]["steps"];
    assert_eq!(osc_reverse[0]["canonicalWire"], 0.01);
    assert_eq!(osc_reverse[0]["legacyStudioF32Wire"], 0.009999999776482582);
    assert_eq!(osc_reverse[1]["canonicalWire"], 0.0);
    assert_eq!(osc_reverse[1]["legacyEqualsCanonical"], true);
}

#[test]
fn continuous_step_conversion_validates_and_preserves_precision() {
    use crate::{ContinuousStepClamp, continuous_step_conversion};
    let conversion = continuous_step_conversion(0.5, 0.01, 1.0).unwrap();
    assert_eq!(conversion.canonical_position, 0.51);
    assert_eq!(conversion.clamp, ContinuousStepClamp::None);
    assert!(conversion.f32_writeback_abs_error > 0.0);
    assert_eq!(
        continuous_step_conversion(0.995, 0.01, 1.0)
            .unwrap()
            .canonical_position,
        1.0
    );
    assert_eq!(
        continuous_step_conversion(0.995, 0.01, 1.0).unwrap().clamp,
        ContinuousStepClamp::Upper
    );
    assert_eq!(
        continuous_step_conversion(0.005, 0.01, -1.0)
            .unwrap()
            .canonical_position,
        0.0
    );
    assert!(continuous_step_conversion(f64::NAN, 0.01, 1.0).is_err());
    assert!(continuous_step_conversion(0.5, 0.0, 1.0).is_err());
    assert!(continuous_step_conversion(0.5, 0.01, f64::INFINITY).is_err());
}

#[test]
fn fw37_fixture_preserves_sync_preview_disclosure() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw37-sync-preview-disclosure.json"
    ))
    .expect("valid FW37 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["actualStudioPreview"]["semantics"],
        "StaticTableCycle"
    );
    assert_eq!(
        fixture["actualStudioPreview"]["descriptionDisclosesStatic"],
        false
    );
    assert_eq!(
        fixture["actualStudioPreview"]["descriptionDisclosesTimeVarying"],
        false
    );
    let corrected = &fixture["correctedDisclosureReference"];
    assert_eq!(
        corrected["staticTableCycle"]["visualLabel"],
        "Static table cycle · morph position only"
    );
    assert_eq!(
        corrected["timeVaryingHistory"]["visualLabel"],
        "Time-varying oscillator history · seeded voice render"
    );
    assert!(
        corrected["staticTableCycle"]["omits"]
            .as_str()
            .unwrap()
            .contains("warp/sync phase scaling")
    );
    let why = &fixture["whySyncNeedsDisclosure"];
    assert_eq!(why["syncAmountHalfVsStaticPreview"]["bitEqualCount"], 0);
    assert_eq!(
        why["syncAmountHalfVsStaticPreview"]["firstDifferentIndex"],
        0
    );
    assert!(
        (why["syncAmountHalfVsStaticPreview"]["maxAbsError"]
            .as_f64()
            .unwrap()
            - 1.9855128526687622)
            .abs()
            < 1e-12
    );
    assert_eq!(why["syncAmountZeroVsUnwarped"]["bitEqualCount"], 2048);
    assert_eq!(why["unwarpedVsStaticPreview"]["bitEqualCount"], 2026);
    assert_eq!(
        fixture["integrationExpectedData"]["mustNotClaim"],
        "current Frames preview is not time-varying oscillator history"
    );
}

#[test]
fn fw38_fixture_preserves_sync_preview_invalidation_keys() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw38-sync-preview-invalidation-keys.json"
    ))
    .expect("valid FW38 fixture");
    assert_eq!(fixture["schema"], 1);
    let static_evidence = &fixture["staticKeyEvidence"];
    assert_eq!(static_evidence["basicEqualsRepeatedConstruction"], true);
    assert_eq!(static_evidence["basicEqualsFeltTooth"], false);
    assert_eq!(static_evidence["positionIncluded"], false);
    assert_eq!(static_evidence["retriggerIncluded"], false);
    assert_eq!(static_evidence["visibilityIncluded"], false);
    assert_eq!(static_evidence["counts"], static_evidence["expected"]);

    let time = &fixture["timeVaryingKeyEvidence"];
    assert_eq!(time["sameInputRepeatedConstructionEqual"], true);
    assert_eq!(time["sameSeedRetriggerStable"], true);
    assert_eq!(time["altSeedEqualsBase"], false);
    assert_eq!(time["randomZeroAltSeedEqualsRandomZeroBase"], true);
    assert_eq!(time["randomZeroKeySeedFieldsZeroed"], true);
    assert_eq!(time["tinyWarpAmountChangeEqualsBase"], false);
    assert_eq!(time["posChangeEqualsBase"], false);
    assert_eq!(time["syncAaEqualsSync"], false);
    assert_eq!(time["visibilityIncluded"], false);
    assert_eq!(time["timeCursorIncluded"], false);
    assert_eq!(time["retriggerCountIncluded"], false);
    assert_eq!(time["counts"], time["expected"]);
    assert_eq!(fixture["validationErrors"].as_array().unwrap().len(), 6);
}

#[test]
fn oscillator_preview_invalidation_keys_are_deterministic_and_zero_canonical() {
    use crate::{
        TimeVaryingOscillatorPreviewInputs, static_oscillator_preview_key,
        time_varying_oscillator_preview_key,
    };
    assert_eq!(
        static_oscillator_preview_key("Basic"),
        static_oscillator_preview_key("Basic")
    );
    let input = TimeVaryingOscillatorPreviewInputs {
        pos: -0.0,
        warp_amount: 0.5,
        random: 0.0,
        detune_cents: 0.0,
        curve: 1.0,
        spread: 0.0,
        blend: 0.5,
        unison: 1,
        note_tick: 960,
        key: 60,
        cycles_per_sample: 1.0 / 2048.0,
    };
    let key = time_varying_oscillator_preview_key("Basic", "sync", input).unwrap();
    assert_eq!(key.pos_bits, 0.0f32.to_bits());
    assert_eq!(key.note_tick, 0);
    assert_eq!(key.key, 0);
    let random_input = TimeVaryingOscillatorPreviewInputs {
        random: 0.5,
        ..input
    };
    let random_key = time_varying_oscillator_preview_key("Basic", "sync", random_input).unwrap();
    assert_eq!(random_key.note_tick, 960);
    assert_eq!(random_key.key, 60);
    assert!(
        time_varying_oscillator_preview_key(
            "Basic",
            "sync",
            TimeVaryingOscillatorPreviewInputs {
                unison: 17,
                ..input
            }
        )
        .is_err()
    );
}

#[test]
fn fw39_fixture_preserves_rune_retrigger_capability_comparison() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw39-rune-retrigger-capability.json"
    ))
    .expect("valid FW39 fixture");
    assert_eq!(fixture["schema"], 1);
    let canonical = &fixture["canonicalCapabilityOracle"];
    assert_eq!(canonical["initial"], "restart");
    assert_eq!(canonical["typeLegato"], "legato");
    assert_eq!(canonical["transactionDuring"], "legato");
    assert_eq!(canonical["transactionCancelValue"], "restart");
    assert_eq!(canonical["transactionCancelRestoresOpeningPatch"], true);
    let comparison = &fixture["runeSourceComparison"];
    assert_eq!(comparison["choiceLaneUsesCanonicalScalarStep"], true);
    assert_eq!(comparison["keyboardStepArms"], true);
    assert_eq!(comparison["pointerChevronHitZones"], true);
    assert_eq!(comparison["wheelStepPath"], true);
    assert_eq!(comparison["accesskitOrHostStepPath"], true);
    assert_eq!(comparison["sessionCancelEvidence"], true);
    assert_eq!(comparison["deleteResetArmInChoiceLane"], false);
    assert_eq!(comparison["textOrEnterEntryArmInChoiceLane"], false);
    assert_eq!(comparison["setValueArmInChoiceLane"], false);
    assert_eq!(
        fixture["fw32ClaimDisposition"]["retiredForRune"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        fixture["minimalFailingInputsForRemainingRuneGaps"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn fw40_fixture_preserves_rune_unison_capability_comparison() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw40-rune-unison-capability.json"))
            .expect("valid FW40 fixture");
    assert_eq!(fixture["schema"], 1);
    let canonical = &fixture["canonicalCapabilityOracle"];
    assert_eq!(canonical["initial"], 1);
    assert_eq!(canonical["typeFive"], 5);
    assert_eq!(canonical["transactionDuring"], 5);
    assert_eq!(canonical["transactionCommitValue"], 5);
    assert_eq!(canonical["transactionCancelValue"], 1);
    assert_eq!(canonical["transactionCancelRestoresOpeningPatch"], true);
    let comparison = &fixture["runeSourceComparison"];
    for key in [
        "unisonInCanonicalOscillatorOrder",
        "scalarStepUsesCanonicalStepGesture",
        "deleteResetArm",
        "enterAndTextExactEntryArms",
        "exactEntryParsesCanonicalDescriptor",
        "wheelStepPath",
        "accesskitOrHostStepAndSetValue",
        "scalarTransactionDrag",
        "unisonRenderTestPresent",
    ] {
        assert_eq!(comparison[key], true, "{key}");
    }
    assert_eq!(
        fixture["fw32ClaimDisposition"]["remainingRuneGap"],
        "none identified by this comparison for osc1.unison scalar transaction capability"
    );
    let bounds = &fixture["exactRenderBoundsEvidence"];
    assert_eq!(bounds["compactProbe"]["exactStackHeightPx"], 52.0);
    assert_eq!(
        bounds["captionBothLayouts"],
        "5 lanes · vertical ±100 ct · horizontal stereo spread"
    );
}

#[test]
fn fw41_fixture_preserves_high_dpi_readout_unmeasured_boundary() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw41-high-dpi-narrow-readout-fit.json"
    ))
    .expect("valid FW41 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["canonicalPhysicalReadoutInventory"]["summary"]["descriptorCount"],
        394
    );
    assert_eq!(
        fixture["canonicalPhysicalReadoutInventory"]["summary"]["maxUnicodeScalars"],
        14
    );
    assert_eq!(fixture["explicitUnmeasuredStatus"]["status"], "UNMEASURED");
    assert_eq!(fixture["studioComparison"]["physicalUnitReadoutPath"], true);
    assert_eq!(
        fixture["studioComparison"]["highDpiTestCoversReadoutFit"],
        false
    );
    assert_eq!(fixture["runeComparison"]["canonicalReadoutPath"], true);
    assert_eq!(
        fixture["runeComparison"]["narrowInspectorCoversDeepScalarReadoutTextFit"],
        false
    );
    assert_eq!(
        fixture["minimalMeasurementInputsForConsumers"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn fw42_fixture_preserves_keyboard_reset_compare_cancel_evidence() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw42-keyboard-reset-compare-cancel.json"
    ))
    .expect("valid FW42 fixture");
    assert_eq!(fixture["schema"], 1);
    let reset = &fixture["canonicalOracle"]["resetAndDraftCancel"];
    assert_eq!(reset["steppedOsc1Pos"], 0.51);
    assert_eq!(reset["resetChanged"], true);
    assert_eq!(reset["resetValue"], 0.0);
    assert_eq!(reset["cancelRestoresOpeningPatch"], true);
    assert_eq!(reset["cancelRequestAbsent"], true);
    let compare = &fixture["canonicalOracle"]["draftCompareVectorReport"];
    assert_eq!(compare["clean_compare_rejected"], true);
    assert_eq!(compare["compare_entered"], true);
    assert_eq!(compare["patch_unchanged_by_compare"], true);
    assert_eq!(compare["restore_exits_without_patch_mutation"], true);
    assert_eq!(compare["edit_during_compare_exits"], true);
    assert_eq!(compare["cross_target_rejected"], true);
    assert_eq!(compare["first_changed_key"], "filter1.cutoff");
    let rune = &fixture["runeComparison"];
    for key in [
        "dockRingDeleteReset",
        "dockRingEnterPress",
        "compareUsesDockButton",
        "compareRestoreUsesDockButton",
        "cancelUsesDockButton",
        "keyboardCancelRuntimeAssertion",
        "tabRingIncludesApplyAndCancel",
        "scalarDeleteRuntimeAssertion",
    ] {
        assert_eq!(rune[key], true, "{key}");
    }
    assert_eq!(
        rune["explicitKeyboardCompareActivationRuntimeAssertion"],
        false
    );
    assert_eq!(fixture["studioComparison"]["compareSurfacePresent"], false);
    assert_eq!(
        fixture["explicitUnmeasuredStatus"]["status"],
        "PARTIALLY UNMEASURED"
    );
}

#[test]
fn compact_time_format_preserves_budget_exact_accessibility_and_fallback() {
    use crate::compact_time_format;
    let attack = compact_time_format(0.01025).unwrap();
    assert_eq!(attack.compact_text, "10.2 ms");
    assert_eq!(attack.accessible_text, "10.25 ms");
    assert_eq!(attack.compact_unit, "ms");
    assert!(!attack.fallback_used);
    assert!(attack.compact_text.chars().count() <= 8);

    let boundary = compact_time_format(0.99994).unwrap();
    assert_eq!(boundary.compact_text, "999.9 ms");
    assert_eq!(boundary.accessible_text, "999.94 ms");
    let seconds = compact_time_format(1.2345).unwrap();
    assert_eq!(seconds.compact_text, "1.23 s");
    assert_eq!(seconds.accessible_text, "1.2345 s");
    let fallback = compact_time_format(150.).unwrap();
    assert_eq!(fallback.compact_text, "150 s");
    assert_eq!(fallback.accessible_text, "150 s");
    assert!(fallback.fallback_used);
    assert!(compact_time_format(-0.001).is_err());
    assert!(compact_time_format(f64::NAN).is_err());
}

#[test]
fn compact_frequency_format_preserves_budget_exact_accessibility_and_fallback() {
    use crate::compact_frequency_format;
    let low = compact_frequency_format(112.47).unwrap();
    assert_eq!(low.compact_text, "112.47 Hz");
    assert_eq!(low.accessible_text, "112.47 Hz");
    let crossover = compact_frequency_format(1000.).unwrap();
    assert_eq!(crossover.compact_text, "1.000 kHz");
    assert_eq!(crossover.accessible_text, "1 kHz");
    let high = compact_frequency_format(20_000.).unwrap();
    assert_eq!(high.compact_text, "20.00 kHz");
    assert_eq!(high.accessible_text, "20 kHz");
    assert!(!high.fallback_used);
    let fallback = compact_frequency_format(21_000.).unwrap();
    assert_eq!(fallback.compact_text, "21000 Hz");
    assert_eq!(fallback.accessible_text, "21000 Hz");
    assert!(fallback.fallback_used);
    assert!(compact_frequency_format(-1.).is_err());
}

#[test]
fn bipolar_ratio_format_is_signed_exact_and_never_clamps_fallback() {
    use crate::{BipolarPolarity, bipolar_ratio_format};
    let positive = bipolar_ratio_format(0.32).unwrap();
    assert_eq!(positive.compact_text, "+32.0%");
    assert_eq!(positive.ratio_text, "+0.320 ratio");
    assert_eq!(positive.accessible_text, "+0.32 ratio (+32%)");
    assert_eq!(positive.polarity, BipolarPolarity::Positive);
    let negative = bipolar_ratio_format(-0.325).unwrap();
    assert_eq!(negative.compact_text, "-32.5%");
    assert_eq!(negative.polarity, BipolarPolarity::Negative);
    let zero = bipolar_ratio_format(0.).unwrap();
    assert_eq!(zero.compact_text, "0.0%");
    assert_eq!(zero.polarity, BipolarPolarity::Zero);
    let fallback = bipolar_ratio_format(1.25).unwrap();
    assert_eq!(fallback.accessible_text, "+1.25 ratio (+125%)");
    assert!(fallback.fallback_used);
    assert!(bipolar_ratio_format(f64::NAN).is_err());
}

#[test]
fn fw43_fixture_preserves_compact_time_helper_contract() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw43-compact-physical-time.json"))
            .expect("valid FW43 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["helperApi"],
        "rizz_forge_visual_model::compact_time_format(seconds) -> CompactPhysicalText"
    );
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/controls.rs"
    );
    assert!(
        fixture["runeCallSite"]["lineAtLocalRuneSource"]
            .as_u64()
            .unwrap()
            > 0
    );
    let rows = fixture["descriptorRows"].as_array().unwrap();
    assert_eq!(rows.len(), 9);
    assert!(
        rows.iter()
            .all(|row| row["format"]["budget"]["maxUnicodeScalars"] == 8)
    );
    let direct = fixture["directRows"].as_array().unwrap();
    assert!(
        direct
            .iter()
            .any(|row| row["format"]["fallbackUsed"] == true)
    );
    assert_eq!(fixture["invalidRows"].as_array().unwrap().len(), 3);
}

#[test]
fn fw44_fixture_preserves_frequency_and_ratio_helper_contracts() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw44-compact-frequency-bipolar-ratio.json"
    ))
    .expect("valid FW44 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSites"]["frequency"]["path"],
        "experimental/rune/src/studio/forge/controls.rs"
    );
    assert_eq!(
        fixture["runeCallSites"]["bipolarRatio"]["path"],
        "experimental/rune/src/studio/forge/matrix.rs"
    );
    let frequency = fixture["frequencyDirectRows"].as_array().unwrap();
    assert!(
        frequency
            .iter()
            .any(|row| row["format"]["compactText"] == "20.00 kHz")
    );
    assert!(
        frequency
            .iter()
            .any(|row| row["format"]["fallbackUsed"] == true)
    );
    let ratios = fixture["ratioRows"].as_array().unwrap();
    assert!(
        ratios
            .iter()
            .any(|row| row["format"]["compactText"] == "+32.0%")
    );
    assert!(
        ratios
            .iter()
            .any(|row| row["format"]["fallbackUsed"] == true)
    );
    assert_eq!(fixture["ratioDescriptor"]["unit"], "r");
}

#[test]
fn modulation_depth_endpoints_convert_linear_log_zero_and_clamping() {
    use crate::{
        ControlTaper, ModulationRouteDepthState, modulation_depth_endpoints,
        modulation_route_depth_state,
    };
    let linear = modulation_depth_endpoints(ControlTaper::Linear, 0.0, 1.0, 0.5, 0.25).unwrap();
    assert_eq!(linear.base_physical, 0.5);
    assert_eq!(linear.positive_depth_endpoint.physical, 0.75);
    assert_eq!(linear.positive_depth_endpoint.delta_physical, 0.25);
    assert_eq!(linear.negative_depth_endpoint.physical, 0.25);
    assert!(!linear.zero_depth);

    let log = modulation_depth_endpoints(ControlTaper::Log, 20.0, 20_000.0, 0.8, 0.25).unwrap();
    assert_eq!(log.positive_depth_endpoint.raw_normalized, 1.05);
    assert!(log.positive_depth_endpoint.endpoint_clamped);
    assert_eq!(log.positive_depth_endpoint.physical, 20_000.0);
    assert!(log.negative_depth_endpoint.delta_physical < 0.0);
    assert!(
        log.positive_depth_endpoint.delta_physical > -log.negative_depth_endpoint.delta_physical
    );

    let zero = modulation_depth_endpoints(ControlTaper::Linear, 0.0, 1.0, 0.5, 0.0).unwrap();
    assert!(zero.zero_depth);
    assert_eq!(zero.positive_depth_endpoint.physical, zero.base_physical);
    assert_eq!(
        modulation_route_depth_state(true, Some(0.0)).unwrap(),
        ModulationRouteDepthState::ZeroDepthRoute
    );
    assert_eq!(
        modulation_route_depth_state(false, None).unwrap(),
        ModulationRouteDepthState::DisabledNoRoute
    );
    assert!(modulation_depth_endpoints(ControlTaper::Linear, 0.0, 1.0, 0.5, 1.1).is_err());
    assert!(modulation_depth_endpoints(ControlTaper::Log, 0.0, 1.0, 0.5, 0.1).is_err());
    assert!(modulation_depth_endpoints(ControlTaper::Choice(&["a"]), 0.0, 1.0, 0.5, 0.1).is_err());
}

#[test]
fn clamped_modulation_span_converts_ordered_static_hull() {
    use crate::{ControlTaper, clamped_modulation_span};
    let span = clamped_modulation_span(ControlTaper::Log, 20.0, 20_000.0, 0.35, 0.8, 1.0).unwrap();
    assert_eq!(span.high_physical, 20_000.0);
    assert!(span.low_physical > 20.0);
    assert!(span.downward_physical_span > 0.0);
    assert!(span.upward_physical_span > 0.0);
    assert!(span.at_normalized_maximum);
    assert!(!span.zero_width);

    let zero = clamped_modulation_span(ControlTaper::Linear, 0.0, 1.0, 0.5, 0.5, 0.5).unwrap();
    assert!(zero.zero_width);
    assert_eq!(zero.physical_width, 0.0);
    assert!(clamped_modulation_span(ControlTaper::Linear, 0.0, 1.0, 0.6, 0.5, 0.7).is_err());
    assert!(clamped_modulation_span(ControlTaper::Linear, 0.0, 1.0, -0.1, 0.5, 0.7).is_err());
}

#[test]
fn fw45_fixture_preserves_modulation_depth_descriptor_unit_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw45-modulation-depth-descriptor-units.json"
    ))
    .expect("valid FW45 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/matrix.rs"
    );
    assert_eq!(fixture["absentRouteState"], "DisabledNoRoute");
    assert_eq!(fixture["zeroAndDisabledDistinct"], true);
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|row| row["destinationUnit"] == "Hz"
        && row["positiveFullDepthCoefficientEndpoint"]["endpointClamped"] == true));
    assert!(rows.iter().any(|row| row["routeState"] == "ZeroDepthRoute"));
    assert!(rows.iter().all(|row| row["staticNotLive"] == true));
}

#[test]
fn fw46_fixture_preserves_clamped_span_descriptor_unit_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw46-clamped-modulation-span-units.json"
    ))
    .expect("valid FW46 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/controls.rs"
    );
    assert_eq!(fixture["filter1Cutoff"]["physicalSpan"]["high"], 20000.0);
    assert_eq!(fixture["filter1Cutoff"]["atNormalizedMaximum"], true);
    assert_eq!(fixture["osc1PosZeroDepthRoute"]["zeroWidth"], true);
    assert_eq!(
        fixture["osc1PosZeroDepthRoute"]["zeroWidthRouteIsNotDisabled"],
        true
    );
    assert_eq!(
        fixture["filter2CutoffNoRoutes"]["state"],
        "disabled-no-routes"
    );
}

#[test]
fn tempo_time_label_preserves_free_time_and_division_truth() {
    use crate::{TempoDivisionDuration, tempo_time_label};
    let divisions = [
        TempoDivisionDuration {
            label: "1/2",
            seconds: 1.0,
        },
        TempoDivisionDuration {
            label: "1/4",
            seconds: 0.5,
        },
        TempoDivisionDuration {
            label: "1/16D",
            seconds: 0.1875,
        },
    ];
    let exact = tempo_time_label(0.5, 120.0, &divisions, 0.0).unwrap();
    assert_eq!(exact.compact_text, "1/4");
    assert_eq!(exact.exact_division_label.as_deref(), Some("1/4"));
    assert_eq!(exact.free_compact_text, "500.0 ms");
    assert!(exact.accessible_text.contains("exactly 1/4"));

    let nearest = tempo_time_label(0.2, 120.0, &divisions, 0.0).unwrap();
    assert_eq!(nearest.compact_text, "200.0 ms");
    assert_eq!(nearest.exact_division_label, None);
    assert_eq!(nearest.nearest_division_label, "1/16D");
    assert!(nearest.nearest_error_seconds > 0.0);
    assert!(nearest.accessible_text.contains("nearest 1/16D"));
    assert!(nearest.accessible_text.contains("+0.0125"));

    let tolerance = tempo_time_label(1.0 + 1e-13, 120.0, &divisions, 1e-12).unwrap();
    assert_eq!(tolerance.compact_text, "1/2");
    assert!(tolerance.accessible_text.contains("matches 1/2"));
    assert!(tempo_time_label(-0.1, 120.0, &divisions, 0.0).is_err());
    assert!(tempo_time_label(0.5, 19.0, &divisions, 0.0).is_err());
    assert!(tempo_time_label(0.5, 120.0, &[], 0.0).is_err());
}

#[test]
fn fw47_fixture_preserves_tempo_free_time_label_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw47-env-tempo-free-time-labels.json"
    ))
    .expect("valid FW47 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/adsr.rs"
    );
    let rows = fixture["rowsAt120Bpm"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["tempoLabel"]["compactText"], "1/4");
    assert_eq!(rows[0]["tempoLabel"]["exactDivisionLabel"], "1/4");
    assert_eq!(rows[1]["tempoLabel"]["compactText"], "200.0 ms");
    assert_eq!(
        rows[1]["tempoLabel"]["exactDivisionLabel"],
        serde_json::Value::Null
    );
    assert!(rows.iter().all(|row| {
        row["tempoLabel"]["freeAccessibleText"]
            .as_str()
            .unwrap()
            .contains("ms")
            || row["tempoLabel"]["freeAccessibleText"]
                .as_str()
                .unwrap()
                .contains('s')
    }));
    assert_eq!(fixture["rowsAt140Bpm"].as_array().unwrap().len(), 3);
}

#[test]
fn fw48_fixture_preserves_existing_retrigger_mode_cue() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw48-retrigger-mode-cue.json"))
            .expect("valid FW48 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["existingImplementation"]["canonicalPath"],
        "crates/rizz-vm/src/forge/envelope.rs"
    );
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/adsr.rs"
    );
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert!(
        rows.iter()
            .all(|row| row["modeDrivenByActualPatchWire"] == true)
    );
    assert!(rows.iter().any(|row| {
        row["retriggerText"]
            .as_str()
            .unwrap()
            .contains("continue attack progress")
    }));
    assert!(rows.iter().any(|row| {
        row["retriggerText"]
            .as_str()
            .unwrap()
            .contains("snap to zero")
    }));
}

#[test]
fn unison_spread_summary_preserves_pitch_stereo_distinction_and_edge_states() {
    use crate::unison_spread_summary;
    let summary = unison_spread_summary(
        &[-25.0, -2.777777910232544, 0.0, 2.777777910232544, 25.0],
        &[-1.0, -0.5, 0.0, 0.5, 1.0],
    )
    .unwrap();
    assert_eq!(summary.lane_count, 5);
    assert_eq!(summary.detune_span_cents, 50.0);
    assert!(summary.symmetric_detune);
    assert_eq!(summary.compact_text, "5 lanes · ±25.00 ct · ±100%");
    assert!(summary.accessible_text.contains("-25.00 ct to +25.00 ct"));
    assert!(summary.accessible_text.contains("not live modulation"));

    let zero = unison_spread_summary(&[0.0, 0.0], &[-1.0, 1.0]).unwrap();
    assert!(zero.all_centered_pitch);
    assert_eq!(zero.compact_text, "2 lanes · 0.00 ct · ±100%");
    let single = unison_spread_summary(&[0.0], &[0.0]).unwrap();
    assert_eq!(single.compact_text, "1 lane · 0.00 ct · centre");
    assert!(unison_spread_summary(&[], &[]).is_err());
    assert!(unison_spread_summary(&[101.0], &[0.0]).is_err());
    assert!(unison_spread_summary(&[0.0], &[1.1]).is_err());
}

#[test]
fn warp_phase_explanation_reports_sync_scale_without_animated_wave_claim() {
    use crate::warp_phase_explanation;
    let sync = warp_phase_explanation("sync", 0.5).unwrap();
    assert_eq!(sync.sync_phase_scale, Some(4.5));
    assert_eq!(sync.compact_text, "sync ×4.50 phase · static table preview");
    assert!(sync.accessible_text.contains("time-varying self-warp"));
    assert!(
        sync.accessible_text
            .contains("not external hard-sync input")
    );
    assert!(sync.accessible_text.contains("not an animated waveform"));
    let zero = warp_phase_explanation("sync", 0.0).unwrap();
    assert!(zero.amount_zero_identity);
    assert_eq!(zero.compact_text, "sync ×1.00 phase · amount zero identity");
    let aa = warp_phase_explanation("sync-aa", 0.25).unwrap();
    assert_eq!(aa.sync_phase_scale, Some(2.75));
    assert!(aa.anti_aliased_variant);
    assert!(warp_phase_explanation("hard-sync", 0.5).is_err());
    assert!(warp_phase_explanation("sync", 1.1).is_err());
}

#[test]
fn fw49_fixture_preserves_unison_spread_cents_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw49-unison-spread-cents-summary.json"
    ))
    .expect("valid FW49 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/osection.rs"
    );
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0]["summary"]["compactText"],
        "7 lanes · ±25.00 ct · ±100%"
    );
    assert_eq!(rows[0]["summary"]["detuneSpanCents"], 50.0);
    assert_eq!(rows[1]["summary"]["allCenteredPitch"], true);
    assert_eq!(
        rows[2]["summary"]["compactText"],
        "1 lane · 0.00 ct · centre"
    );
}

#[test]
fn fw50_fixture_preserves_phase_sync_explanatory_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw50-phase-sync-explanatory-readout.json"
    ))
    .expect("valid FW50 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/osection.rs"
    );
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["explanation"]["syncPhaseScale"], 4.5);
    assert_eq!(rows[1]["explanation"]["amountZeroIdentity"], true);
    assert!(
        rows.iter()
            .all(|row| row["doesNotInventAnimatedWave"] == true)
    );
    assert!(
        fixture["invalidExamples"]["unknownMode"]
            .as_str()
            .unwrap()
            .contains("Unknown Forge warp mode")
    );
}

#[test]
fn preset_display_name_provenance_distinguishes_factory_alias_user_and_fallback() {
    use crate::{PresetDisplayNameSource, PresetNameProvenance, preset_display_name_provenance};
    let factories = ["Gold Finch", "Wobble 1/8T"];
    let factory =
        preset_display_name_provenance("Gold Finch", Some("Gold Finch"), None, &factories).unwrap();
    assert_eq!(factory.provenance, PresetNameProvenance::FactoryAlias);
    assert_eq!(factory.source, PresetDisplayNameSource::PatchPresetToken);
    assert!(factory.accessible_text.contains("not proof"));

    let selected = preset_display_name_provenance(
        "Gold Finch",
        Some("Gold Finch"),
        Some("Gold Finch"),
        &factories,
    )
    .unwrap();
    assert_eq!(
        selected.source,
        PresetDisplayNameSource::SelectedLibraryPreset
    );

    let user =
        preset_display_name_provenance("User bank name", Some("User bank name"), None, &factories)
            .unwrap();
    assert_eq!(user.provenance, PresetNameProvenance::UserDisplayName);
    let case =
        preset_display_name_provenance("gold finch", Some("gold finch"), None, &factories).unwrap();
    assert_eq!(
        case.provenance,
        PresetNameProvenance::UserDisplayNameFactoryCaseVariant
    );
    assert_eq!(
        case.case_insensitive_factory_match.as_deref(),
        Some("Gold Finch")
    );
    let fallback = preset_display_name_provenance("Custom patch", None, None, &factories).unwrap();
    assert_eq!(fallback.provenance, PresetNameProvenance::FallbackNoName);
    assert_eq!(
        fallback.source,
        PresetDisplayNameSource::FallbackCustomPatch
    );
    let mismatched =
        preset_display_name_provenance("Host clip label", Some("User bank name"), None, &factories)
            .unwrap();
    assert_eq!(
        mismatched.source,
        PresetDisplayNameSource::HostProvidedDisplayName
    );
    assert!(mismatched.display_differs_from_patch_token);
    assert!(preset_display_name_provenance("", None, None, &factories).is_err());
    assert!(preset_display_name_provenance("bad\nname", None, None, &factories).is_err());
}

#[test]
fn patch_comparison_summary_exposes_context_counts_rows_and_omission() {
    use crate::{
        PatchComparisonChangedParameter, PatchComparisonContext, patch_comparison_summary,
    };
    let rows = vec![
        PatchComparisonChangedParameter {
            key: "filter1.cutoff".into(),
            before: "3.098 kHz".into(),
            after: "799.89 Hz".into(),
        },
        PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0.860".into(),
            after: "0.500".into(),
        },
    ];
    let summary = patch_comparison_summary(
        PatchComparisonContext::PresetSelection,
        5,
        1,
        0,
        true,
        &rows,
    )
    .unwrap();
    assert_eq!(summary.omitted_scalar_change_count, 3);
    assert!(
        summary
            .compact_text
            .contains("preset identity, 5 scalars and 1 route changed")
    );
    assert!(summary.accessible_text.contains("filter1.cutoff"));
    assert!(
        summary
            .accessible_text
            .contains("3 additional scalar changes")
    );

    let undo =
        patch_comparison_summary(PatchComparisonContext::UndoRedo, 1, 0, 0, false, &rows[..1])
            .unwrap();
    assert!(undo.compact_text.starts_with("undo comparison"));
    let representation =
        patch_comparison_summary(PatchComparisonContext::LoadedDraft, 0, 0, 0, false, &[]).unwrap();
    assert!(representation.representation_only);
    assert!(
        patch_comparison_summary(PatchComparisonContext::UndoRedo, 0, 0, 0, false, &rows[..1])
            .is_err()
    );
    assert!(
        patch_comparison_summary(
            PatchComparisonContext::LoadedDraft,
            1,
            0,
            0,
            false,
            &[PatchComparisonChangedParameter {
                key: "x".into(),
                before: "".into(),
                after: "1".into(),
            }]
        )
        .is_err()
    );
}

#[test]
fn fw51_fixture_preserves_display_name_provenance_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw51-preset-display-name-provenance.json"
    ))
    .expect("valid FW51 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/playable.rs"
    );
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 7);
    assert_eq!(rows[0]["provenance"], "FactoryAlias");
    assert_eq!(rows[1]["displayName"], "Gold Finch");
    assert_eq!(rows[2]["source"], "SelectedLibraryPreset");
    assert_eq!(rows[3]["provenance"], "UserDisplayName");
    assert_eq!(rows[4]["provenance"], "UserDisplayNameFactoryCaseVariant");
    assert_eq!(rows[5]["provenance"], "FallbackNoName");
    assert_eq!(rows[6]["displayDiffersFromPatchToken"], true);
}

#[test]
fn fw52_fixture_preserves_patch_comparison_summary_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw52-patch-comparison-summary.json"
    ))
    .expect("valid FW52 fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/editor.rs"
    );
    let rows = fixture["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["case"], "preset-selection");
    assert_eq!(rows[0]["scalarChangeCount"], 6);
    assert_eq!(rows[0]["routeChangeCount"], 1);
    assert_eq!(rows[0]["presetIdentityChanged"], true);
    assert!(
        rows[0]["accessibleText"]
            .as_str()
            .unwrap()
            .contains("filter1.cutoff changed from 3.098 kHz")
    );
    assert_eq!(rows[1]["case"], "undo-redo-snapshots");
    assert_eq!(rows[1]["scalarChangeCount"], 1);
    assert_eq!(
        fixture["representationOnlyExample"]["representationOnly"],
        true
    );
}

#[test]
fn enum_and_automation_lock_fallbacks_are_explicit_without_inventing_policy() {
    use crate::{automation_lock_explanation, enum_choice_label_fallback};
    let choices = ["restart", "legato", "reset-to-zero"];
    let known = enum_choice_label_fallback("ENV1 retrigger", "legato", &choices).unwrap();
    assert!(known.canonical);
    assert_eq!(known.compact_text, "legato");
    let unknown = enum_choice_label_fallback("ENV1 retrigger", "glide", &choices).unwrap();
    assert!(!unknown.canonical);
    assert_eq!(unknown.compact_text, "unknown choice: glide");
    assert!(
        unknown
            .accessible_text
            .contains("no nearest canonical label is invented")
    );
    assert!(enum_choice_label_fallback("ENV1 retrigger", "bad\nvalue", &choices).is_err());

    let unlocked = automation_lock_explanation("filter1 cutoff", false, None).unwrap();
    assert_eq!(unlocked.compact_text, "filter1 cutoff editable");
    let reason =
        automation_lock_explanation("filter1 cutoff", true, Some("lane automation is playing"))
            .unwrap();
    assert!(!reason.fallback_reason_used);
    assert!(reason.compact_text.contains("lane automation is playing"));
    let fallback = automation_lock_explanation("filter1 cutoff", true, None).unwrap();
    assert!(fallback.fallback_reason_used);
    assert!(
        fallback
            .accessible_text
            .contains("did not supply a more specific")
    );
    assert!(automation_lock_explanation("filter1 cutoff", false, Some("bad")).is_err());
}

#[test]
fn fw_fallback_fixture_preserves_enum_automation_lock_contract() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../fixtures/fw-fallback-enum-automation-lock.json"
    ))
    .expect("valid FW fallback fixture");
    assert_eq!(fixture["schema"], 1);
    assert_eq!(
        fixture["runeCallSite"]["path"],
        "experimental/rune/src/studio/forge/controls.rs"
    );
    assert_eq!(fixture["enumRows"][1]["canonical"], false);
    assert!(
        fixture["enumRows"][1]["accessibleText"]
            .as_str()
            .unwrap()
            .contains("unknown stored choice")
    );
    assert_eq!(fixture["automationRows"][0]["state"], "Unlocked");
    assert_eq!(fixture["automationRows"][2]["fallbackReasonUsed"], true);
}

#[test]
fn comparison_grouping_uses_exact_sections_and_navigation_is_deterministic() {
    use crate::{
        ComparisonSectionOrder, PatchComparisonChangedParameter,
        group_changed_parameters_by_section, navigate_changed_control,
    };
    let sections = [
        ComparisonSectionOrder {
            section_id: "oscillator1",
            visual_title: "Osc 1",
            accessibility_caption: "Oscillator 1",
            ordered_keys: &["osc1.table", "osc1.pos"],
        },
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff", "filter1.resonance"],
        },
    ];
    let changes = vec![
        PatchComparisonChangedParameter {
            key: "filter1.cutoff".into(),
            before: "3.098 kHz".into(),
            after: "799.89 Hz".into(),
        },
        PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0.860".into(),
            after: "0.500".into(),
        },
    ];
    let grouping = group_changed_parameters_by_section(&sections, &changes).unwrap();
    assert_eq!(grouping.change_count, 2);
    assert_eq!(grouping.flattened_keys, ["osc1.pos", "filter1.cutoff"]);
    assert_eq!(grouping.sections[0].section_id, "oscillator1");
    assert_eq!(grouping.sections[1].changes[0].key, "filter1.cutoff");

    let first = navigate_changed_control(&grouping, None, 1)
        .unwrap()
        .unwrap();
    assert_eq!(first.key, "osc1.pos");
    assert_eq!(first.section_id, "oscillator1");
    let next = navigate_changed_control(&grouping, Some("osc1.pos"), 1)
        .unwrap()
        .unwrap();
    assert_eq!(next.key, "filter1.cutoff");
    assert!(!next.wrapped);
    let wrapped = navigate_changed_control(&grouping, Some("filter1.cutoff"), 1)
        .unwrap()
        .unwrap();
    assert_eq!(wrapped.key, "osc1.pos");
    assert!(wrapped.wrapped);
    let previous = navigate_changed_control(&grouping, Some("osc1.pos"), -1)
        .unwrap()
        .unwrap();
    assert_eq!(previous.key, "filter1.cutoff");
    assert!(previous.wrapped);
    let missing = navigate_changed_control(&grouping, Some("osc2.pos"), -1)
        .unwrap()
        .unwrap();
    assert_eq!(missing.key, "filter1.cutoff");

    let unknown = vec![PatchComparisonChangedParameter {
        key: "osc2.pos".into(),
        before: "0".into(),
        after: "1".into(),
    }];
    assert!(group_changed_parameters_by_section(&sections, &unknown).is_err());
    let duplicate = vec![changes[0].clone(), changes[0].clone()];
    assert!(group_changed_parameters_by_section(&sections, &duplicate).is_err());
}

#[test]
fn comparison_pair_readouts_share_units_and_preserve_tiny_or_enumerated_precision() {
    use crate::{
        ComparisonReadoutUnit, continuous_comparison_readout, enumerated_comparison_readout,
    };
    let frequency = continuous_comparison_readout(
        "filter1.cutoff",
        3098.0,
        799.89,
        ComparisonReadoutUnit::FrequencyHz,
    )
    .unwrap();
    assert_eq!(frequency.shared_unit.as_deref(), Some("kHz"));
    assert!(frequency.compact_text.contains("→"));
    assert!(frequency.compact_within_budget);
    assert!(
        frequency
            .accessible_text
            .contains("exact change -2298.11 Hz")
    );

    let tiny =
        continuous_comparison_readout("osc1.pos", 0.5, 0.500001, ComparisonReadoutUnit::Custom(""))
            .unwrap();
    assert!(tiny.tiny_delta_preserved);
    assert!(tiny.decimals_used > 3);
    assert_ne!(
        tiny.compact_text.split('→').next(),
        tiny.compact_text.split('→').nth(1)
    );
    assert!(tiny.accessible_text.contains("+0.000001"));

    let time =
        continuous_comparison_readout("env1.decay", 0.2, 2.0, ComparisonReadoutUnit::TimeSeconds)
            .unwrap();
    assert_eq!(time.shared_unit.as_deref(), Some("s"));
    assert!(time.compact_within_budget);

    let enumerated = enumerated_comparison_readout("osc1.table", "Clay Whistle", "Basic").unwrap();
    assert_eq!(enumerated.compact_text, "Clay Whistle → Basic");
    assert!(
        enumerated
            .accessible_text
            .contains("exact choice Clay Whistle")
    );
    assert!(
        continuous_comparison_readout("x", f64::NAN, 1.0, ComparisonReadoutUnit::Custom(""))
            .is_err()
    );
    assert!(enumerated_comparison_readout("x", "", "Basic").is_err());
}

#[test]
fn comparison_selection_retains_parameter_id_across_zero_diff() {
    use crate::{
        ComparisonSectionOrder, PatchComparisonChangedParameter, comparison_selection_state,
        group_changed_parameters_by_section,
    };
    let sections = [ComparisonSectionOrder {
        section_id: "filter1",
        visual_title: "Filter 1",
        accessibility_caption: "Filter 1",
        ordered_keys: &["filter1.cutoff"],
    }];
    let changes = vec![PatchComparisonChangedParameter {
        key: "filter1.cutoff".into(),
        before: "3.098 kHz".into(),
        after: "799.89 Hz".into(),
    }];
    let nonempty = group_changed_parameters_by_section(&sections, &changes).unwrap();
    let active = comparison_selection_state("filter1.cutoff", &nonempty).unwrap();
    assert!(active.present_in_current_diff);
    assert_eq!(active.flattened_change_index, Some(0));

    let empty = group_changed_parameters_by_section(&sections, &[]).unwrap();
    let latent = comparison_selection_state("filter1.cutoff", &empty).unwrap();
    assert!(!latent.present_in_current_diff);
    assert!(latent.current_diff_empty);
    assert!(latent.retained_latent_selection);
    assert_eq!(latent.selected_key, "filter1.cutoff");
    assert!(
        latent
            .accessible_text
            .contains("reduced the difference count to zero")
    );

    let reappeared = comparison_selection_state("filter1.cutoff", &nonempty).unwrap();
    assert_eq!(reappeared.selected_key, latent.selected_key);
    assert!(comparison_selection_state("", &nonempty).is_err());
}

#[test]
fn modulation_route_comparison_distinguishes_connection_mute_depth_and_polarity() {
    use crate::{ComparisonModulationRoute, compare_modulation_route};
    let before = ComparisonModulationRoute {
        slot: 1,
        source: "lfo1".into(),
        via: None,
        destination: "filter1.cutoff".into(),
        depth: 0.25,
        depth_overridden: false,
    };
    let polarity = ComparisonModulationRoute {
        depth: -0.25,
        ..before.clone()
    };
    let polarity_row = compare_modulation_route(Some(&before), Some(&polarity)).unwrap();
    assert!(polarity_row.polarity_changed);
    assert!(polarity_row.depth_changed);
    assert!(!polarity_row.connection_changed);
    assert!(polarity_row.compact_text.contains("polarity changed"));

    let zero = ComparisonModulationRoute {
        depth: 0.0,
        ..before.clone()
    };
    let muted = compare_modulation_route(Some(&before), Some(&zero)).unwrap();
    assert!(muted.mute_state_changed);
    assert!(!muted.polarity_changed);
    assert!(muted.compact_text.contains("effective mute entered"));

    let connection = ComparisonModulationRoute {
        destination: "osc1.pos".into(),
        ..before.clone()
    };
    let connection_row = compare_modulation_route(Some(&before), Some(&connection)).unwrap();
    assert!(connection_row.connection_changed);
    assert!(!connection_row.depth_changed);

    let removed = compare_modulation_route(Some(&before), None).unwrap();
    assert!(removed.before_present);
    assert!(!removed.after_present);
    assert!(removed.connection_changed);
    assert!(removed.compact_text.contains("connection removed"));
    assert!(!removed.mute_state_changed);
    assert!(compare_modulation_route(None, None).is_err());
}

#[test]
fn oscillator_filter_activity_uses_real_enable_rules_honestly() {
    let active_pos =
        oscillator_control_activity("osc1.pos", 0.45, ExternalLevelModulation::Absent).unwrap();
    assert_eq!(active_pos.activity, ActivePathActivity::Active);
    assert!(!active_pos.enable_control);

    let inactive_pos =
        oscillator_control_activity("osc2.pos", 0.0, ExternalLevelModulation::Absent).unwrap();
    assert_eq!(inactive_pos.activity, ActivePathActivity::Inactive);
    assert!(inactive_pos.accessible_text.contains("level is zero"));

    let unknown_pos =
        oscillator_control_activity("osc2.pos", 0.0, ExternalLevelModulation::Present).unwrap();
    assert_eq!(unknown_pos.activity, ActivePathActivity::Unknown);
    assert!(unknown_pos.reason.contains("reactivate"));

    let enable_level =
        oscillator_control_activity("osc2.level", 0.0, ExternalLevelModulation::Absent).unwrap();
    assert_eq!(enable_level.activity, ActivePathActivity::Active);
    assert!(enable_level.enable_control);

    let invalid_level =
        oscillator_control_activity("osc1.pos", 1.1, ExternalLevelModulation::Absent).unwrap();
    assert_eq!(invalid_level.activity, ActivePathActivity::Unknown);

    let inactive_cutoff = filter_control_activity("filter2.cutoff", "off").unwrap();
    assert_eq!(inactive_cutoff.activity, ActivePathActivity::Inactive);
    let active_cutoff = filter_control_activity("filter1.cutoff", "low").unwrap();
    assert_eq!(active_cutoff.activity, ActivePathActivity::Active);
    let enable_mode = filter_control_activity("filter2.mode", "off").unwrap();
    assert_eq!(enable_mode.activity, ActivePathActivity::Active);
    assert!(enable_mode.enable_control);
    let unknown_mode = filter_control_activity("filter1.resonance", "surprise").unwrap();
    assert_eq!(unknown_mode.activity, ActivePathActivity::Unknown);

    assert!(oscillator_control_activity("osc3.pos", 0.5, ExternalLevelModulation::Absent).is_err());
    assert!(filter_control_activity("filter1.weight", "low").is_err());
}

#[test]
fn comparison_activity_annotation_preserves_change_and_honest_badge() {
    let change = PatchComparisonChangedParameter {
        key: "osc2.pos".into(),
        before: "0.25".into(),
        after: "0.75".into(),
    };
    let activity =
        oscillator_control_activity("osc2.pos", 0.0, ExternalLevelModulation::Unknown).unwrap();
    let annotated = annotate_comparison_change_activity(&change, &activity).unwrap();
    assert_eq!(annotated.before, "0.25");
    assert_eq!(annotated.after, "0.75");
    assert_eq!(annotated.activity, ActivePathActivity::Unknown);
    assert!(annotated.compact_text.contains("unknown activity"));
    assert!(annotated.accessible_text.contains("before 0.25"));

    let mismatched =
        oscillator_control_activity("osc1.pos", 0.5, ExternalLevelModulation::Absent).unwrap();
    assert!(annotate_comparison_change_activity(&change, &mismatched).is_err());
}

#[test]
fn user_preset_load_missing_metadata_has_no_false_factory_association() {
    let factories = ["Gold Finch", "Wobble 1/8T"];

    let missing = user_preset_load_provenance(None, None, None, &factories).unwrap();
    assert_eq!(
        missing.kind,
        UserPresetLoadProvenanceKind::UserMissingMetadata
    );
    assert_eq!(missing.display_name, "Unnamed user preset");
    assert!(!missing.factory_provenance);
    assert_eq!(
        missing.factory_association,
        UserPresetFactoryAssociation::None
    );
    assert!(missing.accessible_text.contains("missing"));

    let exact_token =
        user_preset_load_provenance(None, Some("Gold Finch"), None, &factories).unwrap();
    assert_eq!(
        exact_token.kind,
        UserPresetLoadProvenanceKind::UserEmbeddedFactoryToken
    );
    assert_eq!(
        exact_token.factory_association,
        UserPresetFactoryAssociation::ExactFactoryTokenOnly
    );
    assert!(!exact_token.factory_provenance);
    assert!(
        exact_token
            .accessible_text
            .contains("not evidence of factory-library origin")
    );

    let case_variant =
        user_preset_load_provenance(Some("gold finch"), None, None, &factories).unwrap();
    assert_eq!(
        case_variant.kind,
        UserPresetLoadProvenanceKind::UserLibraryNamed
    );
    assert_eq!(
        case_variant.factory_association,
        UserPresetFactoryAssociation::CaseVariantOnly
    );
    assert!(!case_variant.factory_provenance);

    let custom =
        user_preset_load_provenance(None, Some("Bedroom Whistle"), None, &factories).unwrap();
    assert_eq!(
        custom.kind,
        UserPresetLoadProvenanceKind::UserEmbeddedCustomToken
    );
    assert_eq!(
        custom.factory_association,
        UserPresetFactoryAssociation::None
    );

    let host_only =
        user_preset_load_provenance(None, None, Some("Recovered performance"), &factories).unwrap();
    assert_eq!(
        host_only.kind,
        UserPresetLoadProvenanceKind::UserHostDisplayOnly
    );

    assert!(user_preset_load_provenance(Some(""), None, None, &factories).is_err());
    assert!(
        user_preset_load_provenance(None, Some("Gold Finch"), None, &["", "Gold Finch"]).is_err()
    );
}

#[test]
fn end_to_end_comparison_projection_is_stable_bounded_and_joinable() {
    let orders = [
        ComparisonSectionOrder {
            section_id: "oscillator1",
            visual_title: "Oscillator 1",
            accessibility_caption: "Oscillator 1",
            ordered_keys: &["osc1.pos", "osc1.level"],
        },
        ComparisonSectionOrder {
            section_id: "filter1",
            visual_title: "Filter 1",
            accessibility_caption: "Filter 1",
            ordered_keys: &["filter1.cutoff"],
        },
    ];
    let changes = [
        PatchComparisonChangedParameter {
            key: "filter1.cutoff".into(),
            before: "100 Hz".into(),
            after: "200 Hz".into(),
        },
        PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0.2".into(),
            after: "0.3".into(),
        },
        PatchComparisonChangedParameter {
            key: "osc1.level".into(),
            before: "0.4".into(),
            after: "0.5".into(),
        },
    ];
    let activities = [
        oscillator_control_activity("osc1.pos", 0.5, ExternalLevelModulation::Absent).unwrap(),
        oscillator_control_activity("osc1.level", 0.5, ExternalLevelModulation::Absent).unwrap(),
        filter_control_activity("filter1.cutoff", "low").unwrap(),
    ];
    let routes = [
        compare_modulation_route(
            None,
            Some(&ComparisonModulationRoute {
                slot: 2,
                source: "env1".into(),
                via: None,
                destination: "osc1.pos".into(),
                depth: 0.2,
                depth_overridden: false,
            }),
        )
        .unwrap(),
        compare_modulation_route(
            Some(&ComparisonModulationRoute {
                slot: 1,
                source: "lfo1".into(),
                via: None,
                destination: "filter1.cutoff".into(),
                depth: 0.1,
                depth_overridden: false,
            }),
            None,
        )
        .unwrap(),
    ];
    let provenance = user_preset_load_provenance(None, None, None, &["Gold Finch"]).unwrap();
    let projection = build_comparison_projection(ComparisonProjectionInput {
        changes: &changes,
        section_orders: &orders,
        activities: &activities,
        routes: &routes,
        provenance: Some(&provenance),
        selected_key: Some("filter1.cutoff"),
        max_rows: 2,
    })
    .unwrap();
    assert_eq!(
        projection
            .rows
            .iter()
            .map(|row| row.key.as_str())
            .collect::<Vec<_>>(),
        ["osc1.pos", "osc1.level"]
    );
    assert_eq!(projection.total_change_count, 3);
    assert_eq!(projection.emitted_row_count, 2);
    assert_eq!(projection.omitted_row_count, 1);
    assert_eq!(
        projection
            .routes
            .iter()
            .map(|row| row.slot)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(projection.bounded_output);
    assert_eq!(projection.join_site.function, "compare_surface");
    assert_eq!(projection.rows[0].readout_key, "forge-compare-row-osc1.pos");
    assert!(
        projection
            .selected
            .as_ref()
            .unwrap()
            .present_in_current_diff
    );

    let unbounded = vec![
        PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0".into(),
            after: "1".into()
        };
        COMPARISON_PROJECTION_MAX_ROWS + 1
    ];
    assert!(
        build_comparison_projection(ComparisonProjectionInput {
            changes: &unbounded,
            section_orders: &orders,
            activities: &[],
            routes: &[],
            provenance: None,
            selected_key: None,
            max_rows: 1
        })
        .is_err()
    );

    let mut long = changes.clone();
    long[0].before = "x".repeat(COMPARISON_PROJECTION_MAX_TEXT_SCALARS + 1);
    assert!(
        build_comparison_projection(ComparisonProjectionInput {
            changes: &long,
            section_orders: &orders,
            activities: &activities,
            routes: &routes,
            provenance: Some(&provenance),
            selected_key: None,
            max_rows: 2
        })
        .is_err()
    );
}

#[test]
fn factory_draft_comparison_adapter_returns_ordered_bounded_true_changes() {
    use rizz_core::{DeviceId, TrackId};
    use rizz_vm::forge::{Draft, Preset};
    let target = rizz_vm::forge::Target {
        track: TrackId::from_u128(63),
        slot: DeviceId::from_u128(630),
        revision: 1,
    };
    let factory =
        Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").unwrap()).unwrap();
    let mut draft = Draft::new(target, factory.patch.clone()).unwrap();
    draft.set_plain("filter1.cutoff", 8000.0).unwrap();
    draft.set_plain("osc1.pos", 0.72).unwrap();
    draft
        .set_route_field(
            1,
            rizz_vm::forge::modulation::RouteField::Destination,
            Some("osc1.pos"),
        )
        .unwrap();

    let comparison =
        compare_factory_patch_to_draft("Gold Finch", &draft, FACTORY_DRAFT_COMPARISON_MAX_ROWS)
            .unwrap();
    assert!(comparison.bounded_output);
    assert!(comparison.draft_modified);
    assert_eq!(comparison.scalar_change_count, 2);
    assert_eq!(comparison.route_change_count, 1);
    assert_eq!(comparison.total_change_count, 3);
    assert_eq!(comparison.rows[0].key, "filter1.cutoff");
    assert_eq!(comparison.rows[1].key, "osc1.pos");
    assert_eq!(comparison.rows[2].key, "matrix.1");
    assert!(comparison.rows[1].original_value.contains("0.86"));
    assert!(comparison.rows[0].draft_value.contains("8"));
    assert!(comparison.rows[2].original_value.contains("filter1.cutoff"));
    assert!(comparison.rows[2].draft_value.contains("osc1.pos"));
    assert!(
        comparison
            .rows
            .iter()
            .all(|row| row.stable_order < comparison.total_change_count)
    );

    let capped = compare_factory_patch_to_draft("Gold Finch", &draft, 2).unwrap();
    assert_eq!(capped.emitted_row_count, 2);
    assert_eq!(capped.omitted_row_count, 1);
    assert_eq!(capped.rows.len(), 2);

    assert!(matches!(
        compare_factory_patch_to_draft("Missing Factory", &draft, 8),
        Err(FactoryDraftComparisonError::UnknownFactory(_))
    ));
    assert!(matches!(
        compare_factory_patch_to_draft("Wobble 1/8T", &draft, 8),
        Err(FactoryDraftComparisonError::FactoryReferenceMismatch(_))
    ));
    assert!(matches!(
        compare_factory_patch_to_draft("Gold Finch", &draft, 0),
        Err(FactoryDraftComparisonError::InvalidRowCap(_))
    ));
}

#[test]
fn changed_control_reveal_targets_authoritative_sound_and_matrix_controls() {
    let orders = [
        ComparisonSectionOrder {
            section_id: "oscillator1",
            visual_title: "Oscillator 1",
            accessibility_caption: "Oscillator 1",
            ordered_keys: &["osc1.pos"],
        },
        ComparisonSectionOrder {
            section_id: "matrix",
            visual_title: "Matrix",
            accessibility_caption: "Modulation matrix",
            ordered_keys: &["matrix.1", "matrix.1.depth"],
        },
    ];
    let changes = [
        PatchComparisonChangedParameter {
            key: "matrix.1".into(),
            before: "a".into(),
            after: "b".into(),
        },
        PatchComparisonChangedParameter {
            key: "osc1.pos".into(),
            before: "0.8".into(),
            after: "0.7".into(),
        },
        PatchComparisonChangedParameter {
            key: "matrix.1.depth".into(),
            before: "+6%".into(),
            after: "+8%".into(),
        },
    ];
    let grouping = group_changed_parameters_by_section(&orders, &changes).unwrap();

    let first = project_changed_control_reveal(&grouping, None, 1)
        .unwrap()
        .unwrap();
    assert_eq!(first.navigation.key, "osc1.pos");
    assert_eq!(first.page, ForgeEditorPage::Sound);
    assert_eq!(first.page_key, "forge-tab-Sound");
    assert_eq!(first.focus_key, "forge-deep-osc1.pos");
    assert_eq!(first.matrix_slot, None);
    assert!(first.baseline_selection_usable);

    let matrix_row = project_changed_control_reveal(&grouping, Some("osc1.pos"), 1)
        .unwrap()
        .unwrap();
    assert_eq!(matrix_row.navigation.key, "matrix.1");
    assert_eq!(matrix_row.page, ForgeEditorPage::Matrix);
    assert_eq!(matrix_row.page_key, "forge-tab-Matrix");
    assert_eq!(matrix_row.focus_key, "forge-matrix-1-dest");
    assert_eq!(matrix_row.scroll_key, "forge-matrix-row-1");
    assert_eq!(
        matrix_row.matrix_row_key.as_deref(),
        Some("forge-matrix-row-1")
    );

    let depth = project_changed_control_reveal(&grouping, Some("matrix.1"), 1)
        .unwrap()
        .unwrap();
    assert_eq!(depth.navigation.key, "matrix.1.depth");
    assert_eq!(depth.focus_key, "forge-matrix-1-depth");
    assert_eq!(depth.scroll_key, "forge-matrix-row-1");

    assert!(
        project_changed_control_reveal(&grouping, Some("missing"), 1)
            .unwrap()
            .is_some()
    );
    let empty = ComparisonChangeGrouping {
        sections: vec![],
        flattened_keys: vec![],
        change_count: 0,
    };
    assert!(
        project_changed_control_reveal(&empty, None, 1)
            .unwrap()
            .is_none()
    );
}

#[test]
fn keyboard_ab_audition_is_reversible_and_cancels_deterministically() {
    let mut audition = ForgeAbAudition::new();
    assert_eq!(
        audition.active_identity(),
        ForgeAuditionSoundIdentity::CurrentDraft
    );

    let started = audition
        .press(ForgeAuditionBaseline::AppliedReference, "KeyA")
        .unwrap();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].generation, 1);
    assert_eq!(
        started[0].active_identity,
        ForgeAuditionSoundIdentity::AppliedReference
    );
    assert!(started[0].accessible_text.contains("applied reference"));
    assert!(started[0].accessible_text.contains("current draft"));

    let released = audition.release("KeyA").unwrap().unwrap();
    assert_eq!(released.generation, 1);
    assert_eq!(
        released.active_identity,
        ForgeAuditionSoundIdentity::CurrentDraft
    );
    assert_eq!(
        released.cancel_reason,
        Some(ForgeAuditionCancelReason::KeyRelease)
    );
    assert!(released.returned_to_current_draft);
    assert!(audition.release("KeyA").unwrap().is_none());

    let saved = audition
        .press(ForgeAuditionBaseline::SavedPreset, "KeyB")
        .unwrap();
    assert_eq!(
        saved[0].active_identity,
        ForgeAuditionSoundIdentity::SavedPreset
    );
    let blurred = audition.blur().unwrap();
    assert_eq!(blurred.cancel_reason, Some(ForgeAuditionCancelReason::Blur));
    assert_eq!(
        blurred.active_identity,
        ForgeAuditionSoundIdentity::CurrentDraft
    );
    assert!(audition.blur().is_none());

    let saved_again = audition
        .press(ForgeAuditionBaseline::SavedPreset, "KeyB")
        .unwrap();
    assert_eq!(saved_again[0].generation, 3);
    let replacement = audition
        .press(ForgeAuditionBaseline::AppliedReference, "KeyA")
        .unwrap();
    assert_eq!(replacement.len(), 2);
    assert_eq!(
        replacement[0].cancel_reason,
        Some(ForgeAuditionCancelReason::ReplacedByNewAudition)
    );
    assert_eq!(
        replacement[0].canceled_baseline,
        Some(ForgeAuditionBaseline::SavedPreset)
    );
    assert_eq!(
        replacement[1].started_baseline,
        Some(ForgeAuditionBaseline::AppliedReference)
    );
    assert_eq!(
        audition.active_identity(),
        ForgeAuditionSoundIdentity::AppliedReference
    );

    let draft_replaced = audition.draft_replaced().unwrap();
    assert_eq!(
        draft_replaced.cancel_reason,
        Some(ForgeAuditionCancelReason::DraftReplaced)
    );
    assert_eq!(
        audition.active_identity(),
        ForgeAuditionSoundIdentity::CurrentDraft
    );
    assert!(audition.release("KeyA").unwrap().is_none());
    assert!(
        audition
            .press(ForgeAuditionBaseline::SavedPreset, "")
            .is_err()
    );

    let applied = audition
        .press(ForgeAuditionBaseline::AppliedReference, "KeyA")
        .unwrap();
    assert_ne!(
        applied[0].active_identity,
        ForgeAuditionSoundIdentity::SavedPreset
    );
    let preset_replaced = audition.saved_preset_replaced().unwrap();
    assert_eq!(
        preset_replaced.cancel_reason,
        Some(ForgeAuditionCancelReason::SavedPresetReplaced)
    );
}

#[test]
fn per_control_restore_is_descriptor_valid_atomic_and_voice_aware() {
    let target = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(69),
        slot: rizz_core::DeviceId::from_u128(690),
        revision: 1,
    };
    let factory =
        rizz_vm::forge::Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").unwrap())
            .unwrap();
    let mut draft = rizz_vm::forge::Draft::new(target, factory.patch).unwrap();
    draft.set_plain("filter1.cutoff", 8000.).unwrap();
    draft.set_plain("osc1.pos", 0.72).unwrap();
    let rev = draft.edit_revision();
    let restored = restore_original_control(&mut draft, "filter1.cutoff").unwrap();
    assert!(restored.changed);
    assert_eq!(restored.edit_revision_before, rev);
    assert_eq!(restored.edit_revision_after, rev + 1);
    assert!((draft.plain("filter1.cutoff").unwrap() - 3097.63330078125).abs() < 0.01);
    assert!((draft.plain("osc1.pos").unwrap() - 0.72).abs() < 0.001);
    assert!(restored.original_value_matches);
    assert!(
        !restored.representation_residue,
        "explicit original wire value restores exactly"
    );

    draft.set_plain("osc2.pos", 0.75).unwrap();
    let sparse = restore_original_control(&mut draft, "osc2.pos").unwrap();
    assert!(sparse.changed);
    assert!(sparse.original_value_matches);
    assert!(
        sparse.representation_residue,
        "omitted original key cannot be removed through public Draft"
    );

    let rev = draft.edit_revision();
    let again = restore_original_control(&mut draft, "filter1.cutoff").unwrap();
    assert!(!again.changed);
    assert_eq!(again.edit_revision_after, rev);
    assert_eq!(draft.edit_revision(), rev);

    assert!(matches!(
        restore_original_control(&mut draft, "unknown.control"),
        Err(ControlRestoreError::UnknownControl(_))
    ));

    let explanation = explain_control_restore_lock(&draft, "filter1.cutoff", true, true).unwrap();
    assert!(explanation.can_restore);
    assert!(!explanation.automation_lock_supported);
    assert!(
        explanation
            .accessible_text
            .contains("Unlock the track to edit mixer automation")
    );
    assert!(
        explanation
            .accessible_text
            .contains("no canonical per-control Forge automation lock")
    );
}

#[test]
fn inactive_voice_lane_restore_fails_without_mutation_and_explains_rune_contract() {
    let target = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(70),
        slot: rizz_core::DeviceId::from_u128(700),
        revision: 1,
    };
    let factory =
        rizz_vm::forge::Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").unwrap())
            .unwrap();
    let mut draft = rizz_vm::forge::Draft::new(target, factory.patch).unwrap();
    draft.set("mode", serde_json::json!("mono")).unwrap();
    draft.set_plain("glide.time", 0.).unwrap();
    let key = if draft.value("glide.trigger").is_some() {
        "glide.trigger"
    } else {
        "glide.type"
    };
    let before = draft.value(key).unwrap();
    let rev = draft.edit_revision();
    let result = restore_original_control(&mut draft, key);
    assert!(
        matches!(result, Err(ControlRestoreError::InactiveVoiceLane(_))),
        "{result:?}"
    );
    assert_eq!(draft.value(key).unwrap(), before);
    assert_eq!(draft.edit_revision(), rev);

    let explanation = explain_control_restore_lock(&draft, key, true, false).unwrap();
    assert!(!explanation.can_restore);
    assert!(explanation.voice_lane);
    assert!(!explanation.voice_lane_active);
    assert!(
        explanation
            .accessible_text
            .contains("keyboard-reachable for inspection")
    );
    assert!(
        explanation
            .accessible_text
            .contains("does not mutate latent patch state")
    );
}

#[test]
fn hosted_scalar_identity_matches_canonical_rotary_keys_and_values() {
    let cutoff = hosted_scalar_identity("filter1.cutoff").unwrap();
    assert_eq!(cutoff.vst3_param_id, 0x4647_0001);
    assert_eq!(cutoff.studio_control_key, "forge-deep-filter1.cutoff");
    assert_eq!(cutoff.param_block_key, "forge.filter1.cutoff");
    let osc1 = hosted_scalar_identity("osc1.pos").unwrap();
    assert_eq!(osc1.rotary_host_index, 2);
    assert_eq!(osc1.vst3_param_id, 0x4647_0003);
    let level = hosted_scalar_identity("osc1.level").unwrap();
    assert_eq!(level.rotary_host_index, 4);
    assert_eq!(level.vst3_param_id, 0x4647_0005);
    assert_eq!(
        rizz_vm::forge::control::ROTARY_HOST_BACKED_KEYS[cutoff.rotary_host_index],
        "filter1.cutoff"
    );
    assert!(hosted_scalar_identity("matrix.1.depth").is_err());

    let target = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(71),
        slot: rizz_core::DeviceId::from_u128(710),
        revision: 1,
    };
    let factory =
        rizz_vm::forge::Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").unwrap())
            .unwrap();
    let mut draft = rizz_vm::forge::Draft::new(target, factory.patch).unwrap();
    draft.set_plain("filter1.cutoff", 8000.).unwrap();
    draft.set_plain("osc1.pos", 0.72).unwrap();
    draft.set_plain("osc1.level", 0.80).unwrap();
    let cutoff_value = hosted_scalar_value_identity(&draft, "filter1.cutoff").unwrap();
    assert!((cutoff_value.physical - 8000.).abs() < 0.01);
    assert!(cutoff_value.readout.contains("kHz"));
    let pos_value = hosted_scalar_value_identity(&draft, "osc1.pos").unwrap();
    assert!((pos_value.normalized - 0.72).abs() < 1e-9);
    assert!((pos_value.physical - 0.72).abs() < 1e-9);
    let level_value = hosted_scalar_value_identity(&draft, "osc1.level").unwrap();
    assert!((level_value.normalized - 0.8).abs() < 1e-9);
    assert!((level_value.physical - 0.8).abs() < 1e-9);
}

#[test]
fn ambiguous_user_names_use_stable_source_identity_not_display_or_revision() {
    let left = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(6301),
        slot: rizz_core::DeviceId::from_u128(6401),
        revision: 1,
    };
    let right = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(6302),
        slot: rizz_core::DeviceId::from_u128(6402),
        revision: 1,
    };
    let comparison = compare_ambiguous_user_names_by_source("My Bass", &left, &right).unwrap();
    assert!(comparison.display_names_ambiguous);
    assert!(comparison.stable_sources_distinct);
    assert_ne!(
        comparison.left_source_identity,
        comparison.right_source_identity
    );
    assert!(
        comparison
            .accessible_text
            .contains("Display name alone is not identity")
    );

    let newer_revision = rizz_vm::forge::Target {
        revision: 9,
        ..left
    };
    assert_eq!(
        forge_stable_source_identity(&left),
        forge_stable_source_identity(&newer_revision)
    );
    let same = compare_ambiguous_user_names_by_source("My Bass", &left, &newer_revision).unwrap();
    assert!(!same.stable_sources_distinct);
    assert!(compare_ambiguous_user_names_by_source("", &left, &right).is_err());
}

#[test]
fn unavailable_factory_reference_leaves_live_draft_untouched() {
    let target = rizz_vm::forge::Target {
        track: rizz_core::TrackId::from_u128(6303),
        slot: rizz_core::DeviceId::from_u128(6403),
        revision: 1,
    };
    let factory =
        rizz_vm::forge::Preset::from_factory(rizz_dsp::forge::presets::find("Gold Finch").unwrap())
            .unwrap();
    let mut draft = rizz_vm::forge::Draft::new(target, factory.patch).unwrap();
    draft.set_plain("filter1.cutoff", 8000.).unwrap();
    let before_patch = draft.patch().clone();
    let before_revision = draft.edit_revision();
    let error = compare_factory_patch_to_draft("Missing Factory", &draft, 64).unwrap_err();
    assert!(matches!(
        error,
        FactoryDraftComparisonError::UnknownFactory(_)
    ));
    assert_eq!(draft.patch(), &before_patch);
    assert_eq!(draft.edit_revision(), before_revision);
    assert!((draft.plain("filter1.cutoff").unwrap() - 8000.).abs() < 0.01);
}

#[test]
fn expressive_patch_data_is_original_valid_and_distinct() {
    let files = [
        include_str!("../expressive-patches/velvet-anchor-bass.patch.json"),
        include_str!("../expressive-patches/glass-velocity-keys.patch.json"),
        include_str!("../expressive-patches/slow-horizon-pad.patch.json"),
    ];
    let names = [
        "Velvet Anchor Bass",
        "Glass Velocity Keys",
        "Slow Horizon Pad",
    ];
    let mut patches = Vec::new();
    for (text, name) in files.iter().zip(names) {
        let patch: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(patch["preset"], name);
        let target = rizz_vm::forge::Target {
            track: rizz_core::TrackId::from_u128(7300),
            slot: rizz_core::DeviceId::from_u128(7400),
            revision: 1,
        };
        let draft = rizz_vm::forge::Draft::new(target, patch.clone()).unwrap();
        assert_eq!(draft.edit_revision(), 0);
        assert!(
            !rizz_dsp::forge::presets::ALL
                .iter()
                .any(|factory| factory.name == name)
        );
        assert!(patch["route"].as_array().unwrap().len() >= 3);
        patches.push(patch);
    }
    assert_ne!(patches[0], patches[1]);
    assert_ne!(patches[0], patches[2]);
    assert_ne!(patches[1], patches[2]);

    let bass_routes = patches[0]["route"].as_array().unwrap();
    assert!(
        bass_routes
            .iter()
            .any(|r| r["source"] == "velocity" && r["dest"] == "filter1.cutoff")
    );
    assert!(
        bass_routes
            .iter()
            .any(|r| r["source"] == "lfo1" && r["dest"] == "filter1.cutoff")
    );
    let keys_routes = patches[1]["route"].as_array().unwrap();
    assert!(
        keys_routes
            .iter()
            .any(|r| r["source"] == "velocity" && r["dest"] == "osc2.level")
    );
    assert!(
        keys_routes
            .iter()
            .any(|r| r["source"] == "key" && r["dest"] == "filter1.cutoff")
    );
    let pad_routes = patches[2]["route"].as_array().unwrap();
    assert!(
        pad_routes
            .iter()
            .any(|r| r["source"] == "lfo1" && r["dest"] == "filter1.cutoff")
    );
    assert!(
        pad_routes
            .iter()
            .any(|r| r["source"] == "lfo2" && r["dest"] == "osc1.pos")
    );
}

#[test]
fn expressive_patch_data_round_trips_into_existing_slot_editor() {
    use rizz_core::{DeviceId, NativeInstrumentSlot, Rgb, Track, TrackId};
    use rizz_vm::forge::browser::{custom_preset_from_draft, custom_preset_name_conflict};
    use rizz_vm::forge::editor::SlotEditor;

    let files = [
        (
            include_str!("../expressive-patches/velvet-anchor-bass.patch.json"),
            "Velvet Anchor Bass",
        ),
        (
            include_str!("../expressive-patches/glass-velocity-keys.patch.json"),
            "Glass Velocity Keys",
        ),
        (
            include_str!("../expressive-patches/slow-horizon-pad.patch.json"),
            "Slow Horizon Pad",
        ),
    ];
    for (index, (text, name)) in files.iter().enumerate() {
        let input: serde_json::Value = serde_json::from_str(text).unwrap();
        let source_target = rizz_vm::forge::Target {
            track: TrackId::from_u128(7500 + index as u128),
            slot: DeviceId::from_u128(7600 + index as u128),
            revision: 1,
        };
        let source_draft = rizz_vm::forge::Draft::new(source_target, input.clone()).unwrap();
        let preset = custom_preset_from_draft(name, &source_draft, &[], &[]).unwrap();
        assert_eq!(preset.name, *name);
        let library = vec![preset.clone()];
        assert!(matches!(
            custom_preset_name_conflict(name, &library),
            Some(rizz_vm::forge::browser::PresetNameConflict::Library { index: 0 })
        ));

        let track_id = TrackId::from_u128(7700 + index as u128);
        let slot_id = DeviceId::from_u128(7800 + index as u128);
        let revision = 90 + index as u64;
        let patch_json = serde_json::to_string(&preset.patch).unwrap();
        let track = Track::new(track_id, "FW75 import", Rgb::new(30, 180, 200))
            .with_native_instrument(Some(NativeInstrumentSlot {
                id: slot_id,
                enabled: true,
                patch_json: patch_json.clone(),
            }));
        let editor = SlotEditor::open(&track, revision).unwrap();
        assert_eq!(editor.draft().patch(), &input);
        assert_eq!(
            serde_json::to_string(editor.draft().patch()).unwrap(),
            patch_json
        );
        assert_eq!(editor.draft().name(), *name);
        assert_eq!(editor.draft().target().track, track_id);
        assert_eq!(editor.draft().target().slot, slot_id);
        assert_eq!(editor.draft().target().revision, revision);
        editor.validate(&track, revision).unwrap();
        assert!(editor.apply_request(&track, revision).unwrap().is_none());
        assert!(
            !rizz_dsp::forge::presets::ALL
                .iter()
                .any(|factory| factory.name == *name)
        );
    }
}

#[test]
fn expressive_patch_real_render_velocity_and_release_are_measurable_and_bounded() {
    use rizz_core::{ConstantTempoMap, TempoBpm};
    use rizz_engine::forge_node::{CompiledNote, ForgeNode};
    use rizz_engine::forge_patch::RecipeBanks;

    const RATE: u32 = 48_000;
    const FRAMES: usize = RATE as usize * 3 / 2;
    fn render(raw: &str, key: u8, velocity: u8, off: usize) -> (Vec<f32>, Vec<f32>) {
        let mut banks = RecipeBanks::default();
        let patch = banks.bind(raw).unwrap();
        let note = CompiledNote {
            start: 0,
            off: off as i64,
            note_tick: 960,
            lane: 0,
            key,
            velocity,
        };
        let map = ConstantTempoMap::new(TempoBpm::new(120.0).unwrap(), RATE).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[note]).unwrap();
        let positions: Vec<i64> = (0..FRAMES as i64).collect();
        let mut left = vec![0.0; FRAMES];
        let mut right = vec![0.0; FRAMES];
        node.render(&positions, &mut left, &mut right);
        (left, right)
    }
    fn rms_at(left: &[f32], right: &[f32], start: f64, end: f64) -> f64 {
        let a = (start * RATE as f64) as usize;
        let b = (end * RATE as f64) as usize;
        let energy = left[a..b]
            .iter()
            .chain(&right[a..b])
            .map(|x| f64::from(x * x))
            .sum::<f64>();
        (energy / ((b - a) * 2) as f64).sqrt()
    }

    let cases = [
        (
            include_str!("../expressive-patches/velvet-anchor-bass.patch.json"),
            36u8,
        ),
        (
            include_str!("../expressive-patches/glass-velocity-keys.patch.json"),
            60u8,
        ),
        (
            include_str!("../expressive-patches/slow-horizon-pad.patch.json"),
            57u8,
        ),
    ];
    for (raw, key) in cases {
        let off = RATE as usize / 2;
        let low = render(raw, key, 32, off);
        let high = render(raw, key, 127, off);
        let reference = render(raw, key, 80, off);
        for (left, right) in [&low, &high, &reference] {
            assert!(left.iter().chain(right).all(|x| x.is_finite()));
            assert!(left.iter().chain(right).all(|x| x.abs() <= 1.0));
        }
        let low_rms = rms_at(&low.0, &low.1, 0.2, 0.45);
        let high_rms = rms_at(&high.0, &high.1, 0.2, 0.45);
        assert!(low_rms > 0.0005);
        assert!(
            high_rms / low_rms > 1.25,
            "velocity RMS ratio {}",
            high_rms / low_rms
        );

        let pre = rms_at(&reference.0, &reference.1, 0.40, 0.48);
        let immediate_tail = rms_at(&reference.0, &reference.1, 0.50, 0.60);
        assert!(pre > 0.001);
        assert!(immediate_tail > 0.00001);
        assert!(immediate_tail / pre < 1.5);
    }
}

#[test]
fn expressive_patch_session_state_and_project_round_trip_restore_exactly() {
    use rizz_core::{
        DeviceId, Document, NativeInstrumentSlot, ProjectId, ProjectMeta, Rgb, Track, TrackId,
    };
    use rizz_engine::forge_live::{
        RecipeStateClass, decode_session_state, encode_session_state, patch_parameters,
    };
    use rizz_persist::{Extensions, ParamCodec, SaveOptions, open_project, save_atomic};
    use rizz_vm::forge::editor::SlotEditor;
    use std::sync::Arc;

    struct Codec {
        patches: Vec<String>,
    }
    impl ParamCodec for Codec {
        fn accepts_forge(&self, _: &Document, _: &Track, slot: &NativeInstrumentSlot) -> bool {
            self.patches.contains(&slot.patch_json)
        }
        fn choices(&self, _: &str, _: &str) -> Option<&'static [&'static str]> {
            None
        }
    }

    let files = [
        include_str!("../expressive-patches/velvet-anchor-bass.patch.json"),
        include_str!("../expressive-patches/glass-velocity-keys.patch.json"),
        include_str!("../expressive-patches/slow-horizon-pad.patch.json"),
    ];
    let mut compact = Vec::new();
    for text in files {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        let patch_json = serde_json::to_string(&value).unwrap();
        let params = patch_parameters(&patch_json);
        let encoded = encode_session_state(&patch_json, params, RecipeStateClass::Exact).unwrap();
        let decoded = decode_session_state(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.patch_json, patch_json);
        assert_eq!(decoded.params, params);
        assert_eq!(decoded.recipe_state, RecipeStateClass::Exact);
        compact.push(patch_json);
    }

    let codec = Codec {
        patches: compact.clone(),
    };
    let tracks = compact
        .iter()
        .enumerate()
        .map(|(index, patch_json)| {
            Arc::new(
                Track::new(
                    TrackId::from_u128(8200 + index as u128),
                    "FW81 test",
                    Rgb::new(30, 180, 200),
                )
                .with_native_instrument(Some(NativeInstrumentSlot {
                    id: DeviceId::from_u128(8300 + index as u128),
                    enabled: true,
                    patch_json: patch_json.clone(),
                })),
            )
        })
        .collect::<Vec<_>>();
    let document = Document::new(ProjectMeta::new(
        ProjectId::from_u128(8100),
        "FW81 test",
        "2026-12-22T00:00:00Z",
        "0.9.2",
    ))
    .with_tracks(tracks);
    let dir = std::env::temp_dir().join(format!("fw81-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("roundtrip.rizz");
    save_atomic(
        &path,
        &document,
        &Extensions::default(),
        &codec,
        &SaveOptions::default(),
    )
    .unwrap();
    let loaded = open_project(&path, &codec).unwrap();
    assert_eq!(loaded.document.tracks().len(), 3);
    for (index, patch_json) in compact.iter().enumerate() {
        let track = &loaded.document.tracks()[index];
        let slot = track.native_instrument().unwrap();
        assert_eq!(slot.patch_json, *patch_json);
        let editor = SlotEditor::open(track, 900 + index as u64).unwrap();
        assert_eq!(
            serde_json::to_string(editor.draft().patch()).unwrap(),
            *patch_json
        );
        editor.validate(track, 900 + index as u64).unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn expressive_patch_mono_fold_and_voice_burst_fallbacks_are_bounded() {
    use rizz_core::{ConstantTempoMap, TempoBpm};
    use rizz_dsp::forge::matrix::TrackInput;
    use rizz_dsp::forge::voice::Gate;
    use rizz_engine::forge_node::{CompiledNote, ForgeNode, Hooks};
    use rizz_engine::forge_patch::RecipeBanks;

    #[derive(Default)]
    struct Counts {
        starts: usize,
        steals: usize,
    }
    impl Hooks for Counts {
        fn controls(&mut self, _: &mut [TrackInput; 7]) {}
        fn gate(&mut self, gate: Gate) {
            if let Gate::Start { stolen, .. } = gate {
                self.starts += 1;
                self.steals += usize::from(stolen.is_some());
            }
        }
    }
    fn render(raw: &str, count: u8) -> (Vec<f32>, Vec<f32>, Counts) {
        let mut banks = RecipeBanks::default();
        let patch = banks.bind(raw).unwrap();
        let notes = (0..count)
            .map(|i| CompiledNote {
                start: 0,
                off: 24_000,
                note_tick: 0,
                lane: i,
                key: 48 + i * 3,
                velocity: 127,
            })
            .collect::<Vec<_>>();
        let map = ConstantTempoMap::new(TempoBpm::new(120.0).unwrap(), 48_000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &notes).unwrap();
        let positions: Vec<i64> = (0..48_000).collect();
        let mut left = vec![0.0; 48_000];
        let mut right = vec![0.0; 48_000];
        let mut counts = Counts::default();
        node.render_with(&positions, &mut left, &mut right, &mut counts);
        (left, right, counts)
    }

    let pad = include_str!("../expressive-patches/slow-horizon-pad.patch.json");
    let (left, right, eight) = render(pad, 8);
    assert_eq!((eight.starts, eight.steals), (8, 0));
    assert!(left.iter().chain(&right).all(|x| x.is_finite()));
    let mono = left
        .iter()
        .zip(&right)
        .map(|(l, r)| (l + r) * 0.5)
        .collect::<Vec<_>>();
    let mono_rms = (mono.iter().map(|x| f64::from(x * x)).sum::<f64>() / mono.len() as f64).sqrt();
    assert!(mono_rms > 0.001);
    let (_, _, nine) = render(pad, 9);
    assert_eq!((nine.starts, nine.steals), (9, 1));
}

#[test]
fn northbound_editable_midi_input_is_exact_canonical_pattern_data() {
    let value: serde_json::Value = serde_json::from_str(include_str!(
        "../expressive-patches/northbound-circuit.midi.json"
    ))
    .unwrap();
    assert_eq!(value["title"], "Northbound Circuit");
    assert_eq!(value["tempoBpm"], 120.0);
    assert_eq!(value["bars"], 4);
    assert_eq!(value["ppq"], 960);
    let tracks = value["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 3);
    let counts: Vec<usize> = tracks
        .iter()
        .map(|track| track["pattern"]["midi"]["notes"].as_array().unwrap().len())
        .collect();
    assert_eq!(counts, [31, 16, 18]);
    for track in tracks {
        let pattern = &track["pattern"];
        assert_eq!(pattern["version"], 1);
        assert_eq!(pattern["instrument"], "synth");
        assert_eq!(pattern["midi"]["version"], 1);
        assert_eq!(pattern["midi"]["bars"], 4);
        assert_eq!(pattern["midi"]["step"], 240);
        assert_eq!(pattern["midi"]["scale"], "Chromatic");
        for note in pattern["midi"]["notes"].as_array().unwrap() {
            assert!(note["start"].as_i64().unwrap() >= 0);
            assert!(note["duration"].as_i64().unwrap() > 0);
            assert!((1..=127).contains(&note["velocity"].as_u64().unwrap()));
            assert!((0..=127).contains(&note["key"].as_u64().unwrap()));
        }
    }
}

#[test]
fn exposed_performance_moves_round_trip_as_non_default_session_state() {
    let raw = include_str!("../expressive-patches/glass-velocity-keys.patch.json");
    let compact =
        serde_json::to_string(&serde_json::from_str::<serde_json::Value>(raw).unwrap()).unwrap();
    let base = rizz_engine::forge_live::patch_parameters(&compact);
    let mut low = base;
    low[0] = rizz_dsp::forge::params::DESCRIPTORS[0]
        .normalize(620.0)
        .unwrap();
    low[7] = 0.82;
    low[8] = 0.68;
    low[9] = 0.31;
    low[10] = 1.0;
    let encoded = rizz_engine::forge_live::encode_session_state(
        &compact,
        low,
        rizz_engine::forge_live::RecipeStateClass::Exact,
    )
    .unwrap();
    let decoded = rizz_engine::forge_live::decode_session_state(encoded.as_bytes()).unwrap();
    assert_eq!(decoded.patch_json, compact);
    assert_eq!(decoded.params, low);
    assert_ne!(decoded.params, base);
    assert_eq!(decoded.params[11], 0.0);
    assert_eq!(decoded.params[12], 0.0);
}

#[test]
fn forge_vst3_inventory_fixture_preserves_frozen_automation_identity() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/fw87-forge-vst3-inventory.json")).unwrap();
    let rows = fixture["inventory"].as_array().unwrap();
    assert_eq!(fixture["pin"], "58928671b545c8c96e45cdf6520fa29d80f4881e");
    assert_eq!(rows.len(), 14);
    let expected = [
        (0x46470001u32, "filter1.cutoff"),
        (0x46470002, "filter2.cutoff"),
        (0x46470003, "osc1.pos"),
        (0x46470004, "osc2.pos"),
        (0x46470005, "osc1.level"),
        (0x46470006, "osc2.level"),
        (0x46470007, "glide.time"),
        (0x46470101, "Mod Wheel"),
        (0x46470102, "Channel Pressure"),
        (0x46470103, "Pitch Bend"),
        (0x46470104, "Sustain Pedal"),
        (0x46470105, "All Notes Off"),
        (0x46470106, "All Sound Off"),
        (0x46470107, "Factory Program"),
    ];
    for (row, (id, title)) in rows.iter().zip(expected) {
        assert_eq!(row["paramId"].as_u64().unwrap() as u32, id);
        assert_eq!(row["title"], title);
    }
    let automatable: Vec<u64> = rows
        .iter()
        .filter(|row| row["automatable"].as_bool().unwrap())
        .map(|row| row["semanticIndex"].as_u64().unwrap())
        .collect();
    assert_eq!(automatable, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(rows[13]["flags"], "kIsList|kIsProgramChange");
    assert_eq!(
        fixture["midiMappingAssignments"].as_array().unwrap().len(),
        6
    );
}

#[test]
fn renamed_expressive_variation_keeps_playback_patch_and_session_state_exact() {
    use rizz_vm::forge::{Draft, Preset, Target, browser::custom_preset_from_draft};
    let source: serde_json::Value = serde_json::from_str(include_str!(
        "../expressive-patches/glass-velocity-keys.patch.json"
    ))
    .unwrap();
    let library = vec![Preset {
        name: "Glass Velocity Keys".into(),
        patch: source.clone(),
        mappings: Vec::new(),
    }];
    let target = Target {
        track: rizz_core::TrackId::from_u128(8901),
        slot: rizz_core::DeviceId::from_u128(8902),
        revision: 1,
    };
    let mut draft = Draft::new(target, source).unwrap();
    draft.set_plain("filter1.cutoff", 620.0).unwrap();
    draft.set_plain("osc1.pos", 0.18).unwrap();
    draft.set_plain("osc1.level", 0.65).unwrap();
    draft.set_plain("glide.time", 0.03).unwrap();
    let renamed =
        custom_preset_from_draft("Glass Velocity Keys / Low Bend", &draft, &[], &library).unwrap();
    let compact = serde_json::to_string(&renamed.patch).unwrap();
    let params = rizz_engine::forge_live::patch_parameters(&compact);
    let encoded = rizz_engine::forge_live::encode_session_state(
        &compact,
        params,
        rizz_engine::forge_live::RecipeStateClass::Exact,
    )
    .unwrap();
    let decoded = rizz_engine::forge_live::decode_session_state(encoded.as_bytes()).unwrap();
    assert_eq!(decoded.patch_json, compact);
    assert_eq!(decoded.params, params);
    let value: serde_json::Value = serde_json::from_str(&decoded.patch_json).unwrap();
    assert_eq!(value["preset"], "Glass Velocity Keys / Low Bend");
    assert_eq!(value["set"]["osc1.pos"], 0.18);
    assert_eq!(value["set"]["osc1.level"], 0.65);
}

#[test]
fn twin_tunnels_matrix_depth_edit_is_exact_and_readout_mismatch_is_explicit() {
    use rizz_vm::forge::{Draft, Preset, Target, control::ScalarControl};
    let preset = rizz_dsp::forge::presets::find("Twin Tunnels").unwrap();
    let factory = Preset::from_factory(preset).unwrap();
    let target = Target {
        track: rizz_core::TrackId::from_u128(9101),
        slot: rizz_core::DeviceId::from_u128(9102),
        revision: 1,
    };
    let mut draft = Draft::new(target, factory.patch).unwrap();
    assert_eq!(
        ScalarControl::bind(&draft, "osc1.detune")
            .unwrap()
            .readout(),
        "8.00 cents"
    );
    assert_eq!(
        ScalarControl::bind(&draft, "osc1.unison")
            .unwrap()
            .readout(),
        "2"
    );
    assert_eq!(
        ScalarControl::bind(&draft, "mode").unwrap().readout(),
        "poly"
    );
    draft.set_plain("matrix.1.depth", -0.35).unwrap();
    assert_eq!(draft.patch()["set"]["matrix.1.depth"], 0.325);
    let route = draft.routes_to("filter1.cutoff")[0];
    assert_eq!(route.base_depth, 0.08);
    assert_eq!(route.depth, -0.35);
    assert!(route.depth_overridden);
    assert_eq!(
        ScalarControl::bind(&draft, "matrix.1.depth")
            .unwrap()
            .readout(),
        "-0.350"
    );
}

#[test]
fn interrupted_note_off_release_tail_becomes_silent() {
    let raw = include_str!("../expressive-patches/slow-horizon-pad.patch.json");
    let patch = rizz_engine::forge_patch::RecipeBanks::default()
        .bind(raw)
        .unwrap();
    let note = rizz_engine::forge_node::CompiledNote {
        start: 0,
        off: 24_000,
        note_tick: 0,
        lane: 0,
        key: 57,
        velocity: 104,
    };
    let map =
        rizz_core::ConstantTempoMap::new(rizz_core::TempoBpm::new(120.0).unwrap(), 48_000).unwrap();
    let mut node = rizz_engine::forge_node::ForgeNode::prepare(map, patch, &[note]).unwrap();
    let frames = 5 * 48_000;
    let positions: Vec<i64> = (0..frames as i64).collect();
    let mut left = vec![0.0f32; frames];
    let mut right = vec![0.0f32; frames];
    node.render(&positions, &mut left, &mut right);
    assert!(left.iter().chain(&right).all(|x| x.is_finite()));
    assert!(
        left[..48_000]
            .iter()
            .chain(&right[..48_000])
            .any(|x| x.abs() > 0.001)
    );
    assert!(
        left[4 * 48_000..]
            .iter()
            .chain(&right[4 * 48_000..])
            .all(|x| *x == 0.0)
    );
}

#[test]
fn fw93_real_cli_recipe_is_three_track_editable_original_and_bounded() {
    let recipe: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw93-blank-sketch-recipe.json")).unwrap();
    assert_eq!(recipe["version"], 1);
    assert!(recipe.get("revision").is_none());
    assert_eq!(recipe["actions"].as_array().unwrap().len(), 11);
    let mut counts = std::collections::BTreeMap::new();
    for action in recipe["actions"].as_array().unwrap() {
        if action["op"] == "notes" {
            let notes = action["notes"].as_array().unwrap();
            assert!(!notes.is_empty());
            assert!(notes.len() <= 4096);
            for note in notes {
                assert_eq!(note.as_object().unwrap().len(), 4);
                let end = note["start"].as_u64().unwrap() + note["duration"].as_u64().unwrap();
                assert!(end <= 30_720);
                assert!(note["key"].as_u64().unwrap() <= 127);
                assert!((1..=127).contains(&note["velocity"].as_u64().unwrap()));
            }
            counts.insert(action["track"].as_str().unwrap().to_owned(), notes.len());
        }
    }
    assert_eq!(
        counts,
        std::collections::BTreeMap::from([
            ("Bass".to_owned(), 62),
            ("Chords".to_owned(), 36),
            ("Lead".to_owned(), 32),
        ])
    );
    assert_eq!(counts.values().sum::<usize>(), 130);
    let patch_files = std::collections::BTreeMap::from([
        (
            "Bass",
            include_str!("../expressive-patches/velvet-anchor-bass.patch.json"),
        ),
        (
            "Chords",
            include_str!("../expressive-patches/slow-horizon-pad.patch.json"),
        ),
        (
            "Lead",
            include_str!("../expressive-patches/glass-velocity-keys.patch.json"),
        ),
    ]);
    for action in recipe["actions"].as_array().unwrap() {
        if action["op"] == "forge" {
            assert!(action.get("preset").is_none());
            let track = action["track"].as_str().unwrap();
            let patch: serde_json::Value = serde_json::from_str(patch_files[track]).unwrap();
            assert_eq!(action["set"], patch["set"]);
            assert_eq!(action["route"], patch["route"]);
        }
    }
}

#[test]
fn fw95_recipe_varies_sections_and_leaves_bar_eight_empty() {
    let recipe: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw95-variation-silence-recipe.json"
    ))
    .unwrap();
    assert!(recipe.get("revision").is_none());
    assert_eq!(recipe["actions"].as_array().unwrap().len(), 3);
    let mut total = 0;
    for action in recipe["actions"].as_array().unwrap() {
        assert_eq!(action["op"], "notes");
        let track = action["track"].as_str().unwrap();
        let (count, last_end) = match track {
            "Bass" => (52, 26_352),
            "Chords" => (26, 26_784),
            "Lead" => (28, 26_496),
            other => panic!("unexpected track {other}"),
        };
        let notes = action["notes"].as_array().unwrap();
        assert_eq!(notes.len(), count);
        total += notes.len();
        assert!(notes.iter().all(|n| n["start"].as_u64().unwrap() < 26_880));
        assert_eq!(
            notes
                .iter()
                .map(|n| n["start"].as_u64().unwrap() + n["duration"].as_u64().unwrap())
                .max(),
            Some(last_end)
        );
        let a: Vec<_> = notes
            .iter()
            .filter(|n| n["start"].as_u64().unwrap() < 15_360)
            .collect();
        let b: Vec<_> = notes
            .iter()
            .filter(|n| (15_360..26_880).contains(&n["start"].as_u64().unwrap()))
            .collect();
        assert!(!a.is_empty() && !b.is_empty() && a != b);
    }
    assert_eq!(total, 106);
}

#[test]
fn fw97_102_automation_provenance_export_and_refusal_evidence_is_exact() {
    let automation: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw97-automation-recipe.json")).unwrap();
    assert_eq!(automation["actions"][0]["target"], "forge:filter1.cutoff");
    assert_eq!(
        automation["actions"][0]["points"],
        serde_json::json!([
            {"tick":0,"value":650.0},
            {"tick":15360,"value":1400.0},
            {"tick":26880,"value":900.0}
        ])
    );
    let dark: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw97-embedded-dark-recipe.json"
    ))
    .unwrap();
    assert_eq!(
        dark["actions"][0]["set"],
        serde_json::json!({
            "filter1.cutoff":0.28169934667141894,
            "env1.release":0.428989807114955,
            "matrix.3.depth":0.515
        })
    );
    let bright: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw97-unlabeled-bright-recipe.json"
    ))
    .unwrap();
    assert_eq!(
        bright["actions"][0]["set"],
        serde_json::json!({
            "filter1.cutoff":0.3713144507689456,
            "env1.release":0.4834147256558686,
            "glide.time":0.0125
        })
    );
    let factory: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw97-factory-preset-recipe.json"
    ))
    .unwrap();
    assert_eq!(factory["actions"][0]["preset"], "Wobble 1/8T");
    let unknown: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw101-rejected-unknown-preset-recipe.json"
    ))
    .unwrap();
    assert_eq!(unknown["actions"][0]["preset"], "Velvet Anchor Bass");
    let unsupported: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw101-rejected-unsupported-automation-recipe.json"
    ))
    .unwrap();
    assert_eq!(unsupported["actions"][0]["target"], "forge:matrix.1.depth");

    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw93-102-evidence.json")).unwrap();
    assert_eq!(
        evidence["studioPerformPin"],
        "042a23e8f5a65ef9366a52cfec3a309083b0011c"
    );
    assert_eq!(evidence["noteBudget"]["v1Total"], 130);
    assert_eq!(evidence["noteBudget"]["v3Total"], 106);
    assert_eq!(evidence["tracksAtV3"]["Bass"]["bar8StartCount"], 0);
    assert_eq!(evidence["tracksAtV3"]["Chords"]["bar8StartCount"], 0);
    assert_eq!(evidence["tracksAtV3"]["Lead"]["bar8StartCount"], 0);
    assert_eq!(evidence["export"]["durationSeconds"], 18.0);
    assert_eq!(evidence["export"]["frames"], 864_000);
    assert_eq!(evidence["export"]["peak"], 0.07654594630002975);
    assert_eq!(
        evidence["export"]["sectionBoundaries"]["bar1VsBar5"]["bitIdentical"],
        false
    );
    assert_eq!(evidence["export"]["tail"]["last500msPeak"], 0.0);
    assert_eq!(
        evidence["export"]["tail"]["lastAboveThresholdSeconds"]["1e-6"],
        17.1488125
    );
    assert_eq!(evidence["refusals"]["unknownPreset"]["planExit"], 64);
    assert_eq!(
        evidence["refusals"]["unsupportedAutomation"]["applyExit"],
        64
    );
    assert_eq!(
        evidence["refusals"]["goodTakeSha256Before"],
        evidence["refusals"]["goodTakeSha256After"]
    );
    assert_eq!(evidence["studioReplay"]["studioSourceEditsRequired"], 0);
}

#[test]
fn fw103_104_playthrough_sections_registers_and_excerpts_are_exact() {
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw103-110-evidence.json")).unwrap();
    assert_eq!(
        evidence["sectionMap"],
        serde_json::json!([
            {"name":"A statement","bars":"1-4","ticks":[0,15360],"seconds":[0.0,8.0]},
            {"name":"variation / sparse chorus answer","bars":"5-7","ticks":[15360,26880],"seconds":[8.0,14.0]},
            {"name":"deliberate silence / release tail","bars":"8","ticks":[26880,30720],"seconds":[14.0,16.0]},
            {"name":"export post-roll","bars":"9","ticks":[30720,34560],"seconds":[16.0,18.0]}
        ])
    );
    assert_eq!(
        evidence["keyboardRegister"]["Bass"]["keys"],
        serde_json::json!([28, 41])
    );
    assert_eq!(
        evidence["keyboardRegister"]["Chords"]["keys"],
        serde_json::json!([53, 73])
    );
    assert_eq!(
        evidence["keyboardRegister"]["Lead"]["keys"],
        serde_json::json!([67, 79])
    );
    assert_eq!(
        evidence["keyboardRegister"]["transposedLowEndOption"]["keys"],
        serde_json::json!([40, 53])
    );
    let best = &evidence["bestPlayableExcerpts"];
    assert_eq!(best["Bass"]["excerpt"], "bar7");
    assert_eq!(best["Bass"]["keys"], serde_json::json!([33, 40]));
    assert_eq!(best["Bass"]["maxSimultaneousNotes"], 1);
    assert_eq!(best["Bass"]["headroom"], 0.9586363434791565);
    assert_eq!(best["Chords"]["excerpt"], "bar7");
    assert_eq!(best["Chords"]["maxSimultaneousNotes"], 3);
    assert_eq!(best["Chords"]["headroom"], 0.9738799221813679);
    assert_eq!(best["Lead"]["excerpt"], "bars5-6");
    assert_eq!(best["Lead"]["keys"], serde_json::json!([69, 78]));
    assert_eq!(best["Lead"]["headroom"], 0.9650679342448711);
}

#[test]
fn fw105_110_touch_chorus_relocation_identity_and_reversal_are_exact() {
    let touch: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw105-touch-exercise-recipe.json"
    ))
    .unwrap();
    let lead = touch["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action["track"] == "Lead")
        .unwrap()["notes"]
        .as_array()
        .unwrap();
    assert_eq!(lead.len(), 28);
    assert!(
        lead.iter()
            .all(|note| [69, 72, 76, 74].contains(&note["key"].as_u64().unwrap()))
    );
    assert!(
        lead.iter()
            .take(8)
            .all(|note| note["velocity"] == 64 && note["duration"] == 192)
    );
    assert!(
        lead.iter()
            .skip(8)
            .take(8)
            .all(|note| note["velocity"] == 104 && note["duration"] == 192)
    );
    assert!(
        lead.iter()
            .skip(16)
            .take(8)
            .all(|note| note["velocity"] == 64 && note["duration"] == 576)
    );

    let chorus: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw107-sparse-chorus-answer-recipe.json"
    ))
    .unwrap();
    let counts: std::collections::BTreeMap<_, _> = chorus["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| {
            (
                action["track"].as_str().unwrap().to_owned(),
                action["notes"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        std::collections::BTreeMap::from([
            ("Bass".to_owned(), 37),
            ("Chords".to_owned(), 24),
            ("Lead".to_owned(), 20),
        ])
    );

    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw103-110-evidence.json")).unwrap();
    assert_eq!(
        evidence["touchExercise"]["measuredRatios"]["velocityShortLoudOverSoftRms"],
        1.7359084815978076
    );
    assert_eq!(
        evidence["touchExercise"]["measuredRatios"]["lengthSoftLongOverShortRms"],
        1.208350790312591
    );
    assert_eq!(evidence["sparseChorusAnswer"]["totalNotes"], 81);
    assert_eq!(
        evidence["sparseChorusAnswer"]["render"]["final500msPeak"],
        0.0
    );
    assert_eq!(
        evidence["relocation"]["renderedWavSha256"],
        evidence["sparseChorusAnswer"]["render"]["sha256"]
    );
    assert_eq!(evidence["relocation"]["bitIdenticalToOriginalRender"], true);
    assert_eq!(
        evidence["recoveredVariationIdentity"]["factoryLookupUsed"],
        false
    );
    assert_eq!(
        evidence["quickEditReversal"]["byteIdenticalRecovered"],
        true
    );
    assert_eq!(
        evidence["quickEditReversal"]["beforeSha256"],
        evidence["quickEditReversal"]["afterSha256"]
    );
}

#[test]
fn fw111_single_recipe_starts_with_live_forge_and_current_fallback_is_exact() {
    let draft: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw111-single-original-live-forge-draft.json"
    ))
    .unwrap();
    let current: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw111-current-equivalent-recipe.json"
    ))
    .unwrap();
    let actions = draft["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 19);
    assert_eq!(
        serde_json::json!(actions[..3]),
        serde_json::json!([
            {"op":"live_forge","name":"Bass","preset":"Deep Diction"},
            {"op":"live_forge","name":"Chords","preset":"Pad High Window"},
            {"op":"live_forge","name":"Lead","preset":"Pluck/Keys Porcelain"}
        ])
    );
    assert_eq!(current["actions"], serde_json::json!(actions[3..]));
    let forge: Vec<_> = actions.iter().filter(|a| a["op"] == "forge").collect();
    assert_eq!(forge.len(), 3);
    for action in forge {
        assert!(action.get("preset").is_none());
        assert!(!action["set"].as_object().unwrap().is_empty());
        assert!(!action["route"].as_array().unwrap().is_empty());
    }
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw111-120-evidence.json")).unwrap();
    assert_eq!(evidence["pendingCliBoundary"]["liveForgeOpPresent"], false);
    assert_eq!(evidence["pendingCliBoundary"]["draftPlanExit"], 64);
    assert_eq!(
        evidence["currentEquivalentOnKnownSeedFallback"]["equalsDraftWithoutFirstThreeLiveForgeActions"],
        true
    );
}

#[test]
fn fw113_120_clip_contract_sections_fx_reversal_and_criteria_are_exact() {
    let chorus: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw115-contrasting-chorus-recipe.json"
    ))
    .unwrap();
    let counts: std::collections::BTreeMap<_, _> = chorus["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|action| {
            assert_eq!(action["clip"], action["track"]);
            (
                action["track"].as_str().unwrap().to_owned(),
                action["notes"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        counts,
        std::collections::BTreeMap::from([
            ("Bass".to_owned(), 44),
            ("Chords".to_owned(), 46),
            ("Lead".to_owned(), 30),
        ])
    );
    let fx: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw117-fx-return-mix-recipe.json"
    ))
    .unwrap();
    assert_eq!(
        fx["actions"][0],
        serde_json::json!({"op":"add_return","name":"Verb","effect":"reverb"})
    );
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw111-120-evidence.json")).unwrap();
    assert_eq!(
        evidence["clipNamingAndNotesContract"]["clipNames"],
        serde_json::json!({"Bass":"Bass","Chords":"Chords","Lead":"Lead"})
    );
    assert_eq!(
        evidence["verifiedEightBarSections"]["sparseAnswer"]["totalNotes"],
        81
    );
    assert_eq!(
        evidence["verifiedEightBarSections"]["contrastingChorus"]["totalNotes"],
        120
    );
    assert_eq!(
        evidence["verifiedEightBarSections"]["contrastObserved"]["bar8RmsRatio"],
        2.8276892786541588
    );
    assert_eq!(
        evidence["fxReturnMix"]["fxOverDryBars5to7RmsRatio"],
        1.0423818453582465
    );
    assert_eq!(evidence["chosenEditReversal"]["cmpExit"], 0);
    assert_eq!(
        evidence["chosenEditReversal"]["byteIdenticalRecovered"],
        true
    );
    assert!(
        evidence["unsupportedOrPendingRecipeInputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row.as_str().unwrap().contains("live_forge"))
    );
}

#[test]
fn fw121_gold_finch_controls_and_fallback_recipes_are_exact() {
    let c4: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw121-gold-finch-c4-note-recipe.json"
    ))
    .unwrap();
    let empty: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw121-gold-finch-empty-control-recipe.json"
    ))
    .unwrap();
    let edge: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw121-gold-finch-range-edge-quiet-recipe.json"
    ))
    .unwrap();
    for recipe in [&c4, &empty, &edge] {
        assert!(recipe["actions"].as_array().unwrap().iter().any(|action| {
            action["op"] == "forge" && action["track"] == "Lead" && action["preset"] == "Gold Finch"
        }));
    }
    let lead_notes = |recipe: &serde_json::Value| {
        recipe["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|action| action["op"] == "notes" && action["track"] == "Lead")
            .unwrap()["notes"]
            .clone()
    };
    assert_eq!(
        lead_notes(&c4),
        serde_json::json!([{"start":0,"duration":480,"key":60,"velocity":96}])
    );
    assert_eq!(lead_notes(&empty), serde_json::json!([]));
    assert_eq!(
        lead_notes(&edge),
        serde_json::json!([{"start":0,"duration":480,"key":48,"velocity":48}])
    );
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw121-130-evidence.json")).unwrap();
    assert_eq!(
        evidence["context"]["goldFinchFactoryKeyRange"],
        serde_json::json!([48, 88])
    );
    assert_eq!(evidence["noteAndEmptyControl"]["emptyPeak"], 0.0);
    assert_eq!(
        evidence["noteAndEmptyControl"]["notePeak"],
        0.03697612136602402
    );
}

#[test]
fn fw123_130_mute_solo_timing_and_fx_recoveries_are_exact() {
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw121-130-evidence.json")).unwrap();
    assert_eq!(
        evidence["muteRecovery"]["mutedRenderMatchesEmptyControl"],
        true
    );
    assert_eq!(evidence["muteRecovery"]["projectCmpExit"], 0);
    assert_eq!(evidence["muteRecovery"]["renderCmpExit"], 0);
    assert_eq!(evidence["soloExclusionRecovery"]["projectCmpExit"], 0);
    assert_eq!(evidence["soloExclusionRecovery"]["renderCmpExit"], 0);
    assert_eq!(evidence["timingAndRange"]["onsetShiftSeconds"], 1.0);
    assert_eq!(
        evidence["timingAndRange"]["oneBarDataMatchesFullRangePrefix"],
        true
    );
    assert_eq!(
        evidence["fxSendState"]["activeVsDry"]["firstSecondRmsRatio"],
        1.1231077808850305
    );
    assert_eq!(evidence["fxSendState"]["recoveredRenderCmpExit"], 0);
    assert_eq!(evidence["fxSendState"]["recoveredProjectCmpExit"], 1);
    assert!(
        evidence["musicianRecoveryGuide"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row.as_str().unwrap().contains("Muted track"))
    );
}

#[test]
fn fw131_blank_and_fw133_live_forge_verification_are_exact() {
    let recipe: serde_json::Value = serde_json::from_str(include_str!(
        "../song-sketch/fw133-live-forge-blank-patch-recipe.json"
    ))
    .unwrap();
    let actions = recipe["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 19);
    for (index, name) in ["Bass", "Chords", "Lead"].iter().enumerate() {
        assert_eq!(
            actions[index],
            serde_json::json!({"op":"live_forge","name":name,"patch":{"version":1,"set":{},"route":[]}})
        );
    }
    assert_eq!(
        actions
            .iter()
            .filter(|action| action["op"] == "add_return")
            .count(),
        1
    );
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw131-140-evidence.json")).unwrap();
    assert_eq!(
        evidence["combinedImplementation"]["commit"],
        "85350a055f6bb21b67cb763c560c58f6fd3ee273"
    );
    assert_eq!(evidence["blankVerification"]["trackCount"], 0);
    assert_eq!(evidence["blankVerification"]["mediaCount"], 0);
    assert_eq!(
        evidence["blankVerification"]["render"]["overall"]["peak"],
        0.0
    );
    assert_eq!(evidence["liveForgeExecution"]["noteCount"], 81);
    assert_eq!(evidence["liveForgeExecution"]["render"]["frames"], 864000);
    assert_eq!(
        evidence["liveForgeExecution"]["render"]["overall"]["peak"],
        0.08157751709222794
    );
}

#[test]
fn fw135_140_identity_velocity_and_restore_evidence_are_exact() {
    let evidence: serde_json::Value =
        serde_json::from_str(include_str!("../song-sketch/fw131-140-evidence.json")).unwrap();
    assert_eq!(evidence["identityAndReopen"]["inspectRepeatCmpExit"], 0);
    assert_eq!(evidence["identityAndReopen"]["renderRepeatCmpExit"], 0);
    assert_eq!(
        evidence["identityAndReopen"]["replayFromSameBlank"]["patchesEqual"],
        true
    );
    assert_eq!(
        evidence["identityAndReopen"]["replayFromSameBlank"]["midiEqual"],
        true
    );
    assert_eq!(evidence["muteRecoveryFromBlank"]["projectCmpExit"], 0);
    assert_eq!(evidence["muteRecoveryFromBlank"]["renderCmpExit"], 0);
    assert_eq!(
        evidence["velocityVariationFromBlank"]["comparison"]["halfPeak"],
        0.07225782424211502
    );
    assert_eq!(
        evidence["velocityVariationFromBlank"]["comparison"]["hotPeak"],
        0.08747539669275284
    );
    assert_eq!(
        evidence["savedRestoredAudioComparison"]["priorFallbackOriginal"]["priorFirst18SecondsDataEqualsNew"],
        true
    );
}
