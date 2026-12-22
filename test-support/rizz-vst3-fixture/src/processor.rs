use super::*;

const FLOAT: i32 = SymbolicSampleSizes_::kSample32 as i32;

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
        if matches!(self.class.case, Case::Decline | Case::Mono) || self.layout.active.load(Relaxed)
        {
            return kResultFalse;
        }
        if self.class.case == Case::Switch {
            self.layout.switched.store(true, Relaxed);
            return kResultFalse;
        }
        for (dir, n, ptr) in [(INPUT, ins, inputs), (OUTPUT, outs, outputs)] {
            if n < 0 || n != self.count(AUDIO, dir) || (n != 0 && ptr.is_null()) {
                return kResultFalse;
            }
            // Released fixtures require a complete proposal but only negotiate
            // the main. The optional probes check each auxiliary as well.
            let checked = if self.class.case.released() {
                n.min(1)
            } else {
                n
            };
            for i in 0..checked {
                if unsafe { *ptr.add(i as usize) } != self.arrangement(dir, i) {
                    return kResultFalse;
                }
            }
        }
        kResultOk
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if arr.is_null() || self.bus(AUDIO, dir, index).is_none() {
            return kInvalidArgument;
        }
        unsafe { arr.write(self.arrangement(dir, index)) };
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
        u32::from(
            matches!(self.class.case, Case::Key | Case::Detector(_))
                && self.layout.active.load(Relaxed),
        )
    }
    unsafe fn getTailSamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if self.class.case == Case::SetupWidth {
            self.layout.switched.store(true, Relaxed);
        }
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
            self.layout.pending.store(0, Relaxed);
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
        let flush = frames == 0
            || !self.audio_out[0].load(Relaxed)
            || (data.numInputs == 0 && data.numOutputs == 0);
        if frames > 0
            && (!flush || !self.class.case.released())
            && !unsafe { self.check_tables(data) }
        {
            return kInvalidArgument;
        }
        let mut automation = points(changes, self.class.id, frames);
        if self.class.case == Case::Feedback {
            // Dense meter feedback; require the host to keep servicing it.
            let Some(output) = (unsafe { ComRef::from_raw(data.outputParameterChanges) }) else {
                return kInvalidArgument;
            };
            let mut index = 0;
            let Some(queue) =
                (unsafe { ComRef::from_raw(output.addParameterData(&self.class.id, &mut index)) })
            else {
                return kInvalidArgument;
            };
            for i in 0..frames {
                if unsafe { queue.addPoint(i, 0.25, &mut index) } != kResultOk {
                    return kResultFalse;
                }
            }
        }
        // A parameter flush need not supply any audio buffers.
        if flush {
            if let Some((_, value)) = automation.last() {
                self.param.store(value.to_bits(), Relaxed);
            }
            return kResultOk;
        }
        let enabled = self.input_enabled();
        let Some([left, right]) = (unsafe { stereo(data.outputs) }) else {
            return kInvalidArgument;
        };
        let inputs = if !self.class.synth && enabled {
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
        // Detector-only sidechain: attenuation follows the larger absolute
        // input. Anti-phase stereo distinguishes a genuine pair from mono.
        let detector = if let Case::Detector(width) = self.class.case
            && self.audio_in[1].load(Relaxed)
        {
            // SAFETY: check_tables verified the physical slot, exact width
            // and non-null buffers before the synchronous SDK processing call.
            unsafe {
                let ptrs = (*data.inputs.add(1)).__field0.channelBuffers32;
                Some([*ptrs, *ptrs.add(width as usize - 1)])
            }
        } else {
            None
        };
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
            let gain = if self.class.case == Case::Pass {
                1.0
            } else {
                gain
            };
            let (mut l, mut r) = if let Some([a, b]) = inputs {
                unsafe { (*a.add(j) * gain, *b.add(j) * gain) }
            } else {
                let sample = f32::from_bits(voice as u32) * gain;
                (sample, sample)
            };
            if let Some([a, b]) = detector {
                let amount = unsafe { (*a.add(j)).abs().max((*b.add(j)).abs()) };
                let multiplier = 1. - amount.min(1.);
                l *= multiplier;
                r *= multiplier;
            }
            if matches!(self.class.case, Case::Key | Case::Detector(_)) {
                let packed = u64::from(l.to_bits()) | (u64::from(r.to_bits()) << 32);
                let old = self.layout.pending.swap(packed, Relaxed);
                l = f32::from_bits(old as u32);
                r = f32::from_bits((old >> 32) as u32);
            }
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
