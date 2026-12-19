// Append to the archived plugins/forge-vst3/src/tests.rs. This is a
// diagnostic: the safety assertion should fail on a lost final release.
#[test]
fn lab_last_event_releases_the_held_note() {
    fn run(count: usize) -> f32 {
        unsafe {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let mut input = vec![note_on_id_channel(0, 60, 7, 0.9, 0)];
            // An otherwise inert flood of unmatched releases isolates the
            // host list limit from polyphony, steals, and retrigger behavior.
            for i in 1..count - 1 {
                input.push(note_off_id_channel(i as i32, 62, 11, 1));
            }
            input.push(note_off_id_channel(300, 60, 7, 0));
            let notes = ComWrapper::new(Events(input))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let none = std::ptr::null_mut();
            let initial = process_with(&p, notes.as_ptr(), none, 512);
            assert!(initial.0[..300].iter().any(|&v| v != 0.));
            let mut peak = 0_f32;
            for idx in 0..384 {
                let (left, right) = process_with(&p, std::ptr::null_mut(), none, 512);
                for sample in left.iter().chain(&right) {
                    assert!(sample.is_finite());
                    if idx >= 336 {
                        peak = peak.max(sample.abs());
                    }
                }
            }
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            peak
        }
    }
    let control = run(256);
    let overflow = run(257);
    println!("tail peaks at 256/257 events = {control}/{overflow}");
    assert_eq!(control, 0., "control did not drain");
    assert_eq!(overflow, 0., "lost release on event 257");
}

#[test]
fn lab_limit_retires_pedal_chord_and_next_attack_recovers() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 64);
        let notes = |events| {
            ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap()
        };
        let chord = notes(vec![
            note_on(0, 60, 0.9),
            note_on(0, 64, 0.9),
            note_on(0, 67, 0.9),
        ]);
        let down = changes(ID_SUSTAIN, &[(0, 1.)]);
        let up = changes(ID_SUSTAIN, &[(0, 0.)]);
        let mut input = vec![note_off(0, 60), note_off(0, 64), note_off(0, 67)];
        for i in 3..254 {
            input.push(note_off_id_channel((i % 63) as i32, 71, 55, 2));
        }
        input.extend([note_on(63, 69, 1.), note_on(63, 72, 1.), note_off(63, 69)]);
        let dense = notes(input);
        let next = notes(vec![note_on(0, 69, 1.), note_off(60, 69)]);
        let mut left = [0.; 64];
        let mut right = [0.; 64];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 64,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: chord.as_ptr(),
            inputParameterChanges: down.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(p.process(&mut data), kResultOk);
            data.inputEvents = dense.as_ptr();
            data.inputParameterChanges = null_mut();
            assert_eq!(p.process(&mut data), kResultOk);
            data.inputEvents = null_mut();
            // Allow the canonical 1 ms panic fade to complete.
            assert_eq!(p.process(&mut data), kResultOk);
            assert_eq!(p.process(&mut data), kResultOk);
        });
        assert!(left.iter().chain(&right).all(|&v| v == 0.));
        data.inputParameterChanges = up.as_ptr();
        data.inputEvents = next.as_ptr();
        rizz_engine::alloc_guard::assert_no_alloc(|| assert_eq!(p.process(&mut data), kResultOk));
        assert!(left.iter().chain(&right).any(|v| v.abs() > 0.0001));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}
