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

    /// Reads one bus arrangement, falling back to stereo when the plugin
    /// reports none yet (some plugins only finalize arrangements when asked).
    unsafe fn arrangement(&self, dir: BusDirection, index: i32) -> SpeakerArrangement {
        let mut arrangement = 0;
        // SAFETY: arrangement is a writable integer; read only on success.
        if unsafe {
            self.processor
                .getBusArrangement(dir, index, &mut arrangement)
        } == kResultOk
            && arrangement != 0
        {
            arrangement
        } else {
            SpeakerArr::kStereo
        }
    }

    /// Enumerates and negotiates the complete audio bus layout (CR-006).
    ///
    /// Steinberg requires the host to address every audio bus in
    /// `setBusArrangements` and `ProcessData`, regardless of activation
    /// state. The host proposes stereo on each main bus (index 0) and the
    /// current arrangement on auxiliary buses, then re-reads the resulting
    /// arrangements: a plugin may adapt or fall back, and only the actual
    /// outcome is recorded. Auxiliary buses are never activated; whether the
    /// resulting layout is insertable is decided by the shared
    /// [`AudioPortLayout`] rules so scanner and runtime always agree.
    pub fn layout(&self, instrument: bool) -> Result<AudioPortLayout, PluginError> {
        let max = rizz_core::plugin_api::MAX_HOST_BUSES as i32;
        // SAFETY: called before activation. Arrangement arrays cover exactly
        // the reported bus counts and outlive the synchronous calls.
        unsafe {
            let counts = |dir| self.component.getBusCount(AUDIO, dir);
            let (in_count, out_count) = (counts(INPUT), counts(OUTPUT));
            if !(0..=max).contains(&in_count) || !(0..=max).contains(&out_count) {
                return Err(PluginError::Unsupported(format!(
                    "VST3 audio bus count out of range ({in_count} inputs, {out_count} outputs)"
                )));
            }
            if out_count == 0 {
                return Err(PluginError::Unsupported(
                    "VST3 plugin has no audio output bus".into(),
                ));
            }
            if !instrument && in_count == 0 {
                return Err(PluginError::Unsupported(
                    "VST3 effect has no audio input bus".into(),
                ));
            }
            // Bus 0 must be the main bus wherever the host routes audio:
            // the output always, and the input for effects. Instrument
            // inputs are never activated, so their bus types are irrelevant
            // (Surge XT types its instrument input as a kAux sidechain).
            // The shared layout contract requires the main port first, and
            // reordering positional VST3 buses would corrupt ProcessData
            // indexing.
            let propose = |dir, count| -> Result<Vec<SpeakerArrangement>, PluginError> {
                let mut arrangements = Vec::with_capacity(count as usize);
                for index in 0..count {
                    let mut bus: BusInfo = std::mem::zeroed();
                    if self.component.getBusInfo(AUDIO, dir, index, &mut bus) != kResultOk {
                        return Err(PluginError::Unsupported(format!(
                            "VST3 audio bus {index} enumeration failed"
                        )));
                    }
                    let routed = dir == OUTPUT || !instrument;
                    if routed && index == 0 && bus.busType != MAIN {
                        return Err(PluginError::Unsupported(
                            "VST3 first routed audio bus is not the main bus".into(),
                        ));
                    }
                    arrangements.push(if index == 0 && routed {
                        SpeakerArr::kStereo
                    } else {
                        self.arrangement(dir, index)
                    });
                }
                Ok(arrangements)
            };
            let mut inputs = propose(INPUT, in_count)?;
            let mut outputs = propose(OUTPUT, out_count)?;
            // Even kResultFalse can mean a plugin chose a fallback. Verify
            // the actual resulting arrangements and channel counts below.
            self.processor.setBusArrangements(
                if in_count == 0 {
                    ptr::null_mut()
                } else {
                    inputs.as_mut_ptr()
                },
                in_count,
                if out_count == 0 {
                    ptr::null_mut()
                } else {
                    outputs.as_mut_ptr()
                },
                out_count,
            );
            if counts(INPUT) != in_count || counts(OUTPUT) != out_count {
                return Err(PluginError::Unsupported(
                    "VST3 audio bus count changed during negotiation".into(),
                ));
            }
            // Record the actual post-negotiation channel counts, including
            // for unusable plugins: a mono or surround main bus is diagnosed
            // accurately from the layout instead of failing the probe.
            let collect = |dir, count| -> Result<Vec<u32>, PluginError> {
                let mut channels = Vec::with_capacity(count as usize);
                for index in 0..count {
                    let mut bus: BusInfo = std::mem::zeroed();
                    if self.component.getBusInfo(AUDIO, dir, index, &mut bus) != kResultOk
                        || !(0..=rizz_core::plugin_api::MAX_BUS_CHANNELS as i32)
                            .contains(&bus.channelCount)
                    {
                        return Err(PluginError::Unsupported(format!(
                            "VST3 audio bus {index} channels unreadable or unsound"
                        )));
                    }
                    channels.push(bus.channelCount as u32);
                }
                Ok(channels)
            };
            let inputs = collect(INPUT, in_count)?;
            let outputs = collect(OUTPUT, out_count)?;
            // Instruments need an event input, regardless of any audio
            // input buses (those stay deactivated): samplers and workstations
            // like Maschine and Reaktor expose both. CR-006.
            if instrument
                && (self.component.getBusCount(EVENT, INPUT) == 0
                    || self.bus(EVENT, INPUT)?.channelCount <= 0)
            {
                return Err(PluginError::Unsupported(
                    "Expected VST3 note input on event bus 0".into(),
                ));
            }
            Ok(AudioPortLayout { inputs, outputs })
        }
    }

    /// Validates the negotiated layout against the shared host rules and
    /// returns the total audio bus counts for processor preallocation.
    pub fn validate(&self, instrument: bool) -> Result<(usize, usize), PluginError> {
        let layout = self.layout(instrument)?;
        let supported = if instrument {
            layout.is_host_instrument()
        } else {
            layout.is_host_effect()
        };
        if !supported {
            return Err(PluginError::Unsupported(format!(
                "VST3 audio layout unsupported: inputs {:?}, outputs {:?} (need stereo main buses)",
                layout.inputs, layout.outputs
            )));
        }
        // SAFETY: counts were validated against MAX_HOST_BUSES in layout().
        unsafe {
            Ok((
                self.component.getBusCount(AUDIO, INPUT) as usize,
                self.component.getBusCount(AUDIO, OUTPUT) as usize,
            ))
        }
    }

    pub fn activate(
        &mut self,
        sample_rate: u32,
        block: i32,
        instrument: bool,
    ) -> Result<(u32, u32), PluginError> {
        self.validate(instrument)?;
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
                if !(0..=256).contains(&count) || (enabled && count == 0) {
                    self.disable_buses();
                    return Err(PluginError::ActivateFailed("Invalid VST3 bus count".into()));
                }
                // Only the main bus of each direction is activated (CR-006).
                // Auxiliary buses stay inactive: the plugin must not process
                // them, and ProcessData carries zero-channel entries for them.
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

    /// Total audio bus counts after activation, for processor preallocation.
    /// ProcessData must carry an entry for every bus, active or not.
    pub fn audio_bus_counts(&self) -> (usize, usize) {
        // SAFETY: read-only enumeration on the UI thread.
        unsafe {
            (
                self.component.getBusCount(AUDIO, INPUT).max(0) as usize,
                self.component.getBusCount(AUDIO, OUTPUT).max(0) as usize,
            )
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

#[cfg(test)]
mod probe_tests {
    //! Raw bus enumeration diagnostics for installed system plugins.
    //! Run: cargo test -p rizz-plugin-clap --lib probe_tests -- --ignored --nocapture
    #![cfg(windows)]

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
                    let Some(component) = Component::new(module, &class.cid).ok() else {
                        eprintln!("{}: no component", class.name);
                        continue;
                    };
                    let mut line = format!("{} (inst={}):", class.name, class.instrument);
                    for (media, dir, label) in [
                        (
                            MediaTypes_::kAudio as i32,
                            BusDirections_::kInput as i32,
                            "ain",
                        ),
                        (
                            MediaTypes_::kAudio as i32,
                            BusDirections_::kOutput as i32,
                            "aout",
                        ),
                        (
                            MediaTypes_::kEvent as i32,
                            BusDirections_::kInput as i32,
                            "ein",
                        ),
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
                    match component.layout(class.instrument) {
                        Ok(l) => line.push_str(&format!(" -> in{:?} out{:?}", l.inputs, l.outputs)),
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
