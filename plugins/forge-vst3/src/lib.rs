//! Forge VST3 adapter. DSP, voice allocation, modulation and patch expansion
//! remain in the canonical rizz-dsp/rizz-engine implementation; this crate is
//! only the host ABI, MIDI identity mapping, state persistence and scheduling.
#![cfg_attr(windows, allow(clippy::unnecessary_cast))]

use rizz_dsp::forge::{params::DESCRIPTORS, presets};
use rizz_engine::forge_live::{
    ALL_NOTES_OFF, AdapterEvent, AutomationBlock, BEND, ControlState, Generation,
    GenerationExchange, MAX_HOST_EVENTS, MAX_POINTS, PANIC, PARAM_COUNT, PRESSURE, PROGRAM,
    ParameterBank, RecipeStateClass, RenderState, SUSTAIN, WHEEL, decode_session_state,
    default_normalized, encode_session_state, factory_patch, flush_automation_params, normalized,
    normalized_program, patch_parameters, program_count, program_index_for_normalized,
    program_steps, push_adapter,
};
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicU32, AtomicU64,
            Ordering::{Relaxed, SeqCst},
        },
    },
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

mod controller;
#[cfg(test)]
mod editor;
mod processor;
mod scalar;

const AUDIO: i32 = MediaTypes_::kAudio as i32;
const EVENT: i32 = MediaTypes_::kEvent as i32;
const INPUT: i32 = BusDirections_::kInput as i32;
const OUTPUT: i32 = BusDirections_::kOutput as i32;
#[cfg_attr(not(windows), allow(clippy::unnecessary_cast))]
const DEFAULT_ACTIVE: u32 = BusInfo_::BusFlags_::kDefaultActive as u32;
const FLOAT: i32 = SymbolicSampleSizes_::kSample32 as i32;

// Append-only host automation IDs. Never derive these from registry ordering;
// retired entries become tombstones in docs/forge-plugin-integration.md.
const ID_FILTER1_CUTOFF: ParamID = 0x4647_0001;
const ID_FILTER2_CUTOFF: ParamID = 0x4647_0002;
const ID_OSC1_POS: ParamID = 0x4647_0003;
const ID_OSC2_POS: ParamID = 0x4647_0004;
const ID_OSC1_LEVEL: ParamID = 0x4647_0005;
const ID_OSC2_LEVEL: ParamID = 0x4647_0006;
const ID_GLIDE_TIME: ParamID = 0x4647_0007;
const ID_WHEEL: ParamID = 0x4647_0101;
const ID_PRESSURE: ParamID = 0x4647_0102;
const ID_BEND: ParamID = 0x4647_0103;
const ID_SUSTAIN: ParamID = 0x4647_0104;
const ID_ALL_NOTES_OFF: ParamID = 0x4647_0105;
const ID_PANIC: ParamID = 0x4647_0106;
const ID_PROGRAM_CHANGE: ParamID = 0x4647_0107;

const PROGRAM_LIST_ID: ProgramListID = 0;

const PARAM_IDS: [ParamID; PARAM_COUNT] = [
    ID_FILTER1_CUTOFF,
    ID_FILTER2_CUTOFF,
    ID_OSC1_POS,
    ID_OSC2_POS,
    ID_OSC1_LEVEL,
    ID_OSC2_LEVEL,
    ID_GLIDE_TIME,
    ID_WHEEL,
    ID_PRESSURE,
    ID_BEND,
    ID_SUSTAIN,
    ID_ALL_NOTES_OFF,
    ID_PANIC,
    ID_PROGRAM_CHANGE,
];

