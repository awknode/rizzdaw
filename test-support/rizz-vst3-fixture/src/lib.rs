//! Synthetic, headless host probes. A class implements all three interfaces on
//! one COM object. Host-owned pointers are borrowed for one ABI call only.

// The bindings use signed C++ enums on Windows, unsigned elsewhere.
#![cfg_attr(windows, allow(clippy::unnecessary_cast))]

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

mod controller;
mod processor;
#[cfg(test)]
mod tests;

const DEFAULT: f64 = 0.5;
const AUDIO: i32 = MediaTypes_::kAudio as i32;
const EVENT: i32 = MediaTypes_::kEvent as i32;
const INPUT: i32 = BusDirections_::kInput as i32;
const OUTPUT: i32 = BusDirections_::kOutput as i32;
#[cfg_attr(not(windows), allow(clippy::unnecessary_cast))]
const DEFAULT_ACTIVE: u32 = BusInfo_::BusFlags_::kDefaultActive as u32;

struct Descriptor {
    cid: TUID,
    name: &'static str,
    category: &'static str,
    synth: bool,
    id: ParamID,
    title: &'static str,
    tag: [u8; 4],
    // Audio bus topology (CR-006 host-negotiation coverage). The main bus is
    // index 0 in each direction; additional buses are auxiliaries the host
    // must deactivate. `mono` mains reject stereo arrangements.
    inputs: i32,
    outputs: i32,
    mono: bool,
}

const GAIN: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x4741494E, 1),
    name: "Rizz Fixture Gain",
    category: "Fx",
    synth: false,
    id: 1,
    title: "Gain",
    tag: *b"RFG1",
    inputs: 1,
    outputs: 1,
    mono: false,
};

const SYNTH: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x53594E54, 2),
    name: "Rizz Fixture Synth",
    category: "Instrument|Synth",
    synth: true,
    id: 2,
    title: "Level",
    tag: *b"RFS1",
    inputs: 0,
    outputs: 1,
    mono: false,
};

// Effect with a stereo sidechain input on aux bus 1 (like TDR Nova).
const SIDECHAIN: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x53434455, 3),
    name: "Rizz Fixture Sidechain",
    category: "Fx",
    synth: false,
    id: 3,
    title: "Gain",
    tag: *b"RFS3",
    inputs: 2,
    outputs: 1,
    mono: false,
};

// Instrument with three stereo outputs (like Surge XT / Kontakt).
const MULTIOUT: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x4D554C54, 4),
    name: "Rizz Fixture Multiout",
    category: "Instrument|Synth",
    synth: true,
    id: 4,
    title: "Level",
    tag: *b"RFM4",
    inputs: 0,
    outputs: 3,
    mono: false,
};

// Mono-only effect: negotiation can never yield stereo mains.
const MONO: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x4D4F4E4F, 5),
    name: "Rizz Fixture Mono",
    category: "Fx",
    synth: false,
    id: 5,
    title: "Gain",
    tag: *b"RFM5",
    inputs: 1,
    outputs: 1,
    mono: true,
};

// More input buses than any host bound permits (33 > MAX_HOST_BUSES).
const WIDE: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x57494445, 6),
    name: "Rizz Fixture Wide",
    category: "Fx",
    synth: false,
    id: 6,
    title: "Gain",
    tag: *b"RFW6",
    inputs: 33,
    outputs: 1,
    mono: false,
};

// Effect with several auxiliary input and output buses to deactivate.
const AUXES: Descriptor = Descriptor {
    cid: uid(0x52495A5A, 0x46585452, 0x41555845, 7),
    name: "Rizz Fixture Auxes",
    category: "Fx",
    synth: false,
    id: 7,
    title: "Gain",
    tag: *b"RFA7",
    inputs: 3,
    outputs: 2,
    mono: false,
};

static CLASSES: [Descriptor; 7] = [GAIN, SYNTH, SIDECHAIN, MULTIOUT, MONO, WIDE, AUXES];

fn ascii<const N: usize>(s: &str) -> [char8; N] {
    let mut buf = [0; N];
    for (dst, byte) in buf.iter_mut().take(N.saturating_sub(1)).zip(s.bytes()) {
        *dst = byte as char8;
    }
    buf
}

