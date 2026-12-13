//! Owning, main-thread half of the SDK component lifecycle.

use std::ptr;
use std::rc::Rc;

use rizz_core::plugin_api::{AudioPortLayout, PluginError};
use vst3::ComPtr;
use vst3::Steinberg::{Vst::*, *};

use super::module::Module;

const AUDIO: MediaType = MediaTypes_::kAudio as _;
const EVENT: MediaType = MediaTypes_::kEvent as _;
const INPUT: BusDirection = BusDirections_::kInput as _;
const OUTPUT: BusDirection = BusDirections_::kOutput as _;
const SAMPLE32: i32 = SymbolicSampleSizes_::kSample32 as _;
const MAIN: BusType = BusTypes_::kMain as _;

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
}

impl Component {
    pub fn new(module: Rc<Module>, cid: &TUID) -> Result<Self, PluginError> {
        let component = module.create::<IComponent>(cid)?;
        let init = Initialized::new(component.clone().upcast(), &module)?;
        let processor = component
            .cast::<IAudioProcessor>()
            .ok_or_else(|| PluginError::Unsupported("VST3 class has no audio processor".into()))?;
        // SAFETY: initialized component on UI thread, before setupProcessing.
        if unsafe { processor.canProcessSampleSize(SAMPLE32) } != kResultOk {
            return Err(PluginError::Unsupported(
                "VST3 requires 32-bit float processing".into(),
            ));
        }
        Ok(Self {
            connection: None,
            controller_init: None,
            _component_init: init,
            processor,
            controller: None,
            component,
            module,
            buses: Vec::new(),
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

    pub fn note_input(&self) -> bool {
        // SAFETY: queried on the UI thread, never during processing.
        unsafe {
            self.component.getBusCount(AUDIO, INPUT) == 0
                && self.component.getBusCount(EVENT, INPUT) > 0
        }
    }

    fn bus(&self, media: MediaType, direction: BusDirection) -> Result<BusInfo, PluginError> {
        // SAFETY: BusInfo is a C record of integers; read only on success.
        unsafe {
            let mut bus: BusInfo = std::mem::zeroed();
            if self.component.getBusInfo(media, direction, 0, &mut bus) == kResultOk
                && bus.busType == MAIN
            {
                return Ok(bus);
            }
        }
        Err(PluginError::Unsupported("Missing VST3 main bus".into()))
    }

    pub fn layout(&self, instrument: bool) -> Result<AudioPortLayout, PluginError> {
        let inputs = i32::from(!instrument);
        // The audio adapter has exactly one slot per direction. VST3 can
        // require slots even for inactive buses, so reject extra audio buses.
        // SAFETY: called before activation, with one arrangement per bus.
        unsafe {
            let counts_match = || {
                self.component.getBusCount(AUDIO, INPUT) == inputs
                    && self.component.getBusCount(AUDIO, OUTPUT) == 1
            };
            if !counts_match() {
                return Err(PluginError::Unsupported(
                    "Expected one VST3 output and no auxiliary audio buses".into(),
                ));
            }
            let mut input = SpeakerArr::kStereo;
            let mut output = SpeakerArr::kStereo;
            // Even kResultFalse can mean a plugin chose a fallback. Verify
            // the actual resulting arrangement and channel count below.
            self.processor.setBusArrangements(
                if instrument {
                    ptr::null_mut()
                } else {
                    &mut input
                },
                inputs,
                &mut output,
                1,
            );
            if !counts_match() {
                return Err(PluginError::Unsupported(
                    "VST3 audio bus count changed".into(),
                ));
            }
            for dir in [INPUT, OUTPUT] {
                if dir == INPUT && instrument {
                    continue;
                }
                let mut arrangement = 0;
                if self.bus(AUDIO, dir)?.channelCount != 2
                    || self.processor.getBusArrangement(dir, 0, &mut arrangement) != kResultOk
                    || arrangement != SpeakerArr::kStereo
                {
                    return Err(PluginError::Unsupported(
                        "Expected stereo VST3 main audio buses".into(),
                    ));
                }
            }
        }
        if instrument && (!self.note_input() || self.bus(EVENT, INPUT)?.channelCount <= 0) {
            return Err(PluginError::Unsupported(
                "Expected VST3 note input on event bus 0".into(),
            ));
        }
        Ok(AudioPortLayout {
            inputs: vec![2; inputs as usize],
            outputs: vec![2],
        })
    }

    pub fn activate(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
    ) -> Result<(u32, u32), PluginError> {
        self.layout(instrument)?;
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as _,
            symbolicSampleSize: SAMPLE32,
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
            for (media, dir, enabled) in [
                (AUDIO, INPUT, !instrument),
                (AUDIO, OUTPUT, true),
                (EVENT, INPUT, instrument),
                (EVENT, OUTPUT, false),
            ] {
                let count = self.component.getBusCount(media, dir);
                if !(0..=256).contains(&count)
                    || (media == AUDIO && count != i32::from(enabled))
                    || (enabled && count == 0)
                {
                    self.disable_buses();
                    return Err(PluginError::ActivateFailed("Invalid VST3 bus count".into()));
                }
                for index in 0..count {
                    let on = enabled && index == 0;
                    if self.component.activateBus(media, dir, index, u8::from(on)) != kResultOk {
                        self.disable_buses();
                        return Err(PluginError::ActivateFailed(
                            "VST3 bus activation failed".into(),
                        ));
                    }
                    if on {
                        self.buses.push((media, dir, index));
                    }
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
            ))
        }
    }

    fn disable_buses(&mut self) {
        for (media, dir, index) in self.buses.drain(..).rev() {
            // SAFETY: these buses were successfully enabled while inactive.
            unsafe { self.component.activateBus(media, dir, index, 0) };
        }
    }

    pub fn deactivate(&mut self) {
        // SAFETY: only after processor retirement (including setProcessing(false)).
        unsafe { self.component.setActive(0) };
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
