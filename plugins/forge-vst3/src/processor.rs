use super::*;

pub(super) fn flush_automation_params(
    params: &[AtomicU64; PARAM_COUNT],
    automation: &AutomationBlock,
    frames: i32,
    patch_changed: bool,
) {
    if patch_changed {
        // Automation captured for the outgoing patch must not overwrite the
        // replacement patch's prepared parameter values.
        return;
    }
    for (index, param) in params.iter().enumerate() {
        let value = automation.final_value(index, frames);
        let current = f64::from_bits(param.load(Relaxed));
        // A control-thread write made while this block was being processed is
        // the next block's initial value. Do not overwrite it with this block's
        // stale snapshot. Explicit host automation points still win for the
        // block they describe.
        if automation.count[index] > 0 || current == automation.initial[index] {
            param.store(value.to_bits(), Relaxed);
        }
    }
}

fn push_adapter(render: &mut RenderState, event: AdapterEvent) {
    if render.adapter_events.len() < MAX_HOST_EVENTS {
        render.adapter_events.push(event);
    } else {
        render.dropped_events += 1;
    }
}

fn push_live(render: &mut RenderState, sample: u32, gate: LiveGate) {
    if render.live_events.len() < MAX_LIVE_EVENTS {
        render.live_events.push(LiveEvent { sample, gate });
    } else {
        render.dropped_events += 1;
    }
}

impl RenderState {
    fn note_on(&mut self, sample: u32, channel: u8, pitch: u8, note_id: i32, velocity: f32) {
        let key = Lanes::key(channel, pitch);
        let existing = self.lanes.lane_for(key, note_id);
        if existing != u8::MAX {
            let lane = existing;
            push_live(self, sample, LiveGate::NoteOff { lane });
            self.lanes.sustained[usize::from(lane)] = false;
            push_live(
                self,
                sample,
                LiveGate::NoteOn {
                    lane,
                    key: pitch,
                    velocity,
                },
            );
            return;
        }
        let (lane, victim) = self.lanes.allocate(key, note_id);
        if victim == Some(lane) {
            push_live(self, sample, LiveGate::NoteOff { lane });
        }
        self.lanes.sustained[usize::from(lane)] = false;
        push_live(
            self,
            sample,
            LiveGate::NoteOn {
                lane,
                key: pitch,
                velocity,
            },
        );
    }

    fn note_off(&mut self, sample: u32, channel: u8, pitch: u8, note_id: i32) {
        let key = Lanes::key(channel, pitch);
        let lane = self.lanes.lane_for(key, note_id);
        if lane == u8::MAX {
            return;
        }
        if self.lanes.sustain {
            self.lanes.sustained[usize::from(lane)] = true;
            // The key is no longer held even though the lane's release is
            // deferred. Retriggering the same key must allocate another lane
            // instead of cutting off the sustained voice.
            if self.lanes.key_lane[key] == lane {
                self.lanes.key_lane[key] = u8::MAX;
            }
        } else {
            self.lanes.release_lane(lane);
            push_live(self, sample, LiveGate::NoteOff { lane });
        }
    }

    fn sustain(&mut self, sample: u32, on: bool) {
        self.lanes.sustain = on;
        if on {
            return;
        }
        for lane in 0..32u8 {
            if !self.lanes.sustained[usize::from(lane)] {
                continue;
            }
            self.lanes.sustained[usize::from(lane)] = false;
            let key = self.lanes.lane_key[usize::from(lane)];
            if key != u16::MAX {
                if self.lanes.key_lane[usize::from(key).min(2047)] == lane {
                    self.lanes.key_lane[usize::from(key).min(2047)] = u8::MAX;
                }
                self.lanes.lane_key[usize::from(lane)] = u16::MAX;
                self.lanes.lane_note_id[usize::from(lane)] = -1;
            }
            push_live(self, sample, LiveGate::NoteOff { lane });
        }
    }

    fn all_notes_off(&mut self, sample: u32) {
        for lane in 0..32u8 {
            if self.lanes.lane_key[usize::from(lane)] == u16::MAX {
                continue;
            }
            if self.lanes.sustain {
                self.lanes.sustained[usize::from(lane)] = true;
                let key = self.lanes.lane_key[usize::from(lane)];
                if self.lanes.key_lane[usize::from(key).min(2047)] == lane {
                    self.lanes.key_lane[usize::from(key).min(2047)] = u8::MAX;
                }
            } else {
                self.lanes.release_lane(lane);
                push_live(self, sample, LiveGate::NoteOff { lane });
            }
        }
    }

    fn panic(&mut self, sample: u32) {
        self.lanes.clear();
        push_live(self, sample, LiveGate::Panic);
    }

