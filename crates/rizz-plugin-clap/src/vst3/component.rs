//! Owning, main-thread half of the SDK component lifecycle.

use std::ptr;
use std::rc::Rc;

use rizz_core::plugin_api::{AudioPortLayout, PluginError};
use rizz_plugin::layout::{
    CaptureError, Direction, Inventory, Kind, MAX_PORTS, Plan, Policy, Port, Precision, Role,
    Unsupported, checked_count,
};
use vst3::ComPtr;
use vst3::Steinberg::{Vst::*, *};

use super::module::Module;

const AUDIO: MediaType = MediaTypes_::kAudio as _;
const EVENT: MediaType = MediaTypes_::kEvent as _;
const INPUT: BusDirection = BusDirections_::kInput as _;
const OUTPUT: BusDirection = BusDirections_::kOutput as _;
const SAMPLE32: i32 = SymbolicSampleSizes_::kSample32 as _;
const MAIN: BusType = BusTypes_::kMain as _;
const AUX: BusType = BusTypes_::kAux as _;
const DEFAULT_ACTIVE: u32 = BusInfo_::BusFlags_::kDefaultActive as _;
const CONTROL: u32 = BusInfo_::BusFlags_::kIsControlVoltage as _;
const SIDES: [(Direction, BusDirection); 2] =
    [(Direction::Input, INPUT), (Direction::Output, OUTPUT)];

fn unsupported(reason: Unsupported) -> PluginError {
    PluginError::Unsupported(format!("VST3 layout: {reason:?}"))
}

// CR-006 records physical ports, even for unsupported mono/surround mains.
// P2's inventory instead imposes cumulative sample budgets and nonzero
// widths, and projects only the mains into the descriptor.
pub(super) struct Layout {
    pub ports: AudioPortLayout,
    pub extended: bool,
}

impl Layout {
    // Disabled CR-006 buses need not have useful roles. An audible key
    // must identify itself positively, at exactly the first auxiliary slot.
    fn key_width(&self, bus: &BusInfo) -> Result<usize, PluginError> {
        if bus.mediaType != AUDIO
            || bus.direction != INPUT
            || bus.busType != AUX
            || bus.flags & CONTROL != 0
            || !matches!(bus.channelCount, 1 | 2)
            || self.ports.inputs.get(1) != Some(&(bus.channelCount as u32))
        {
            return Err(PluginError::Unsupported(
                "VST3 input 1 is not a stable mono or stereo auxiliary audio key".into(),
            ));
        }
        Ok(bus.channelCount as usize)
    }

    fn production(
        counts: [usize; 2],
        mut channel_count: impl FnMut(BusDirection, i32) -> Result<i32, PluginError>,
    ) -> Result<Self, PluginError> {
        let mut ports = [Vec::new(), Vec::new()];
        for (side, (dir, native)) in SIDES.into_iter().enumerate() {
            for i in 0..counts[side] {
                let width = channel_count(native, i as i32)?;
                // CR-006 MAX_BUS_CHANNELS. Zero-width inactive buses are valid.
                if !(0..=16).contains(&width) {
                    return Err(unsupported(Unsupported::Width(
                        dir,
                        i as u32,
                        i64::from(width),
                    )));
                }
                ports[side].push(width as u32);
            }
        }
        let [inputs, outputs] = ports;
        Ok(Self {
            ports: AudioPortLayout { inputs, outputs },
            extended: false,
        })
    }

