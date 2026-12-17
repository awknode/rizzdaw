//! Miniature host. Exercise the vtables returned by the exported factory.
use super::*;
use std::cell::Cell;
use std::mem::zeroed;

fn instance(index: i32) -> ComPtr<IComponent> {
    unsafe {
        let factory = ComPtr::from_raw(GetPluginFactory()).unwrap();
        let mut info: PClassInfo = zeroed();
        assert_eq!(factory.getClassInfo(index, &mut info), kResultOk);
        let mut raw = null_mut();
        assert_eq!(
            factory.createInstance(info.cid.as_ptr(), IComponent_iid.as_ptr(), &mut raw),
            kResultOk
        );
        let component = ComPtr::<IComponent>::from_raw(raw.cast()).unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        component
    }
}

#[test]
fn factory_bus_and_parameter_contracts() {
    unsafe {
        let factory = ComPtr::from_raw(GetPluginFactory())
            .unwrap()
            .cast::<IPluginFactory2>()
            .unwrap();
        let layouts = option_env!("RIZZ_VST3_LAYOUTS") == Some("1");
        let count = if layouts { 18 } else { 7 };
        assert_eq!(factory.countClasses(), count);
        let mut info: PClassInfo2 = zeroed();
        assert_ne!(factory.getClassInfo2(count, &mut info), kResultOk);
        for (index, category, title, id) in
            [(0, "Fx", "Gain", 1), (1, "Instrument|Synth", "Level", 2)]
        {
            assert_eq!(factory.getClassInfo2(index, &mut info), kResultOk);
            assert_eq!(info.category, ascii("Audio Module Class"));
            assert_eq!(info.subCategories, ascii(category));
            let mut bad = std::ptr::dangling_mut();
            assert_eq!(
                factory.createInstance(info.cid.as_ptr(), IBStream_iid.as_ptr(), &mut bad),
                kNoInterface
            );
            assert!(bad.is_null());
            let c = instance(index);
            assert_eq!(c.getBusCount(AUDIO, INPUT), 1 - index);
            assert_eq!(c.getBusCount(EVENT, INPUT), index);
            assert_eq!(c.getBusCount(AUDIO, OUTPUT), 1);
            assert_eq!(c.getBusCount(EVENT, OUTPUT), 0);
            let mut bus: BusInfo = zeroed();
            assert_eq!(c.getBusInfo(AUDIO, OUTPUT, 0, &mut bus), kResultOk);
            assert_eq!(bus.channelCount, 2);
            let p = c.cast::<IAudioProcessor>().unwrap();
            assert_ne!(p.canProcessSampleSize(1), kResultOk);
            assert_eq!(
                p.setBusArrangements(&mut 3, 1 - index, &mut 3, 1),
                kResultOk
            );
            assert_ne!(
                p.setBusArrangements(&mut 3, 1 - index, &mut 1, 1),
                kResultOk
            );
            let ctrl = c.cast::<IEditController>().unwrap();
            let mut param: ParameterInfo = zeroed();
            assert_eq!(ctrl.getParameterCount(), 1);
            assert_eq!(ctrl.getParameterInfo(0, &mut param), kResultOk);
            assert_eq!(param.title, wide(title));
            assert_eq!(param.id, id);
            assert_eq!(param.defaultNormalizedValue, 0.5);
            assert_eq!(param.flags, ParameterInfo_::ParameterFlags_::kCanAutomate);
            assert_eq!(ctrl.getParamNormalized(id), 0.5);
            assert_ne!(ctrl.setParamNormalized(id, f64::NAN), kResultOk);
            assert_ne!(ctrl.setParamNormalized(99, 0.25), kResultOk);
            assert_eq!(ctrl.getParamNormalized(id), 0.5);
            assert!(ctrl.createView(null_mut()).is_null());
            assert_eq!(c.terminate(), kResultOk);
        }
    }
}

