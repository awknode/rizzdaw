//! Forge VST3 adapter. DSP, voice allocation, modulation and patch expansion
//! remain in the canonical rizz-dsp/rizz-engine implementation; this crate is
//! only the host ABI, MIDI identity mapping, state persistence and scheduling.
#![cfg_attr(windows, allow(clippy::unnecessary_cast))]

use rizz_core::{ConstantTempoMap, TempoBpm};
use rizz_dsp::forge::{
    params::DESCRIPTORS,
    presets,
    recipes::{self, CATALOG_VERSION},
};
use rizz_engine::{
    forge_node::{ForgeNode, Hooks, LiveEvent, LiveGate},
    forge_patch::{RecipeBanks, table_references},
};
use std::{
    cell::UnsafeCell,
    ffi::c_void,
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicPtr, AtomicU32, AtomicU64,
            Ordering::{AcqRel, Acquire, Relaxed, Release},
        },
    },
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*, uid};

mod controller;
mod processor;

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

const WHEEL: usize = 7;
const PRESSURE: usize = 8;
const BEND: usize = 9;
const SUSTAIN: usize = 10;
const ALL_NOTES_OFF: usize = 11;
const PANIC: usize = 12;
const PROGRAM: usize = 13;
const PARAM_COUNT: usize = 14;
const PROGRAM_LIST_ID: ProgramListID = 0;
const MAX_POINTS: usize = 128;
const MAX_HOST_EVENTS: usize = 256;
const MAX_CONTROL_EVENTS: usize = 128;
const MAX_LIVE_EVENTS: usize = 512;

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

fn normalized(index: usize, value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        default_normalized(index)
    }
}

fn program_count() -> usize {
    presets::ALL.len()
}

fn program_steps() -> i32 {
    program_count().saturating_sub(1) as i32
}

fn normalized_program(index: usize) -> f64 {
    if program_count() <= 1 {
        0.
    } else {
        index as f64 / program_steps() as f64
    }
}

fn program_index_for_normalized(value: f64) -> usize {
    if !value.is_finite() || program_count() == 0 {
        return 0;
    }
    ((value.clamp(0., 1.) * program_steps() as f64).round() as usize)
        .min(program_count().saturating_sub(1))
}

fn factory_program_index() -> usize {
    presets::ALL
        .iter()
        .position(|preset| preset.name == "Wobble 1/8T")
        .unwrap_or(0)
}

fn default_normalized(index: usize) -> f64 {
    match index {
        0..=6 => DESCRIPTORS[index]
            .normalize(f64::from(DESCRIPTORS[index].default))
            .unwrap_or(0.),
        BEND => 0.5,
        PROGRAM => normalized_program(factory_program_index()),
        _ => 0.,
    }
}

fn patch_parameters(raw: &str) -> [f64; PARAM_COUNT] {
    let mut values = std::array::from_fn(default_normalized);
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(raw) {
        if let Some(program) = json
            .get("preset")
            .and_then(|v| v.as_str())
            .and_then(|name| presets::ALL.iter().position(|preset| preset.name == name))
        {
            values[PROGRAM] = normalized_program(program);
        }
        if let Some(set) = json.get("set").and_then(|v| v.as_object()) {
            for index in 0..7 {
                if let Some(value) = set
                    .get(DESCRIPTORS[index].key)
                    .and_then(|v| v.as_f64())
                    .filter(|v| (0.0..=1.0).contains(v))
                {
                    values[index] = value;
                }
            }
        }
    }
    values
}

fn factory_patch() -> String {
    presets::find("Wobble 1/8T")
        .expect("canonical factory preset")
        .patch_json()
}

struct AutomationBlock {
    points: [[(i32, f64); MAX_POINTS]; PARAM_COUNT],
    count: [usize; PARAM_COUNT],
    initial: [f64; PARAM_COUNT],
}

impl AutomationBlock {
    fn new() -> Self {
        Self {
            points: [[(0, 0.); MAX_POINTS]; PARAM_COUNT],
            count: [0; PARAM_COUNT],
            initial: [0.; PARAM_COUNT],
        }
    }

    fn reset(&mut self, params: &[AtomicU64; PARAM_COUNT]) {
        self.count = [0; PARAM_COUNT];
        self.initial = std::array::from_fn(|i| f64::from_bits(params[i].load(Relaxed)));
    }