fn wide(s: &str) -> String128 {
    let mut buf = [0; 128];
    for (dst, unit) in buf.iter_mut().take(127).zip(s.encode_utf16()) {
        *dst = unit;
    }
    buf
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
pub extern "C" fn ModuleEntry(_: *mut c_void) -> bool {
    true
}

#[cfg(target_os = "linux")]
#[unsafe(no_mangle)]
pub extern "C" fn ModuleExit() -> bool {
    true
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn InitDll() -> bool {
    true
}

#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn ExitDll() -> bool {
    true
}

#[unsafe(no_mangle)]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory)
        .to_com_ptr::<IPluginFactory>()
        .map_or(null_mut(), ComPtr::into_raw)
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory2,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(PFactoryInfo {
                vendor: ascii("RizzDAW"),
                url: ascii(""),
                email: ascii(""),
                flags: 0,
            })
        };
        kResultOk
    }

    unsafe fn countClasses(&self) -> i32 {
        CLASSES.len() as i32
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let Some(class) = CLASSES.get(index as usize) else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(PClassInfo {
                cid: class.cid,
                cardinality: i32::MAX,
                category: ascii("Audio Module Class"),
                name: ascii(class.name),
            })
        };
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        if obj.is_null() {
            return kInvalidArgument;
        }
        unsafe { obj.write_unaligned(null_mut()) };
        if cid.is_null() || iid.is_null() {
            return kInvalidArgument;
        }
        // FIDString here is a binary 16-byte ID, not a C string. QueryInterface
        // adds the host reference before our temporary wrapper is dropped.
        let cid = unsafe { cid.cast::<TUID>().read_unaligned() };
        let Some(class) = CLASSES.iter().find(|c| c.cid == cid) else {
            return kNoInterface;
        };
        let plugin = ComWrapper::new(Plugin {
            class,
            param: AtomicU64::new(DEFAULT.to_bits()),
            voice: AtomicU64::new(0),
            audio_in: std::array::from_fn(|_| AtomicBool::new(true)),
            audio_out: std::array::from_fn(|_| AtomicBool::new(true)),
            events_in: AtomicBool::new(true),
        });
        let Some(base) = plugin.as_com_ref::<FUnknown>() else {
            return kNoInterface;
        };
        let ptr = base.as_ptr();
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast(), obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        let Some(class) = CLASSES.get(index as usize) else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(PClassInfo2 {
                cid: class.cid,
                cardinality: i32::MAX,
                category: ascii("Audio Module Class"),
                name: ascii(class.name),
                classFlags: 0,
                subCategories: ascii(class.category),
                vendor: ascii("RizzDAW"),
                version: ascii(env!("CARGO_PKG_VERSION")),
                sdkVersion: ascii("VST 3.8.0"),
            })
        };
        kResultOk
    }
}

struct Plugin {
    class: &'static Descriptor,
    param: AtomicU64,
    voice: AtomicU64,
    // Activation state per bus index. The strict fixture rejects activation
    // of auxiliary buses outright: a correct host activates main buses only.
    // Four slots cover every multi-bus fixture; WIDE never reaches activation.
    audio_in: [AtomicBool; 4],
    audio_out: [AtomicBool; 4],
    events_in: AtomicBool,
}

impl Class for Plugin {
    type Interfaces = (IComponent, IAudioProcessor, IEditController);
}

impl IPluginBaseTrait for Plugin {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl Plugin {
    fn bus_count(&self, media: MediaType, dir: BusDirection) -> i32 {
        match (media, dir) {
            (AUDIO, INPUT) => self.class.inputs,
            (AUDIO, OUTPUT) => self.class.outputs,
            (EVENT, INPUT) if self.class.synth => 1,
            _ => 0,
        }
    }

    fn activation(&self, media: MediaType, dir: BusDirection, index: i32) -> Option<&AtomicBool> {
        let index = index as usize;
        match (media, dir) {
            (AUDIO, INPUT) => self.audio_in.get(index),
            (AUDIO, OUTPUT) => self.audio_out.get(index),
            (EVENT, INPUT) if index == 0 && self.class.synth => Some(&self.events_in),
            _ => None,
        }
    }

    fn value(&self) -> f64 {
        f64::from_bits(self.param.load(Relaxed))
    }
}

impl IComponentTrait for Plugin {
    unsafe fn getControllerClassId(&self, _: *mut TUID) -> tresult {
        kResultFalse
    }
    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        self.bus_count(media, dir)
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        info: *mut BusInfo,
    ) -> tresult {
        if info.is_null() || !(0..self.bus_count(media, dir)).contains(&index) {
            return kInvalidArgument;
        }
        let (name, channels) = match (media, dir) {
            (EVENT, INPUT) => ("Notes", 16),
            _ if self.class.mono => ("Mono", 1),
            (AUDIO, INPUT) if index == 0 => ("Stereo In", 2),
            (AUDIO, INPUT) => ("Aux In", 2),
            _ if index == 0 => ("Stereo Out", 2),
            _ => ("Aux Out", 2),
        };
        let bus_type = if index == 0 {
            BusTypes_::kMain as i32
        } else {
            BusTypes_::kAux as i32
        };
        unsafe {
            info.write(BusInfo {
                mediaType: media,
                direction: dir,
                channelCount: channels,
                name: wide(name),
                busType: bus_type,
                flags: DEFAULT_ACTIVE,
            })
        };
        kResultOk
    }

    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        state: TBool,
    ) -> tresult {
        if !(0..self.bus_count(media, dir)).contains(&index) {
            return kInvalidArgument;
        }
        // Strictness is the point of the fixture: activating an auxiliary
        // bus means the host's deactivation logic is broken. Deactivation
        // always succeeds, including for never-activated buses.
        if state != 0 && index != 0 && media == AUDIO {
            return kResultFalse;
        }
        let Some(bus) = self.activation(media, dir, index) else {
            return kInvalidArgument;
        };
        bus.store(state != 0, Relaxed);
        if state == 0 {
            self.voice.store(0, Relaxed);
        }
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state == 0 {
            self.voice.store(0, Relaxed);
        }
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        self.restore(unsafe { ComRef::from_raw(stream) })
    }
    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        self.save(unsafe { ComRef::from_raw(stream) })
    }
}