#[test]
fn released_inventory_and_negotiation() {
    if option_env!("RIZZ_VST3_LAYOUTS") == Some("1") {
        return;
    }
    unsafe {
        let factory = ComPtr::from_raw(GetPluginFactory())
            .unwrap()
            .cast::<IPluginFactory2>()
            .unwrap();
        for (index, code, ins, outs, notes, width, tag) in [
            (2, 0x53434455, 2, 1, 0, 2, b"RFS3"),
            (3, 0x4D554C54, 0, 3, 1, 2, b"RFM4"),
            (4, 0x4D4F4E4F, 1, 1, 0, 1, b"RFM5"),
            (5, 0x57494445, 33, 1, 0, 2, b"RFW6"),
            (6, 0x41555845, 3, 2, 0, 2, b"RFA7"),
        ] {
            let id = index as u32 + 1;
            let mut info = zeroed();
            assert_eq!(factory.getClassInfo2(index, &mut info), kResultOk);
            assert_eq!(info.cid, uid(0x52495A5A, 0x46585452, code, id));
            let role = if notes == 1 { "Instrument|Synth" } else { "Fx" };
            assert_eq!(info.subCategories, ascii(role));
            let c = instance(index);
            let p = c.cast::<IAudioProcessor>().unwrap();
            let ctrl = c.cast::<IEditController>().unwrap();
            assert_eq!(ctrl.getParamNormalized(id), 0.5);
            let stream = ComWrapper::new(Stream(Cell::new([0; 12])));
            assert_eq!(
                c.getState(stream.as_com_ref::<IBStream>().unwrap().as_ptr()),
                kResultOk
            );
            assert_eq!(&stream.0.get()[..4], tag);
            assert_eq!(c.getBusCount(EVENT, INPUT), notes);
            for (dir, n) in [(INPUT, ins), (OUTPUT, outs)] {
                assert_eq!(c.getBusCount(AUDIO, dir), n);
                for i in 0..n {
                    let mut bus = zeroed();
                    assert_eq!(c.getBusInfo(AUDIO, dir, i, &mut bus), kResultOk);
                    assert_eq!(bus.channelCount, width);
                    assert_eq!(bus.flags, DEFAULT_ACTIVE);
                    let kind = if i == 0 {
                        BusTypes_::kMain
                    } else {
                        BusTypes_::kAux
                    };
                    assert_eq!(bus.busType, kind as i32);
                    let mut arr = 0;
                    assert_eq!(p.getBusArrangement(dir, i, &mut arr), kResultOk);
                    assert_eq!(
                        arr,
                        if width == 1 {
                            SpeakerArr::kMono
                        } else {
                            SpeakerArr::kStereo
                        }
                    );
                    if index == 2 && dir == INPUT && i == 1 {
                        assert_eq!(c.activateBus(AUDIO, dir, i, 1), kResultOk);
                    } else if i > 0 {
                        assert_eq!(c.activateBus(AUDIO, dir, i, 1), kResultFalse);
                    }
                }
            }
            let mut inputs = [SpeakerArr::kStereo; 33];
            let mut outputs = [SpeakerArr::kStereo; 3];
            let mut propose =
                |a, b| p.setBusArrangements(inputs.as_mut_ptr(), a, outputs.as_mut_ptr(), b);
            assert_eq!(propose(ins, outs) == kResultOk, width == 2);
            if ins > 1 || outs > 1 {
                assert_eq!(propose(ins.min(1), 1), kResultFalse);
            }
            assert_eq!(c.terminate(), kResultOk);
        }
    }
}

#[test]
fn released_sidechain_rejects_foreign_activation_before_mutation() {
    // Substitute only the identity; never send a COM object across threads.
    let mut plugin = Plugin::new(&CLASSES[2]);
    assert_eq!(plugin.creator, Some(activation_thread()));
    let other = std::thread::spawn(activation_thread).join().unwrap();
    assert_ne!(other, activation_thread());
    plugin.creator = Some(other);
    unsafe {
        assert_eq!(plugin.activateBus(AUDIO, INPUT, 1, 1), kInvalidArgument);
        assert!(!plugin.key_requested.load(Relaxed));
        assert_eq!(plugin.setActive(1), kInvalidArgument);
        assert!(!plugin.layout.active.load(Relaxed));
    }
}