    fn push(&mut self, index: usize, offset: i32, value: f64, frames: i32) {
        if self.count[index] < MAX_POINTS
            && (0..frames.max(1)).contains(&offset)
            && (0.0..=1.0).contains(&value)
        {
            self.points[index][self.count[index]] = (offset, value);
            self.count[index] += 1;
        }
    }

    fn value_at(&self, index: usize, frame: i32) -> f64 {
        let count = self.count[index];
        let valid = &self.points[index][..count];
        let mut previous = (-1, self.initial[index]);
        for &(offset, value) in valid.iter().take_while(|p| p.0 <= frame) {
            previous = (offset, value);
        }
        let Some(&(end, target)) = valid.iter().find(|p| p.0 > frame) else {
            return previous.1;
        };
        let (start, value) = previous;
        if end == start {
            target
        } else {
            value + (target - value) * f64::from(frame - start) / f64::from(end - start)
        }
    }

    fn final_value(&self, index: usize, frames: i32) -> f64 {
        self.value_at(index, frames.saturating_sub(1).max(0))
    }
}

struct ControlHook<'a> {
    automation: &'a AutomationBlock,
    cursors: [usize; PARAM_COUNT],
    previous: [(i32, f64); PARAM_COUNT],
    frame: i32,
}

impl<'a> ControlHook<'a> {
    fn new(automation: &'a AutomationBlock) -> Self {
        Self {
            automation,
            cursors: [0; PARAM_COUNT],
            previous: std::array::from_fn(|i| (-1, automation.initial[i])),
            frame: 0,
        }
    }

    fn value(&mut self, index: usize, frame: i32) -> f64 {
        let count = self.automation.count[index];
        while self.cursors[index] < count
            && self.automation.points[index][self.cursors[index]].0 <= frame
        {
            self.previous[index] = self.automation.points[index][self.cursors[index]];
            self.cursors[index] += 1;
        }
        let (start, value) = self.previous[index];
        if self.cursors[index] < count {
            let (end, target) = self.automation.points[index][self.cursors[index]];
            if end != start {
                return value
                    + (target - value) * f64::from(frame - start) / f64::from(end - start);
            }
        }
        value
    }
}

