use super::*;

const FLOAT: i32 = SymbolicSampleSizes_::kSample32 as i32;
const STEREO: SpeakerArrangement = SpeakerArr::kStereo;

// Host storage (including each queue and event list) lives through process().
// ComRef borrows it without reference-count traffic on the render thread.
fn points(
    changes: Option<ComRef<'_, IParameterChanges>>,
    id: ParamID,
    frames: i32,
) -> impl Iterator<Item = (i32, f64)> {
    let queue = changes.and_then(|changes| unsafe {
        (0..changes.getParameterCount()).find_map(|i| {
            ComRef::from_raw(changes.getParameterData(i)).filter(|q| q.getParameterId() == id)
        })
    });
    queue.into_iter().flat_map(move |q| unsafe {
        (0..q.getPointCount()).filter_map(move |i| {
            let (mut offset, mut value) = (0, 0.0);
            (q.getPoint(i, &mut offset, &mut value) == kResultOk
                && (0..frames.max(1)).contains(&offset)
                && (0.0..=1.0).contains(&value))
            .then_some((offset, value))
        })
    })
}

fn notes(events: Option<ComRef<'_, IEventList>>, frames: i32) -> impl Iterator<Item = Event> {
    events.into_iter().flat_map(move |list| unsafe {
        (0..list.getEventCount()).filter_map(move |i| {
            let mut e: Event = std::mem::zeroed();
            (list.getEvent(i, &mut e) == kResultOk
                && e.busIndex == 0
                && (0..frames).contains(&e.sampleOffset))
            .then_some(e)
        })
    })
}

// Pack a monophonic note key and velocity into one atomic snapshot. Negative
// keys encode channel and pitch when the host supplies no note identifier.
fn key(id: i32, channel: i16, pitch: i16) -> u64 {
    let key = if id == -1 {
        -1 - i32::from(channel) * 128 - i32::from(pitch)
    } else {
        id
    };
    (key as u64) << 32
}

fn apply(voice: &mut u64, e: Event) {
    use Event_::EventTypes_::{kNoteOffEvent, kNoteOnEvent};
    // Read only the union member selected by the event discriminator.
    if e.r#type == kNoteOnEvent as u16 {
        let n = unsafe { e.__field0.noteOn };
        if (0.0..=1.0).contains(&n.velocity) {
            *voice = key(n.noteId, n.channel, n.pitch) | u64::from(n.velocity.to_bits());
        }
    } else if e.r#type == kNoteOffEvent as u16 {
        let n = unsafe { e.__field0.noteOff };
        if *voice >> 32 == key(n.noteId, n.channel, n.pitch) >> 32 {
            *voice = 0;
        }
    }
}

// The host supplies two valid planar buffers of numSamples floats. Retain raw
// pointers so an in-place input/output pair never creates aliased Rust slices.
unsafe fn stereo(bus: *mut AudioBusBuffers) -> Option<[*mut f32; 2]> {
    let bus = unsafe { bus.as_ref()? };
    if bus.numChannels != 2 {
        return None;
    }
    let channels = unsafe { bus.__field0.channelBuffers32 };
    if channels.is_null() {
        return None;
    }
    let pair = unsafe { channels.cast::<[*mut f32; 2]>().read() };
    pair.iter().all(|p| !p.is_null()).then_some(pair)
}

