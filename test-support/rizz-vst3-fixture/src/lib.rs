//! Synthetic, headless host probes. A class implements all three interfaces on
//! one COM object. Host-owned pointers are borrowed for one ABI call only.

// The bindings use signed C++ enums on Windows, unsigned elsewhere.
#![cfg_attr(windows, allow(clippy::unnecessary_cast))]

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

mod controller;
mod layout;
use layout::Case;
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
    case: Case,
    cid: TUID,
    name: &'static str,
    category: &'static str,
    synth: bool,
    id: ParamID,
    title: &'static str,
    tag: [u8; 4],
}

const GAIN: Descriptor = Descriptor {
    case: Case::Stereo(1, 1),
    cid: uid(0x52495A5A, 0x46585452, 0x4741494E, 1),
    name: "Rizz Fixture Gain",
    category: "Fx",
    synth: false,
    id: 1,
    title: "Gain",
    tag: *b"RFG1",
};

const SYNTH: Descriptor = Descriptor {
    case: Case::Stereo(0, 1),
    cid: uid(0x52495A5A, 0x46585452, 0x53594E54, 2),
    name: "Rizz Fixture Synth",
    category: "Instrument|Synth",
    synth: true,
    id: 2,
    title: "Level",
    tag: *b"RFS1",
};

// Released inventory. Keep both factory orders stable: the optional probes
// have their own IDs and a different inactive-bus contract.
static CLASSES: [Descriptor; 7] = [
    GAIN,
    SYNTH,
    Descriptor {
        case: Case::Stereo(2, 1),
        cid: uid(0x52495A5A, 0x46585452, 0x53434455, 3),
        name: "Rizz Fixture Sidechain",
        id: 3,
        tag: *b"RFS3",
        ..GAIN
    },
    Descriptor {
        case: Case::Stereo(0, 3),
        cid: uid(0x52495A5A, 0x46585452, 0x4D554C54, 4),
        name: "Rizz Fixture Multiout",
        id: 4,
        tag: *b"RFM4",
        ..SYNTH
    },
    Descriptor {
        case: Case::Mono,
        cid: uid(0x52495A5A, 0x46585452, 0x4D4F4E4F, 5),
        name: "Rizz Fixture Mono",
        id: 5,
        tag: *b"RFM5",
        ..GAIN
    },
    Descriptor {
        case: Case::Stereo(33, 1),
        cid: uid(0x52495A5A, 0x46585452, 0x57494445, 6),
        name: "Rizz Fixture Wide",
        id: 6,
        tag: *b"RFW6",
        ..GAIN
    },
    Descriptor {
        case: Case::Stereo(3, 2),
        cid: uid(0x52495A5A, 0x46585452, 0x41555845, 7),
        name: "Rizz Fixture Auxes",
        id: 7,
        tag: *b"RFA7",
        ..GAIN
    },
];

static LAYOUTS: [Descriptor; 18] = [
    GAIN,
    SYNTH,
    layout::descriptor(3, "Key", Case::Key, false),
    layout::descriptor(4, "Aux", Case::Aux, true),
    layout::descriptor(5, "Multi", Case::Multi, true),
    layout::descriptor(6, "Change", Case::Change, false),
    layout::descriptor(7, "Mandatory", Case::Mandatory, false),
    layout::descriptor(8, "Invalid", Case::Invalid, false),
    layout::descriptor(9, "Fail", Case::Fail, false),
    layout::descriptor(10, "Decline", Case::Decline, false),
    layout::descriptor(11, "Pass", Case::Pass, false),
    Descriptor {
        category: "Fx",
        ..layout::descriptor(12, "Switch", Case::Switch, true)
    },
    layout::descriptor(13, "Restart", Case::Restart, false),
    layout::descriptor(14, "Feedback", Case::Feedback, true),
    layout::descriptor(15, "SetupWidth", Case::SetupWidth, false),
    layout::descriptor(16, "ActiveRole", Case::ActiveRole, false),
    layout::descriptor(17, "Remap", Case::Remap, false),
    layout::descriptor(18, "ActiveWidth", Case::ActiveWidth, false),
];