fn param_index(id: ParamID) -> Option<usize> {
    PARAM_IDS.iter().position(|&candidate| candidate == id)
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

struct Plugin {
    // Control data is mutable only off the audio callback. The mutex is never
    // taken by `process`. It serializes patch preparation with host-visible
    // writes to the newest parameter bank.
    control: Arc<Mutex<ControlState>>,
    // Host edit handler is used only by control/UI threads, never by audio.
    component_handler: Arc<Mutex<Option<ComPtr<IComponentHandler>>>>,
    // Host-originated replacement/automation revisions. UI-owned gesture
    // cancellation compares these atomics and never overwrites a superseding
    // host value; the audio callback only performs atomic increments.
    param_revisions: Arc<[AtomicU64; PARAM_COUNT]>,
    // Last authoritative host/structural values, write sequences, and active
    // writer counts. These atomics let control/UI cancellation reconcile a
    // concurrent host write without taking locks or allocating in the audio callback.
    host_values: Arc<[AtomicU64; PARAM_COUNT]>,
    host_write_sequences: Arc<[AtomicU64; PARAM_COUNT]>,
    host_write_active: Arc<[AtomicU64; PARAM_COUNT]>,
    // Consumer-owned headless scalar adapter state. It is control/UI-thread
    // only and is closed during teardown before the component handler drops.
    scalar_adapter: Arc<Mutex<scalar::HeadlessScalarAdapter>>,
    // Host-neutral audio-owned generation exchange. VST3 host process calls
    // are serialized; control hands off fully prepared replacements only.
    exchange: GenerationExchange,
    events_in: AtomicBool,
    audio_out: AtomicBool,
    active: AtomicBool,
    processing: AtomicBool,
    tail: AtomicU32,
}

#[derive(Clone)]
struct HostGestureChannel {
    control: Arc<Mutex<ControlState>>,
    component_handler: Arc<Mutex<Option<ComPtr<IComponentHandler>>>>,
    param_revisions: Arc<[AtomicU64; PARAM_COUNT]>,
    host_values: Arc<[AtomicU64; PARAM_COUNT]>,
    host_write_sequences: Arc<[AtomicU64; PARAM_COUNT]>,
    host_write_active: Arc<[AtomicU64; PARAM_COUNT]>,
}

impl HostGestureChannel {
    fn begin_edit(&self, index: usize) -> tresult {
        if index >= PARAM_COUNT {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.beginEdit(PARAM_IDS[index])
        })
    }

    fn perform_edit(&self, index: usize, value: f64) -> tresult {
        if index >= PARAM_COUNT || !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        if index == PROGRAM {
            return kInvalidArgument;
        }
        if !self.write_value_only(index, value) {
            return kResultFalse;
        }
        self.notify_perform_edit(index, value)
    }

    fn notify_perform_edit(&self, index: usize, value: f64) -> tresult {
        if index >= PARAM_COUNT || !(0.0..=1.0).contains(&value) || index == PROGRAM {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.performEdit(PARAM_IDS[index], value)
        })
    }

    fn end_edit(&self, index: usize) -> tresult {
        if index >= PARAM_COUNT {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.endEdit(PARAM_IDS[index])
        })
    }

    fn value(&self, index: usize) -> f64 {
        self.control
            .lock()
            .map(|control| f64::from_bits(control.current_params.values[index].load(Relaxed)))
            .unwrap_or(0.)
    }

    fn revision(&self, index: usize) -> u64 {
        self.param_revisions[index].load(SeqCst)
    }

    fn host_write_sequence(&self, index: usize) -> u64 {
        self.host_write_sequences[index].load(SeqCst)
    }

    fn host_write_active(&self, index: usize) -> u64 {
        self.host_write_active[index].load(SeqCst)
    }

    fn host_write_in_progress(&self, index: usize) -> bool {
        self.host_write_active(index) != 0
    }

    fn authoritative_host_value(&self, index: usize) -> f64 {
        f64::from_bits(self.host_values[index].load(SeqCst))
    }

    fn write_value_only(&self, index: usize, value: f64) -> bool {
        let Ok(control) = self.control.lock() else {
            return false;
        };
        control.current_params.values[index].store(value.to_bits(), Relaxed);
        true
    }

    fn write_value_if_current(&self, index: usize, expected: f64, value: f64) -> bool {
        let Ok(control) = self.control.lock() else {
            return false;
        };
        control.current_params.values[index]
            .compare_exchange(expected.to_bits(), value.to_bits(), SeqCst, SeqCst)
            .is_ok()
    }
}

// The host serializes audio processing for one component. Control-thread code
// communicates only by atomics and ownership-transfer pointers, never by
// accessing `render` directly.
unsafe impl Sync for Plugin {}

