//! Optional ABI cases. Main buses always precede auxiliaries. The fixtures
//! start with every bus inactive and require explicit host decisions.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Case {
    Legacy,
    Key,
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
    extra: [AtomicBool; 3],
    pub active: AtomicBool,
    pub restored: AtomicBool,
    pub disabled: AtomicU64,
    pub failed: AtomicBool,
    pub pending: AtomicU64,
}

impl Plugin {
    pub(super) fn count(&self, media: MediaType, dir: BusDirection) -> i32 {
        match (media, dir, self.class.case) {
            (AUDIO, INPUT, Case::Invalid) => -1,
            (AUDIO, INPUT, Case::Aux) => 1,
            (AUDIO, INPUT, Case::Key | Case::Fail | Case::Mandatory) => 2,
            (AUDIO, INPUT, Case::Change) if self.layout.restored.load(Relaxed) => 2,
            (AUDIO, INPUT, Case::Restart) if self.layout.switched.load(Relaxed) => 2,
            (AUDIO, OUTPUT, Case::Multi) => 3,
            _ => i32::from(self.main_bus(media, dir).is_some()),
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
        if index != 0 || self.aux(media, dir, index) {
            self.layout.extra.get(index as usize)
        } else {
            self.main_bus(media, dir)
        }
    }

    pub(super) fn ready(&self) -> bool {
        if matches!(self.class.case, Case::Mandatory | Case::Invalid)
            || !self.input.load(Relaxed)
            || !self.output.load(Relaxed)
        {
            return false;
        }
        for dir in [INPUT, OUTPUT] {
            for i in 0..self.count(AUDIO, dir) {
                if self.aux(AUDIO, dir, i)
                    && !self.layout.extra[i as usize].load(Relaxed)
                    && self.layout.disabled.load(Relaxed) & (1 << i) == 0
                {
                    return false;
                }
            }
        }
        true
    }

    pub(super) fn arrangement(&self, dir: BusDirection, i: i32) -> SpeakerArrangement {
        if self.aux(AUDIO, dir, i) && i != 2 {
            SpeakerArr::kMono
        } else {
            SpeakerArr::kStereo
        }
    }

    // SAFETY: the caller supplies ABI-sized tables and valid sample storage
    // for active channels. Never read sample data from an inactive bus.
    pub(super) unsafe fn check_tables(&self, data: &ProcessData) -> bool {
        if !self.layout.active.load(Relaxed) {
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
                if !self.aux(AUDIO, dir, i) {
                    continue;
                }
                let bus = unsafe { &mut *table.add(i as usize) };
                let channels = unsafe { bus.__field0.channelBuffers32 };
                if channels.is_null() || bus.numChannels != if i == 2 { 2 } else { 1 } {
                    return false;
                }
                if !self.layout.extra[i as usize].load(Relaxed) {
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