fn classes() -> &'static [Descriptor] {
    if option_env!("RIZZ_VST3_LAYOUTS") == Some("1") {
        &LAYOUTS
    } else {
        &CLASSES
    }
}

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
        classes().len() as i32
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let Some(class) = classes().get(index as usize) else {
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
        let Some(class) = classes().iter().find(|c| c.cid == cid) else {
            return kNoInterface;
        };
        let plugin = ComWrapper::new(Plugin::new(class));
        let Some(base) = plugin.as_com_ref::<FUnknown>() else {
            return kNoInterface;
        };
        let ptr = base.as_ptr();
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast(), obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        let Some(class) = classes().get(index as usize) else {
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

// A host thread can outlive this cdylib. Do not initialize std::thread::current()
// here: its cached Thread can require cleanup in an already unloaded module.
// Native TLS holds only a const-initialized scalar with no destructor. Assign
// distinct tokens even if a later thread reuses the same native thread ID.
fn activation_thread() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    thread_local! {
        static TOKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }
    TOKEN.with(|token| {
        if token.get() == 0 {
            token.set(NEXT.fetch_add(1, Relaxed));
        }
        token.get()
    })
}

struct Plugin {
    creator: Option<u64>,
    key_requested: AtomicBool,
    layout: layout::State,
    class: &'static Descriptor,
    param: AtomicU64,
    voice: AtomicU64,
    // Separate activation slots even for same-index auxiliaries in Auxes.
    audio_in: [AtomicBool; 33],
    audio_out: [AtomicBool; 3],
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
    fn new(class: &'static Descriptor) -> Self {
        let active = class.case.released();
        Self {
            class,
            creator: (class.case == Case::Stereo(2, 1)).then(activation_thread),
            key_requested: AtomicBool::new(false),
            param: AtomicU64::new(DEFAULT.to_bits()),
            voice: AtomicU64::new(0),
            audio_in: std::array::from_fn(|_| AtomicBool::new(active)),
            audio_out: std::array::from_fn(|_| AtomicBool::new(active)),
            events_in: AtomicBool::new(active),
            layout: layout::State::default(),
        }
    }

    fn sidechain(&self) -> bool {
        self.class.case == Case::Stereo(2, 1)
    }

    fn wrong_activation_thread(&self) -> bool {
        self.sidechain() && self.creator != Some(activation_thread())
    }

    fn input_enabled(&self) -> bool {
        if self.class.synth {
            self.events_in.load(Relaxed)
        } else {
            self.audio_in[0].load(Relaxed)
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
        self.count(media, dir)
    }

    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        info: *mut BusInfo,
    ) -> tresult {
        if info.is_null() || self.bus(media, dir, index).is_none() {
            return kInvalidArgument;
        }
        let aux = self.aux(media, dir, index)
            || (self.class.case == Case::ActiveRole
                && dir == OUTPUT
                && self.layout.active.load(Relaxed)
                && !self.layout.switched.load(Relaxed));
        let (name, channels) = match (media, dir) {
            (AUDIO, OUTPUT)
                if self.class.case == Case::SetupWidth && self.layout.switched.load(Relaxed) =>
            {
                ("Changed", 4)
            }
            (AUDIO, OUTPUT) if self.class.case == Case::ActiveRole => ("Changed", 2),
            (AUDIO, OUTPUT) if self.class.case == Case::ActiveWidth => {
                ("Changed", self.arrangement(dir, index).count_ones() as i32)
            }
            (AUDIO, _) if self.class.case == Case::Mono => ("Mono", 1),
            (AUDIO, INPUT) if aux && self.class.case.released() => ("Aux In", 2),
            (AUDIO, OUTPUT) if aux && self.class.case.released() => ("Aux Out", 2),
            (AUDIO, _) if aux => ("Extra", if index == 2 { 2 } else { 1 }),
            (EVENT, INPUT) => ("Notes", 16),
            (AUDIO, INPUT) => ("Stereo In", 2),
            _ => ("Stereo Out", 2),
        };
        unsafe {
            info.write(BusInfo {
                mediaType: media,
                direction: dir,
                channelCount: channels,
                name: wide(name),
                busType: if aux {
                    BusTypes_::kAux as i32
                } else {
                    BusTypes_::kMain as i32
                },
                flags: if aux && !self.class.case.released() {
                    0
                } else {
                    DEFAULT_ACTIVE
                },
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
        if self.wrong_activation_thread() {
            return kInvalidArgument;
        }
        let Some(bus) = self.bus(media, dir, index) else {
            return kInvalidArgument;
        };
        if self.layout.active.load(Relaxed) {
            return kInvalidArgument;
        }
        // A retry must find both buses off after reversing activation.
        if matches!(self.class.case, Case::ActiveRole | Case::ActiveWidth)
            && state != 0
            && bus.load(Relaxed)
        {
            return kResultFalse;
        }
        if self.class.case == Case::Fail
            && dir == OUTPUT
            && state != 0
            && !self.layout.failed.swap(true, Relaxed)
        {
            return kResultFalse;
        }
        if self.class.case == Case::Fail && dir == INPUT && state != 0 && bus.load(Relaxed) {
            return kResultFalse;
        }
        if self.aux(media, dir, index) {
            if self.sidechain() && media == AUDIO && dir == INPUT && index == 1 {
                self.key_requested.store(state != 0, Relaxed);
            } else if self.class.case.released() && state != 0 {
                return kResultFalse;
            }
            if state == 0 {
                self.layout.disabled.fetch_or(1 << index, Relaxed);
            }
        }
        bus.store(state != 0, Relaxed);
        if state == 0 {
            self.voice.store(0, Relaxed);
        }
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if self.sidechain() {
            if self.wrong_activation_thread() {
                return kInvalidArgument;
            }
            // DEFAULT_ACTIVE is not an explicit host decision.
            if state != 0 && self.audio_in[1].load(Relaxed) != self.key_requested.load(Relaxed) {
                return kResultFalse;
            }
            self.layout.active.store(state != 0, Relaxed);
        } else if !self.class.case.released() {
            if state != 0 && !self.ready() {
                return kResultFalse;
            }
            self.layout.active.store(state != 0, Relaxed);
            if matches!(self.class.case, Case::ActiveRole | Case::ActiveWidth) && state == 0 {
                self.layout.switched.store(true, Relaxed);
            }
            if self.class.case == Case::Restart {
                if state == 0 {
                    self.layout.switched.store(true, Relaxed);
                } else if self.value() == 0.75 && !self.layout.switched.load(Relaxed) {
                    self.invalidate();
                }
            }
            if state == 0 {
                self.layout.disabled.store(0, Relaxed);
            }
        }
        if state == 0 {
            self.voice.store(0, Relaxed);
            self.layout.pending.store(0, Relaxed);
        }
        kResultOk
    }

    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        if self.layout.active.load(Relaxed) {
            return kResultFalse;
        }
        let result = self.restore(unsafe { ComRef::from_raw(stream) });
        if result == kResultOk {
            self.layout.restored.store(true, Relaxed);
        }
        result
    }
    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        self.save(unsafe { ComRef::from_raw(stream) })
    }
}