impl Plugin {
    fn new() -> Self {
        let patch = factory_patch();
        let values = patch_parameters(&patch);
        let bank = Arc::new(ParameterBank::new(values));
        let control = Arc::new(Mutex::new(ControlState {
            patch_json: patch,
            ..ControlState::new(bank.clone())
        }));
        let component_handler = Arc::new(Mutex::new(None));
        let param_revisions = Arc::new(std::array::from_fn(|_| AtomicU64::new(0)));
        let host_values = Arc::new(std::array::from_fn(|index| {
            AtomicU64::new(values[index].to_bits())
        }));
        let host_write_sequences = Arc::new(std::array::from_fn(|_| AtomicU64::new(0)));
        let host_write_active = Arc::new(std::array::from_fn(|_| AtomicU64::new(0)));
        let scalar_adapter = Arc::new(Mutex::new(scalar::HeadlessScalarAdapter::new(
            HostGestureChannel {
                control: control.clone(),
                component_handler: component_handler.clone(),
                param_revisions: param_revisions.clone(),
                host_values: host_values.clone(),
                host_write_sequences: host_write_sequences.clone(),
                host_write_active: host_write_active.clone(),
            },
        )));
        Self {
            control,
            component_handler,
            param_revisions,
            host_values,
            host_write_sequences,
            host_write_active,
            scalar_adapter,
            exchange: GenerationExchange::new(Generation::with_bank(bank)),
            events_in: AtomicBool::new(true),
            audio_out: AtomicBool::new(true),
            active: AtomicBool::new(false),
            processing: AtomicBool::new(false),
            tail: AtomicU32::new(0),
        }
    }

    fn value(&self, index: usize) -> f64 {
        self.editor_channel().value(index)
    }

    #[cfg(test)]
    fn editor_scalar_adapter(&self) -> Arc<Mutex<scalar::HeadlessScalarAdapter>> {
        self.scalar_adapter.clone()
    }

    fn editor_channel(&self) -> HostGestureChannel {
        HostGestureChannel {
            control: self.control.clone(),
            component_handler: self.component_handler.clone(),
            param_revisions: self.param_revisions.clone(),
            host_values: self.host_values.clone(),
            host_write_sequences: self.host_write_sequences.clone(),
            host_write_active: self.host_write_active.clone(),
        }
    }

    fn begin_host_value_write(&self, index: usize, value: f64) {
        self.host_write_active[index].fetch_add(1, SeqCst);
        self.host_write_sequences[index].fetch_add(1, SeqCst);
        self.host_values[index].store(value.to_bits(), SeqCst);
    }

    fn end_host_value_write(&self, index: usize) {
        self.param_revisions[index].fetch_add(1, SeqCst);
        self.host_write_sequences[index].fetch_add(1, SeqCst);
        self.host_write_active[index].fetch_sub(1, SeqCst);
    }

    fn begin_host_replacement_write(&self, values: &[f64; PARAM_COUNT]) {
        for index in 0..PARAM_COUNT {
            self.host_write_active[index].fetch_add(1, SeqCst);
            self.host_write_sequences[index].fetch_add(1, SeqCst);
            self.host_values[index].store(values[index].to_bits(), SeqCst);
        }
    }

    fn end_host_replacement_write(&self) {
        for index in 0..PARAM_COUNT {
            self.param_revisions[index].fetch_add(1, SeqCst);
            self.host_write_sequences[index].fetch_add(1, SeqCst);
            self.host_write_active[index].fetch_sub(1, SeqCst);
        }
    }

    fn note_host_automation(&self, automation: &AutomationBlock, frames: i32) {
        for (index, count) in automation.count.iter().enumerate() {
            if *count > 0 {
                self.begin_host_value_write(index, automation.final_value(index, frames));
            }
        }
    }

    fn finish_host_automation(&self, automation: &AutomationBlock) {
        for (index, count) in automation.count.iter().enumerate() {
            if *count > 0 {
                self.end_host_value_write(index);
            }
        }
    }

    /// Publish a fully prepared generation. Runs off the audio thread with
    /// `control` held; a previously unconsumed prepared generation is dropped
    /// here because it never entered the audio callback. The control-visible
    /// bank changes immediately, while audio adopts the matching render and
    /// bank together at the next block boundary.
    fn publish_generation(&self, control: &mut ControlState, prepared: Box<Generation>) {
        self.exchange.publish(control, prepared);
    }

    /// Reclaim audio-retired states on a control thread. This is the only
    /// place heavyweight render resources are destroyed after a handoff.
    fn reclaim_retired(&self) {
        self.exchange.reclaim_retired();
    }

    /// Apply a prepared state at an audio block boundary through the shared
    /// host-neutral exchange.
    fn apply_published(&self) {
        unsafe { self.exchange.apply_published() };
    }