#[test]
fn released_sidechain_stereo_tables_and_unkeyed_restoration() {
    if option_env!("RIZZ_VST3_LAYOUTS") == Some("1") {
        return;
    }
    // Each non-null channel has four samples; malformed cases only remove
    // entries or pointers. Keep native tables alive through both activations.
    unsafe {
        let c = instance(2);
        let p = c.cast::<IAudioProcessor>().unwrap();
        let mut setup = ProcessSetup {
            sampleRate: 48000.,
            maxSamplesPerBlock: 4,
            ..zeroed()
        };
        assert_eq!(p.setupProcessing(&mut setup), kResultOk);
        assert_eq!(c.setActive(1), kResultFalse);
        assert_eq!(c.activateBus(AUDIO, INPUT, 1, 1), kResultOk);
        assert_eq!(c.setActive(1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, INPUT, 1, 0), kInvalidArgument);
        assert_eq!(p.setProcessing(1), kResultOk);
        let mut main_l = [1., -0., -0.5, 0.25];
        let mut main_r = [-1., 0.5, 0., -0.25];
        let mut key_l = [-1., 0.5, 0., 1.];
        let mut key_r = [0., -1., 0.25, 0.5];
        let mut left = [0.; 4];
        let mut right = [0.; 4];
        let mut main = [main_l.as_mut_ptr(), main_r.as_mut_ptr()];
        let mut key = [key_l.as_mut_ptr(), key_r.as_mut_ptr()];
        let mut bad = [key[0], null_mut()];
        let mut out = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut inputs = [bus(&mut main), zeroed()];
        let mut output = bus(&mut out);
        let mut data = ProcessData {
            numSamples: 4,
            numInputs: 1,
            numOutputs: 1,
            inputs: inputs.as_mut_ptr(),
            outputs: &mut output,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kInvalidArgument);
        data.numInputs = 2;
        for invalid in [
            zeroed(),
            AudioBusBuffers {
                numChannels: 2,
                ..zeroed()
            },
            bus(&mut bad),
        ] {
            inputs[1] = invalid;
            data.inputs = inputs.as_mut_ptr();
            assert_eq!(p.process(&mut data), kInvalidArgument);
        }
        inputs[1] = bus(&mut key);
        data.inputs = inputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.25, 0.125, -0.25, 0.375]);
        assert_eq!(right, [-0.5, 0., 0.0625, 0.]);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.activateBus(AUDIO, INPUT, 1, 0), kResultOk);
        assert_eq!(c.setActive(1), kResultOk);
        assert_eq!(p.setProcessing(1), kResultOk);
        assert_eq!(p.process(&mut data), kInvalidArgument);
        inputs[1] = zeroed();
        data.inputs = inputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(
            left.map(f32::to_bits),
            [0.5, -0., -0.25, 0.125].map(f32::to_bits)
        );
        assert_eq!(right, [-0.5, 0.25, 0., -0.125]);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn released_auxes_require_independent_deactivation_and_empty_entries() {
    if option_env!("RIZZ_VST3_LAYOUTS") == Some("1") {
        return;
    }
    unsafe {
        let c = instance(6);
        let p = c.cast::<IAudioProcessor>().unwrap();
        let mut left = [1.; 4];
        let mut right = [0.5; 4];
        let mut main = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out_channels = main;
        let mut inputs = [bus(&mut main), zeroed(), zeroed()];
        let mut outputs = [bus(&mut out_channels), zeroed()];
        let mut data = ProcessData {
            numSamples: 4,
            numInputs: 3,
            numOutputs: 2,
            inputs: inputs.as_mut_ptr(),
            outputs: outputs.as_mut_ptr(),
            ..zeroed()
        };
        for i in 1..3 {
            assert_eq!(c.activateBus(AUDIO, INPUT, i, 0), kResultOk);
        }
        assert_eq!(p.process(&mut data), kInvalidArgument);
        assert_eq!(c.activateBus(AUDIO, OUTPUT, 1, 0), kResultOk);
        assert_eq!(c.setActive(1), kResultOk);
        data.numInputs = 2;
        assert_eq!(p.process(&mut data), kInvalidArgument);
        data.numInputs = 3;
        let mut channel = null_mut();
        inputs[1].__field0.channelBuffers32 = &mut channel;
        data.inputs = inputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kInvalidArgument);
        inputs[1] = zeroed();
        data.inputs = inputs.as_mut_ptr();
        outputs[1].numChannels = 2;
        data.outputs = outputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kInvalidArgument);
        outputs[1].numChannels = 0;
        data.outputs = outputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.5; 4]);
        assert_eq!(right, [0.25; 4]);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn released_multiout_plays_notes_on_the_primary_output() {
    if option_env!("RIZZ_VST3_LAYOUTS") == Some("1") {
        return;
    }
    unsafe {
        let c = instance(3);
        let p = c.cast::<IAudioProcessor>().unwrap();
        assert_eq!(c.activateBus(EVENT, INPUT, 0, 1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, OUTPUT, 0, 1), kResultOk);
        for i in 1..3 {
            assert_eq!(c.activateBus(AUDIO, OUTPUT, i, 0), kResultOk);
        }
        assert_eq!(c.setActive(1), kResultOk);
        let mut on: Event = zeroed();
        on.sampleOffset = 1;
        on.__field0.noteOn = NoteOnEvent {
            pitch: 60,
            velocity: 1.,
            noteId: 7,
            ..zeroed()
        };
        let events = ComWrapper::new(Events(vec![on]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = [9.; 4];
        let mut right = [9.; 4];
        let mut main = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut outputs = [bus(&mut main), zeroed(), zeroed()];
        let mut data = ProcessData {
            numSamples: 4,
            numOutputs: 3,
            outputs: outputs.as_mut_ptr(),
            inputEvents: events.as_ptr(),
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0., 0.5, 0.5, 0.5]);
        assert_eq!(right, left);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn optional_layout_inventory() {
    if option_env!("RIZZ_VST3_LAYOUTS") != Some("1") {
        return;
    }
    unsafe {
        // Expected audio inputs, outputs, and note inputs in factory order.
        for (index, ins, outs, notes) in [
            (2, 2, 1, 0), // key
            (3, 1, 1, 1), // auxiliary only
            (4, 0, 3, 1), // extra outs
            (5, 1, 1, 0), // changes on restore
            (6, 2, 1, 0), // second main
            (7, -1, 1, 0),
            (8, 2, 1, 0),  // activation failure
            (9, 1, 1, 0),  // declined but unchanged
            (10, 1, 1, 0), // passthrough
            (11, 1, 1, 0), // switches to notes on decline
            (12, 1, 1, 0), // I/O restart
            (13, 0, 1, 1), // dense feedback
            (14, 1, 1, 0), // width changes during setup
            (15, 1, 1, 0), // role changes during activation
            (16, 1, 1, 0), // parameter IDs change
            (17, 1, 1, 0), // width changes during activation
        ] {
            let c = instance(index);
            assert_eq!(c.getBusCount(AUDIO, INPUT), ins);
            assert_eq!(c.getBusCount(AUDIO, OUTPUT), outs);
            assert_eq!(c.getBusCount(EVENT, INPUT), notes);
            let mut info = zeroed();
            assert_ne!(c.getBusInfo(AUDIO, INPUT, ins, &mut info), kResultOk);
            if index == 3 {
                assert_eq!(c.getBusInfo(AUDIO, INPUT, 0, &mut info), kResultOk);
                assert_eq!(info.busType, BusTypes_::kAux as i32);
                assert_eq!(info.channelCount, 1);
            }
            assert_eq!(c.terminate(), kResultOk);
        }
    }
}

#[test]
fn rollback_then_retry_and_restore_layout() {
    if option_env!("RIZZ_VST3_LAYOUTS") != Some("1") {
        return;
    }
    unsafe {
        let c = instance(8);
        assert_eq!(c.activateBus(AUDIO, INPUT, 0, 1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, INPUT, 1, 0), kResultOk);
        assert_ne!(c.activateBus(AUDIO, OUTPUT, 0, 1), kResultOk);
        // Retrying without unwinding the main input must fail.
        assert_ne!(c.activateBus(AUDIO, INPUT, 0, 1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, INPUT, 0, 0), kResultOk);
        for _ in 0..2 {
            assert_eq!(c.activateBus(AUDIO, INPUT, 0, 1), kResultOk);
            assert_eq!(c.activateBus(AUDIO, INPUT, 1, 0), kResultOk);
            assert_eq!(c.activateBus(AUDIO, OUTPUT, 0, 1), kResultOk);
            assert_eq!(c.setActive(1), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.activateBus(AUDIO, OUTPUT, 0, 0), kResultOk);
            assert_eq!(c.activateBus(AUDIO, INPUT, 0, 0), kResultOk);
        }
        assert_eq!(c.terminate(), kResultOk);
        let c = instance(5);
        let stream = ComWrapper::new(Stream(Cell::new([0; 12])));
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(c.getState(ptr), kResultOk);
        assert_eq!(c.getBusCount(AUDIO, INPUT), 1);
        assert_eq!(c.setState(ptr), kResultOk);
        assert_eq!(c.getBusCount(AUDIO, INPUT), 2);
        let p = c.cast::<IAudioProcessor>().unwrap();
        let mut inputs = [SpeakerArr::kStereo, SpeakerArr::kMono];
        assert_ne!(
            p.setBusArrangements(inputs.as_mut_ptr(), 1, &mut 3, 1),
            kResultOk
        );
        assert_eq!(
            p.setBusArrangements(inputs.as_mut_ptr(), 2, &mut 3, 1),
            kResultOk
        );
        assert_eq!(c.terminate(), kResultOk);
        let c = instance(9);
        let p = c.cast::<IAudioProcessor>().unwrap();
        assert_ne!(p.setBusArrangements(&mut 3, 1, &mut 3, 1), kResultOk);
        let mut actual = 0;
        assert_eq!(p.getBusArrangement(OUTPUT, 0, &mut actual), kResultOk);
        assert_eq!(actual, SpeakerArr::kStereo);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn inactive_key_still_requires_table_and_latency_is_real() {
    if option_env!("RIZZ_VST3_LAYOUTS") != Some("1") {
        return;
    }
    unsafe {
        let c = instance(2);
        let p = c.cast::<IAudioProcessor>().unwrap();
        assert_eq!(p.getLatencySamples(), 0);
        assert_eq!(c.activateBus(AUDIO, INPUT, 0, 1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, OUTPUT, 0, 1), kResultOk);
        assert_ne!(c.setActive(1), kResultOk);
        assert_eq!(c.activateBus(AUDIO, INPUT, 1, 0), kResultOk);
        assert_eq!(c.setActive(1), kResultOk);
        assert_eq!(p.getLatencySamples(), 1);
        let mut left = [1., 0., 0.];
        let mut right = [-0.5, 0., 0.];
        let mut main = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out_channels = main;
        let mut inputs = [bus(&mut main), zeroed()];
        let mut output = bus(&mut out_channels);
        let mut data = ProcessData {
            numSamples: 3,
            numInputs: 1,
            numOutputs: 1,
            inputs: inputs.as_mut_ptr(),
            outputs: &mut output,
            ..zeroed()
        };
        assert_ne!(p.process(&mut data), kResultOk);
        data.numInputs = 2;
        inputs[1].numChannels = 1;
        assert_ne!(p.process(&mut data), kResultOk);
        let mut null_channel = null_mut();
        inputs[1].__field0.channelBuffers32 = &mut null_channel;
        data.inputs = inputs.as_mut_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0., 0.5, 0.]);
        assert_eq!(right, [0., -0.25, 0.]);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn multi_keeps_indices_and_writes_distinct_active_outputs() {
    if option_env!("RIZZ_VST3_LAYOUTS") != Some("1") {
        return;
    }
    unsafe {
        let c = instance(4);
        let p = c.cast::<IAudioProcessor>().unwrap();
        assert_eq!(c.activateBus(EVENT, INPUT, 0, 1), kResultOk);
        for i in 0..3 {
            assert_eq!(c.activateBus(AUDIO, OUTPUT, i, 1), kResultOk);
        }
        assert_eq!(c.setActive(1), kResultOk);
        let mut samples = [[9.; 2]; 5];
        let [a, b, d, e, f] = samples.each_mut().map(|s| s.as_mut_ptr());
        let mut main = [a, b];
        let mut extra = [e, f];
        let mut mono = [d, null_mut()];
        let mut outputs = [bus(&mut main), bus(&mut mono), bus(&mut extra)];
        let mut data = ProcessData {
            numSamples: 2,
            numOutputs: 3,
            outputs: outputs.as_mut_ptr(),
            ..zeroed()
        };
        assert_ne!(p.process(&mut data), kResultOk);
        outputs[1].numChannels = 1;
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(
            samples,
            [[0.; 2], [0.; 2], [0.125; 2], [0.25; 2], [-0.25; 2]]
        );
        assert_eq!(outputs[0].silenceFlags, 3);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

struct Stream(Cell<[u8; 12]>);
impl Class for Stream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for Stream {
    unsafe fn read(&self, buf: *mut c_void, n: i32, count: *mut i32) -> tresult {
        if n != 12 {
            return kResultFalse;
        }
        unsafe {
            buf.cast::<[u8; 12]>().write(self.0.get());
            count.write(n);
        }
        kResultOk
    }
    unsafe fn write(&self, buf: *mut c_void, n: i32, count: *mut i32) -> tresult {
        if n != 12 {
            return kResultFalse;
        }
        unsafe {
            self.0.set(buf.cast::<[u8; 12]>().read());
            count.write(n);
        }
        kResultOk
    }
    unsafe fn seek(&self, _: i64, _: i32, _: *mut i64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _: *mut i64) -> tresult {
        kNotImplemented
    }
}

#[test]
fn component_and_controller_state_round_trip_and_reject_wrong_class() {
    unsafe {
        let stream = ComWrapper::new(Stream(Cell::new([0; 12])));
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        for (index, id, tag) in [(0, 1, b"RFG1"), (1, 2, b"RFS1")] {
            let c = instance(index);
            let ctrl = c.cast::<IEditController>().unwrap();
            assert_ne!(c.setState(ptr), kResultOk);
            assert_eq!(ctrl.getParamNormalized(id), 0.5);
            assert_eq!(ctrl.setParamNormalized(id, 0.375), kResultOk);
            assert_eq!(c.getState(ptr), kResultOk);
            assert_eq!(&stream.0.get()[..4], tag);
            assert_eq!(ctrl.setParamNormalized(id, 0.0), kResultOk);
            assert_eq!(ctrl.setComponentState(ptr), kResultOk);
            assert_eq!(ctrl.getParamNormalized(id), 0.375);
            assert_eq!(ctrl.getState(ptr), kResultOk);
            let other = instance(index);
            assert_eq!(other.setState(ptr), kResultOk);
            assert_eq!(
                other
                    .cast::<IEditController>()
                    .unwrap()
                    .getParamNormalized(id),
                0.375
            );
            assert_eq!(other.terminate(), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
        }
    }
}

struct Queue(u32, &'static [(i32, f64)]);
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 {
        self.0
    }
    unsafe fn getPointCount(&self) -> i32 {
        self.1.len() as i32
    }
    unsafe fn getPoint(&self, i: i32, offset: *mut i32, value: *mut f64) -> tresult {
        let Some(&(frame, v)) = self.1.get(i as usize) else {
            return kResultFalse;
        };
        unsafe {
            offset.write(frame);
            value.write(v);
        }
        kResultOk
    }
    unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
        kNotImplemented
    }
}

struct Changes(ComPtr<IParamValueQueue>);
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        1
    }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue {
        if i == 0 { self.0.as_ptr() } else { null_mut() }
    }
    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut i32) -> *mut IParamValueQueue {
        null_mut()
    }
}

fn changes(id: u32, points: &'static [(i32, f64)]) -> ComPtr<IParameterChanges> {
    let queue = ComWrapper::new(Queue(id, points)).to_com_ptr().unwrap();
    ComWrapper::new(Changes(queue)).to_com_ptr().unwrap()
}

fn bus(channels: &mut [*mut f32; 2]) -> AudioBusBuffers {
    AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: channels.as_mut_ptr(),
        },
    }
}

#[test]
fn in_place_gain_handles_ramps_steps_and_empty_flush() {
    unsafe {
        let c = instance(0);
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        let flush = changes(1, &[(0, 0.0)]);
        let mut data: ProcessData = zeroed();
        data.inputParameterChanges = flush.as_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(ctrl.getParamNormalized(1), 0.0);
        let points = changes(1, &[(3, 1.0), (4, 0.25), (5, f64::NAN)]);
        let mut left = [1.0; 6];
        let mut right = [-0.5; 6];
        let mut buffers = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut out_channels = buffers;
        let mut input = bus(&mut buffers);
        let mut output = bus(&mut out_channels);
        data.numSamples = 6;
        data.numInputs = 1;
        data.inputs = &mut input;
        data.numOutputs = 1;
        data.outputs = &mut output;
        data.inputParameterChanges = points.as_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.25, 0.5, 0.75, 1.0, 0.25, 0.25]);
        assert_eq!(right, [-0.125, -0.25, -0.375, -0.5, -0.125, -0.125]);
        assert_eq!(ctrl.getParamNormalized(1), 0.25);
        assert_eq!(c.terminate(), kResultOk);
    }
}