impl IAudioProcessorTrait for Plugin {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        ins: i32,
        outputs: *mut SpeakerArrangement,
        outs: i32,
    ) -> tresult {
        // Steinberg: arrays cover every bus. A host omitting auxiliary buses
        // has not implemented the negotiation contract.
        if ins != self.class.inputs || outs != self.class.outputs {
            return kResultFalse;
        }
        if self.class.mono {
            return kResultFalse;
        }
        let main_in_ok = ins == 0 || unsafe { inputs.as_ref() } == Some(&STEREO);
        let main_out_ok = outs == 0 || unsafe { outputs.as_ref() } == Some(&STEREO);
        if main_in_ok && main_out_ok {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if arr.is_null() || !(0..self.bus_count(AUDIO, dir)).contains(&index) {
            return kInvalidArgument;
        }
        let arrangement = if self.class.mono {
            SpeakerArr::kMono
        } else {
            STEREO
        };
        unsafe { arr.write(arrangement) };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == FLOAT {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }
    unsafe fn getTailSamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        let Some(setup) = (unsafe { setup.as_ref() }) else {
            return kInvalidArgument;
        };
        if setup.symbolicSampleSize == FLOAT
            && setup.maxSamplesPerBlock > 0
            && setup.sampleRate.is_finite()
            && setup.sampleRate > 0.0
        {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        if state == 0 {
            self.voice.store(0, Relaxed);
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Some(data) = (unsafe { data.as_ref() }) else {
            return kInvalidArgument;
        };
        let frames = data.numSamples;
        if frames < 0 || data.symbolicSampleSize != FLOAT {
            return kInvalidArgument;
        }
        let changes = unsafe { ComRef::from_raw(data.inputParameterChanges) };
        let mut automation = points(changes, self.class.id, frames);
        // A parameter flush need not supply any audio buffers.
        if frames == 0
            || !self.audio_out[0].load(Relaxed)
            || (data.numInputs == 0 && data.numOutputs == 0)
        {
            if let Some((_, value)) = automation.last() {
                self.param.store(value.to_bits(), Relaxed);
            }
            return kResultOk;
        }
        // CR-006 contract: one entry per bus, exactly the reported counts.
        if data.numInputs != self.class.inputs || data.numOutputs != self.class.outputs {
            return kInvalidArgument;
        }
        // Deactivated buses must carry zero channels and no buffers; only
        // main buses are active, since the strict fixture refuses aux
        // activation. An input entry is present only when input buses exist.
        for (entries, count, dir) in [
            (data.inputs, data.numInputs, INPUT),
            (data.outputs, data.numOutputs, OUTPUT),
        ] {
            if count == 0 {
                continue;
            }
            if entries.is_null() {
                return kInvalidArgument;
            }
            for i in 0..count {
                let entry = unsafe { entries.add(i as usize).as_ref() };
                let Some(entry) = entry else {
                    return kInvalidArgument;
                };
                // Active buses carry their full channel count with valid
                // buffers; inactive buses carry none.
                let active = self
                    .activation(AUDIO, dir, i)
                    .is_some_and(|bus| bus.load(Relaxed));
                let expect = if active {
                    if self.class.mono {
                        1
                    } else {
                        2
                    }
                } else {
                    0
                };
                if entry.numChannels != expect {
                    return kInvalidArgument;
                }
                if entry.numChannels == 0 && !unsafe { entry.__field0.channelBuffers32 }.is_null() {
                    return kInvalidArgument;
                }
            }
        }
        let enabled = if self.class.synth {
            self.events_in.load(Relaxed)
        } else {
            self.audio_in[0].load(Relaxed)
        };
        let Some([left, right]) = (unsafe { stereo(data.outputs) }) else {
            return kInvalidArgument;
        };
        let inputs = if !self.class.synth && enabled {
            if data.numInputs < 1 {
                return kInvalidArgument;
            }
            let Some(pair) = (unsafe { stereo(data.inputs) }) else {
                return kInvalidArgument;
            };
            Some(pair)
        } else {
            None
        };
        let list = if self.class.synth && enabled {
            unsafe { ComRef::from_raw(data.inputEvents) }
        } else {
            None
        };
        let mut events = notes(list, frames).peekable();
        let mut voice = self.voice.load(Relaxed);
        let mut silent = 3u64;
        // VST linear segments start at the previous block's final sample (-1).
        let mut previous = (-1, self.value());
        let mut next = automation.next();
        for i in 0..frames {
            while let Some(point) = next.filter(|p| p.0 <= i) {
                previous = point;
                next = automation.next();
            }
            let (start, value) = previous;
            let gain = match next {
                Some((end, target)) => {
                    value + (target - value) * f64::from(i - start) / f64::from(end - start)
                }
                None => value,
            } as f32;
            while let Some(e) = events.next_if(|e| e.sampleOffset <= i) {
                apply(&mut voice, e);
            }
            let j = i as usize;
            let (l, r) = if let Some([a, b]) = inputs {
                unsafe { (*a.add(j) * gain, *b.add(j) * gain) }
            } else {
                let sample = f32::from_bits(voice as u32) * gain;
                (sample, sample)
            };
            unsafe {
                left.add(j).write(l);
                right.add(j).write(r);
            }
            if l != 0.0 {
                silent &= !1;
            }
            if r != 0.0 {
                silent &= !2;
            }
        }
        unsafe {
            (*data.outputs).silenceFlags = silent;
        }
        self.voice.store(voice, Relaxed);
        if previous.0 >= 0 {
            self.param.store(previous.1.to_bits(), Relaxed);
        }
        kResultOk
    }
}