    fn control_events(&mut self, frames: i32) {
        self.control_events.clear();
        let automation = &self.automation;
        let initial_sustain = automation.initial[SUSTAIN] >= 0.5;
        let mut sustain = self.lanes.sustain;
        if initial_sustain != sustain {
            self.control_events.push(AdapterEvent::Sustain {
                sample: 0,
                on: initial_sustain,
            });
            sustain = initial_sustain;
        }
        for &(offset, value) in automation.points[SUSTAIN][..automation.count[SUSTAIN]].iter() {
            let on = value >= 0.5;
            if on != sustain {
                if self.control_events.len() < MAX_CONTROL_EVENTS {
                    self.control_events.push(AdapterEvent::Sustain {
                        sample: offset as u32,
                        on,
                    });
                }
                sustain = on;
            }
        }
        let initial_all_notes = automation.initial[ALL_NOTES_OFF] >= 0.5;
        if initial_all_notes && !self.all_notes_level {
            self.control_events
                .push(AdapterEvent::AllNotesOff { sample: 0 });
        }
        for &(offset, _) in
            automation.points[ALL_NOTES_OFF][..automation.count[ALL_NOTES_OFF]].iter()
        {
            // Like all-sound-off, MIDI all-notes-off conventionally carries
            // value zero. Explicit points are momentary triggers.
            if self.control_events.len() < MAX_CONTROL_EVENTS {
                self.control_events.push(AdapterEvent::AllNotesOff {
                    sample: offset as u32,
                });
            }
        }
        let initial_panic = automation.initial[PANIC] >= 0.5;
        if initial_panic && !self.panic_level {
            self.control_events.push(AdapterEvent::Panic { sample: 0 });
        }
        for &(offset, _) in automation.points[PANIC][..automation.count[PANIC]].iter() {
            // MIDI all-notes-off/all-sound-off conventionally carries value
            // zero. As a momentary action, every explicit host point is the
            // trigger; the parameter value is only edge-compatible state for
            // direct controller writes.
            if self.control_events.len() < MAX_CONTROL_EVENTS {
                self.control_events.push(AdapterEvent::Panic {
                    sample: offset as u32,
                });
            }
        }
        self.control_events
            .sort_unstable_by_key(|e| (e.sample(), matches!(e, AdapterEvent::Panic { .. }) as u8));
        self.control_events.retain(|e| (e.sample() as i32) < frames);
    }

    fn merge_and_convert(&mut self, frames: i32) {
        self.control_events(frames);
        self.live_events.clear();
        let mut host = 0;
        let mut control = 0;
        while host < self.adapter_events.len() || control < self.control_events.len() {
            let use_control = match (
                self.adapter_events.get(host),
                self.control_events.get(control),
            ) {
                (Some(h), Some(c)) => c.sample() <= h.sample(),
                (None, Some(_)) => true,
                _ => false,
            };
            let event = if use_control {
                control += 1;
                self.control_events[control - 1]
            } else {
                host += 1;
                self.adapter_events[host - 1]
            };
            match event {
                AdapterEvent::NoteOn {
                    sample,
                    channel,
                    pitch,
                    note_id,
                    velocity,
                } => self.note_on(sample, channel, pitch, note_id, velocity),
                AdapterEvent::NoteOff {
                    sample,
                    channel,
                    pitch,
                    note_id,
                } => self.note_off(sample, channel, pitch, note_id),
                AdapterEvent::Sustain { sample, on } => self.sustain(sample, on),
                AdapterEvent::AllNotesOff { sample } => self.all_notes_off(sample),
                AdapterEvent::Panic { sample } => self.panic(sample),
            }
        }
    }
}

unsafe fn parse_automation(
    changes: *mut IParameterChanges,
    automation: &mut AutomationBlock,
    frames: i32,
) {
    let Some(changes) = (unsafe { ComRef::from_raw(changes) }) else {
        return;
    };
    unsafe {
        for queue_index in 0..changes.getParameterCount().min(32) {
            let Some(queue) = ComRef::from_raw(changes.getParameterData(queue_index)) else {
                continue;
            };
            let Some(index) = param_index(queue.getParameterId()) else {
                continue;
            };
            if index == PROGRAM {
                // Program changes are structural patch swaps prepared on the
                // controller thread. They are intentionally not continuous
                // audio automation and must never allocate in this callback.
                continue;
            }
            for point in 0..queue.getPointCount().min(MAX_POINTS as i32) {
                let (mut offset, mut value) = (0, 0.);
                if queue.getPoint(point, &mut offset, &mut value) == kResultOk {
                    automation.push(index, offset, value, frames);
                }
            }
        }
    }
}

