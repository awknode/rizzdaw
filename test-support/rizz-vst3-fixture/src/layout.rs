//! ABI cases. Released buses start active; optional probes start inactive
//! and require explicit host decisions.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Case {
    Stereo(i32, i32), // released input and output bus counts
    Mono,
    Key,
    Detector(i32),
    Aux,
    Multi,
    Change,
    Mandatory,
    Invalid,
    Fail,
    Decline,
    Pass,
    Switch,
    Restart,
    Feedback,
    SetupWidth,
    ActiveRole,
    ActiveWidth,
    Remap,
}

impl Case {
    pub(super) fn released(self) -> bool {
        matches!(self, Self::Stereo(..) | Self::Mono)
    }
}

pub(super) const fn descriptor(id: u32, name: &'static str, case: Case, synth: bool) -> Descriptor {
    Descriptor {
        cid: uid(0x52495A5A, 0x46585452, 0x42555353, id),
        name,
        case,
        synth,
        category: if synth { "Instrument|Synth" } else { "Fx" },
        id: if synth { 2 } else { 1 },
        title: if synth { "Level" } else { "Gain" },
        tag: [b'B', b'U', b'S', id as u8],
    }
}

#[derive(Default)]
pub(super) struct State {
    pub switched: AtomicBool,
    pub handler: std::cell::RefCell<Option<ComPtr<IComponentHandler>>>,
    pub active: AtomicBool,
    pub restored: AtomicBool,
    pub disabled: AtomicU64,
    pub failed: AtomicBool,
    pub pending: AtomicU64,
}

impl Plugin {
    pub(super) fn count(&self, media: MediaType, dir: BusDirection) -> i32 {
        let synth = self.class.synth
            && (self.class.case != Case::Switch || self.layout.switched.load(Relaxed));
        match (media, dir, self.class.case) {
            (AUDIO, INPUT, Case::Stereo(ins, _)) => ins,
            (AUDIO, OUTPUT, Case::Stereo(_, outs)) => outs,
            (AUDIO, INPUT, Case::Invalid) => -1,
            (AUDIO, INPUT, Case::Aux) => 1,
            (AUDIO, INPUT, Case::Key | Case::Detector(_) | Case::Fail | Case::Mandatory) => 2,
            (AUDIO, INPUT, Case::Change) if self.layout.restored.load(Relaxed) => 2,
            (AUDIO, INPUT, Case::Restart) if self.layout.switched.load(Relaxed) => 2,
            (AUDIO, OUTPUT, Case::Multi) => 3,
            (AUDIO, OUTPUT, _) => 1,
            (AUDIO, INPUT, _) => i32::from(!synth),
            (EVENT, INPUT, _) => i32::from(synth),
            _ => 0,
        }
    }

    pub(super) fn aux(&self, media: MediaType, dir: BusDirection, index: i32) -> bool {
        media == AUDIO
            && self.class.case != Case::Mandatory
            && (index != 0 || (dir == INPUT && self.class.case == Case::Aux))
    }

    pub(super) fn bus(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
    ) -> Option<&AtomicBool> {
        if !(0..self.count(media, dir)).contains(&index) {
            return None;
        }
        match (media, dir) {
            (AUDIO, INPUT) => self.audio_in.get(index as usize),
            (AUDIO, OUTPUT) => self.audio_out.get(index as usize),
            (EVENT, INPUT) => Some(&self.events_in),
            _ => None,
        }
    }

    pub(super) fn ready(&self) -> bool {
        if matches!(self.class.case, Case::Mandatory | Case::Invalid)
            || !self.input_enabled()
            || !self.audio_out[0].load(Relaxed)
        {
            return false;
        }
        for dir in [INPUT, OUTPUT] {
            for i in 0..self.count(AUDIO, dir) {
                if self.aux(AUDIO, dir, i)
                    && !self.bus(AUDIO, dir, i).is_some_and(|bus| bus.load(Relaxed))
                    && self.layout.disabled.load(Relaxed) & (1 << i) == 0
                {
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn arrangement(&self, dir: BusDirection, i: i32) -> SpeakerArrangement {
        if let Case::Detector(width) = self.class.case
            && dir == INPUT
            && i == 1
        {
            return if width == 1 {
                SpeakerArr::kMono
            } else {
                SpeakerArr::kStereo
            };
        }
        if self.class.case == Case::Mono
            || (self.class.case == Case::ActiveWidth
                && dir == OUTPUT
                && self.layout.active.load(Relaxed)
                && !self.layout.switched.load(Relaxed))
            || (!self.class.case.released() && self.aux(AUDIO, dir, i) && i != 2)
        {
            SpeakerArr::kMono
        } else {
            SpeakerArr::kStereo
        }
    }

    // SAFETY: the caller supplies ABI-sized tables and valid sample storage
    // for active channels. Never read sample data from an inactive bus.
    pub(super) unsafe fn check_tables(&self, data: &ProcessData) -> bool {
        let released = self.class.case.released();
        if !released && !self.layout.active.load(Relaxed) {
            return false;
        }
        for (dir, count, table) in [
            (INPUT, data.numInputs, data.inputs),
            (OUTPUT, data.numOutputs, data.outputs),
        ] {
            if count != self.count(AUDIO, dir) || (count > 0 && table.is_null()) {
                return false;
            }
            for i in 0..count {
                let Some(active) = self.bus(AUDIO, dir, i) else {
                    return false;
                };
                let active = active.load(Relaxed);
                let bus = unsafe { &mut *table.add(i as usize) };
                let channels = unsafe { bus.__field0.channelBuffers32 };
                if let Case::Detector(width) = self.class.case
                    && dir == INPUT
                    && i == 1
                {
                    if active {
                        if bus.numChannels != width
                            || channels.is_null()
                            || (0..width)
                                .any(|ch| unsafe { (*channels.add(ch as usize)).is_null() })
                        {
                            return false;
                        }
                    } else if bus.numChannels != 0 || !channels.is_null() {
                        return false;
                    }
                    continue;
                }
                if released {
                    // The release host must deactivate all auxiliaries and
                    // send an empty entry at each inactive bus index.
                    if active {
                        let width = if self.class.case == Case::Mono { 1 } else { 2 };
                        if i != 0 || bus.numChannels != width {
                            return false;
                        }
                    } else if bus.numChannels != 0 || !channels.is_null() {
                        return false;
                    }
                    continue;
                }
                if !self.aux(AUDIO, dir, i) {
                    continue;
                }
                if channels.is_null() || bus.numChannels != if i == 2 { 2 } else { 1 } {
                    return false;
                }
                if !active {
                    continue;
                }
                for ch in 0..bus.numChannels {
                    let ptr = unsafe { *channels.add(ch as usize) };
                    if ptr.is_null() {
                        return false;
                    }
                    for j in 0..data.numSamples as usize {
                        if dir == INPUT {
                            if unsafe { *ptr.add(j) } != 0. {
                                return false;
                            }
                        } else {
                            unsafe {
                                ptr.add(j)
                                    .write(if ch == 0 { 0.125 * i as f32 } else { -0.25 });
                            }
                        }
                    }
                }
                if dir == OUTPUT {
                    bus.silenceFlags = 0;
                }
            }
        }
        true
    }
}