    pub fn require_stereo(&self, instrument: bool) -> Result<(), PluginError> {
        if self.ports.outputs.first() != Some(&2)
            || (!instrument && self.ports.inputs.first() != Some(&2))
        {
            return Err(PluginError::Unsupported(format!(
                "VST3 audio layout unsupported: inputs {:?}, outputs {:?} (need stereo main buses)",
                self.ports.inputs, self.ports.outputs
            )));
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
struct Inspection {
    inventory: Inventory,
    arrangements: [[SpeakerArrangement; MAX_PORTS]; 2],
    events: [usize; 2],
}

impl Inspection {
    pub fn instrument(&self, class_instrument: bool) -> bool {
        class_instrument
            || (self.inventory.notes()
                && self
                    .inventory
                    .ports(Direction::Input)
                    .iter()
                    .all(|p| p.role == Role::Auxiliary))
    }

    pub fn extended(&self) -> bool {
        SIDES.iter().any(|&(dir, _)| {
            self.inventory
                .ports(dir)
                .iter()
                .any(|p| p.role != Role::Main)
        })
    }

    pub fn effective(&self) -> AudioPortLayout {
        let mains = |dir| {
            self.inventory
                .ports(dir)
                .iter()
                .filter(|p| p.role == Role::Main)
                .map(|p| p.channels as u32)
                .collect()
        };
        AudioPortLayout {
            inputs: mains(Direction::Input),
            outputs: mains(Direction::Output),
        }
    }

    fn plan(
        &self,
        instrument: bool,
        policy: Policy,
        block: usize,
    ) -> Result<Plan<'_>, PluginError> {
        let kind = if instrument {
            Kind::Instrument
        } else {
            Kind::Effect
        };
        let plan = self
            .inventory
            .plan(kind, policy, block)
            .map_err(unsupported)?;
        for (side, (dir, _)) in SIDES.into_iter().enumerate() {
            if plan.main(dir).is_some() && self.arrangements[side][0] != SpeakerArr::kStereo {
                return Err(unsupported(Unsupported::NotStereo(dir)));
            }
        }
        Ok(plan)
    }
}

// Each successful initialize gets exactly one terminate, including partial
// initialization failures. A combined controller must NOT get a second one.
struct Initialized(ComPtr<IPluginBase>);

impl Initialized {
    fn new(base: ComPtr<IPluginBase>, module: &Module) -> Result<Self, PluginError> {
        // SAFETY: all references are owned, context outlives termination.
        if unsafe { base.initialize(module.host.as_ptr()) } != kResultOk {
            return Err(PluginError::InstantiateFailed(
                "VST3 initialize failed".into(),
            ));
        }
        Ok(Self(base))
    }
}

impl Drop for Initialized {
    fn drop(&mut self) {
        // SAFETY: the handler and connections have already been detached.
        unsafe { self.0.terminate() };
    }
}

struct Connection(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>);

impl Connection {
    fn new(a: ComPtr<IConnectionPoint>, b: ComPtr<IConnectionPoint>) -> Result<Self, PluginError> {
        // SAFETY: main-thread connection between two initialized objects.
        unsafe {
            if a.connect(b.as_ptr()) == kResultOk {
                if b.connect(a.as_ptr()) == kResultOk {
                    return Ok(Self(a, b));
                }
                a.disconnect(b.as_ptr());
            }
        }
        Err(PluginError::InstantiateFailed(
            "VST3 controller connection failed".into(),
        ))
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: both endpoints remain alive and initialized through disconnect.
        unsafe {
            self.0.disconnect(self.1.as_ptr());
            self.1.disconnect(self.0.as_ptr());
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Activation {
    Ordinary,
    Keyed,
    Fallback,
}

type BusSlot = (MediaType, BusDirection, i32);

#[derive(Default)]
struct BusState {
    enabled: Vec<BusSlot>,
    teardown_failed: bool,
}

impl BusState {
    fn can_retry(&self) -> bool {
        !self.teardown_failed && self.enabled.is_empty()
    }

    fn refused(&mut self, mode: Activation, slot: BusSlot, on: bool) {
        if mode != Activation::Ordinary {
            // An attempted enable may have partially succeeded. A refused
            // disable already means the inactive state cannot be verified.
            if on {
                self.enabled.push(slot);
            } else {
                self.teardown_failed = true;
            }
        }
    }

    fn unwind(&mut self, mut disable: impl FnMut(BusSlot) -> bool) {
        for slot in self.enabled.drain(..).rev() {
            // Keep trying earlier slots even after one refusal. Never clear
            // the latch just because the list is now empty.
            self.teardown_failed |= !disable(slot);
        }
    }
}

pub(super) struct Component {
    // Field order matters: disconnect, terminate, release, unload.
    connection: Option<Connection>,
    controller_init: Option<Initialized>,
    _component_init: Initialized,
    pub processor: ComPtr<IAudioProcessor>,
    pub controller: Option<ComPtr<IEditController>>,
    component: ComPtr<IComponent>,
    module: Rc<Module>,
    buses: BusState,
    // None: production CR-006. Explicitly select a P2 policy only at load.
    policy: Option<Policy>,
    class_instrument: bool,
    precision: Precision,
}

impl Component {
    pub fn new(
        module: Rc<Module>,
        cid: &TUID,
        class_instrument: bool,
    ) -> Result<Self, PluginError> {
        let component = module.create::<IComponent>(cid)?;
        let init = Initialized::new(component.clone().upcast(), &module)?;
        let processor = component
            .cast::<IAudioProcessor>()
            .ok_or_else(|| PluginError::Unsupported("VST3 class has no audio processor".into()))?;
        // ivstaudioprocessor.h limits this query to Initialized/Connected;
        // do not repeat it in Setup Done, even during reactivation.
        // SAFETY: initialized processor on UI thread, before setupProcessing.
        let status = unsafe { processor.canProcessSampleSize(SAMPLE32) };
        if status == kResultFalse {
            return Err(unsupported(Unsupported::Precision));
        }
        if status != kResultOk {
            return Err(PluginError::InstantiateFailed(
                "VST3 precision query failed".into(),
            ));
        }
        // SAFETY: same as the float32 query. Float64 is optional.
        let precision =
            if unsafe { processor.canProcessSampleSize(SymbolicSampleSizes_::kSample64 as _) }
                == kResultOk
            {
                Precision::F32AndF64
            } else {
                Precision::F32
            };
        Ok(Self {
            connection: None,
            controller_init: None,
            _component_init: init,
            processor,
            controller: None,
            component,
            module,
            buses: BusState::default(),
            policy: match std::env::var("RIZZ_MAIN_ONLY").as_deref() {
                Ok("1") => Some(Policy::Deactivate),
                Ok("0") => Some(Policy::Strict),
                _ => None,
            },
            class_instrument,
            precision,
        })
    }

    pub fn attach_controller(&mut self) -> Result<(), PluginError> {
        if let Some(controller) = self.component.cast::<IEditController>() {
            self.controller = Some(controller);
            return Ok(());
        }
        let mut cid = [0; 16];
        // SAFETY: component is initialized, cid is a writable TUID.
        if unsafe { self.component.getControllerClassId(&mut cid) } != kResultOk {
            return Ok(());
        }
        let controller = self.module.create::<IEditController>(&cid)?;
        self.controller_init = Some(Initialized::new(controller.clone().upcast(), &self.module)?);
        if let (Some(a), Some(b)) = (self.component.cast(), controller.cast()) {
            self.connection = Some(Connection::new(a, b)?);
        }
        self.controller = Some(controller);
        Ok(())
    }

    pub fn split(&self) -> bool {
        self.controller_init.is_some()
    }

    pub fn component(&self) -> &IComponent {
        // SAFETY: the owning ComPtr cannot drop during this borrow.
        unsafe { &*self.component.as_ptr() }
    }

    pub fn controller(&self) -> Option<&IEditController> {
        // SAFETY: as for component().
        self.controller.as_ref().map(|p| unsafe { &*p.as_ptr() })
    }

    fn bus(
        &self,
        media: MediaType,
        direction: BusDirection,
        index: i32,
    ) -> Result<BusInfo, PluginError> {
        // SAFETY: BusInfo is a C record of integers; read only on success.
        unsafe {
            let mut bus: BusInfo = std::mem::zeroed();
            if self.component.getBusInfo(media, direction, index, &mut bus) == kResultOk
                && (self.policy.is_none()
                    || (bus.mediaType == media
                        && bus.direction == direction
                        && matches!(bus.busType, MAIN | AUX)))
            {
                return Ok(bus);
            }
        }
        Err(PluginError::InstantiateFailed(format!(
            "Invalid VST3 getBusInfo({media}, {direction}, {index})"
        )))
    }

    fn inspect(&self) -> Result<Inspection, PluginError> {
        let mut events = [0; 2];
        let mut counts = [0; 2];
        let mut arrangements = [[0; MAX_PORTS]; 2];
        // SAFETY: UI thread, initialized component. Bound every count before
        // enumerating any bus, including disabled event outputs.
        unsafe {
            for (side, (dir, native)) in SIDES.into_iter().enumerate() {
                counts[side] = i64::from(self.component.getBusCount(AUDIO, native));
                checked_count(dir, counts[side]).map_err(unsupported)?;
                events[side] =
                    checked_count(dir, i64::from(self.component.getBusCount(EVENT, native)))
                        .map_err(unsupported)?;
            }
        }
        let mut notes = false;
        for (side, (_, native)) in SIDES.into_iter().enumerate() {
            for i in 0..events[side] {
                let bus = self.bus(EVENT, native, i as i32)?;
                if native == INPUT && i == 0 {
                    notes = bus.busType == MAIN && bus.channelCount > 0;
                }
            }
        }
        let inventory =
            Inventory::capture(counts[0], counts[1], notes, self.precision, |dir, i| {
                let side = usize::from(dir == Direction::Output);
                let native = SIDES[side].1;
                let bus = self.bus(AUDIO, native, i as i32)?;
                let mask = &mut arrangements[side][i as usize];
                // SAFETY: valid physical index and writable speaker mask.
                if unsafe { self.processor.getBusArrangement(native, i as i32, mask) } != kResultOk
                    || mask.count_ones() as i32 != bus.channelCount
                {
                    return Err(PluginError::InstantiateFailed(format!(
                        "Invalid VST3 arrangement {dir:?} {i}"
                    )));
                }
                if bus.busType == MAIN && bus.flags & CONTROL != 0 {
                    return Err(PluginError::Unsupported(
                        "VST3 control signal as audio main".into(),
                    ));
                }
                Ok(Port {
                    id: None,
                    role: if bus.busType == MAIN {
                        Role::Main
                    } else {
                        Role::Auxiliary
                    },
                    channels: i64::from(bus.channelCount),
                    default_active: bus.flags & DEFAULT_ACTIVE != 0,
                })
            })
            .map_err(|e| match e {
                CaptureError::Probe(_, _, e) => e,
                CaptureError::Unsupported(reason) => unsupported(reason),
            })?;
        Ok(Inspection {
            inventory,
            arrangements,
            events,
        })
    }

    fn audio_counts(&self) -> Result<[usize; 2], PluginError> {
        let mut counts = [0; 2];
        for (side, (dir, native)) in SIDES.into_iter().enumerate() {
            // SAFETY: UI thread, initialized component without a checkout.
            let count = unsafe { self.component.getBusCount(AUDIO, native) };
            counts[side] = checked_count(dir, i64::from(count)).map_err(unsupported)?;
        }
        Ok(counts)
    }

    fn production_events(&self) -> Result<[usize; 2], PluginError> {
        let mut counts = [0; 2];
        for (side, (dir, native)) in SIDES.into_iter().enumerate() {
            // SAFETY: UI thread before checkout. Windows bounds event
            // activation separately; event buses never need audio tables.
            let count = unsafe { self.component.getBusCount(EVENT, native) };
            if !(0..=256).contains(&count) {
                return Err(unsupported(Unsupported::Count(dir, i64::from(count))));
            }
            counts[side] = count as usize;
        }
        Ok(counts)
    }

    /// CR-006: only routed index zero must be main. Other buses may have
    /// default/unknown metadata, including main-typed instrument inputs.
    fn production_layout(&self, instrument: &mut bool) -> Result<Layout, PluginError> {
        let counts = self.audio_counts()?;
        *instrument = self.class_instrument || (counts[0] == 0 && self.production_events()?[0] > 0);
        let mut masks = [[0; MAX_PORTS]; 2];
        for (side, (dir, native)) in SIDES.into_iter().enumerate() {
            let routed = native == OUTPUT || !*instrument;
            if routed && counts[side] == 0 {
                return Err(unsupported(Unsupported::MissingMain(dir)));
            }
            for (i, mask) in masks[side][..counts[side]].iter_mut().enumerate() {
                let bus = self.bus(AUDIO, native, i as i32)?;
                if routed && i == 0 {
                    if bus.busType != MAIN {
                        return Err(unsupported(Unsupported::MisplacedMain(dir)));
                    }
                    *mask = SpeakerArr::kStereo;
                } else {
                    // SAFETY: bounded physical index, writable mask. Some
                    // plugins only supply arrangements after negotiation.
                    let status =
                        unsafe { self.processor.getBusArrangement(native, i as i32, mask) };
                    if status != kResultOk || *mask == 0 {
                        *mask = SpeakerArr::kStereo;
                    }
                }
            }
        }
        // Even a declined proposal may yield usable stereo mains. Trust
        // actual bus widths, not the requested masks or the return code.
        self.propose(&mut masks, counts);
        if self.audio_counts()? != counts {
            return Err(PluginError::Unsupported(
                "VST3 audio bus count changed during negotiation".into(),
            ));
        }
        self.production_snapshot(counts, *instrument)
            .map(|(layout, _)| layout)
    }

    // Read-only: safe after setup and setActive, before handing out a processor.
    // Do not renegotiate or require meaningful roles for deactivated buses.
    fn production_snapshot(
        &self,
        counts: [usize; 2],
        instrument: bool,
    ) -> Result<(Layout, [usize; 2]), PluginError> {
        let actual = Layout::production(counts, |dir, i| {
            let bus = self.bus(AUDIO, dir, i)?;
            if i == 0 && (dir == OUTPUT || !instrument) && bus.busType != MAIN {
                return Err(PluginError::Unsupported(
                    "VST3 routed bus is no longer main".into(),
                ));
            }
            Ok(bus.channelCount)
        })?;
        let events = self.production_events()?;
        if instrument {
            if events[0] == 0 {
                return Err(unsupported(Unsupported::MissingNotes));
            }
            let notes = self.bus(EVENT, INPUT, 0)?;
            if notes.busType != MAIN || notes.channelCount <= 0 {
                return Err(unsupported(Unsupported::MissingNotes));
            }
        }
        Ok((actual, events))
    }

    fn verify_production(
        &self,
        negotiated: &Layout,
        instrument: bool,
    ) -> Result<[usize; 2], PluginError> {
        let (actual, events) = self.production_snapshot(self.audio_counts()?, instrument)?;
        if actual.ports != negotiated.ports {
            return Err(PluginError::ActivateFailed(
                "VST3 audio topology changed after negotiation".into(),
            ));
        }
        Ok(events)
    }

    fn propose(
        &self,
        masks: &mut [[SpeakerArrangement; MAX_PORTS]; 2],
        counts: [usize; 2],
    ) -> tresult {
        let [ins, outs] = masks;
        let inputs = &mut ins[..counts[0]];
        let outputs = &mut outs[..counts[1]];
        // SAFETY: inactive component; both arrays cover the reported buses
        // and remain exclusively borrowed for the synchronous call.
        unsafe {
            self.processor.setBusArrangements(
                if inputs.is_empty() {
                    ptr::null_mut()
                } else {
                    inputs.as_mut_ptr()
                },
                inputs.len() as i32,
                if outputs.is_empty() {
                    ptr::null_mut()
                } else {
                    outputs.as_mut_ptr()
                },
                outputs.len() as i32,
            )
        }
    }

    pub fn layout(&self, instrument: &mut bool, block: usize) -> Result<Layout, PluginError> {
        if self.buses.teardown_failed {
            return Err(PluginError::ActivateFailed(
                "VST3 deactivation failed; reload the instance".into(),
            ));
        }
        let Some(policy) = self.policy else {
            return self.production_layout(instrument);
        };
        let mut before = self.inspect()?;
        *instrument = before.instrument(self.class_instrument);
        let mut counts = [0; 2];
        for (side, (dir, _)) in SIDES.into_iter().enumerate() {
            let ports = before.inventory.ports(dir);
            counts[side] = ports.len();
            for (index, p) in ports.iter().enumerate() {
                if p.role == Role::Main {
                    before.arrangements[side][index] = SpeakerArr::kStereo;
                } else if policy == Policy::Strict {
                    return Err(unsupported(Unsupported::Extra(dir, index as u32)));
                }
            }
        }
        let result = self.propose(&mut before.arrangements, counts);
        if result != kResultOk && result != kResultFalse {
            return Err(PluginError::InstantiateFailed(
                "VST3 setBusArrangements failed".into(),
            ));
        }
        // Decline can also change the layout. Never derive tables from the request.
        let actual = self.inspect()?;
        *instrument = actual.instrument(self.class_instrument);
        actual.plan(*instrument, policy, block)?;
        Ok(Layout {
            ports: actual.effective(),
            extended: actual.extended(),
        })
    }

    pub fn validate(&self, instrument: bool, block: usize) -> Result<Layout, PluginError> {
        let mut detected = self.class_instrument;
        let actual = self.layout(&mut detected, block)?;
        if detected != instrument {
            return Err(PluginError::Unsupported(
                "VST3 class/slot mismatch; rescan".into(),
            ));
        }
        actual.require_stereo(instrument)?;
        Ok(actual)
    }

    pub fn activate(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
    ) -> Result<(u32, u32, super::audio::Tables), PluginError> {
        self.activate_inner(sample_rate, block, instrument, Activation::Ordinary)
    }

    pub(super) fn activate_keyed(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
    ) -> Result<(u32, u32, super::audio::Tables), PluginError> {
        if instrument || self.class_instrument || self.policy.is_some() {
            return Err(PluginError::Unsupported(
                "VST3 sidechain requires a production CR-006 effect".into(),
            ));
        }
        self.activate_inner(sample_rate, block, instrument, Activation::Keyed)
    }

    // Same layout and tables as an unkeyed effect, but a second refusal
    // must unwind just as strictly as the original keyed attempt.
    pub(super) fn activate_fallback(
        &mut self,
        sample_rate: u32,
        block: i32,
    ) -> Result<(u32, u32, super::audio::Tables), PluginError> {
        if !self.can_retry_unkeyed() {
            return Err(PluginError::ActivateFailed(
                "VST3 fallback requires verified teardown; reload the instance".into(),
            ));
        }
        self.activate_inner(sample_rate, block, false, Activation::Fallback)
    }

    // Check immediately after activate_keyed returns Err. The instance still
    // owns the restart latch and must independently check it before retrying.
    pub(super) fn can_retry_unkeyed(&self) -> bool {
        self.buses.can_retry()
    }

    fn key_width(&self, layout: &Layout) -> Result<usize, PluginError> {
        let expected = [layout.ports.inputs.len(), layout.ports.outputs.len()];
        if expected[0] < 2 || self.audio_counts()? != expected {
            return Err(PluginError::Unsupported(
                "VST3 input 1 missing or topology changed".into(),
            ));
        }
        layout.key_width(&self.bus(AUDIO, INPUT, 1)?)
    }

    fn activate_inner(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
        mode: Activation,
    ) -> Result<(u32, u32, super::audio::Tables), PluginError> {
        let keyed = mode == Activation::Keyed;
        let negotiated = self.validate(instrument, block as usize)?;
        if keyed {
            self.key_width(&negotiated)?;
        }
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as _,
            symbolicSampleSize: match self.precision {
                Precision::F32 | Precision::F32AndF64 => SAMPLE32,
                Precision::F64Only => return Err(unsupported(Unsupported::Precision)),
            },
            sampleRate: f64::from(sample_rate),
            maxSamplesPerBlock: block,
        };
        // SAFETY: activation and bus changes are serialized by VstInstance.
        // No processor has been handed out. Unwind partially activated buses.
        unsafe {
            if self.processor.setupProcessing(&mut setup) != kResultOk {
                return Err(PluginError::ActivateFailed(
                    "VST3 setupProcessing failed".into(),
                ));
            }
            let (tables, events, inspected) = if let Some(policy) = self.policy {
                let layout = self.inspect()?;
                let plan = layout.plan(instrument, policy, block as usize)?;
                (
                    super::audio::Tables::new(&plan, block as usize),
                    layout.events,
                    Some(layout),
                )
            } else {
                let events = self.verify_production(&negotiated, instrument)?;
                let counts = [
                    negotiated.ports.inputs.len(),
                    negotiated.ports.outputs.len(),
                ];
                let tables = if keyed {
                    let width = self.key_width(&negotiated)?;
                    super::audio::Tables::production_keyed(counts, block as usize, width)
                } else {
                    super::audio::Tables::production(counts, instrument, block as usize)
                };
                (tables, events, None)
            };
            if instrument && events[0] == 0 {
                return Err(unsupported(Unsupported::MissingNotes));
            }
            // Both planners guarantee that every routed main is at zero.
            // All physical slots, including disabled ones, get a decision.
            for (side, (_, native)) in SIDES.into_iter().enumerate() {
                for index in 0..tables.counts()[side] {
                    let key = keyed && native == INPUT && index == 1;
                    if key && let Err(error) = self.key_width(&negotiated) {
                        self.disable_buses();
                        return Err(error);
                    }
                    let enabled = key || (index == 0 && (native == OUTPUT || !instrument));
                    self.set_bus(AUDIO, native, index as i32, enabled, mode)?;
                }
            }
            for (side, (_, native)) in SIDES.into_iter().enumerate() {
                for index in 0..events[side] {
                    let enabled = native == INPUT && instrument && index == 0;
                    self.set_bus(EVENT, native, index as i32, enabled, mode)?;
                }
            }
            if self.component.setActive(1) != kResultOk {
                if mode != Activation::Ordinary {
                    // Don't assume the failed transition left the component
                    // inactive. Confirm that before touching any more buses.
                    self.deactivate();
                } else {
                    self.disable_buses();
                }
                return Err(PluginError::ActivateFailed("VST3 setActive failed".into()));
            }
            // Compare the physical inventory that produced the tables, not
            // the projected mains. Even a failed query must unwind activation.
            let unchanged = match inspected {
                Some(before) => self.inspect().is_ok_and(|after| after == before),
                None => {
                    self.verify_production(&negotiated, instrument).ok() == Some(events)
                        && (!keyed || self.key_width(&negotiated).is_ok())
                }
            };
            if !unchanged {
                self.deactivate();
                return Err(PluginError::ActivateFailed(
                    "VST3 bus topology changed or unreadable during activation".into(),
                ));
            }
            // A plugin may finalize its delay line only in setActive(true).
            Ok((
                self.processor.getLatencySamples(),
                self.processor.getTailSamples(),
                tables,
            ))
        }
    }

    fn set_bus(
        &mut self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        on: bool,
        mode: Activation,
    ) -> Result<(), PluginError> {
        // SAFETY: inactive component, bounded physical slot from fresh plan.
        if unsafe { self.component.activateBus(media, dir, index, u8::from(on)) } != kResultOk {
            self.buses.refused(mode, (media, dir, index), on);
            self.disable_buses();
            return Err(PluginError::ActivateFailed(format!(
                "VST3 activateBus({media}, {dir}, {index}, {on}) failed"
            )));
        }
        if on {
            self.buses.enabled.push((media, dir, index));
        }
        Ok(())
    }

    fn disable_buses(&mut self) {
        self.buses.unwind(|(media, dir, index)| {
            // SAFETY: bounded slots whose activation was attempted while inactive.
            unsafe { self.component.activateBus(media, dir, index, 0) == kResultOk }
        });
    }

    pub fn deactivate(&mut self) {
        // SAFETY: only after processor retirement (including setProcessing(false)).
        if unsafe { self.component.setActive(0) } != kResultOk {
            self.buses.teardown_failed = true;
            return;
        }
        self.disable_buses();
    }
}

impl Drop for Component {
    fn drop(&mut self) {
        if let Some(controller) = &self.controller {
            // SAFETY: still initialized. Editor was closed by VstInstance.
            unsafe { controller.setComponentHandler(ptr::null_mut()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use vst3::{Class, ComWrapper};

    #[test]
    fn fallback_failed_rollback_blocks_further_retry() {
        let main = (AUDIO, INPUT, 0);
        let key = (AUDIO, INPUT, 1);
        let output = (AUDIO, OUTPUT, 0);
        let mut state = BusState::default();
        state.enabled.push(main);
        state.refused(Activation::Keyed, key, true);
        let mut calls = Vec::new();
        state.unwind(|slot| {
            calls.push(slot);
            true
        });
        assert_eq!(calls, [key, main]);
        assert!(state.can_retry());

        state.enabled.push(main);
        state.refused(Activation::Fallback, output, true);
        calls.clear();
        state.unwind(|slot| {
            calls.push(slot);
            slot != output
        });
        assert_eq!(calls, [output, main]);
        assert!(!state.can_retry());
        state.unwind(|_| true);
        assert!(!state.can_retry());
    }

    #[test]
    fn fallback_refused_key_disable_latches_even_after_main_unwinds() {
        let mut state = BusState::default();
        state.enabled.push((AUDIO, INPUT, 0));
        state.refused(Activation::Fallback, (AUDIO, INPUT, 1), false);
        state.unwind(|_| true);
        assert!(!state.can_retry());
    }

    #[test]
    fn production_key_requires_the_first_audio_aux_and_its_negotiated_width() {
        for width in [0, 1, 2, 6] {
            let layout = Layout::production([3, 1], |dir, i| {
                Ok(if dir == INPUT && i == 1 { width } else { 2 })
            })
            .unwrap();
            // SAFETY: BusInfo is an integer record, as in Component::bus.
            let mut bus: BusInfo = unsafe { std::mem::zeroed() };
            bus.mediaType = AUDIO;
            bus.direction = INPUT;
            bus.busType = AUX;
            bus.channelCount = width;
            bus.flags = DEFAULT_ACTIVE;
            if !matches!(width, 1 | 2) {
                // Even with a stereo second auxiliary, never skip slot 1.
                assert!(layout.key_width(&bus).is_err());
                continue;
            }
            assert_eq!(layout.key_width(&bus).unwrap(), width as usize);
            bus.channelCount = 3 - width;
            assert!(layout.key_width(&bus).is_err());
            bus.channelCount = width;
            bus.busType = MAIN;
            assert!(layout.key_width(&bus).is_err());
            bus.busType = AUX;
            bus.flags = CONTROL;
            assert!(layout.key_width(&bus).is_err());
            bus.flags = 0;
            bus.direction = OUTPUT;
            assert!(layout.key_width(&bus).is_err());
            bus.direction = INPUT;
            bus.mediaType = EVENT;
            assert!(layout.key_width(&bus).is_err());
        }
    }

    #[test]
    fn production_widths_are_per_bus_and_mono_remains_diagnostic() {
        let actual = Layout::production([32, 32], |dir, i| match (dir, i) {
            (OUTPUT, 0) => Ok(2),
            (INPUT, 0) => Ok(1),
            (_, 1) => Ok(0),
            _ => Ok(16),
        })
        .unwrap();
        assert_eq!(&actual.ports.inputs[..2], &[1, 0]);
        assert_eq!(&actual.ports.outputs[2..], &[16; 30]);
        assert!(actual.require_stereo(false).is_err());
        actual.require_stereo(true).unwrap();
        for invalid in [-1, 17] {
            assert!(
                Layout::production([1, 2], |_, i| Ok(if i == 0 { 2 } else { invalid })).is_err()
            );
        }
    }

    #[derive(Default)]
    struct Endpoint {
        refuse: bool,
        peer: Cell<*mut IConnectionPoint>,
    }

    impl Class for Endpoint {
        type Interfaces = (IConnectionPoint,);
    }

    impl IConnectionPointTrait for Endpoint {
        unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
            if self.refuse {
                return kResultFalse;
            }
            self.peer.set(other);
            kResultOk
        }

        unsafe fn disconnect(&self, other: *mut IConnectionPoint) -> tresult {
            if self.peer.get() != other {
                return kResultFalse;
            }
            self.peer.set(ptr::null_mut());
            kResultOk
        }

        unsafe fn notify(&self, _: *mut IMessage) -> tresult {
            kNotImplemented
        }
    }

    #[test]
    fn controller_disconnects_on_normal_and_partial_setup() {
        for refuse in [false, true] {
            let a = ComWrapper::new(Endpoint::default());
            let b = ComWrapper::new(Endpoint {
                refuse,
                ..Endpoint::default()
            });
            let connection = Connection::new(a.to_com_ptr().unwrap(), b.to_com_ptr().unwrap());
            assert_eq!(connection.is_err(), refuse);
            if !refuse {
                assert_eq!(
                    a.peer.get(),
                    b.as_com_ref::<IConnectionPoint>().unwrap().as_ptr()
                );
                assert_eq!(
                    b.peer.get(),
                    a.as_com_ref::<IConnectionPoint>().unwrap().as_ptr()
                );
            }
            drop(connection);
            assert!(a.peer.get().is_null());
            assert!(b.peer.get().is_null());
        }
    }
}

/// Raw bus enumeration diagnostics for installed system plugins.
/// Run: cargo test -p rizz-plugin-clap --lib probe_tests -- --ignored --nocapture
#[cfg(all(test, windows))]
mod probe_tests {
    use super::*;

    #[test]
    #[ignore = "requires installed VST3 plugins"]
    fn enumerate_system_plugin_buses() {
        let roots = [
            std::path::Path::new(r"C:\Program Files\Common Files\VST3"),
            std::path::Path::new(r"C:\Users\kyle\AppData\Local\Programs\Common\VST3"),
        ];
        for entry in roots
            .iter()
            .flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten())
        {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "vst3") {
                continue;
            }
            let binaries = rizz_plugin::find_hosted_plugin_files(std::slice::from_ref(&path));
            for binary in &binaries {
                let Ok(module) = Module::load(binary) else {
                    continue;
                };
                let Ok(classes) = module.classes() else {
                    continue;
                };
                for class in classes {
                    let Ok(module) = Module::load(binary) else {
                        continue;
                    };
                    let Some(component) = Component::new(module, &class.cid, class.instrument).ok()
                    else {
                        eprintln!("{}: no component", class.name);
                        continue;
                    };
                    let mut line = format!("{} (inst={}):", class.name, class.instrument);
                    for (media, dir, label) in [
                        (AUDIO, INPUT, "ain"),
                        (AUDIO, OUTPUT, "aout"),
                        (EVENT, INPUT, "ein"),
                    ] {
                        // SAFETY: diagnostic enumeration before activation.
                        let count = unsafe { component.component.getBusCount(media, dir) };
                        let mut buses = Vec::new();
                        for i in 0..count {
                            let mut bus: BusInfo = unsafe { std::mem::zeroed() };
                            let ok =
                                unsafe { component.component.getBusInfo(media, dir, i, &mut bus) };
                            if ok == kResultOk {
                                buses
                                    .push(format!("{}:ch{}:t{}", i, bus.channelCount, bus.busType));
                            } else {
                                buses.push(format!("{i}:ERR{ok:x}"));
                            }
                        }
                        line.push_str(&format!(" {label}={count}[{}]", buses.join(",")));
                    }
                    let mut instrument = class.instrument;
                    match component.layout(&mut instrument, 1) {
                        Ok(l) => line.push_str(&format!(
                            " -> in{:?} out{:?}",
                            l.ports.inputs, l.ports.outputs
                        )),
                        Err(e) => line.push_str(&format!(" -> ERR {e}")),
                    }
                    let mut probe = component;
                    if probe.attach_controller().is_ok()
                        && let Some(ctrl) = &probe.controller
                    {
                        // SAFETY: diagnostic read on the UI thread.
                        line.push_str(&format!(" params={}", unsafe { ctrl.getParameterCount() }));
                    }
                    eprintln!("{line}");
                }
            }
        }
    }
}
