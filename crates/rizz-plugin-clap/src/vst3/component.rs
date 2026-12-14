//! Owning, main-thread half of the SDK component lifecycle.

use std::ptr;
use std::rc::Rc;

use rizz_core::plugin_api::{AudioPortLayout, PluginError};
use rizz_plugin::layout::{
    CaptureError, Direction, Disposition, Inventory, Kind, MAX_PORTS, Plan, Policy, Port,
    Precision, Role, Unsupported, checked_count,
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

pub(super) struct Layout {
    inventory: Inventory,
    arrangements: [[SpeakerArrangement; MAX_PORTS]; 2],
    events: [usize; 2],
}

impl Layout {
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

pub(super) struct Component {
    // Field order matters: disconnect, terminate, release, unload.
    connection: Option<Connection>,
    controller_init: Option<Initialized>,
    _component_init: Initialized,
    pub processor: ComPtr<IAudioProcessor>,
    pub controller: Option<ComPtr<IEditController>>,
    component: ComPtr<IComponent>,
    module: Rc<Module>,
    buses: Vec<(MediaType, BusDirection, i32)>,
    teardown_failed: bool,
    policy: Policy,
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
            buses: Vec::new(),
            teardown_failed: false,
            policy: if std::env::var_os("RIZZ_MAIN_ONLY").as_deref()
                == Some(std::ffi::OsStr::new("1"))
            {
                Policy::Deactivate
            } else {
                Policy::Strict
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
                && bus.mediaType == media
                && bus.direction == direction
                && matches!(bus.busType, MAIN | AUX)
            {
                return Ok(bus);
            }
        }
        Err(PluginError::InstantiateFailed(format!(
            "Invalid VST3 getBusInfo({media}, {direction}, {index})"
        )))
    }

    fn inspect(&self) -> Result<Layout, PluginError> {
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
        Ok(Layout {
            inventory,
            arrangements,
            events,
        })
    }

    pub fn layout(&self, instrument: &mut bool, block: usize) -> Result<Layout, PluginError> {
        if self.teardown_failed {
            return Err(PluginError::ActivateFailed(
                "VST3 deactivation failed; reload the instance".into(),
            ));
        }
        let mut before = self.inspect()?;
        *instrument = before.instrument(self.class_instrument);
        let mut counts = [0; 2];
        for (side, (dir, _)) in SIDES.into_iter().enumerate() {
            let ports = before.inventory.ports(dir);
            counts[side] = ports.len() as i32;
            for (index, p) in ports.iter().enumerate() {
                if p.role == Role::Main {
                    before.arrangements[side][index] = SpeakerArr::kStereo;
                } else if self.policy == Policy::Strict {
                    return Err(unsupported(Unsupported::Extra(dir, index as u32)));
                }
            }
        }
        let [ins, outs] = &mut before.arrangements;
        // SAFETY: UI thread, inactive, arrays sized for the bounded counts.
        let result = unsafe {
            self.processor.setBusArrangements(
                if counts[0] == 0 {
                    ptr::null_mut()
                } else {
                    ins.as_mut_ptr()
                },
                counts[0],
                if counts[1] == 0 {
                    ptr::null_mut()
                } else {
                    outs.as_mut_ptr()
                },
                counts[1],
            )
        };
        if result != kResultOk && result != kResultFalse {
            return Err(PluginError::InstantiateFailed(
                "VST3 setBusArrangements failed".into(),
            ));
        }
        // Decline can also change the layout. Never derive tables from the request.
        let actual = self.inspect()?;
        *instrument = actual.instrument(self.class_instrument);
        actual.plan(*instrument, self.policy, block)?;
        Ok(actual)
    }

    pub fn validate(&self, instrument: bool, block: usize) -> Result<Layout, PluginError> {
        let mut detected = self.class_instrument;
        let actual = self.layout(&mut detected, block)?;
        if detected != instrument {
            return Err(PluginError::Unsupported(
                "VST3 class/slot mismatch; rescan".into(),
            ));
        }
        Ok(actual)
    }

    pub fn activate(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
    ) -> Result<(u32, u32, super::audio::Tables), PluginError> {
        let negotiated = self.validate(instrument, block as usize)?;
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as _,
            symbolicSampleSize: match negotiated.inventory.precision() {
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
            let layout = self.inspect()?;
            let plan = layout.plan(instrument, self.policy, block as usize)?;
            let tables = super::audio::Tables::new(&plan, block as usize);
            for (dir, native) in SIDES {
                for (index, _, action) in plan.ports(dir) {
                    self.set_bus(AUDIO, native, index as i32, action == Disposition::Main)?;
                }
            }
            for (side, (_, native)) in SIDES.into_iter().enumerate() {
                for index in 0..layout.events[side] {
                    let enabled = native == INPUT && plan.note_input() == Some(index as u32);
                    self.set_bus(EVENT, native, index as i32, enabled)?;
                }
            }
            if self.component.setActive(1) != kResultOk {
                self.disable_buses();
                return Err(PluginError::ActivateFailed("VST3 setActive failed".into()));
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
    ) -> Result<(), PluginError> {
        // SAFETY: inactive component, bounded physical slot from fresh plan.
        if unsafe { self.component.activateBus(media, dir, index, u8::from(on)) } != kResultOk {
            self.disable_buses();
            return Err(PluginError::ActivateFailed(format!(
                "VST3 activateBus({media}, {dir}, {index}, {on}) failed"
            )));
        }
        if on {
            self.buses.push((media, dir, index));
        }
        Ok(())
    }

    fn disable_buses(&mut self) {
        for (media, dir, index) in self.buses.drain(..).rev() {
            // SAFETY: these buses were successfully enabled while inactive.
            self.teardown_failed |=
                unsafe { self.component.activateBus(media, dir, index, 0) } != kResultOk;
        }
    }

    pub fn deactivate(&mut self) {
        // SAFETY: only after processor retirement (including setProcessing(false)).
        if unsafe { self.component.setActive(0) } != kResultOk {
            self.teardown_failed = true;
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