impl Hooks for ControlHook<'_> {
    fn controls(&mut self, inputs: &mut [rizz_dsp::forge::matrix::TrackInput; 7]) {
        let frame = self.frame;
        for (index, input) in inputs.iter_mut().enumerate().take(7) {
            let x = self.value(index, frame);
            if let Some(plain) = DESCRIPTORS[index].denormalize(x) {
                // Canonical patch binding stores these controls as f32 DSP values.
                // Quantize the host plain value through the same representation;
                // otherwise an untouched factory patch would differ numerically
                // between native Forge and the adapter.
                input.base_plain = f64::from(plain as f32);
                input.offset = 0.;
            }
        }
        self.frame += 1;
    }

    fn performance(&mut self) -> [f32; 3] {
        let frame = self.frame.saturating_sub(1);
        [
            self.value(WHEEL, frame) as f32,
            (self.value(BEND, frame) * 2. - 1.) as f32,
            self.value(PRESSURE, frame) as f32,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
enum AdapterEvent {
    NoteOn {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
        velocity: f32,
    },
    NoteOff {
        sample: u32,
        channel: u8,
        pitch: u8,
        note_id: i32,
    },
    Sustain {
        sample: u32,
        on: bool,
    },
    AllNotesOff {
        sample: u32,
    },
    Panic {
        sample: u32,
    },
}

impl AdapterEvent {
    fn sample(self) -> u32 {
        match self {
            Self::NoteOn { sample, .. }
            | Self::NoteOff { sample, .. }
            | Self::Sustain { sample, .. }
            | Self::AllNotesOff { sample }
            | Self::Panic { sample } => sample,
        }
    }
}

struct Lanes {
    key_lane: [u8; 2048],
    lane_key: [u16; 32],
    lane_note_id: [i32; 32],
    lane_age: [u64; 32],
    sustained: [bool; 32],
    sustain: bool,
    serial: u64,
}

impl Lanes {
    fn new() -> Self {
        Self {
            key_lane: [u8::MAX; 2048],
            lane_key: [u16::MAX; 32],
            lane_note_id: [-1; 32],
            lane_age: [0; 32],
            sustained: [false; 32],
            sustain: false,
            serial: 0,
        }
    }

    fn key(channel: u8, pitch: u8) -> usize {
        usize::from(channel.min(15)) * 128 + usize::from(pitch.min(127))
    }

    fn clear(&mut self) {
        self.key_lane.fill(u8::MAX);
        self.lane_key.fill(u16::MAX);
        self.lane_note_id.fill(-1);
        self.sustained.fill(false);
    }

    fn lane_for(&self, key: usize, note_id: i32) -> u8 {
        if note_id >= 0 {
            return (0..32)
                .find(|&lane| {
                    self.lane_key[lane] == key as u16 && self.lane_note_id[lane] == note_id
                })
                .map_or(u8::MAX, |lane| lane as u8);
        }
        self.key_lane[key]
    }

    fn release_lane(&mut self, lane: u8) {
        let key = self.lane_key[usize::from(lane)];
        if key != u16::MAX {
            let key = usize::from(key).min(2047);
            if self.key_lane[key] == lane {
                self.key_lane[key] = u8::MAX;
            }
        }
        self.lane_key[usize::from(lane)] = u16::MAX;
        self.lane_note_id[usize::from(lane)] = -1;
    }

    fn allocate(&mut self, key: usize, note_id: i32) -> (u8, Option<u8>) {
        self.serial = self.serial.wrapping_add(1);
        let lane = if let Some(free) = self.lane_key.iter().position(|&k| k == u16::MAX) {
            free as u8
        } else {
            self.lane_age
                .iter()
                .enumerate()
                .min_by_key(|(_, age)| **age)
                .map(|(lane, _)| lane as u8)
                .unwrap_or(0)
        };
        let old = (self.lane_key[usize::from(lane)] != u16::MAX).then_some(lane);
        if let Some(old_key) = self
            .lane_key
            .get(usize::from(lane))
            .copied()
            .filter(|&k| k != u16::MAX)
        {
            let old_key = usize::from(old_key).min(2047);
            if self.key_lane[old_key] == lane {
                self.key_lane[old_key] = u8::MAX;
            }
        }
        self.lane_key[usize::from(lane)] = key as u16;
        self.lane_note_id[usize::from(lane)] = note_id;
        self.lane_age[usize::from(lane)] = self.serial;
        self.key_lane[key] = lane;
        (lane, old)
    }
}

struct RenderState {
    node: Option<ForgeNode>,
    positions: Vec<i64>,
    adapter_events: Vec<AdapterEvent>,
    control_events: Vec<AdapterEvent>,
    live_events: Vec<LiveEvent>,
    automation: AutomationBlock,
    lanes: Lanes,
    all_notes_level: bool,
    panic_level: bool,
    frame: i64,
    dropped_events: u64,
    reset_generation: u64,
}

impl RenderState {
    fn new() -> Self {
        Self {
            node: None,
            positions: Vec::new(),
            adapter_events: Vec::with_capacity(MAX_HOST_EVENTS),
            control_events: Vec::with_capacity(MAX_CONTROL_EVENTS),
            live_events: Vec::with_capacity(MAX_LIVE_EVENTS),
            automation: AutomationBlock::new(),
            lanes: Lanes::new(),
            all_notes_level: false,
            panic_level: false,
            frame: 0,
            dropped_events: 0,
            reset_generation: 0,
        }
    }

    fn prepared(node: ForgeNode, maxblock: usize) -> Self {
        let mut state = Self::new();
        state.node = Some(node);
        state.positions.resize(maxblock, 0);
        state
    }
}

/// One host-visible parameter bank. A bank belongs to exactly one prepared
/// render generation. Audio automation writeback uses the bank captured with
/// the active render at the block boundary, so writes belonging to an outgoing
/// generation can never reach its replacement.
struct ParameterBank {
    values: [AtomicU64; PARAM_COUNT],
}

impl ParameterBank {
    fn new(values: [f64; PARAM_COUNT]) -> Self {
        Self {
            values: std::array::from_fn(|index| {
                AtomicU64::new(normalized(index, values[index]).to_bits())
            }),
        }
    }
}

/// Render state and its matching parameter bank are transferred as one
/// generation. Control preparation owns the box until publication; after the
/// block-boundary swap the audio callback owns it until retirement.
struct Generation {
    render: RenderState,
    params: Arc<ParameterBank>,
}

impl Generation {
    fn with_bank(params: Arc<ParameterBank>) -> Self {
        Self {
            render: RenderState::new(),
            params,
        }
    }

    fn new(values: [f64; PARAM_COUNT]) -> Self {
        Self::with_bank(Arc::new(ParameterBank::new(values)))
    }

    fn prepared(node: ForgeNode, maxblock: usize, values: [f64; PARAM_COUNT]) -> Self {
        Self {
            render: RenderState::prepared(node, maxblock),
            params: Arc::new(ParameterBank::new(values)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecipeStateClass {
    /// State carried exact portable recipe identities matching this catalog.
    Exact,
    /// Older state omitted the complete recipe identity object. It may load
    /// for compatibility, but exact sonic parity must not be inferred from
    /// recipe names alone.
    Legacy,
}

struct ControlState {
    patch_json: String,
    current_params: Arc<ParameterBank>,
    banks: RecipeBanks,
    sample_rate: u32,
    maxblock: usize,
    dirty: bool,
    recipe_state: RecipeStateClass,
}

impl ControlState {
    fn new(current_params: Arc<ParameterBank>) -> Self {
        Self {
            patch_json: factory_patch(),
            current_params,
            banks: RecipeBanks::default(),
            sample_rate: 0,
            maxblock: 0,
            dirty: true,
            recipe_state: RecipeStateClass::Exact,
        }
    }

    fn prepare_generation(
        &mut self,
        patch_json: &str,
        values: [f64; PARAM_COUNT],
    ) -> Result<Box<Generation>, ()> {
        // Validate through the canonical binder even when audio setup has not
        // yet provided a render configuration. A renderless pre-setup generation
        // must never make an invalid patch current.
        let patch = self.banks.bind(patch_json).map_err(|_| ())?;
        if self.sample_rate == 0 || self.maxblock == 0 {
            // State restore and preset selection remain valid before audio setup.
            // Publish their parameter bank in a renderless generation; setupProcessing
            // later prepares the matching render while preserving those values.
            return Ok(Box::new(Generation::new(values)));
        }
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, self.sample_rate).map_err(|_| ())?;
        let node = ForgeNode::prepare(map, patch, &[]).map_err(|_| ())?;
        self.dirty = false;
        Ok(Box::new(Generation::prepared(node, self.maxblock, values)))
    }
}

struct Plugin {
    // Control data is mutable only off the audio callback. The mutex is never
    // taken by `process`. It serializes patch preparation with host-visible
    // writes to the newest parameter bank.
    control: Mutex<ControlState>,
    // Host edit handler is used only by control/UI threads, never by audio.
    component_handler: Mutex<Option<ComPtr<IComponentHandler>>>,
    // Audio-owned generation. VST3 host process calls are serialized; the
    // control thread never touches this cell and only hands off fully prepared
    // replacements through `published`.
    generation: UnsafeCell<Generation>,
    published: AtomicPtr<Generation>,
    retired: [AtomicPtr<Generation>; 2],
    reset_generation: AtomicU64,
    events_in: AtomicBool,
    audio_out: AtomicBool,
    active: AtomicBool,
    processing: AtomicBool,
    tail: AtomicU32,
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
        Self {
            control: Mutex::new(ControlState {
                patch_json: patch,
                ..ControlState::new(bank.clone())
            }),
            component_handler: Mutex::new(None),
            generation: UnsafeCell::new(Generation::with_bank(bank)),
            published: AtomicPtr::new(null_mut()),
            retired: [AtomicPtr::new(null_mut()), AtomicPtr::new(null_mut())],
            reset_generation: AtomicU64::new(0),
            events_in: AtomicBool::new(true),
            audio_out: AtomicBool::new(true),
            active: AtomicBool::new(false),
            processing: AtomicBool::new(false),
            tail: AtomicU32::new(0),
        }
    }

    fn value(&self, index: usize) -> f64 {
        self.control
            .lock()
            .map(|control| f64::from_bits(control.current_params.values[index].load(Relaxed)))
            .unwrap_or(0.)
    }

    /// Publish a fully prepared generation. Runs off the audio thread with
    /// `control` held; a previously unconsumed prepared generation is dropped
    /// here because it never entered the audio callback. The control-visible
    /// bank changes immediately, while audio adopts the matching render and
    /// bank together at the next block boundary.
    fn publish_generation(&self, control: &mut ControlState, prepared: Box<Generation>) {
        control.current_params = prepared.params.clone();
        let old = self.published.swap(Box::into_raw(prepared), AcqRel);
        if !old.is_null() {
            drop(unsafe { Box::from_raw(old) });
        }
    }

    /// Reclaim audio-retired states on a control thread. This is the only
    /// place heavyweight render resources are destroyed after a handoff.
    fn reclaim_retired(&self) {
        for slot in &self.retired {
            let old = slot.swap(null_mut(), Acquire);
            if !old.is_null() {
                drop(unsafe { Box::from_raw(old) });
            }
        }
    }

    /// Apply a prepared state at an audio block boundary. Moves are bytewise
    /// ownership transfers: no heap allocation, and the old heavyweight state
    /// is queued for control-thread retirement rather than dropped here.
    fn apply_published(&self) {
        let prepared = self.published.swap(null_mut(), Acquire);
        if prepared.is_null() {
            return;
        }
        let mut prepared = unsafe { Box::from_raw(prepared) };
        unsafe { std::ptr::swap(self.generation.get(), &mut *prepared) };
        let old = Box::into_raw(prepared);
        for slot in &self.retired {
            if slot
                .compare_exchange(null_mut(), old, Release, Acquire)
                .is_ok()
            {
                return;
            }
        }
        // The two-slot retirement ring cannot fill while control operations
        // are serialized and reclaim before publishing. If a nonconforming
        // host violates that threading contract, leak the shell rather than
        // deallocating heavyweight DSP state in the audio callback.
        std::mem::forget(unsafe { Box::from_raw(old) });
    }

    /// Begin a host automation gesture for a live host-backed parameter.
    /// Control/UI threads only; the audio callback never uses this path.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_begin_edit(&self, index: usize) -> tresult {
        if index >= PARAM_COUNT {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.beginEdit(PARAM_IDS[index])
        })
    }

    /// Perform a host automation gesture and update the controller-visible
    /// value. The local value is intentionally updated even when no host
    /// handler is available; the result distinguishes that missing automation
    /// notification instead of silently claiming it.
    #[allow(dead_code)] // Used by the editor harness now and IPlugView binding next.
    fn host_perform_edit(&self, index: usize, value: f64) -> tresult {
        if index >= PARAM_COUNT || !(0.0..=1.0).contains(&value) {
            return kInvalidArgument;
        }
        if index == PROGRAM {
            // Program selection is structural, not a continuous gesture. Use
            // host_select_factory_preset so the host receives one grouped
            // parameter-values-changed restart rather than misleading automation.
            return kInvalidArgument;
        }
        {
            let Ok(control) = self.control.lock() else {
                return kResultFalse;
            };
            control.current_params.values[index].store(value.to_bits(), Relaxed);
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.performEdit(PARAM_IDS[index], value)
        })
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
        if index >= PARAM_COUNT {
            return kInvalidArgument;
        }
        let handler = self.component_handler.lock().unwrap().clone();
        handler.as_ref().map_or(kResultFalse, |handler| unsafe {
            handler.endEdit(PARAM_IDS[index])
        })
    }

    fn request_live_reset(&self) {
        self.reset_generation.fetch_add(1, Relaxed);
    }
}

impl Class for Plugin {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IEditController,
        IMidiMapping,
        IUnitInfo,
    );
}

const fn assert_send_sync<T: Send + Sync>() {}
const _: () = assert_send_sync::<Plugin>();

impl IPluginBaseTrait for Plugin {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        *self.component_handler.lock().unwrap() = None;
        let _control = self.control.lock();
        self.reclaim_retired();
        let published = self.published.swap(null_mut(), Acquire);
        if !published.is_null() {
            drop(unsafe { Box::from_raw(published) });
        }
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
