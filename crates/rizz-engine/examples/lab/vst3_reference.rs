// Inserted in the isolated VST3 test host, using its actual COM factory and event bus.
#[test]
fn lab_portable_vst3_reference() {
    use sha2::{Digest, Sha256};
    let reference: serde_json::Value =
        serde_json::from_str(include_str!("lab_reference.json")).unwrap();
    assert!(rizz_engine::alloc_guard::is_installed());
    let mut mismatches = Vec::new();
    for case in reference["comparisons"].as_array().unwrap() {
        let hz = case["hz"].as_u64().unwrap();
        let index = case["program"].as_u64().unwrap() as usize;
        let schedule = &reference["schedules"][hz.to_string()];
        let count = schedule["frames"].as_u64().unwrap() as usize;
        let block = case["live_block"].as_u64().unwrap() as usize;
        assert_eq!(
            rizz_dsp::forge::presets::ALL[index].name,
            case["name"].as_str().unwrap()
        );
        let source = instance();
        let edit = source.cast::<IEditController>().unwrap();
        unsafe {
            assert_eq!(
                edit.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(index)),
                kResultOk
            );
            assert_eq!(
                edit.getParamNormalized(ID_PROGRAM_CHANGE),
                normalized_program(index)
            );
        }
        let saved = save_state_bytes(&source);
        terminate_instance(&source);
        for mode in [ProcessModes_::kRealtime, ProcessModes_::kOffline] {
            let c = instance();
            assert_eq!(restore_state_bytes(&c, &saved), kResultOk);
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare_custom(&c, &p, block as i32, hz as f64, mode);
            let mut hash = Sha256::new();
            let mut left = vec![0f32; block];
            let mut right = left.clone();
            for start in (0..count).step_by(block) {
                let n = block.min(count - start);
                let mut events = Vec::new();
                for v in schedule["notes"].as_array().unwrap() {
                    let key = v["pitch"].as_i64().unwrap() as i16;
                    let id = v["note_id"].as_i64().unwrap() as i32;
                    let vel = v["velocity_midi"].as_u64().unwrap() as f32 / 127.;
                    for (field, on) in [("off", false), ("on", true)] {
                        let at = v[field].as_u64().unwrap() as usize;
                        if (start..start + n).contains(&at) {
                            let pos = (at - start) as i32;
                            events.push((
                                pos,
                                on,
                                if on {
                                    note_on_id(pos, key, id, vel)
                                } else {
                                    note_off_id(pos, key, id)
                                },
                            ));
                        }
                    }
                }
                events.sort_by_key(|e| (e.0, e.1));
                let inputs = ComWrapper::new(Events(events.into_iter().map(|e| e.2).collect()))
                    .to_com_ptr::<IEventList>()
                    .unwrap();
                let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
                let mut output = bus(&mut channels);
                // SAFETY: all buffers, context and event list outlive this synchronous process call.
                unsafe {
                    let mut context = ProcessContext {
                        sampleRate: hz as f64,
                        projectTimeSamples: start as i64,
                        projectTimeMusic: start as f64 * 120. / (60. * hz as f64),
                        tempo: 120.,
                        state: states_and_flags_to_ffi(
                            ProcessContext_::StatesAndFlags_::kPlaying
                                | ProcessContext_::StatesAndFlags_::kTempoValid
                                | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
                        ),
                        ..zeroed()
                    };
                    let mut data = ProcessData {
                        numSamples: n as i32,
                        numOutputs: 1,
                        outputs: &mut output,
                        inputEvents: inputs.as_ptr(),
                        processContext: &mut context,
                        symbolicSampleSize: FLOAT,
                        processMode: process_mode_to_ffi(mode),
                        ..zeroed()
                    };
                    let status = rizz_engine::alloc_guard::assert_no_alloc(|| p.process(&mut data));
                    assert_eq!(status, kResultOk);
                }
                for (&l, &r) in left[..n].iter().zip(&right[..n]) {
                    assert!(l.is_finite() && r.is_finite());
                    hash.update(l.to_le_bytes());
                    hash.update(r.to_le_bytes());
                }
            }
            let actual = format!("{:x}", hash.finalize());
            println!("portable,{hz},{index},{mode},{actual}");
            if actual != case["score_pcm"].as_str().unwrap() {
                mismatches.push((hz, index, mode));
            }
            unsafe {
                assert_eq!(p.setProcessing(0), kResultOk);
                assert_eq!(c.setActive(0), kResultOk);
            }
            terminate_instance(&c);
        }
    }
    assert_eq!(reference["comparisons"].as_array().unwrap().len(), 32);
    assert!(mismatches.is_empty(), "{mismatches:?}");
}