    /// Begin a host automation gesture for a live host-backed parameter.
    /// Control/UI threads only; the audio callback never uses this path.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_begin_edit(&self, index: usize) -> tresult {
        self.editor_channel().begin_edit(index)
    }

    /// Perform a host automation gesture and update the controller-visible
    /// value. The local value is intentionally updated even when no host
    /// handler is available; the result distinguishes that missing automation
    /// notification instead of silently claiming it.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_perform_edit(&self, index: usize, value: f64) -> tresult {
        self.editor_channel().perform_edit(index, value)
    }

    /// Select a factory preset from the plugin editor. The patch swap itself is
    /// internal to this single-component plugin; notify the host once with
    /// kParamValuesChanged instead of emitting performEdit for every affected
    /// parameter. kResultFalse means the local selection succeeded but no host
    /// handler was available for that notification.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_select_factory_preset(&self, name: &str) -> tresult {
        if !self.select_factory_preset(name) {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.restartComponent(RestartFlags_::kParamValuesChanged)
        })
    }

    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_end_edit(&self, index: usize) -> tresult {
        self.editor_channel().end_edit(index)
    }

    fn request_live_reset(&self) {
        self.exchange.request_live_reset();
    }
}

impl Class for Plugin {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IEditController,
        IMidiMapping,
        IUnitInfo,
        IProcessContextRequirements,
    );
}

const fn assert_send_sync<T: Send + Sync>() {}
const _: () = assert_send_sync::<Plugin>();

impl IPluginBaseTrait for Plugin {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut scalar) = self.scalar_adapter.lock() {
            let _ = scalar.close_without_writeback();
        }
        *self.component_handler.lock().unwrap() = None;
        let _control = self.control.lock();
        self.reclaim_retired();
        self.exchange.drop_published();
        kResultOk
    }
}

impl IMidiMappingTrait for Plugin {
    unsafe fn getMidiControllerAssignment(
        &self,
        bus_index: i32,
        channel: i16,
        controller: CtrlNumber,
        id: *mut ParamID,
    ) -> tresult {
        if bus_index != 0 || !(0..16).contains(&channel) || id.is_null() {
            return kInvalidArgument;
        }
        use ControllerNumbers_::*;
        let parameter = match controller {
            x if x == kCtrlModWheel as i16 => ID_WHEEL,
            x if x == kAfterTouch as i16 => ID_PRESSURE,
            x if x == kPitchBend as i16 => ID_BEND,
            x if x == kCtrlSustainOnOff as i16 => ID_SUSTAIN,
            x if x == kCtrlAllNotesOff as i16 => ID_ALL_NOTES_OFF,
            x if x == kCtrlAllSoundsOff as i16 => ID_PANIC,
            _ => return kResultFalse,
        };
        unsafe { id.write(parameter) };
        kResultOk
    }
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
                url: ascii("https://github.com/mojomast/rizzdaw"),
                email: ascii(""),
                flags: 0,
            })
        };
        kResultOk
    }

    unsafe fn countClasses(&self) -> i32 {
        1
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(PClassInfo {
                cid: CLASS_ID,
                cardinality: i32::MAX,
                category: ascii("Audio Module Class"),
                name: ascii("Forge"),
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
        let cid = unsafe { cid.cast::<TUID>().read_unaligned() };
        if cid != CLASS_ID {
            return kNoInterface;
        }
        let plugin = ComWrapper::new(Plugin::new());
        let Some(base) = plugin.as_com_ref::<FUnknown>() else {
            return kNoInterface;
        };
        let ptr = base.as_ptr();
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast(), obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            info.write(PClassInfo2 {
                cid: CLASS_ID,
                cardinality: i32::MAX,
                category: ascii("Audio Module Class"),
                name: ascii("Forge"),
                classFlags: 0,
                subCategories: ascii("Instrument|Synth"),
                vendor: ascii("RizzDAW"),
                version: ascii(env!("CARGO_PKG_VERSION")),
                sdkVersion: ascii("VST 3.8.0"),
            })
        };
        kResultOk
    }
}

// Stable release identity. Do not regenerate after publishing a build.
const CLASS_ID: TUID = uid(0x52495A5A, 0x464F5247, 0x4553594E, 1);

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

#[cfg(test)]
mod tests;