struct Events(Vec<Event>);
impl Class for Events {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getEvent(&self, i: i32, e: *mut Event) -> tresult {
        let Some(event) = self.0.get(i as usize) else {
            return kResultFalse;
        };
        unsafe {
            e.write(*event);
        }
        kResultOk
    }
    unsafe fn addEvent(&self, _: *mut Event) -> tresult {
        kNotImplemented
    }
}

#[test]
fn synth_holds_across_blocks_and_releases_at_matching_offset() {
    unsafe {
        let c = instance(1);
        let p = c.cast::<IAudioProcessor>().unwrap();
        let mut on: Event = zeroed();
        on.sampleOffset = 1;
        on.__field0.noteOn = NoteOnEvent {
            pitch: 64,
            velocity: 0.75,
            noteId: 5,
            ..zeroed()
        };
        let off = |sample, id| Event {
            r#type: 1,
            sampleOffset: sample,
            __field0: Event__type0 {
                noteOff: NoteOffEvent {
                    pitch: 64,
                    noteId: id,
                    ..zeroed()
                },
            },
            ..zeroed()
        };
        let start = ComWrapper::new(Events(vec![on, off(3, 4)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let stop = ComWrapper::new(Events(vec![off(2, 5)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let points = changes(2, &[(1, 0.5), (2, 1.0)]);
        let mut left = [9.0; 4];
        let mut right = [9.0; 4];
        let mut buffers = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut buffers);
        let mut data = ProcessData {
            numSamples: 4,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: start.as_ptr(),
            inputParameterChanges: points.as_ptr(),
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.0, 0.375, 0.75, 0.75]);
        assert_eq!(right, left);
        data.inputParameterChanges = null_mut();
        data.inputEvents = stop.as_ptr();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.75, 0.75, 0.0, 0.0]);
        assert_eq!(right, left);
        data.inputEvents = null_mut();
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(left, [0.0; 4]);
        assert_eq!(output.silenceFlags, 3);
        assert_eq!(c.terminate(), kResultOk);
    }
}