#[allow(clippy::unnecessary_cast)]
unsafe fn collect_events(render: &mut RenderState, list: *mut IEventList, frames: i32) {
    render.adapter_events.clear();
    let Some(list) = (unsafe { ComRef::from_raw(list) }) else {
        return;
    };
    unsafe {
        for index in 0..list.getEventCount().min(MAX_HOST_EVENTS as i32) {
            let mut event: Event = std::mem::zeroed();
            if list.getEvent(index, &mut event) != kResultOk
                || event.busIndex != 0
                || !(0..frames).contains(&event.sampleOffset)
            {
                continue;
            }
            let sample = event.sampleOffset as u32;
            match event.r#type as u32 {
                x if x == Event_::EventTypes_::kNoteOnEvent as u32 => {
                    let note = event.__field0.noteOn;
                    if !(0..=127).contains(&note.pitch) || !(0..16).contains(&note.channel) {
                        continue;
                    }
                    let channel = note.channel as u8;
                    let pitch = note.pitch as u8;
                    if note.velocity <= 0. {
                        push_adapter(
                            render,
                            AdapterEvent::NoteOff {
                                sample,
                                channel,
                                pitch,
                                note_id: note.noteId,
                            },
                        );
                    } else {
                        push_adapter(
                            render,
                            AdapterEvent::NoteOn {
                                sample,
                                channel,
                                pitch,
                                note_id: note.noteId,
                                velocity: note.velocity.min(1.),
                            },
                        );
                    }
                }
                x if x == Event_::EventTypes_::kNoteOffEvent as u32 => {
                    let note = event.__field0.noteOff;
                    if (0..=127).contains(&note.pitch) && (0..16).contains(&note.channel) {
                        push_adapter(
                            render,
                            AdapterEvent::NoteOff {
                                sample,
                                channel: note.channel as u8,
                                pitch: note.pitch as u8,
                                note_id: note.noteId,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

unsafe fn stereo_output(data: &mut ProcessData) -> Option<(*mut f32, *mut f32)> {
    if data.numOutputs < 1 || data.outputs.is_null() {
        return None;
    }
    let bus = unsafe { data.outputs.as_ref()? };
    if bus.numChannels != 2 {
        return None;
    }
    let channels = unsafe { bus.__field0.channelBuffers32 };
    if channels.is_null() {
        return None;
    }
    let pair = unsafe { channels.cast::<[*mut f32; 2]>().read() };
    (!pair[0].is_null() && !pair[1].is_null() && pair[0] != pair[1]).then_some((pair[0], pair[1]))
}

impl IAudioProcessorTrait for Plugin {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        ins: i32,
        outputs: *mut SpeakerArrangement,
        outs: i32,
    ) -> tresult {
        if ins != 0
            || outs != 1
            || outputs.is_null()
            || unsafe { *outputs } != SpeakerArr::kStereo
            || (!inputs.is_null() && ins != 0)
        {
            kResultFalse
        } else {
            kResultOk
        }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if dir != OUTPUT || index != 0 || arr.is_null() {
            return kInvalidArgument;
        }
        unsafe { arr.write(SpeakerArr::kStereo) };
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
        self.tail.load(Relaxed)
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        let Some(setup) = (unsafe { setup.as_ref() }) else {
            return kInvalidArgument;
        };
        if setup.symbolicSampleSize != FLOAT
            || setup.maxSamplesPerBlock <= 0
            || !setup.sampleRate.is_finite()
        {
            return kResultFalse;
        }
        let rate = setup.sampleRate.round() as u32;
        if !(44100..=192000).contains(&rate) || (setup.sampleRate - f64::from(rate)).abs() > 0.001 {
            return kResultFalse;
        }
        self.reclaim_retired();
        let Ok(mut control) = self.control.lock() else {
            return kResultFalse;
        };
        if control.sample_rate != rate {
            control.sample_rate = rate;
            control.dirty = true;
        }
        control.maxblock = setup.maxSamplesPerBlock as usize;
        let Ok(prepared) = control.prepare_render() else {
            return kResultFalse;
        };
        self.publish_render(prepared);
        self.tail.store(rate.saturating_mul(20), Relaxed);
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        self.processing.store(state != 0, Relaxed);
        if state == 0 {
            self.request_live_reset();
        }
        kResultOk
    }

    // Generated VST3 flag types differ between Linux and Windows targets.
    #[allow(clippy::unnecessary_cast)]
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let Some(data) = (unsafe { data.as_mut() }) else {
            return kInvalidArgument;
        };
        let frames = data.numSamples;
        if frames < 0 || data.symbolicSampleSize != FLOAT {
            return kInvalidArgument;
        }
        self.apply_published();
        let render = unsafe { &mut *self.render.get() };
        let reset_generation = self.reset_generation.load(Relaxed);
        if render.reset_generation != reset_generation {
            render.lanes.clear();
            if let Some(node) = &mut render.node {
                node.reset_live();
            }
            render.reset_generation = reset_generation;
        }
        if frames == 0 {
            // Hosts may flush parameter queues with a zero-frame, bufferless
            // process call. Consume that queue without requiring audio buses.
            let patch_generation = self.patch_generation.load(Acquire);
            render.automation.reset(&self.params);
            unsafe { parse_automation(data.inputParameterChanges, &mut render.automation, 0) };
            flush_automation_params(
                &self.params,
                &render.automation,
                0,
                patch_generation != self.patch_generation.load(Acquire),
            );
            // Momentary MIDI actions are commands even when their conventionally
            // zero value equals the prior parameter value. Convert them as a
            // notional one-sample control block and retire them immediately;
            // there is no audio frame on which they could otherwise be redelivered.
            render.adapter_events.clear();
            render.merge_and_convert(1);
            if let Some(node) = &mut render.node {
                node.apply_live_events(&render.live_events);
            }
            render.live_events.clear();
            render.all_notes_level = render.automation.final_value(ALL_NOTES_OFF, 0) >= 0.5;
            render.panic_level = render.automation.final_value(PANIC, 0) >= 0.5;
            return kResultOk;
        }
        let Some((left_ptr, right_ptr)) = (unsafe { stereo_output(data) }) else {
            return kInvalidArgument;
        };
        let len = frames as usize;
        let (left, right) = unsafe {
            (
                std::slice::from_raw_parts_mut(left_ptr, len),
                std::slice::from_raw_parts_mut(right_ptr, len),
            )
        };
        let patch_generation = self.patch_generation.load(Acquire);
        render.automation.reset(&self.params);
        unsafe { parse_automation(data.inputParameterChanges, &mut render.automation, frames) };
        if frames as usize > render.positions.len() {
            return kInvalidArgument;
        }
        let runnable = self.active.load(Relaxed)
            && self.processing.load(Relaxed)
            && self.audio_out.load(Relaxed);
        if !runnable {
            left.fill(0.);
            right.fill(0.);
            unsafe { (*data.outputs).silenceFlags = 3 };
            return kResultOk;
        }
        if self.events_in.load(Relaxed) {
            unsafe { collect_events(render, data.inputEvents, frames) };
        } else {
            render.adapter_events.clear();
        }
        // Host event lists are expected to be ordered, but do not trust that
        // contract in the render path. This stable insertion sort is bounded
        // by MAX_HOST_EVENTS and preserves same-sample ordering without the
        // allocation permitted inside Rust's stable sort.
        for index in 1..render.adapter_events.len() {
            let event = render.adapter_events[index];
            let mut place = index;
            while place > 0 && render.adapter_events[place - 1].sample() > event.sample() {
                render.adapter_events[place] = render.adapter_events[place - 1];
                place -= 1;
            }
            render.adapter_events[place] = event;
        }
        render.merge_and_convert(frames);

        let context = unsafe { data.processContext.as_ref() };
        let playing = context
            .is_some_and(|c| c.state & ProcessContext_::StatesAndFlags_::kPlaying as u32 != 0);
        let base = if playing {
            context.map_or(render.frame, |c| c.projectTimeSamples)
        } else {
            render.frame
        };
        if let Some(context) = context
            && context.state & ProcessContext_::StatesAndFlags_::kTempoValid as u32 != 0
            && let Some(node) = &mut render.node
        {
            if playing
                && context.state & ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid as u32
                    != 0
            {
                node.set_live_transport(context.tempo, base, context.projectTimeMusic);
            } else {
                node.set_live_tempo(context.tempo);
            }
        }
        for (index, position) in render.positions[..len].iter_mut().enumerate() {
            *position = base + index as i64;
        }
        render.frame = base + i64::from(frames);

        let Some(node) = &mut render.node else {
            left.fill(0.);
            right.fill(0.);
            return kResultFalse;
        };
        let mut hook = ControlHook::new(&render.automation);
        node.render_live(
            &render.positions[..len],
            &render.live_events,
            left,
            right,
            &mut hook,
        );
        flush_automation_params(
            &self.params,
            &render.automation,
            frames,
            patch_generation != self.patch_generation.load(Acquire),
        );
        render.all_notes_level = render.automation.final_value(ALL_NOTES_OFF, frames) >= 0.5;
        render.panic_level = render.automation.final_value(PANIC, frames) >= 0.5;
        unsafe { (*data.outputs).silenceFlags = 0 };
        kResultOk
    }
}
