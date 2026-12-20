use super::*;
use rizz_core::{
    ConstantTempoMap, DeviceId, NativeInstrumentSlot, Passthrough, Rgb, TempoBpm, Ticks, TimeMap,
    Track, TrackId,
};
use rizz_dsp::forge::{matrix::Source, recipes};
use rizz_engine::{
    forge_live::ControlHook,
    forge_node::{
        ForgeNode, LiveEvent, LiveGate, control_id,
        lanes::{RACK_KEY, RackInputs},
    },
    forge_patch::{RecipeBanks, table_references},
    mix::MusicRack,
    rack::macro_lanes,
};
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::mem::zeroed;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

#[global_allocator]
static ALLOC: rizz_engine::alloc_guard::CountingAllocator =
    rizz_engine::alloc_guard::CountingAllocator;

fn instance_from_factory(factory: ComPtr<IPluginFactory>) -> ComPtr<IComponent> {
    unsafe {
        let mut info: PClassInfo = zeroed();
        assert_eq!(factory.getClassInfo(0, &mut info), kResultOk);
        let mut raw = null_mut();
        assert_eq!(
            factory.createInstance(info.cid.as_ptr(), IComponent_iid.as_ptr(), &mut raw),
            kResultOk
        );
        let component = ComPtr::<IComponent>::from_raw(raw.cast()).unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        component
    }
}

fn instance() -> ComPtr<IComponent> {
    unsafe { instance_from_factory(ComPtr::from_raw(GetPluginFactory()).unwrap()) }
}

fn bus(channels: &mut [*mut f32; 2]) -> AudioBusBuffers {
    AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: channels.as_mut_ptr(),
        },
    }
}

fn states_and_flags_to_ffi(flags: ProcessContext_::StatesAndFlags) -> u32 {
    #[cfg(target_os = "windows")]
    {
        flags as u32
    }
    #[cfg(not(target_os = "windows"))]
    {
        flags
    }
}

fn process_mode_to_ffi(mode: ProcessModes) -> i32 {
    #[cfg(target_os = "windows")]
    {
        mode
    }
    #[cfg(not(target_os = "windows"))]
    {
        mode as i32
    }
}

fn prepare_custom(
    c: &ComPtr<IComponent>,
    p: &ComPtr<IAudioProcessor>,
    frames: i32,
    sample_rate: f64,
    mode: ProcessModes,
) {
    unsafe {
        let mut setup = ProcessSetup {
            processMode: process_mode_to_ffi(mode),
            symbolicSampleSize: FLOAT,
            maxSamplesPerBlock: frames,
            sampleRate: sample_rate,
        };
        assert_eq!(p.setupProcessing(&mut setup), kResultOk);
        assert_eq!(c.setActive(1), kResultOk);
        assert_eq!(p.setProcessing(1), kResultOk);
    }
}

fn prepare(c: &ComPtr<IComponent>, p: &ComPtr<IAudioProcessor>, frames: i32) {
    prepare_custom(c, p, frames, 48000., ProcessModes_::kRealtime);
}

struct Events(Vec<Event>);
impl Class for Events {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getEvent(&self, i: i32, e: *mut Event) -> tresult {
        let Some(event) = self.0.get(i as usize) else {
            return kResultFalse;
        };
        unsafe { e.write(*event) };
        kResultOk
    }
    unsafe fn addEvent(&self, _: *mut Event) -> tresult {
        kNotImplemented
    }
}

#[derive(Default)]
struct RecordingComponentHandler(RefCell<Vec<(u8, ParamID, f64)>>);

impl Class for RecordingComponentHandler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for RecordingComponentHandler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.0.borrow_mut().push((0, id, 0.));
        kResultOk
    }
    unsafe fn performEdit(&self, id: ParamID, value: f64) -> tresult {
        self.0.borrow_mut().push((1, id, value));
        kResultOk
    }
    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.0.borrow_mut().push((2, id, 0.));
        kResultOk
    }
    unsafe fn restartComponent(&self, flags: i32) -> tresult {
        self.0.borrow_mut().push((3, 0, flags as f64));
        kResultOk
    }
}

type ResizeRequest = (usize, i32, i32, i32, i32);

#[derive(Default)]
struct RecordingPlugFrame {
    requests: RefCell<Vec<ResizeRequest>>,
    acknowledge: Cell<bool>,
    skip_when_size_matches: Cell<bool>,
    registered_events: RefCell<Vec<(usize, i32)>>,
    unregistered_events: RefCell<Vec<usize>>,
    registered_timers: RefCell<Vec<(usize, u64)>>,
    unregistered_timers: RefCell<Vec<usize>>,
}

impl Class for RecordingPlugFrame {
    type Interfaces = (IPlugFrame, Linux::IRunLoop);
}

impl IPlugFrameTrait for RecordingPlugFrame {
    unsafe fn resizeView(&self, view: *mut IPlugView, new_size: *mut ViewRect) -> tresult {
        if view.is_null() || new_size.is_null() {
            return kInvalidArgument;
        }
        let rect = unsafe { *new_size };
        self.requests.borrow_mut().push((
            view as usize,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
        ));
        let Some(view) = (unsafe { ComRef::from_raw(view) }) else {
            return kResultFalse;
        };
        if self.skip_when_size_matches.get() {
            let mut current: ViewRect = unsafe { zeroed() };
            if unsafe { view.getSize(&mut current) } == kResultOk
                && current.right.saturating_sub(current.left)
                    == rect.right.saturating_sub(rect.left)
                && current.bottom.saturating_sub(current.top)
                    == rect.bottom.saturating_sub(rect.top)
            {
                return kResultOk;
            }
        }
        if !self.acknowledge.get() {
            return kResultOk;
        }
        unsafe { view.onSize(new_size) }
    }
}

impl Linux::IRunLoopTrait for RecordingPlugFrame {
    unsafe fn registerEventHandler(
        &self,
        handler: *mut Linux::IEventHandler,
        fd: Linux::FileDescriptor,
    ) -> tresult {
        if handler.is_null() || fd < 0 {
            return kInvalidArgument;
        }
        self.registered_events
            .borrow_mut()
            .push((handler as usize, fd));
        kResultOk
    }

    unsafe fn unregisterEventHandler(&self, handler: *mut Linux::IEventHandler) -> tresult {
        if handler.is_null() {
            return kInvalidArgument;
        }
        self.unregistered_events.borrow_mut().push(handler as usize);
        kResultOk
    }

    unsafe fn registerTimer(
        &self,
        handler: *mut Linux::ITimerHandler,
        milliseconds: Linux::TimerInterval,
    ) -> tresult {
        if handler.is_null() || milliseconds == 0 {
            return kInvalidArgument;
        }
        self.registered_timers
            .borrow_mut()
            .push((handler as usize, milliseconds));
        kResultOk
    }

    unsafe fn unregisterTimer(&self, handler: *mut Linux::ITimerHandler) -> tresult {
        if handler.is_null() {
            return kInvalidArgument;
        }
        self.unregistered_timers.borrow_mut().push(handler as usize);
        kResultOk
    }
}

#[test]
fn editor_binding_forwards_osc1_pos_gestures_to_host_handler() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        let descriptor = DESCRIPTORS[index];
        assert_eq!(descriptor.key, "osc1.pos");
        assert_eq!(
            (descriptor.min, descriptor.max, descriptor.default),
            (0., 1., 0.)
        );
        let plain = edit.normalizedParamToPlain(ID_OSC1_POS, 0.62);
        assert!((plain - 0.62).abs() < 1e-12);
        assert!((edit.plainParamToNormalized(ID_OSC1_POS, plain) - 0.62).abs() < 1e-12);
        assert_eq!(plugin.host_begin_edit(PARAM_COUNT), kInvalidArgument);
        assert_eq!(plugin.host_perform_edit(PROGRAM, 0.), kInvalidArgument);
        assert_eq!(plugin.host_begin_edit(index), kResultOk);
        assert_eq!(plugin.host_perform_edit(index, 0.62), kResultOk);
        assert_eq!(plugin.host_end_edit(index), kResultOk);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.62),
                (2, ID_OSC1_POS, 0.)
            ]
        );
        assert_eq!(plugin.value(index), 0.62);

        recorder.0.borrow_mut().clear();
        assert_eq!(edit.setComponentHandler(null_mut()), kResultOk);
        assert_eq!(plugin.host_perform_edit(index, 0.5), kResultFalse);
        assert_eq!(plugin.value(index), 0.5);
        assert!(recorder.0.borrow().is_empty());
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

fn recording_editor(plugin: &ComWrapper<Plugin>) -> ComWrapper<editor::EditorView> {
    let view = ComWrapper::new(editor::EditorView::new(
        plugin.editor_scalar_adapter(),
        plugin.output_peak_meter.clone(),
        plugin.output_peak_revision.clone(),
        plugin.audition_router.clone(),
    ));
    if let Some(ptr) = view.to_com_ptr::<IPlugView>() {
        view.set_view_ptr(ptr.as_ptr());
    }
    let event_handler = view.to_com_ptr::<Linux::IEventHandler>();
    let timer_handler = view.to_com_ptr::<Linux::ITimerHandler>();
    view.set_runloop_handler_ptrs(
        event_handler
            .as_ref()
            .map_or(null_mut(), |ptr| ptr.as_ptr()),
        timer_handler
            .as_ref()
            .map_or(null_mut(), |ptr| ptr.as_ptr()),
    );
    view
}

fn editor_platform() -> FIDString {
    #[cfg(target_os = "windows")]
    {
        kPlatformTypeHWND
    }
    #[cfg(target_os = "macos")]
    {
        kPlatformTypeNSView
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        kPlatformTypeX11EmbedWindowID
    }
}

struct PluginRig {
    plugin: ComWrapper<Plugin>,
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    recorder: ComWrapper<RecordingComponentHandler>,
}

fn plugin_rig(frames: i32) -> PluginRig {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, frames);
        PluginRig {
            plugin,
            component,
            processor,
            recorder,
        }
    }
}

impl PluginRig {
    fn render_note_bits(&self) -> (Vec<u32>, Vec<u32>) {
        let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        stereo_bits(&process(&self.processor, events.as_ptr(), 64))
    }

    fn shutdown(&self) {
        unsafe {
            let _ = self.processor.setProcessing(0);
            assert_eq!(self.component.setActive(0), kResultOk);
            assert_eq!(self.plugin.terminate(), kResultOk);
        }
    }
}

fn lane_note_ids_for_channel(plugin: &ComWrapper<Plugin>, pitch: u8, channel: u8) -> Vec<i32> {
    let key = usize::from(pitch) + usize::from(channel) * 128;
    let render = unsafe { &(*plugin.exchange.generation_ptr()).render };
    render
        .lanes
        .lane_key
        .iter()
        .zip(render.lanes.lane_note_id.iter())
        .filter(|(lane_key, _)| usize::from(**lane_key) == key)
        .map(|(_, note_id)| *note_id)
        .collect()
}

fn audition_lane_note_ids(plugin: &ComWrapper<Plugin>, pitch: u8) -> Vec<i32> {
    lane_note_ids_for_channel(plugin, pitch, 15)
}

fn render_drop_count(plugin: &ComWrapper<Plugin>) -> u64 {
    unsafe { (*plugin.exchange.generation_ptr()).render.dropped_events }
}

fn process_note_partitioned_bits(
    processor: &ComPtr<IAudioProcessor>,
    partitions: &[i32],
) -> (Vec<u32>, Vec<u32>) {
    let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (block, frames) in partitions.iter().enumerate() {
        let input = if block == 0 {
            events.as_ptr()
        } else {
            null_mut()
        };
        let (block_left, block_right) = process(processor, input, *frames);
        left.extend(block_left);
        right.extend(block_right);
    }
    stereo_bits(&(left, right))
}

fn scalar_gesture_events(
    recorder: &ComWrapper<RecordingComponentHandler>,
) -> Vec<(u8, ParamID, f64)> {
    recorder
        .0
        .borrow()
        .iter()
        .filter(|(_, id, _)| *id == ID_OSC1_POS)
        .copied()
        .collect()
}

fn assert_one_balanced_osc1_gesture(
    recorder: &ComWrapper<RecordingComponentHandler>,
    expected_perform: f64,
) {
    let events = scalar_gesture_events(recorder);
    assert_eq!(events.first().map(|(kind, _, _)| *kind), Some(0));
    assert_eq!(events.last().map(|(kind, _, _)| *kind), Some(2));
    assert_eq!(
        events.iter().filter(|(kind, _, _)| *kind == 0).count(),
        1,
        "stale host races must not duplicate beginEdit: {events:?}"
    );
    assert_eq!(
        events.iter().filter(|(kind, _, _)| *kind == 2).count(),
        1,
        "stale host races must close exactly one host gesture: {events:?}"
    );
    assert_eq!(
        events.iter().filter(|(kind, _, _)| *kind == 1).count(),
        1,
        "the original automated drag must have exactly one pre-race performEdit: {events:?}"
    );
    assert_eq!(
        events
            .iter()
            .filter(|(kind, _, _)| *kind == 1)
            .map(|(_, _, value)| *value)
            .collect::<Vec<_>>(),
        [expected_perform],
        "no stale post-race writeback may be emitted: {events:?}"
    );
}

fn native_test_parent() -> native_view::NativeWindow {
    native_view::NativeWindow::create_test_parent(640, 360)
        .expect("native editor lifecycle tests require a display/window system")
}

fn native_window_test_guard() -> std::sync::MutexGuard<'static, ()> {
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    SERIAL.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(target_os = "linux")]
struct PrivateXvfb {
    server: std::process::Child,
    atom_primer: std::process::Child,
    display: String,
    auth_file: std::path::PathBuf,
}

#[cfg(target_os = "linux")]
impl PrivateXvfb {
    fn start() -> Option<Self> {
        for server_number in 120..200 {
            let display = format!(":{server_number}");
            let lock = std::path::PathBuf::from(format!("/tmp/.X{server_number}-lock"));
            let socket = std::path::PathBuf::from(format!("/tmp/.X11-unix/X{server_number}"));
            if lock.exists() || socket.exists() {
                continue;
            }
            let auth_file = Self::create_authority_file(server_number)?;
            let mut server = match std::process::Command::new("Xvfb")
                .arg(&display)
                .args(["-screen", "0", "1280x1024x24", "-nolisten", "tcp"])
                .arg("-auth")
                .arg(&auth_file)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
            {
                Ok(child) => child,
                Err(_) => {
                    let _ = std::fs::remove_file(auth_file);
                    return None;
                }
            };
            let mut ready = false;
            for _ in 0..200 {
                if socket.exists()
                    && std::process::Command::new("xset")
                        .arg("q")
                        .env("DISPLAY", &display)
                        .env("XAUTHORITY", &auth_file)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status()
                        .is_ok_and(|status| status.success())
                {
                    ready = true;
                    break;
                }
                match server.try_wait() {
                    Ok(Some(_)) | Err(_) => break,
                    Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            if ready
                && let Some(atom_primer) =
                    Self::spawn_atom_primer(&display, server_number, &auth_file)
            {
                return Some(Self {
                    server,
                    atom_primer,
                    display,
                    auth_file,
                });
            }
            let _ = server.kill();
            let _ = server.wait();
            let _ = std::fs::remove_file(auth_file);
        }
        None
    }

    fn create_authority_file(server_number: i32) -> Option<std::path::PathBuf> {
        use std::os::unix::fs::OpenOptionsExt;

        let auth_file = std::env::temp_dir().join(format!(
            "forge-xvfb-auth-{}-{server_number}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&auth_file);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&auth_file)
            .ok()?;
        use std::io::{Read as _, Write as _};
        let mut random = [0_u8; 16];
        if std::fs::File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut random))
            .is_err()
        {
            let _ = std::fs::remove_file(&auth_file);
            return None;
        }
        let cookie = random
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let spawned = std::process::Command::new("xauth")
            .arg("-f")
            .arg(&auth_file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        let Ok(mut child) = spawned else {
            let _ = std::fs::remove_file(&auth_file);
            return None;
        };
        let write_result = child
            .stdin
            .take()
            .map(|mut stdin| writeln!(stdin, "add :{server_number} . {cookie}"));
        if !matches!(write_result, Some(Ok(()))) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&auth_file);
            return None;
        }
        let Ok(status) = child.wait() else {
            let _ = std::fs::remove_file(&auth_file);
            return None;
        };
        if status.success() {
            Some(auth_file)
        } else {
            let _ = std::fs::remove_file(&auth_file);
            None
        }
    }

    fn spawn_atom_primer(
        display: &str,
        server_number: i32,
        auth_file: &std::path::Path,
    ) -> Option<std::process::Child> {
        const SCRIPT: &str = r#"
import ctypes
import pathlib
import sys
import time

lib = ctypes.CDLL('libX11.so')
lib.XOpenDisplay.argtypes = [ctypes.c_char_p]
lib.XOpenDisplay.restype = ctypes.c_void_p
lib.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
lib.XInternAtom.restype = ctypes.c_ulong
lib.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
display = lib.XOpenDisplay(sys.argv[1].encode())
if not display:
    raise SystemExit(2)
atoms = [
    'WM_STATE', 'WM_PROTOCOLS', 'WM_TAKE_FOCUS', 'WM_DELETE_WINDOW',
    '_NET_WM_PING', '_NET_WM_WINDOW_TYPE', '_NET_WM_WINDOW_TYPE_NORMAL',
    '_NET_WM_WINDOW_TYPE_DIALOG', '_NET_WM_WINDOW_TYPE_UTILITY',
    '_NET_WM_WINDOW_TYPE_COMBO', '_NET_WM_WINDOW_TYPE_TOOLTIP',
    '_NET_WM_STATE', '_NET_WM_STATE_HIDDEN', '_NET_WM_STATE_FULLSCREEN',
    '_NET_WM_STATE_MAXIMIZED_HORZ', '_NET_WM_STATE_MAXIMIZED_VERT',
    '_NET_WM_ALLOWED_ACTIONS', '_NET_WM_MOVERESIZE', '_NET_FRAME_EXTENTS',
    '_NET_WORKAREA', '_MOTIF_WM_HINTS', '_WIN_HINTS', 'KWM_WIN_DECORATION',
    '_KDE_NET_WM_WINDOW_TYPE_OVERRIDE',
]
for atom in atoms:
    lib.XInternAtom(display, atom.encode(), 0)
lib.XSync(display, 0)
pathlib.Path(sys.argv[2]).write_text('ready')
while True:
    time.sleep(3600)
"#;
        let ready_file = std::env::temp_dir().join(format!(
            "forge-xvfb-atom-primer-{}-{server_number}",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&ready_file);
        let mut primer = std::process::Command::new("python3")
            .arg("-c")
            .arg(SCRIPT)
            .arg(display)
            .arg(&ready_file)
            .env("XAUTHORITY", auth_file)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        for _ in 0..200 {
            if ready_file.exists() {
                let _ = std::fs::remove_file(&ready_file);
                return Some(primer);
            }
            match primer.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        let _ = primer.kill();
        let _ = primer.wait();
        let _ = std::fs::remove_file(&ready_file);
        None
    }
}

#[cfg(target_os = "linux")]
impl Drop for PrivateXvfb {
    fn drop(&mut self) {
        let _ = self.atom_primer.kill();
        let _ = self.atom_primer.wait();
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = std::fs::remove_file(&self.auth_file);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn private_xvfb_requires_authority() {
    let _native_window_serial = native_window_test_guard();
    let Some(xvfb) = PrivateXvfb::start() else {
        eprintln!("skipping private Xvfb authority probe: Xvfb/xauth is unavailable");
        return;
    };
    let unauthorized = std::process::Command::new("xset")
        .arg("q")
        .env("DISPLAY", &xvfb.display)
        .env_remove("XAUTHORITY")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("run unauthorized xset probe");
    assert!(
        !unauthorized.success(),
        "private validation display accepted an unauthenticated local client"
    );
    let authorized = std::process::Command::new("xset")
        .arg("q")
        .env("DISPLAY", &xvfb.display)
        .env("XAUTHORITY", &xvfb.auth_file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("run authorized xset probe");
    assert!(
        authorized.success(),
        "private validation display rejected its generated authority file"
    );
}

#[test]
fn editor_osc1_position_view_consumer_uses_shared_geometry_text_and_accessibility() {
    use rizz_vm::forge::control::{
        LogicalPoint, LogicalRect, OSC1_POSITION_KEY, OSC1_POSITION_PREFERRED_SIZE,
        ScalarGestureVisualState, osc1_position_hit, osc1_position_view,
    };

    let plugin = ComWrapper::new(Plugin::new());
    let adapter = plugin.editor_scalar_adapter();
    let (snapshot, revision) = adapter
        .lock()
        .unwrap()
        .osc1_position_snapshot()
        .expect("osc1.pos snapshot");
    assert_eq!(revision, 0);
    let bounds = LogicalRect::new(
        0.,
        0.,
        OSC1_POSITION_PREFERRED_SIZE.width,
        OSC1_POSITION_PREFERRED_SIZE.height,
    );
    let view = osc1_position_view(bounds, &snapshot, true, ScalarGestureVisualState::Idle)
        .expect("shared osc1 position view");
    assert_eq!(view.key, OSC1_POSITION_KEY);
    assert_eq!(view.normalized, 0.5);
    assert_eq!(view.text.caption, "Position");
    assert_eq!(view.text.value, "0.500");
    assert_eq!(view.accessibility.label, "Position · osc1.pos");
    assert_eq!(view.accessibility.numeric_minimum, 0.);
    assert_eq!(view.accessibility.numeric_maximum, 1.);
    assert!(osc1_position_hit(&view.layout, LogicalPoint::new(30., 47.)));
    assert!(!osc1_position_hit(
        &view.layout,
        LogicalPoint::new(-1., -1.)
    ));
    assert!(view.paint.focus_rect.is_some());
    assert!(view.paint.track_arc.points.len() > 2);
    unsafe {
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_timer_invalidates_visual_state_after_host_write() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let timer = view.to_com_ptr::<Linux::ITimerHandler>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(view.visual_test_state(), (true, 0, 0.5));

        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.62), kResultOk);
        Linux::ITimerHandlerTrait::onTimer(&timer);
        let (hit, revision, value) = view.visual_test_state();
        assert!(hit);
        assert_eq!(revision, 1);
        assert_eq!(value, 0.62);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_paint_overlap_stays_dirty_and_repaints_quiet_host_value() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let timer = view.to_com_ptr::<Linux::ITimerHandler>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(view.visual_test_state(), (true, 0, 0.5));
        // Drain the asynchronous exposure generated by attachment before the
        // deterministic probe. Otherwise that exposure and the host-write
        // repaint can coalesce inside one timer callback, hiding the stale
        // intermediate batch behind the converged repaint.
        Linux::ITimerHandlerTrait::onTimer(&timer);

        let fired = std::rc::Rc::new(std::cell::Cell::new(false));
        let probe_fired = fired.clone();
        let probe_edit = edit.clone();
        view.set_paint_probe(std::rc::Rc::new(move || {
            if !probe_fired.replace(true) {
                assert_eq!(probe_edit.setParamNormalized(ID_OSC1_POS, 0.62), kResultOk);
            }
        }));
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.4), kResultOk);
        Linux::ITimerHandlerTrait::onTimer(&timer);

        let first_texts: Vec<_> = view
            .last_paint_commands()
            .into_iter()
            .filter_map(|command| match command {
                crate::native_view::PaintCommand::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert!(
            first_texts.iter().any(|text| text == "0.400"),
            "first emitted paint must still represent the snapshotted value: {first_texts:?}"
        );
        assert!(
            !first_texts.iter().any(|text| text == "0.620"),
            "the overlapping host write must not appear in already-emitted paint commands"
        );
        let (_, revision_after_overlap, value_after_overlap) = view.visual_test_state();
        assert_eq!(revision_after_overlap, 1);
        assert_eq!(value_after_overlap, 0.4);

        Linux::ITimerHandlerTrait::onTimer(&timer);
        let converged_texts: Vec<_> = view
            .last_paint_commands()
            .into_iter()
            .filter_map(|command| match command {
                crate::native_view::PaintCommand::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert!(
            converged_texts.iter().any(|text| text == "0.620"),
            "the next quiet timer must emit the overlapping host value: {converged_texts:?}"
        );
        let (_, revision_converged, value_converged) = view.visual_test_state();
        assert_eq!(revision_converged, 2);
        assert_eq!(value_converged, 0.62);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_timer_tracks_per_control_host_invalidation() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let timer = view.to_com_ptr::<Linux::ITimerHandler>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let filter_index = param_index(ID_FILTER1_CUTOFF).unwrap();
        let (_, revision_before, value_before) = view.visual_state_for_control(filter_index);
        assert_eq!(revision_before, 0);

        assert_eq!(edit.setParamNormalized(ID_FILTER1_CUTOFF, 0.62), kResultOk);
        Linux::ITimerHandlerTrait::onTimer(&timer);
        let (_, revision_after, value_after) = view.visual_state_for_control(filter_index);
        assert_eq!(revision_after, 1);
        assert_eq!(value_after, 0.62);
        assert_ne!(value_before.to_bits(), value_after.to_bits());

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_registers_native_input_and_timer_with_host_run_loop() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let raw_view = edit.createView(ViewType::kEditor);
        assert!(!raw_view.is_null());
        let view_ptr = ComPtr::<IPlugView>::from_raw(raw_view).unwrap();
        let frame = ComWrapper::new(RecordingPlugFrame::default());
        let frame_ptr = frame.to_com_ptr::<IPlugFrame>().unwrap();
        assert_eq!(view_ptr.setFrame(frame_ptr.as_ptr()), kResultOk);
        assert!(frame.registered_events.borrow().is_empty());
        assert!(frame.registered_timers.borrow().is_empty());

        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(frame.registered_events.borrow().len(), 1);
        assert!(frame.registered_events.borrow()[0].1 >= 0);
        assert_eq!(
            frame.registered_timers.borrow().as_slice(),
            &[(frame.registered_timers.borrow()[0].0, 33)]
        );

        assert_eq!(view_ptr.setFrame(null_mut()), kResultOk);
        assert_eq!(frame.unregistered_events.borrow().len(), 1);
        assert_eq!(frame.unregistered_timers.borrow().len(), 1);
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_scalar_grid_arranges_seven_controls_deterministically() {
    let compact: Vec<_> = (0..7)
        .map(|index| crate::editor::scalar_control_bounds(index, 7, 288., 224.))
        .collect();
    assert_eq!(compact[0].x, 12.);
    assert_eq!(compact[0].y, 30.);
    assert_eq!(compact[3].right(), 276.);
    assert_eq!(compact[4].x, 12.);
    assert_eq!(compact[4].y, 144.);
    assert_eq!(compact[6].right(), 208.);
    for rect in &compact {
        assert_eq!(rect.width, 60.);
        assert_eq!(rect.height, 94.);
    }
    for (left_index, left) in compact.iter().enumerate() {
        for right in compact.iter().skip(left_index + 1) {
            let separated = left.right() <= right.x
                || right.right() <= left.x
                || left.bottom() <= right.y
                || right.bottom() <= left.y;
            assert!(
                separated,
                "control bounds must not overlap: {left:?} {right:?}"
            );
        }
    }

    let expanded: Vec<_> = (0..7)
        .map(|index| crate::editor::scalar_control_bounds(index, 7, 600., 448.))
        .collect();
    for rect in &expanded {
        assert_eq!(rect.width, 76.);
        assert_eq!(rect.height, 110.);
    }
    assert_eq!(expanded[0].x, 10.);
    assert_eq!(expanded[0].y, 178.);
    assert_eq!(expanded[6].x, 514.);
    assert_eq!(expanded[6].y, 178.);
    assert!(expanded[6].bottom() + 12. <= 448.);
}

#[test]
fn editor_content_scale_uses_shared_logical_geometry_before_frame() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let scale = view_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("editor must expose VST3 content scale support");
        let mut size: ViewRect = zeroed();

        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!(
            (size.left, size.top, size.right, size.bottom),
            (0, 0, 1280, 720)
        );
        assert_eq!(scale.setContentScaleFactor(1.5), kResultOk);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (1920, 1080));

        let mut constrained = ViewRect {
            left: 3,
            top: 4,
            right: 20,
            bottom: 9000,
        };
        assert_eq!(view_ptr.checkSizeConstraint(&mut constrained), kResultOk);
        assert_eq!((constrained.right, constrained.bottom), (633, 4100));

        assert_eq!(scale.setContentScaleFactor(0.), kResultOk);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (1280, 720));
        assert_eq!(scale.setContentScaleFactor(f32::NAN), kResultOk);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (1280, 720));
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_content_scale_notifies_frame_and_preserves_logical_size() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let raw_view = edit.createView(ViewType::kEditor);
        assert!(!raw_view.is_null());
        let view_ptr = ComPtr::<IPlugView>::from_raw(raw_view).unwrap();
        let scale = view_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("editor must expose VST3 content scale support");
        let frame = ComWrapper::new(RecordingPlugFrame::default());
        frame.acknowledge.set(true);
        let frame_ptr = frame.to_com_ptr::<IPlugFrame>().unwrap();
        assert_eq!(view_ptr.setFrame(frame_ptr.as_ptr()), kResultOk);

        assert_eq!(scale.setContentScaleFactor(2.), kResultOk);
        assert_eq!(
            frame.requests.borrow().as_slice(),
            [(view_ptr.as_ptr() as usize, 0, 0, 2560, 1440),]
        );
        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (2560, 1440));

        let mut host_size = ViewRect {
            left: 0,
            top: 0,
            right: 1000,
            bottom: 600,
        };
        assert_eq!(view_ptr.onSize(&mut host_size), kResultOk);
        assert_eq!(scale.setContentScaleFactor(1.5), kResultOk);
        assert_eq!(frame.requests.borrow().len(), 2);
        assert_eq!(
            frame.requests.borrow()[1],
            (view_ptr.as_ptr() as usize, 0, 0, 750, 450)
        );

        assert_eq!(view_ptr.setFrame(null_mut()), kResultOk);
        assert_eq!(scale.setContentScaleFactor(1.), kResultOk);
        assert_eq!(frame.requests.borrow().len(), 2);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (500, 300));
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_content_scale_waits_for_host_confirmation_when_frame_exists() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let raw_view = edit.createView(ViewType::kEditor);
        assert!(!raw_view.is_null());
        let view_ptr = ComPtr::<IPlugView>::from_raw(raw_view).unwrap();
        let scale = view_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("editor must expose VST3 content scale support");
        let frame = ComWrapper::new(RecordingPlugFrame::default());
        frame.acknowledge.set(true);
        frame.skip_when_size_matches.set(true);
        let frame_ptr = frame.to_com_ptr::<IPlugFrame>().unwrap();
        assert_eq!(view_ptr.setFrame(frame_ptr.as_ptr()), kResultOk);

        assert_eq!(scale.setContentScaleFactor(1.5), kResultOk);
        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!(
            (size.right, size.bottom),
            (1920, 1080),
            "a host that optimizes repeated sizes must still apply the scale resize"
        );
        assert_eq!(frame.requests.borrow().len(), 1);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_commit_cancel_supersession_and_close_preserve_host_values() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let view = recording_editor(&plugin);
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.62), kResultOk);
        assert_eq!(view.commit_osc1_pos(), kResultOk);
        assert_eq!(plugin.value(index), 0.62);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.62),
                (2, ID_OSC1_POS, 0.)
            ]
        );

        recorder.0.borrow_mut().clear();
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.75), kResultOk);
        assert_eq!(view.cancel_osc1_pos(), kResultOk);
        assert_eq!(plugin.value(index), 0.62);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.75),
                (1, ID_OSC1_POS, 0.62),
                (2, ID_OSC1_POS, 0.)
            ]
        );

        recorder.0.borrow_mut().clear();
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.3), kResultOk);
        assert_eq!(
            edit.setParamNormalized(ID_OSC1_POS, 0.9),
            kResultOk,
            "host write should supersede the editor gesture"
        );
        assert_eq!(view.cancel_osc1_pos(), kResultFalse);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.)
            ],
            "stale cancellation must end the host gesture without restoring its baseline"
        );

        recorder.0.borrow_mut().clear();
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.68), kResultOk);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.value(index), 0.68);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.68),
                (2, ID_OSC1_POS, 0.)
            ],
            "closing the editor must end the host gesture without writeback"
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_all_stable_scalar_ids_have_balanced_commit_and_cancel_gestures() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let mut expected = Vec::new();

        for index in 0..7 {
            let key = DESCRIPTORS[index].key;
            let id = PARAM_IDS[index];
            let target = 0.62;
            let changed = 0.91 - index as f64 * 0.02;

            assert_eq!(view.begin_scalar(key), kResultOk);
            assert_eq!(view.change_scalar(target), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
            assert_eq!(plugin.value(index), target);
            expected.extend([(0, id, 0.), (1, id, target), (2, id, 0.)]);

            assert_eq!(view.begin_scalar(key), kResultOk);
            assert_eq!(view.change_scalar(changed), kResultOk);
            assert_eq!(view.cancel_scalar(), kResultOk);
            assert_eq!(plugin.value(index), target);
            expected.extend([(0, id, 0.), (1, id, changed), (1, id, target), (2, id, 0.)]);
        }

        assert_eq!(recorder.0.borrow().as_slice(), expected.as_slice());
        assert_eq!(view.begin_scalar("performance.bend"), kInvalidArgument);
        assert_eq!(view.begin_scalar("programs.factory"), kInvalidArgument);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[derive(Clone)]
struct HostUndoCancelValidation {
    scenario_names: Vec<&'static str>,
    complete_traces: Vec<bool>,
    kind_traces: Vec<Vec<u8>>,
    perform_counts: Vec<usize>,
    restoration_exact: bool,
    invalid_nonmutating: bool,
    close_preserved_current: bool,
    superseded_preserved_host: bool,
}

fn complete_host_undo_trace(events: &[(u8, ParamID, f64)], id: ParamID) -> bool {
    let mut open = false;
    for &(kind, event_id, _) in events {
        if event_id != id {
            return false;
        }
        match (kind, open) {
            (0, false) => open = true,
            (1, true) => {}
            (2, true) => open = false,
            _ => return false,
        }
    }
    !open
}

fn validate_host_undo_cancellation_traces() -> HostUndoCancelValidation {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        let opening = plugin.value(index);
        let mut validation = HostUndoCancelValidation {
            scenario_names: Vec::new(),
            complete_traces: Vec::new(),
            kind_traces: Vec::new(),
            perform_counts: Vec::new(),
            restoration_exact: false,
            invalid_nonmutating: false,
            close_preserved_current: false,
            superseded_preserved_host: false,
        };

        let mut finish_scenario = |name: &'static str| {
            let events = scalar_gesture_events(&recorder);
            validation
                .complete_traces
                .push(complete_host_undo_trace(&events, ID_OSC1_POS));
            validation
                .kind_traces
                .push(events.iter().map(|(kind, _, _)| *kind).collect());
            validation
                .perform_counts
                .push(events.iter().filter(|(kind, _, _)| *kind == 1).count());
            validation.scenario_names.push(name);
            recorder.0.borrow_mut().clear();
            events
        };

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.70), kResultOk);
        assert_eq!(scalar.change_position(0.80), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), opening);
        let changed_cancel = finish_scenario("changed_drag_cancel");
        let perform_values: Vec<_> = changed_cancel
            .iter()
            .filter(|(kind, _, _)| *kind == 1)
            .map(|(_, _, value)| *value)
            .collect();
        validation.restoration_exact = perform_values.len() == 3
            && perform_values[0] == 0.70
            && perform_values[1] == 0.80
            && perform_values[2] == opening;

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), opening);
        let unchanged_cancel = finish_scenario("unchanged_cancel");
        assert_eq!(
            unchanged_cancel
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 2],
            "unchanged cancellation must be one empty host edit"
        );

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.type_text("not a number"), kResultFalse);
        assert_eq!(scalar.cancel(), kResultOk);
        validation.invalid_nonmutating = plugin.value(index) == opening;
        let invalid_cancel = finish_scenario("invalid_exact_cancel");
        assert_eq!(
            invalid_cancel
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 2],
            "invalid exact cancellation must be one empty host edit"
        );

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.type_text("0.70"), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), opening);
        let valid_type_cancel = finish_scenario("valid_exact_cancel");
        let perform_values: Vec<_> = valid_type_cancel
            .iter()
            .filter(|(kind, _, _)| *kind == 1)
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(perform_values.len(), 2);
        assert_eq!(perform_values[1], opening);

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.80), kResultOk);
        assert_eq!(scalar.close_without_writeback(), kResultOk);
        validation.close_preserved_current = plugin.value(index) == 0.80;
        let close_events = finish_scenario("close_without_writeback");
        let perform_values: Vec<_> = close_events
            .iter()
            .filter(|(kind, _, _)| *kind == 1)
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(perform_values, [0.80]);

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.70), kResultOk);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.90), kResultOk);
        assert_eq!(scalar.cancel(), kResultFalse);
        validation.superseded_preserved_host = plugin.value(index) == 0.90;
        let superseded = finish_scenario("host_superseded_cancel");
        let perform_values: Vec<_> = superseded
            .iter()
            .filter(|(kind, _, _)| *kind == 1)
            .map(|(_, _, value)| *value)
            .collect();
        assert_eq!(
            perform_values,
            [0.70],
            "stale cancellation must not emit a baseline restoration"
        );

        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
        validation
    }
}

#[test]
fn editor_cancellation_host_undo_traces_are_complete_without_orphans() {
    let validation = validate_host_undo_cancellation_traces();
    assert!(
        validation.complete_traces.iter().all(|complete| *complete),
        "host undo trace contains a nested, malformed or orphan gesture: {:?}",
        validation.kind_traces
    );
    assert!(
        validation.restoration_exact,
        "fresh cancellation must restore the opening baseline inside the same host edit"
    );
    assert!(
        validation.invalid_nonmutating,
        "invalid exact-entry cancellation must be nonmutating"
    );
    assert!(
        validation.close_preserved_current,
        "editor close must preserve the current value without cancellation writeback"
    );
    assert!(
        validation.superseded_preserved_host,
        "host-superseded cancellation must preserve the authoritative host value"
    );
    assert_eq!(validation.perform_counts, [3, 0, 0, 2, 1, 1]);
}

#[test]
fn editor_views_have_independent_scalar_gesture_lifetimes() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view1 = recording_editor(&plugin);
        let view2 = recording_editor(&plugin);
        let view1_ptr = view1.to_com_ptr::<IPlugView>().unwrap();
        let view2_ptr = view2.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        let parent_handle = parent.handle() as *mut c_void;
        assert_eq!(
            view1_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view2_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );

        let osc = param_index(ID_OSC1_POS).unwrap();
        let cutoff = param_index(ID_FILTER1_CUTOFF).unwrap();
        assert_eq!(view1.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view2.begin_scalar("filter1.cutoff"), kResultOk);
        assert_eq!(view1.change_scalar(0.62), kResultOk);
        assert_eq!(view2.change_scalar(0.7), kResultOk);
        assert_eq!(view2_ptr.removed(), kResultOk);
        assert_eq!(view1.commit_scalar(), kResultOk);
        assert!((plugin.value(osc) - 0.62).abs() < 1e-12);
        assert!((plugin.value(cutoff) - 0.7).abs() < 1e-12);
        assert_eq!(view1_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn overlapping_native_views_negotiate_nonunit_scale_independently() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view1 = recording_editor(&plugin);
        let view2 = recording_editor(&plugin);
        let view1_ptr = view1.to_com_ptr::<IPlugView>().unwrap();
        let view2_ptr = view2.to_com_ptr::<IPlugView>().unwrap();
        assert_ne!(view1_ptr.as_ptr(), view2_ptr.as_ptr());
        let scale1 = view1_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("first editor must expose content scale support");
        let scale2 = view2_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("second editor must expose content scale support");
        let frame1 = ComWrapper::new(RecordingPlugFrame::default());
        let frame2 = ComWrapper::new(RecordingPlugFrame::default());
        frame1.acknowledge.set(true);
        frame2.acknowledge.set(true);
        let frame1_ptr = frame1.to_com_ptr::<IPlugFrame>().unwrap();
        let frame2_ptr = frame2.to_com_ptr::<IPlugFrame>().unwrap();
        assert_eq!(view1_ptr.setFrame(frame1_ptr.as_ptr()), kResultOk);
        assert_eq!(view2_ptr.setFrame(frame2_ptr.as_ptr()), kResultOk);
        let parent = native_test_parent();
        let parent_handle = parent.handle() as *mut c_void;
        assert_eq!(
            view1_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view2_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );
        let child1 = view1.native_handle();
        let child2 = view2.native_handle();
        assert_ne!(child1, 0);
        assert_ne!(child2, 0);
        assert_ne!(child1, child2);
        assert_eq!(parent.child_size(child1), Some((1280, 720)));
        assert_eq!(parent.child_size(child2), Some((1280, 720)));

        assert_eq!(scale1.setContentScaleFactor(1.5), kResultOk);
        assert_eq!(parent.child_size(child1), Some((1920, 1080)));
        assert_eq!(parent.child_size(child2), Some((1280, 720)));
        assert_eq!(scale2.setContentScaleFactor(1.25), kResultOk);
        assert_eq!(parent.child_size(child1), Some((1920, 1080)));
        assert_eq!(parent.child_size(child2), Some((1600, 900)));
        assert_eq!(frame1.requests.borrow().len(), 1);
        assert_eq!(frame2.requests.borrow().len(), 1);
        assert_eq!(
            frame1.requests.borrow()[0],
            (view1_ptr.as_ptr() as usize, 0, 0, 1920, 1080)
        );
        assert_eq!(
            frame2.requests.borrow()[0],
            (view2_ptr.as_ptr() as usize, 0, 0, 1600, 900)
        );

        assert_eq!(view2_ptr.removed(), kResultOk);
        assert!(!parent.has_child(child2));
        assert_eq!(parent.child_size(child1), Some((1920, 1080)));
        assert_eq!(view1_ptr.removed(), kResultOk);
        assert!(!parent.has_child(child1));
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn rotary_invalid_exact_entry_is_nonmutating_and_retryable_in_the_same_gesture() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let index = param_index(ID_OSC1_POS).unwrap();
        let opening = plugin.value(index);

        assert_eq!(view.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view.type_scalar("not a number"), kResultFalse);
        assert_eq!(
            plugin.value(index),
            opening,
            "invalid exact input must not mutate the host-backed value"
        );
        assert_eq!(
            view.type_scalar("0.625"),
            kResultOk,
            "the rejected transaction must remain retryable"
        );
        assert_eq!(view.commit_scalar(), kResultOk);
        assert!((plugin.value(index) - 0.625).abs() < 1e-12);

        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_exact_entry_invalid_retry_commit_focus_loss_and_host_chord() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        let opening = plugin.value(index);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_exact_entry_state(),
            Some((2, "0.5".into(), None)),
            "focused Enter must open the osc1.pos exact-entry transaction"
        );
        let replace_text = |text: &str| {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
                kResultOk
            );
            for _ in 0..16 {
                assert_eq!(
                    view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
                    kResultOk
                );
            }
            for character in text.chars() {
                assert_eq!(
                    view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                    kResultOk
                );
            }
        };

        replace_text("bad");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        let (_, _, error) = view.test_exact_entry_state().unwrap();
        assert!(
            error.is_some(),
            "invalid exact input must stay visibly retryable"
        );
        assert_eq!(
            plugin.value(index),
            opening,
            "invalid exact input must not mutate the host-backed value"
        );
        assert!(
            recorder.0.borrow().iter().all(|(kind, _, _)| *kind != 1),
            "invalid exact input must not emit performEdit"
        );

        replace_text("0.50");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "unchanged valid correction must close and clear transient feedback"
        );
        assert_eq!(plugin.value(index), opening);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        replace_text("0.625");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert!((plugin.value(index) - 0.625).abs() < 1e-12);

        let mut balanced_commits = 0;
        for events in recorder.0.borrow().split(|(kind, _, _)| *kind == 2) {
            if events.is_empty() {
                continue;
            }
            assert_eq!(events[0].0, 0, "every exact-entry gesture must begin first");
            balanced_commits += 1;
        }
        assert!(balanced_commits >= 2);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        replace_text("0.9");
        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "focus loss before confirmation must cancel exact entry"
        );
        assert!(
            (plugin.value(index) - 0.625).abs() < 1e-12,
            "focus-loss cancellation must not commit the edited text"
        );

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        replace_text("0.9");
        assert_eq!(
            view_ptr.onKeyDown('s' as u32 as char16, 0, KeyModifier_::kControlKey as int16,),
            kResultFalse,
            "host-reserved chords must remain host-owned"
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert!((plugin.value(index) - 0.625).abs() < 1e-12);

        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_exact_entry_error_paints_inside_readout_box() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let timer = view.to_com_ptr::<Linux::ITimerHandler>().unwrap();
        let parent = native_view::NativeWindow::create_test_parent(1280, 720)
            .expect("native exact-entry paint test requires a display/window system");
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        for character in "bad".chars() {
            assert_eq!(
                view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                kResultOk
            );
        }
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        Linux::ITimerHandlerTrait::onTimer(&timer);

        let paint = view.last_paint_commands();
        let entry_rect = paint
            .iter()
            .find_map(|command| match command {
                crate::native_view::PaintCommand::FillRect {
                    x,
                    y,
                    width,
                    height,
                    color,
                } if *color == 0x000b_1015 => Some((*x, *y, *width, *height)),
                _ => None,
            })
            .expect("exact entry must paint its readout box");
        let error_text = paint
            .iter()
            .find_map(|command| match command {
                crate::native_view::PaintCommand::Text {
                    x, y, text, color, ..
                } if *color == 0x00e0_6155 && text.contains("Enter a number") => {
                    Some((*x, *y, text.clone()))
                }
                _ => None,
            })
            .expect("invalid exact input must paint transient parse feedback");
        assert!(
            error_text.0 >= entry_rect.0 && error_text.1 <= entry_rect.1 + entry_rect.3 as i32,
            "parse feedback {:?} must remain inside exact-entry rect {:?}",
            error_text,
            entry_rect
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_exact_entry_escape_and_tab_cancel_or_move_focus() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        let opening = plugin.value(index);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view_ptr.onKeyDown('7' as u32 as char16, 0, 0), kResultOk);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert_eq!(plugin.value(index), opening);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk,
            "the exact-entry Escape key-down must consume its matching key-up"
        );

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view_ptr.onKeyDown('7' as u32 as char16, 0, 0), kResultOk);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "Tab focus movement must cancel the unconfirmed transaction"
        );
        assert_eq!(view.test_focused_control(), 3);
        assert_eq!(plugin.value(index), opening);

        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_exact_entry_native_focus_returns_after_invalid_escape_and_structural_resize() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_view::NativeWindow::create_test_parent(1280, 720)
            .expect("native exact-entry focus test requires a display/window system");
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let child = view.native_handle();
        assert_ne!(child, 0);
        let focus_target = || {
            parent
                .keyboard_focus_target()
                .expect("X11 input focus query must succeed")
        };
        let replace_text = |text: &str| {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
                kResultOk
            );
            for _ in 0..16 {
                assert_eq!(
                    view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
                    kResultOk
                );
            }
            for character in text.chars() {
                assert_eq!(
                    view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                    kResultOk
                );
            }
        };
        let osc1_index = param_index(ID_OSC1_POS).unwrap();
        let gesture_counts = || {
            let events = scalar_gesture_events(&recorder);
            (
                events.iter().filter(|(kind, _, _)| *kind == 0).count(),
                events.iter().filter(|(kind, _, _)| *kind == 1).count(),
                events.iter().filter(|(kind, _, _)| *kind == 2).count(),
            )
        };

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(focus_target(), child);
        replace_text("bad");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert!(
            view.test_exact_entry_state().unwrap().2.is_some(),
            "invalid input must keep the same exact transaction retryable"
        );
        assert_eq!(
            focus_target(),
            child,
            "the retryable invalid transaction must keep native keyboard focus"
        );
        replace_text("0.625");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert!((plugin.value(osc1_index) - 0.625).abs() < 1e-12);
        assert_eq!(
            focus_target(),
            parent.handle(),
            "closing the corrected invalid entry must return native keyboard focus to the parent"
        );
        assert_eq!(view.test_focused_control(), 2);
        assert_eq!(gesture_counts(), (1, 1, 1));

        recorder.0.borrow_mut().clear();
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(focus_target(), child);
        replace_text("0.9");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert!((plugin.value(osc1_index) - 0.625).abs() < 1e-12);
        assert_eq!(
            focus_target(),
            parent.handle(),
            "Escape cancellation must return native keyboard focus to the parent"
        );
        assert_eq!(gesture_counts(), (1, 0, 1));

        recorder.0.borrow_mut().clear();
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(focus_target(), child);
        replace_text("0.9");
        assert!(plugin.select_factory_preset("Rain Chain"));
        let mut resized = ViewRect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 540,
        };
        assert_eq!(view_ptr.onSize(&mut resized), kResultOk);
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "a structural replacement observed across resize must close the stale exact transaction"
        );
        assert_eq!(
            focus_target(),
            parent.handle(),
            "structural cancellation across resize must return native keyboard focus to the parent"
        );
        let rain_patch = rizz_dsp::forge::presets::find("Rain Chain")
            .unwrap()
            .patch_json();
        let rain_osc1 = patch_parameters(&rain_patch)[osc1_index];
        assert_eq!(
            plugin.value(osc1_index).to_bits(),
            rain_osc1.to_bits(),
            "the unconfirmed typed draft must not overwrite the structural replacement"
        );
        let control_patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(control_patch["preset"], "Rain Chain");
        assert_eq!(view.test_focused_control(), 2);
        assert_eq!(gesture_counts(), (1, 0, 1));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn rotary_home_reset_matches_delete_and_modifier_chords_remain_host_owned() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        let default = DESCRIPTORS[index]
            .normalize(f64::from(DESCRIPTORS[index].default))
            .unwrap();

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
            kResultOk
        );
        assert_eq!(plugin.value(index), default);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_HOME as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultFalse
        );
        assert_eq!(plugin.value(index), default);

        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_shared_plain_and_type_inputs_use_canonical_log_conversion() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let index = param_index(ID_FILTER1_CUTOFF).unwrap();
        let two_khz = DESCRIPTORS[index].normalize(2000.).unwrap();
        let five_hundred = DESCRIPTORS[index].normalize(500.).unwrap();
        let default = DESCRIPTORS[index]
            .normalize(f64::from(DESCRIPTORS[index].default))
            .unwrap();

        assert_eq!(view.begin_scalar("filter1.cutoff"), kResultOk);
        assert_eq!(view.type_scalar("2.0 kHz"), kResultOk);
        assert_eq!(plugin.value(index), two_khz);
        assert_eq!(view.commit_scalar(), kResultOk);

        assert_eq!(view.begin_scalar("filter1.cutoff"), kResultOk);
        assert_eq!(view.change_plain_scalar(500.), kResultOk);
        assert_eq!(plugin.value(index), five_hundred);
        assert_eq!(view.cancel_scalar(), kResultOk);
        assert_eq!(plugin.value(index), two_khz);

        assert_eq!(view.begin_scalar("filter1.cutoff"), kResultOk);
        assert_eq!(view.reset_scalar(), kResultOk);
        assert_eq!(plugin.value(index), default);
        assert_eq!(view.commit_scalar(), kResultOk);

        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_FILTER1_CUTOFF, 0.),
                (1, ID_FILTER1_CUTOFF, two_khz),
                (2, ID_FILTER1_CUTOFF, 0.),
                (0, ID_FILTER1_CUTOFF, 0.),
                (1, ID_FILTER1_CUTOFF, five_hundred),
                (1, ID_FILTER1_CUTOFF, two_khz),
                (2, ID_FILTER1_CUTOFF, 0.),
                (0, ID_FILTER1_CUTOFF, 0.),
                (1, ID_FILTER1_CUTOFF, default),
                (2, ID_FILTER1_CUTOFF, 0.),
            ]
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_wheel_uses_canonical_fractional_step_input() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        assert_eq!(view_ptr.onWheel(0.5), kResultOk);
        assert!((plugin.value(index) - 0.255).abs() < 1e-12);
        assert_eq!(view_ptr.onWheel(-0.25), kResultOk);
        assert!((plugin.value(index) - 0.2525).abs() < 1e-12);
        assert_eq!(view_ptr.onWheel(0.), kResultFalse);
        assert_eq!(view_ptr.onWheel(f32::NAN), kResultFalse);
        assert!((plugin.value(index) - 0.2525).abs() < 1e-12);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn playable_rotary_tab_traversal_matches_canonical_cyclic_order() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        assert_eq!(
            view.test_focused_control(),
            2,
            "initial playable focus must remain osc1.pos"
        );
        for expected in [3, 4, 5, 6, 0, 1, 2] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
            assert_eq!(view.test_focused_control(), expected);
        }
        for expected in [1, 0, 6, 5, 4, 3, 2] {
            assert_eq!(
                view_ptr.onKeyDown(
                    0,
                    VirtualKeyCodes_::KEY_TAB as int16,
                    KeyModifier_::kShiftKey as int16,
                ),
                kResultOk
            );
            assert_eq!(view.test_focused_control(), expected);
        }
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kControlKey as int16,
            ),
            kResultFalse
        );
        assert_eq!(view.test_focused_control(), 2);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultFalse,
            "Escape with no active rotary edit must remain available to leave the surface"
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_arrows_use_canonical_keyboard_step_input() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_UP as int16, 0),
            kResultOk
        );
        assert!((plugin.value(index) - 0.26).abs() < 1e-12);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_UP as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_DOWN as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert!((plugin.value(index) - 0.259).abs() < 1e-12);
        assert_eq!(
            view_ptr.onKeyUp(
                0,
                VirtualKeyCodes_::KEY_DOWN as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert!((plugin.value(index) - 0.249).abs() < 1e-12);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_RIGHT as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert!((plugin.value(index) - 0.25).abs() < 1e-12);
        assert_eq!(
            view_ptr.onKeyUp(
                0,
                VirtualKeyCodes_::KEY_RIGHT as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 3);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultFalse
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 2);
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_RIGHT as int16,
                KeyModifier_::kControlKey as int16,
            ),
            kResultFalse
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse,
            "releasing Ctrl before Right must not make a host-reserved release consumable"
        );
        for modifier in [
            KeyModifier_::kControlKey as int16,
            KeyModifier_::kCommandKey as int16,
            KeyModifier_::kAlternateKey as int16,
            KeyModifier_::kShiftKey as int16 | KeyModifier_::kControlKey as int16,
        ] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, modifier),
                kResultFalse
            );
            assert_eq!(
                view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, modifier),
                kResultFalse
            );
        }
        assert!((plugin.value(index) - 0.25).abs() < 1e-12);

        let default = DESCRIPTORS[index]
            .normalize(f64::from(DESCRIPTORS[index].default))
            .unwrap();
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
            kResultOk
        );
        assert_eq!(plugin.value(index), default);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
            kResultOk,
            "an accepted unmodified Delete reset must own its matching key release"
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert_ne!(plugin.value(index), default);
        let before_reserved_delete = plugin.value(index);
        for modifier in [
            KeyModifier_::kControlKey as int16,
            KeyModifier_::kCommandKey as int16,
            KeyModifier_::kAlternateKey as int16,
            KeyModifier_::kShiftKey as int16,
            KeyModifier_::kShiftKey as int16 | KeyModifier_::kControlKey as int16,
        ] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, modifier),
                kResultFalse,
                "host-reserved Delete chords must not reset the scalar"
            );
            assert_eq!(
                view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_DELETE as int16, modifier),
                kResultFalse
            );
        }
        assert_eq!(plugin.value(index), before_reserved_delete);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
            kResultOk
        );
        assert_eq!(plugin.value(index), default);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
            kResultOk,
            "releasing an overlapping arrow must not drop Delete release ownership"
        );
        assert_eq!(recorder.0.borrow().len(), 24);
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .enumerate()
                .all(|(index, (kind, id, _))| { *id == ID_OSC1_POS && *kind == (index % 3) as u8 })
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_modified_pointer_is_rejected_and_escape_cancels_drag() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.value(index), 0.50);

        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        let scale = rizz_vm::forge::embedding::FALLBACK_SCALE_FACTOR;
        let logical_width = (size.right - size.left) as f32 / scale;
        let logical_height = (size.bottom - size.top) as f32 / scale;
        let bounds = editor::scalar_control_bounds(2, 7, logical_width, logical_height);
        let center = bounds.center();
        eprintln!(
            "capture geometry scale={scale} logical=({logical_width},{logical_height}) bounds={bounds:?} center={center:?}"
        );
        let x = (center.x * scale).round() as i32;
        let y = (center.y * scale).round() as i32;

        for modifiers in [4, 8, 64] {
            recorder.0.borrow_mut().clear();
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x,
                y,
                button: 1,
                state: modifiers,
            });
            assert!(
                recorder.0.borrow().is_empty(),
                "Ctrl/Alt/Command-modified pointer presses must not begin a scalar drag"
            );
            assert_eq!(plugin.value(index), 0.50);
        }

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 4,
            state: 4,
        });
        assert!(
            recorder.0.borrow().is_empty(),
            "Ctrl-modified wheel input must not step the focused scalar"
        );

        view.handle_native_event(native_view::NativeInputEvent::Wheel {
            x,
            y,
            delta: 0.25,
            state: 0,
        });
        assert!(
            (plugin.value(index) - 0.5025).abs() < 1e-12,
            "fractional wheel detents must preserve fractional step distance"
        );
        assert_eq!(
            recorder
                .0
                .borrow()
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 1, 2],
            "fractional wheel input must produce one balanced host gesture"
        );
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.5), kResultOk);
        recorder.0.borrow_mut().clear();

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        assert_eq!(recorder.0.borrow().len(), 1);
        let accepted_y = y + (18.0 * scale).round() as i32;
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: accepted_y,
            state: 0,
        });
        assert_eq!(recorder.0.borrow().len(), 2);
        let accepted_value = plugin.value(index);
        assert_ne!(accepted_value, 0.50);

        for state in [1, 0] {
            let transition_y = y + ((if state == 1 { 36.0 } else { 54.0 }) * scale).round() as i32;
            view.handle_native_event(native_view::NativeInputEvent::Motion {
                x,
                y: transition_y,
                state,
            });
            assert_eq!(
                plugin.value(index),
                accepted_value,
                "toggling Shift during a continuous drag must not retroactively rescale accepted travel"
            );
        }
        assert_eq!(
            recorder.0.borrow().len(),
            2,
            "fine-mode continuity transitions must not emit extra host edits"
        );

        let modified_y = y + (90.0 * scale).round() as i32;
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: modified_y,
            state: 8,
        });
        assert_eq!(
            recorder.0.borrow().len(),
            2,
            "Alt-modified motion noise must not become scalar drag input"
        );
        assert_eq!(plugin.value(index), accepted_value);

        let resume_y = y + (108.0 * scale).round() as i32;
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: resume_y,
            state: 1,
        });
        assert_eq!(
            plugin.value(index),
            accepted_value,
            "releasing Alt with Shift held must resume from the frozen drag value instead of replaying travel at fine sensitivity"
        );
        assert_eq!(recorder.0.borrow().len(), 2);

        let continued_y = y + (126.0 * scale).round() as i32;
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: continued_y,
            state: 1,
        });
        assert_eq!(recorder.0.borrow().len(), 3);
        assert_ne!(plugin.value(index), accepted_value);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultFalse,
            "Escape is host input again once no native drag is active"
        );
        assert_eq!(plugin.value(index), 0.50);
        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 1, 1, 2]);
        assert!(events.iter().all(|(_, id, _)| *id == ID_OSC1_POS));
        assert_eq!(events[3].2, 0.50);
        drop(events);
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_ctrl_click_readout_opens_exact_entry_and_click_away_cancels() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let index = param_index(ID_OSC1_POS).unwrap();
        let opening = plugin.value(index);
        let scale = rizz_vm::forge::embedding::FALLBACK_SCALE_FACTOR;
        let center = view
            .test_playable_readout_center(2)
            .expect("painted playable rotary readout geometry");
        let x = (center.x * scale).round() as i32;
        let y = (center.y * scale).round() as i32;

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 4,
        });
        assert_eq!(
            view.test_exact_entry_state().map(|(control, _, _)| control),
            Some(2),
            "Ctrl+click in the canonical readout must open exact entry"
        );
        assert_eq!(
            recorder
                .0
                .borrow()
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0],
            "opening exact entry must begin one host transaction"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: 4,
            y: 4,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "clicking away before confirmation must cancel exact entry"
        );
        assert_eq!(plugin.value(index), opening);
        assert_eq!(
            recorder
                .0
                .borrow()
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 2],
            "click-away cancellation must close the host transaction without performEdit"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_focus_loss_cancels_fresh_drag_but_not_host_superseded_value() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let index = param_index(ID_OSC1_POS).unwrap();

        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        let scale = rizz_vm::forge::embedding::FALLBACK_SCALE_FACTOR;
        let logical_width = (size.right - size.left) as f32 / scale;
        let logical_height = (size.bottom - size.top) as f32 / scale;
        let bounds = editor::scalar_control_bounds(2, 7, logical_width, logical_height);
        let center = bounds.center();
        let x = (center.x * scale).round() as i32;
        let y = (center.y * scale).round() as i32;
        let moved_y = y + (36.0 * scale).round() as i32;

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: moved_y,
            state: 0,
        });
        assert_ne!(plugin.value(index), 0.50);
        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(
            plugin.value(index),
            0.50,
            "fresh focus-loss cancellation must restore the pre-drag baseline"
        );
        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 1, 2]);
        drop(events);

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: moved_y,
            state: 0,
        });
        assert_ne!(plugin.value(index), 0.50);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.40), kResultOk);
        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(
            plugin.value(index),
            0.40,
            "a host-superseded focus-loss cancellation must not overwrite the host value"
        );
        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 2]);
        drop(events);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_capture_loss_cancels_fresh_drag_but_not_host_superseded_value() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let index = param_index(ID_OSC1_POS).unwrap();

        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        let scale = rizz_vm::forge::embedding::FALLBACK_SCALE_FACTOR;
        let logical_width = (size.right - size.left) as f32 / scale;
        let logical_height = (size.bottom - size.top) as f32 / scale;
        let bounds = editor::scalar_control_bounds(2, 7, logical_width, logical_height);
        let center = bounds.center();
        let x = (center.x * scale).round() as i32;
        let y = (center.y * scale).round() as i32;
        let moved_y = y + (36.0 * scale).round() as i32;

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: moved_y,
            state: 0,
        });
        assert_ne!(plugin.value(index), 0.50);
        view.handle_native_event(native_view::NativeInputEvent::CaptureLost);
        assert_eq!(
            plugin.value(index),
            0.50,
            "fresh capture-loss cancellation must restore the pre-drag baseline"
        );
        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 1, 2]);
        drop(events);

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: moved_y + 20,
            state: 0,
        });
        assert!(
            recorder.0.borrow().is_empty(),
            "motion after capture loss must not continue the cancelled drag"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: moved_y,
            state: 0,
        });
        assert_ne!(plugin.value(index), 0.50);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.40), kResultOk);
        view.handle_native_event(native_view::NativeInputEvent::CaptureLost);
        assert_eq!(
            plugin.value(index),
            0.40,
            "host-superseded capture-loss cancellation must not overwrite the host value"
        );
        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 2]);
        assert_eq!(
            events.iter().filter(|(kind, _, _)| *kind == 2).count(),
            1,
            "capture loss must close exactly one host gesture"
        );
        drop(events);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_resize_reflow_preserves_drag_destination_and_view_loss_balances_end() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);

        let glide_index = param_index(ID_GLIDE_TIME).unwrap();
        let osc_index = param_index(ID_OSC1_POS).unwrap();
        let initial_values = std::array::from_fn::<f64, 7, _>(|index| plugin.value(index));
        let wide_center = view.test_playable_readout_center(glide_index).unwrap();
        let x = wide_center.x.round() as i32;
        let y = wide_center.y.round() as i32;

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        assert!(view.test_pointer_capture_active());
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y - 36,
            state: 0,
        });
        let first_drag_value = plugin.value(glide_index);
        assert_ne!(first_drag_value, initial_values[glide_index]);

        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 420,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);
        assert!(
            view.test_pointer_capture_active(),
            "expanded-to-compact reflow must preserve pointer capture"
        );
        let compact_center = view.test_playable_readout_center(glide_index).unwrap();
        assert!(
            compact_center.y - wide_center.y > 40.,
            "test must cross the row-reflow threshold: wide {wide_center:?}, compact {compact_center:?}"
        );
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .filter(|(_, id, _)| *id == ID_GLIDE_TIME)
                .all(|(kind, _, _)| *kind != 2),
            "resize implicitly ended the captured host gesture"
        );

        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y - 72,
            state: 0,
        });
        let continued_value = plugin.value(glide_index);
        assert_ne!(continued_value, first_drag_value);
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x,
            y: y - 72,
            button: 1,
            state: 0,
        });
        assert!(!view.test_pointer_capture_active());
        assert_eq!(plugin.value(glide_index), continued_value);
        for (index, initial_value) in initial_values.iter().enumerate() {
            if index != glide_index {
                assert_eq!(
                    plugin.value(index),
                    *initial_value,
                    "reflowed drag wrote wrong host-backed destination {index}"
                );
            }
        }
        let events = recorder.0.borrow();
        let glide_events = events
            .iter()
            .filter(|(_, id, _)| *id == ID_GLIDE_TIME)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(glide_events.first().map(|event| event.0), Some(0));
        assert_eq!(glide_events.last().map(|event| event.0), Some(2));
        assert_eq!(glide_events.iter().filter(|event| event.0 == 0).count(), 1);
        assert_eq!(glide_events.iter().filter(|event| event.0 == 2).count(), 1);
        assert!(glide_events.iter().filter(|event| event.0 == 1).count() >= 2);
        drop(events);
        drop(glide_events);

        recorder.0.borrow_mut().clear();
        let osc_center = view.test_playable_readout_center(osc_index).unwrap();
        let x = osc_center.x.round() as i32;
        let y = osc_center.y.round() as i32;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 36,
            state: 0,
        });
        let detached_value = plugin.value(osc_index);
        assert_ne!(detached_value, initial_values[osc_index]);
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        assert!(
            view.test_pointer_capture_active(),
            "compact-to-expanded reflow must preserve pointer capture before view loss"
        );
        let events_before_loss = recorder.0.borrow().len();

        assert_eq!(view_ptr.removed(), kResultOk);
        assert!(!view.test_pointer_capture_active());
        assert_eq!(plugin.value(osc_index), detached_value);
        assert_eq!(
            recorder.0.borrow().len(),
            events_before_loss + 1,
            "view loss may only close the open host gesture"
        );
        let loss_events = recorder
            .0
            .borrow()
            .iter()
            .filter(|(_, id, _)| *id == ID_OSC1_POS)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(loss_events.first().map(|event| event.0), Some(0));
        assert_eq!(loss_events.last().map(|event| event.0), Some(2));
        assert_eq!(loss_events.iter().filter(|event| event.0 == 0).count(), 1);
        assert_eq!(loss_events.iter().filter(|event| event.0 == 2).count(), 1);
        drop(loss_events);

        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 96,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x,
            y: y + 96,
            button: 1,
            state: 0,
        });
        assert_eq!(plugin.value(osc_index), detached_value);
        assert_eq!(
            recorder.0.borrow().len(),
            events_before_loss + 1,
            "stale input after view loss must not write a reflowed destination"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_arrow_keyup_requires_consumed_matching_keydown() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert!((plugin.value(index) - 0.26).abs() < 1e-12);
        assert_eq!(
            view_ptr.onKeyUp(
                0,
                VirtualKeyCodes_::KEY_RIGHT as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultFalse,
            "a different key-up chord is not the consumed key-down complement"
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse,
            "the physical release already cleared the consumed key-down state"
        );
        assert_eq!(recorder.0.borrow().len(), 3);
        assert_eq!(plugin.terminate(), kResultOk);

        let without_handler = ComWrapper::new(Plugin::new());
        let unhandled_view = recording_editor(&without_handler);
        let unhandled_ptr = unhandled_view.to_com_ptr::<IPlugView>().unwrap();
        assert_eq!(
            unhandled_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse
        );
        assert_eq!(
            unhandled_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse,
            "a failed key-down must not make its key-up consumable"
        );
        assert_eq!(without_handler.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_factory_browser_selects_rows_and_tracks_modified_state() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view.test_factory_status(),
            Some(("Wobble 1/8T".into(), "Factory".into(), "Saved patch".into()))
        );

        let click = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let (button, _, _) = view.test_browser_geometry();
        click(button);
        let (open, query, matches, rows) = view.test_browser_state();
        assert!(open);
        assert_eq!(query, "");
        assert_eq!(matches, 128);
        assert!(rows > 0);
        let paint = view.last_paint_commands();
        let panel_index = paint
            .iter()
            .position(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::FillRect {
                        color: 0x001b_222a,
                        ..
                    }
                )
            })
            .expect("browser panel paint");
        let rotary_index = paint
            .iter()
            .position(|command| matches!(command, crate::native_view::PaintCommand::FillArc { .. }))
            .expect("rotary paint");
        assert!(
            panel_index > rotary_index,
            "the browser overlay must paint above rotary controls at overlapping geometry"
        );

        let (_, _, first_row) = view.test_browser_geometry();
        let (first_match, first_center) = first_row.expect("initial factory row");
        assert_eq!(first_match, 0);
        recorder.0.borrow_mut().clear();
        for _ in 0..2 {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: first_center.x.round() as i32,
                y: first_center.y.round() as i32,
                button: 5,
                state: 0,
            });
        }
        let (_, browser_scroll) = view.test_browser_cursor_and_scroll();
        assert!(
            browser_scroll > 0.,
            "mouse-wheel scrolling must move through the 128-program list"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "browser scrolling must not become scalar automation"
        );
        for _ in 0..2 {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: first_center.x.round() as i32,
                y: first_center.y.round() as i32,
                button: 4,
                state: 0,
            });
        }
        let (_, _, restored_row) = view.test_browser_geometry();
        assert_eq!(restored_row.expect("restored factory row").0, first_match);

        let (_, search, _) = view.test_browser_geometry();
        click(search);
        assert!(view.test_browser_search_focused());
        view.handle_native_event(native_view::NativeInputEvent::KeyPress {
            keysym: 0xffe3,
            text: 0,
            state: 0,
        });
        assert!(
            !view.test_browser_search_focused(),
            "a host-reserved modifier must return keyboard focus before its shortcut key"
        );
        click(search);
        assert!(view.test_browser_search_focused());
        for character in "rain chain".chars() {
            assert!(character.is_ascii());
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym: character as u32,
                text: character as u8,
                state: 0,
            });
        }
        let (_, query, matches, rows) = view.test_browser_state();
        assert_eq!(query, "rain chain");
        assert_eq!(matches, 1);
        assert_eq!(rows, 1);
        let (_, _, row) = view.test_browser_geometry();
        let (_, row_center) = row.expect("visible Rain Chain row");
        recorder.0.borrow_mut().clear();
        click(row_center);
        let (open, query, _, _) = view.test_browser_state();
        assert!(!open);
        assert_eq!(query, "");
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["preset"], "Rain Chain");
        assert_eq!(
            view.test_factory_status(),
            Some(("Rain Chain".into(), "Factory".into(), "Saved patch".into()))
        );
        assert!(recorder.0.borrow().iter().any(|(kind, _, flags)| *kind == 3
            && *flags == f64::from(RestartFlags_::kParamValuesChanged)));

        assert_eq!(edit.setParamNormalized(ID_OSC2_LEVEL, 0.73), kResultOk);
        assert_eq!(
            view.test_factory_status(),
            Some((
                "Rain Chain".into(),
                "Modified".into(),
                "Local changes".into()
            ))
        );

        let (button, _, _) = view.test_browser_geometry();
        click(button);
        let (_, search, _) = view.test_browser_geometry();
        click(search);
        recorder.0.borrow_mut().clear();
        for key_code in [
            VirtualKeyCodes_::KEY_LEFT as int16,
            VirtualKeyCodes_::KEY_RIGHT as int16,
        ] {
            assert_eq!(view_ptr.onKeyDown(0, key_code, 0), kResultOk);
            assert_eq!(view_ptr.onKeyUp(0, key_code, 0), kResultOk);
        }
        assert!(
            recorder.0.borrow().is_empty(),
            "left/right search keys must not fall through to rotary automation"
        );
        for character in "wobble".chars() {
            assert_eq!(
                view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                kResultOk
            );
        }
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            patch["preset"], "Rain Chain",
            "the first Enter over an edited patch must only arm replacement confirmation"
        );
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Wobble 1/8T")
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["preset"], "Wobble 1/8T");
        assert_eq!(
            view.test_factory_status(),
            Some(("Wobble 1/8T".into(), "Factory".into(), "Saved patch".into()))
        );
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_browser_search_editing_clear_escape_and_reserved_chord_release() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let key = |keysym: u32, text: u8, state: u32| {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym,
                text,
                state,
            });
        };

        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        recorder.0.borrow_mut().clear();

        for character in "wobblex".chars() {
            key(character as u32, character as u8, 0);
        }
        key(0xff08, 0, 0);
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(query, "wobble", "Backspace must edit native browser search");
        key(0xffff, 0, 0);
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(query, "", "Delete must clear native browser search");

        for character in "rain".chars() {
            key(character as u32, character as u8, 0);
        }
        key(u32::from(b's'), b's', 4);
        assert!(
            !view.test_browser_search_focused(),
            "a host-reserved shortcut chord must release browser search focus"
        );
        let (open, query, _, _) = view.test_browser_state();
        assert!(open);
        assert_eq!(
            query, "rain",
            "host-reserved chords must not edit the query"
        );

        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        let osc_before_home = plugin.value(param_index(ID_OSC1_POS).unwrap());
        key(0xff50, 0, 0);
        assert_eq!(
            plugin.value(param_index(ID_OSC1_POS).unwrap()),
            osc_before_home,
            "browser-scoped Home must not reset the underlying rotary"
        );
        key(0xff1b, 0, 0);
        let (open, query, _, _) = view.test_browser_state();
        assert!(
            open,
            "Escape must keep the browser open while clearing scoped navigation"
        );
        assert_eq!(query, "");
        assert!(view.test_browser_search_focused());
        let (cursor, _) = view.test_browser_cursor_and_scroll();
        assert_eq!(
            cursor,
            Some(0),
            "Escape must restore the keyboard cursor to the selected factory identity"
        );
        key(0xff1b, 0, 0);
        assert!(
            !view.test_browser_search_focused(),
            "Escape with an already-empty query must release search focus to the host"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "browser search keys must not create parameter gestures or automation"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_host_modifier_bits_distinguish_ctrl_escape_from_plain_escape() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        for character in "rain".chars() {
            assert_eq!(
                view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                kResultOk
            );
        }

        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_ESCAPE as int16,
                KeyModifier_::kControlKey as int16,
            ),
            kResultFalse,
            "explicit host Control bits must keep Ctrl+Escape host-owned"
        );
        assert!(
            !view.test_browser_search_focused(),
            "the host-reserved chord must still release browser keyboard capture"
        );
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(
            query, "rain",
            "Ctrl+Escape must not be treated as plain scoped Escape input"
        );

        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(query, "", "plain Escape must clear the non-empty query");
        assert!(view.test_browser_search_focused());
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert!(
            !view.test_browser_search_focused(),
            "plain Escape with an empty query must release focus"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(windows)]
#[test]
fn windows_child_key_messages_drive_browser_search_and_release_focus() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_CONTROL, VK_ESCAPE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_CHAR, WM_KEYDOWN};

    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        let child = view
            .test_native_child_handle()
            .expect("Windows editor child window");

        for character in "rainx".bytes() {
            SendMessageW(child as _, WM_CHAR, usize::from(character), 0);
        }
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(query, "rainx");
        SendMessageW(child as _, WM_KEYDOWN, VK_BACK as usize, 0);
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(query, "rain", "native Backspace must edit browser search");
        SendMessageW(child as _, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        let (open, query, _, _) = view.test_browser_state();
        assert!(
            open,
            "native Escape must keep the browser open while clearing search"
        );
        assert_eq!(query, "");
        assert!(view.test_browser_search_focused());
        SendMessageW(child as _, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        assert!(
            !view.test_browser_search_focused(),
            "plain Escape with an empty query must release search focus"
        );

        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        for character in "rain".bytes() {
            SendMessageW(child as _, WM_CHAR, usize::from(character), 0);
        }
        native_view::set_test_key_modifier_state(Some(4));
        SendMessageW(child as _, WM_KEYDOWN, VK_CONTROL as usize, 0);
        assert!(
            view.test_browser_search_focused(),
            "a bare native modifier must keep search focused until an actual chord arrives"
        );
        SendMessageW(child as _, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        native_view::set_test_key_modifier_state(None);
        assert!(
            !view.test_browser_search_focused(),
            "Ctrl+Escape must release keyboard capture back to the host"
        );
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(
            query, "rain",
            "Ctrl+Escape must be classified as host-reserved and must not clear search text"
        );

        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        SendMessageW(child as _, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        let (_, query, _, _) = view.test_browser_state();
        assert_eq!(
            query, "",
            "plain Escape separately clears the non-empty browser query"
        );
        assert!(view.test_browser_search_focused());
        SendMessageW(child as _, WM_KEYDOWN, VK_ESCAPE as usize, 0);
        assert!(!view.test_browser_search_focused());

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_compact_browser_overlay_intercepts_covered_rotary_input() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 720,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);

        let control_bounds = crate::editor::scalar_control_bounds(2, 7, 720., 532.);
        let covered_point = control_bounds.center();
        assert_eq!(covered_point.x, 292.);
        assert_eq!(covered_point.y, 77.);
        assert!(
            (8. ..=308.).contains(&covered_point.x) && (34. ..=274.).contains(&covered_point.y),
            "test point must be inside the compact browser overlay"
        );

        let press = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let release = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let (button, _, _) = view.test_browser_geometry();
        press(button);
        assert!(view.test_browser_state().0);

        let osc1 = param_index(ID_OSC1_POS).unwrap();
        recorder.0.borrow_mut().clear();
        press(covered_point);
        assert!(
            recorder.0.borrow().is_empty(),
            "covered rotary input reached the scalar adapter through the browser overlay"
        );
        assert_eq!(plugin.value(osc1), 0.5);
        assert!(
            view.test_browser_state().0,
            "status-panel input must remain inside the open browser"
        );

        let (button, _, _) = view.test_browser_geometry();
        press(button);
        assert!(!view.test_browser_state().0);
        recorder.0.borrow_mut().clear();
        press(covered_point);
        release(covered_point);
        let events = recorder.0.borrow();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].0, 0,
            "uncovered rotary press must begin one gesture"
        );
        assert_eq!(events[1].0, 2, "rotary release must end that gesture");
        assert!(events.iter().all(|(_, id, _)| *id == ID_OSC1_POS));
        drop(events);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn factory_browser_zero_match_keeps_clear_and_status_then_clear_restores_selection() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let key = |keysym: u32, text: u8| {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym,
                text,
                state: 0,
            });
        };

        let patch_before = plugin.control.lock().unwrap().patch_json.clone();
        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        for character in "zzzz-none".chars() {
            key(character as u32, character as u8);
        }

        let (open, query, matches, rows) = view.test_browser_state();
        assert!(open);
        assert_eq!(query, "zzzz-none");
        assert_eq!(matches, 0);
        assert_eq!(rows, 0);
        assert!(view.test_paint_has_text("No presets match"));
        assert!(view.test_paint_has_text("Clear"));
        assert!(view.test_paint_has_text("0 /"));

        press_point(view.test_browser_clear_center());
        let (open, query, matches, _) = view.test_browser_state();
        assert!(open);
        assert_eq!(query, "");
        assert!(matches > 0);
        assert!(view.test_browser_search_focused());
        let (cursor, _) = view.test_browser_cursor_and_scroll();
        assert_eq!(
            cursor,
            Some(0),
            "Clear must restore the cursor to the selected factory preset without mutating it"
        );
        assert_eq!(plugin.control.lock().unwrap().patch_json, patch_before);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_factory_browser_bank_navigation_filters_retains_query_and_cancels_without_program_change()
 {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let key = |keysym: u32, text: u8, state: u32| {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym,
                text,
                state,
            });
        };

        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        assert!(view.test_browser_search_focused());
        for character in "rain chain".chars() {
            key(character as u32, character as u8, 0);
        }
        let (_, query, matches, _) = view.test_browser_state();
        assert_eq!((query.as_str(), matches), ("rain chain", 1));
        let opening_patch = plugin.control.lock().unwrap().patch_json.clone();
        recorder.0.borrow_mut().clear();

        let (previous_bank, next_bank) = view.test_browser_bank_navigation_centers();
        press_point(next_bank);
        let (_, query, matches, rows) = view.test_browser_state();
        assert_eq!(
            (query.as_str(), matches),
            ("bank:\"Bass\"", 24),
            "next-bank navigation must use the canonical exact Bass scope"
        );
        assert!(rows > 0, "the filtered Bass bank must expose visible rows");
        let visible_names = view.test_browser_visible_row_names();
        assert!(!visible_names.is_empty());
        assert!(
            visible_names
                .iter()
                .all(|name| presets::find(name).unwrap().bank == "Bass"),
            "every visible filtered row must be a Bass factory preset: {visible_names:?}"
        );
        assert_eq!(plugin.control.lock().unwrap().patch_json, opening_patch);

        press_point(previous_bank);
        let (_, query, matches, rows) = view.test_browser_state();
        assert_eq!(
            (query.as_str(), matches),
            ("bank:\"Wobble\"", 24),
            "previous-bank navigation must use the canonical exact Wobble scope"
        );
        assert!(
            rows > 0,
            "the filtered Wobble bank must expose visible rows"
        );
        let visible_names = view.test_browser_visible_row_names();
        assert!(!visible_names.is_empty());
        assert!(
            visible_names
                .iter()
                .all(|name| presets::find(name).unwrap().bank == "Wobble"),
            "every visible filtered row must be a Wobble factory preset: {visible_names:?}"
        );
        assert_eq!(plugin.control.lock().unwrap().patch_json, opening_patch);

        press_point(next_bank);
        key(0xff1b, 0, 0);
        let (open, query, matches, _) = view.test_browser_state();
        assert!(
            open && view.test_browser_search_focused(),
            "canceling bank navigation must keep the browser search active"
        );
        assert_eq!(
            (query.as_str(), matches),
            ("rain chain", 1),
            "canceling bank navigation must retain the pre-navigation query"
        );
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            opening_patch,
            "bank-navigation cancel must not change the loaded program"
        );

        key(0xff54, 0, 1);
        let (_, query, matches, _) = view.test_browser_state();
        assert_eq!(
            (query.as_str(), matches),
            ("bank:\"Bass\"", 24),
            "Shift+Down must provide keyboard bank navigation"
        );
        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (open, query, _, _) = view.test_browser_state();
        assert!(!open);
        assert_eq!(query, "bank:\"Bass\"");
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            opening_patch,
            "closing/canceling the chooser must not change the loaded program"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "bank navigation and cancellation must not create program or parameter automation"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_dirty_patch_replacement_guard_preserves_cancel_query_focus_host_recall_and_audio()
{
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let rig = plugin_rig(64);
        let peer = plugin_rig(64);
        let rig_edit = rig.plugin.to_com_ptr::<IEditController>().unwrap();
        let peer_edit = peer.plugin.to_com_ptr::<IEditController>().unwrap();
        assert_eq!(rig_edit.setParamNormalized(ID_OSC2_LEVEL, 0.73), kResultOk);
        assert_eq!(peer_edit.setParamNormalized(ID_OSC2_LEVEL, 0.73), kResultOk);
        assert_eq!(
            rig.render_note_bits(),
            peer.render_note_bits(),
            "the held-note comparison must start from bit-identical edited patches"
        );

        let view = recording_editor(&rig.plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let key = |keysym: u32, text: u8, state: u32| {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym,
                text,
                state,
            });
        };

        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        for character in "rain chain".chars() {
            key(character as u32, character as u8, 0);
        }
        let opening_patch = rig.plugin.control.lock().unwrap().patch_json.clone();
        rig.recorder.0.borrow_mut().clear();
        let row = view
            .test_browser_first_row_center()
            .expect("the exact query must expose Rain Chain");

        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Rain Chain"),
            "selecting a replacement over an edited patch must arm a guard before mutating"
        );
        assert_eq!(rig.plugin.control.lock().unwrap().patch_json, opening_patch);
        assert!(view.test_browser_search_focused());
        let (_, query, matches, _) = view.test_browser_state();
        assert_eq!((query.as_str(), matches), ("rain chain", 1));

        let (_, cancel) = view.test_browser_replace_control_centers();
        press_point(cancel);
        assert_eq!(view.test_browser_replace_guard(), None);
        assert!(view.test_browser_search_focused());
        assert_eq!(rig.plugin.control.lock().unwrap().patch_json, opening_patch);
        let (open, query, matches, _) = view.test_browser_state();
        assert!(open);
        assert_eq!((query.as_str(), matches), ("rain chain", 1));

        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Rain Chain")
        );
        key(0xff1b, 0, 0);
        assert_eq!(view.test_browser_replace_guard(), None);
        assert!(view.test_browser_search_focused());
        assert_eq!(rig.plugin.control.lock().unwrap().patch_json, opening_patch);
        let (_, query, matches, _) = view.test_browser_state();
        assert_eq!((query.as_str(), matches), ("rain chain", 1));

        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Rain Chain")
        );
        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(
            view.test_browser_replace_guard(),
            None,
            "view focus loss must cancel the pending replacement rather than mutate later"
        );
        assert_eq!(view_ptr.onFocus(1), kResultOk);
        assert!(view.test_browser_search_focused());
        assert_eq!(rig.plugin.control.lock().unwrap().patch_json, opening_patch);
        let (_, query, matches, _) = view.test_browser_state();
        assert_eq!((query.as_str(), matches), ("rain chain", 1));

        assert_eq!(
            stereo_bits(&process(&rig.processor, null_mut(), 64)),
            stereo_bits(&process(&peer.processor, null_mut(), 64)),
            "arming and canceling replacement must not change held-note audio"
        );
        let off_a = ComWrapper::new(Events(vec![note_off(0, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let off_b = ComWrapper::new(Events(vec![note_off(0, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        assert_eq!(
            stereo_bits(&process(&rig.processor, off_a.as_ptr(), 64)),
            stereo_bits(&process(&peer.processor, off_b.as_ptr(), 64)),
            "cancellation must not strand or reroute the held note at note-off"
        );
        assert!(
            rig.recorder.0.borrow().is_empty(),
            "guard arm/cancel must not emit parameter automation or host restarts"
        );

        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Rain Chain")
        );
        let (confirm, _) = view.test_browser_replace_control_centers();
        press_point(confirm);
        assert_eq!(view.test_browser_replace_guard(), None);
        let rain_index = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        assert_eq!(
            rig.plugin.value(PROGRAM),
            normalized_program(rain_index),
            "a second selection of the guarded row must confirm the replacement"
        );

        assert_eq!(rig_edit.setParamNormalized(ID_OSC2_LEVEL, 0.81), kResultOk);
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        press_point(view.test_browser_clear_center());
        for character in "floor pillow".chars() {
            key(character as u32, character as u8, 0);
        }
        let row = view
            .test_browser_first_row_center()
            .expect("the exact query must expose Floor Pillow");
        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Floor Pillow")
        );
        let automation_patch = rig.plugin.control.lock().unwrap().patch_json.clone();
        let automation_value = rig.plugin.value(5);
        let (confirm, _) = view.test_browser_replace_control_centers();
        assert_eq!(rig_edit.setParamNormalized(ID_OSC2_LEVEL, 0.82), kResultOk);
        press_point(confirm);
        assert_eq!(
            view.test_browser_replace_guard(),
            None,
            "host automation after the decision must invalidate the stale confirmation"
        );
        assert_eq!(
            rig.plugin.control.lock().unwrap().patch_json,
            automation_patch,
            "stale confirmation must not replace the host-owned patch"
        );
        assert_eq!(rig.plugin.value(5), 0.82);
        assert_ne!(automation_value, 0.82);

        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Floor Pillow"),
            "the same row must be able to arm a fresh confirmation after the stale one is discarded"
        );

        let wobble_index = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();
        assert_eq!(
            rig.plugin.host_select_factory_preset("Wobble 1/8T"),
            kResultOk,
            "host recall must remain immediate and must not be intercepted by the editor-local guard"
        );
        assert_eq!(rig.plugin.value(PROGRAM), normalized_program(wobble_index));
        let mut resized = ViewRect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 540,
        };
        assert_eq!(view_ptr.onSize(&mut resized), kResultOk);
        assert_eq!(
            view.test_browser_replace_guard(),
            None,
            "a newer structural host recall must invalidate the stale replacement guard"
        );
        assert_eq!(
            rig.plugin.value(PROGRAM),
            normalized_program(wobble_index),
            "clearing the stale guard must not undo or overwrite host recall"
        );
        let (open, query, _, _) = view.test_browser_state();
        assert!(open);
        assert_eq!(query, "floor pillow");

        assert_eq!(view_ptr.removed(), kResultOk);
        rig.shutdown();
        peer.shutdown();
    }
}

#[test]
fn editor_native_same_name_replacement_confirmation_cancel_and_editor_reopen() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        let key = |keysym: u32, text: u8, state: u32| {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym,
                text,
                state,
            });
        };
        let search_wobble = || {
            let (button, _, _) = view.test_browser_geometry();
            press_point(button);
            let (_, search, _) = view.test_browser_geometry();
            press_point(search);
            press_point(view.test_browser_clear_center());
            for character in "wobble".chars() {
                key(character as u32, character as u8, 0);
            }
            view.test_browser_first_row_center()
                .expect("the wobble query must expose its factory row")
        };

        let opening_patch = plugin.control.lock().unwrap().patch_json.clone();
        let row = search_wobble();
        recorder.0.borrow_mut().clear();
        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard(),
            None,
            "a clean same-name activation must be a shared no-op rather than a replacement"
        );
        assert_eq!(plugin.control.lock().unwrap().patch_json, opening_patch);
        assert!(
            recorder.0.borrow().is_empty(),
            "clean same-name no-op must not emit a replacement restart"
        );
        let (open, _, _, _) = view.test_browser_state();
        assert!(!open);

        assert_eq!(edit.setParamNormalized(ID_OSC2_LEVEL, 0.73), kResultOk);
        let host_state = || {
            let patch = plugin.control.lock().unwrap().patch_json.clone();
            let value = plugin.value(5).to_bits();
            (patch, value)
        };
        let edited_state = host_state();
        assert_ne!(edited_state.1, 0.45f64.to_bits());
        let row = search_wobble();
        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Wobble 1/8T"),
            "same-name import over a dirty host patch must require confirmation"
        );
        assert!(view.test_paint_has_text("Replace dirty draft"));
        assert!(view.test_paint_has_text("Keep current sound"));
        assert!(view.test_paint_has_text("Replace current sound"));
        assert_eq!(host_state(), edited_state);

        let (_, cancel) = view.test_browser_replace_control_centers();
        press_point(cancel);
        assert_eq!(view.test_browser_replace_guard(), None);
        assert_eq!(
            view.test_browser_cursor(),
            Some(0),
            "cancel must return focus identity to the activating row"
        );
        assert_eq!(
            host_state(),
            edited_state,
            "cancel must preserve the dirty host state"
        );

        let row = view
            .test_browser_first_row_center()
            .expect("cancellation must retain the wobble row");
        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Wobble 1/8T")
        );
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(
            view.test_browser_replace_guard(),
            None,
            "closing the editor must cancel the pending replacement"
        );
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(
            host_state(),
            edited_state,
            "editor reopen must not apply or roll back the cancelled replacement"
        );

        let row = view
            .test_browser_first_row_center()
            .expect("reopened editor must retain the browser row without the stale prompt");
        press_point(row);
        assert_eq!(
            view.test_browser_replace_guard().as_deref(),
            Some("Wobble 1/8T")
        );
        let (confirm, _) = view.test_browser_replace_control_centers();
        press_point(confirm);
        let replaced_state = host_state();
        assert_ne!(replaced_state, edited_state);
        assert_eq!(
            view.test_factory_status(),
            Some(("Wobble 1/8T".into(), "Factory".into(), "Saved patch".into()))
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn factory_browser_cursor_scrolls_into_view_once_without_manual_snap_back() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let press_point = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };

        let (button, _, _) = view.test_browser_geometry();
        press_point(button);
        let (_, search, _) = view.test_browser_geometry();
        press_point(search);
        for _ in 0..12 {
            view.handle_native_event(native_view::NativeInputEvent::KeyPress {
                keysym: 0xff54,
                text: 0,
                state: 0,
            });
        }
        let (cursor, scrolled) = view.test_browser_cursor_and_scroll();
        assert_eq!(cursor, Some(11));
        assert!(
            scrolled > 0.,
            "moving the keyboard cursor below the viewport must scroll it into view once"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: search.x.round() as i32,
            y: search.y.round() as i32,
            button: 4,
            state: 0,
        });
        let (_, manual_scroll) = view.test_browser_cursor_and_scroll();
        assert!(
            manual_scroll < scrolled,
            "manual mouse-wheel scrolling must be able to move away from the cursor row"
        );
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        let (_, after_repaint) = view.test_browser_cursor_and_scroll();
        assert_eq!(
            after_repaint, manual_scroll,
            "a repaint without cursor movement must not recenter or snap back"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn factory_browser_stale_row_indices_fail_before_patch_mutation() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        assert!(view.test_choose_factory_match("rain chain", 0, None));
        let before = plugin.control.lock().unwrap().patch_json.clone();
        assert!(!view.test_choose_factory_match("rain chain", 1, None));
        assert_eq!(plugin.control.lock().unwrap().patch_json, before);
        assert!(!view.test_choose_factory_match("rain chain", 0, Some("Wobble 1/8T")));
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            before,
            "an in-range row with a stale identity must not activate a different preset"
        );
        assert!(!view.test_choose_factory_match("no such factory preset", 0, None));
        assert_eq!(plugin.control.lock().unwrap().patch_json, before);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn shared_interaction_vectors_validate_against_plugin_conformance_target() {
    let target = rizz_vm::forge::Target {
        track: TrackId::new(),
        slot: DeviceId::new(),
        revision: 1,
    };
    let scalar = rizz_vm::forge::vectors::scalar_vectors();
    let direct = rizz_vm::forge::vectors::direct_vectors();
    let topology = rizz_vm::forge::vectors::topology_vectors();
    assert_eq!(scalar.len(), 18);
    assert_eq!(direct.len(), 9);
    assert_eq!(topology.len(), 6);

    for vector in scalar {
        let report = rizz_vm::forge::vectors::validate_scalar_vector(vector, target)
            .unwrap_or_else(|error| panic!("{}: {error}", vector.id));
        assert_eq!(report.vector_id, vector.id);
    }
    for vector in direct {
        let report = rizz_vm::forge::vectors::validate_direct_vector(vector, target)
            .unwrap_or_else(|error| panic!("{}: {error}", vector.id));
        assert_eq!(report.vector_id, vector.id);
    }
    for vector in topology {
        let report = rizz_vm::forge::vectors::validate_topology_vector(vector, target)
            .unwrap_or_else(|error| panic!("{}: {error}", vector.id));
        assert_eq!(report.vector_id, vector.id);
    }
    let rotary = rizz_vm::forge::vectors::validate_rotary_control_vectors(target)
        .unwrap_or_else(|error| panic!("rotary control vectors: {error}"));
    assert_eq!(rotary.host_backed_keys.len(), 7);
    assert!(rotary.modifiers.shift.fine);
    assert!(!rotary.modifiers.shift.host_reserved);
    assert!(rotary.modifiers.control.host_reserved);
    assert!(rotary.modifiers.alternate.host_reserved);
    assert!(rotary.modifiers.command.host_reserved);
    assert!((rotary.drag_continuity.coarse_after_first_move - 0.1).abs() < 1e-12);
    assert_eq!(
        rotary.drag_continuity.shift_press_position, rotary.drag_continuity.coarse_after_first_move,
        "shared vectors forbid retroactive Shift rescaling"
    );
    assert_eq!(
        rotary.drag_continuity.unreserved_resume_position,
        rotary.drag_continuity.reserved_noise_position,
        "shared vectors require re-anchoring after host-reserved drag noise"
    );
    assert!(rotary.drag_continuity.cancel_restored);
    let browser = rizz_vm::forge::vectors::validate_factory_browser_vectors(target)
        .unwrap_or_else(|error| panic!("factory browser vectors: {error}"));
    assert!(browser.cancel_restored_opening_patch);
    assert!(browser.explicit_choice_cleared_query);
    assert!(browser.explicit_choice_cleared_cursor);
    let session = rizz_vm::forge::vectors::validate_session_workflow(target)
        .unwrap_or_else(|error| panic!("factory session workflow: {error}"));
    assert!(session.cancel_restored_opening_patch);
    assert!(session.apply_replaced_patch);
    assert!(session.stale_editor_apply_rejected);
    let stale = rizz_vm::forge::vectors::validate_stale_apply_fixture(target)
        .unwrap_or_else(|error| panic!("stale Apply fixture: {error}"));
    assert!(stale.dirty_preserved);
    let envelope = rizz_vm::forge::vectors::validate_envelope_adsr_vectors(target)
        .unwrap_or_else(|error| panic!("envelope ADSR vectors: {error}"));
    assert_eq!(envelope.focus_keys.len(), 8);
    assert_eq!(envelope.focus_keys[0], "env1.attack");
    assert_eq!(envelope.focus_keys[7], "env1.retrigger");
    assert!(envelope.sustain_cancel_restored_opening_patch);
    assert_eq!(envelope.preview_sample_count, 192);
    assert_eq!(envelope.retrigger_mode, "legato");
    let auxiliary = rizz_vm::forge::vectors::validate_auxiliary_envelope_vectors(target)
        .unwrap_or_else(|error| panic!("auxiliary envelope vectors: {error}"));
    assert_eq!(
        auxiliary.independent_focus_keys,
        ["env2.attack", "env2.retrigger"]
    );
    assert!(auxiliary.independent_previews_differ);
    assert_eq!(auxiliary.env2_assigned_slots, [2, 3]);
    assert_eq!(auxiliary.env3_assigned_slots, [4]);
    assert!(auxiliary.via_assignment_visualized);
    assert!(auxiliary.reset_changed);
    assert_eq!(auxiliary.reset_revision_delta, 1);
    assert!(auxiliary.reset_only_current_envelope);
    assert!(auxiliary.reset_preserves_routes_and_depth_overrides);
    assert!(auxiliary.second_reset_disabled_and_nonmutating);
    let filter = rizz_vm::forge::vectors::validate_filter_response_vectors(target)
        .unwrap_or_else(|error| panic!("filter response vectors: {error}"));
    assert_eq!(filter.focus_order, [1, 2, 3, 4, 5]);
    assert!(filter.off_preview_flat);
    assert!(!filter.off_direct_manipulation_enabled);
    assert!(filter.resonance_cancel_restored_opening_patch);
    let oscillator = rizz_vm::forge::vectors::validate_oscillator_section_vectors(target)
        .unwrap_or_else(|error| panic!("oscillator section vectors: {error}"));
    assert_eq!(oscillator.focus_order, (1..=11).collect::<Vec<_>>());
    assert!(oscillator.preview_matches_canonical_analysis);
    assert!(oscillator.active_frames_follow_independent_positions);
    assert!(oscillator.position_cancel_restored_opening_patch);
    assert!(oscillator.stale_frame_bank_rejected);
    assert_eq!(oscillator.default_stack_lane_count, 1);
    assert!(oscillator.default_stack_single_centered);
    assert_eq!(oscillator.max_stack_lane_count, 16);
    assert!((oscillator.max_stack_outer_tuning[0] + 25.).abs() < 0.0001);
    assert!((oscillator.max_stack_outer_tuning[1] - 25.).abs() < 0.0001);
    assert!((oscillator.max_stack_outer_pan[0] + 0.5).abs() < 0.0001);
    assert!((oscillator.max_stack_outer_pan[1] - 0.5).abs() < 0.0001);
    assert_eq!(oscillator.max_stack_center_lane_count, 2);
    assert!(oscillator.stack_accessibility_lists_all_lanes);
    assert!(oscillator.stack_geometry_valid);
    let lfo = rizz_vm::forge::vectors::validate_lfo_section_vectors(target)
        .unwrap_or_else(|error| panic!("LFO section vectors: {error}"));
    assert_eq!(lfo.focus_order, (1..=12).collect::<Vec<_>>());
    assert_eq!(lfo.focus_keys[0], "lfo1.shape");
    assert_eq!(lfo.focus_keys[11], "lfo1.count");
    assert!(lfo.free_rate_enabled_after_free_sync);
    assert!(lfo.division_disabled_while_origin_free);
    assert!(lfo.width_enabled_for_pulse);
    assert!(lfo.count_enabled_for_steps);
    assert!(lfo.waveform_hidden_for_pattern);
    assert!(lfo.preview_matches_canonical_analysis);
    assert!(lfo.gate_matches_canonical_analysis);
    assert!(lfo.phase_cancel_restored_opening_patch);
    assert_eq!(lfo.independent_rate_labels, ["2.00 Hz", "4.00 Hz"]);
    assert!(lfo.compact_hit_geometry_valid);
    assert!(lfo.expanded_hit_geometry_valid);
    let matrix = rizz_vm::forge::vectors::validate_matrix_section_vectors(target)
        .unwrap_or_else(|error| panic!("matrix section vectors: {error}"));
    assert_eq!(matrix.default_add_slot, 1);
    assert_eq!(matrix.source_choice_count, 22);
    assert_eq!(matrix.via_choice_count, 23);
    assert_eq!(
        matrix.exact_edit_values,
        ["lfo2", "macro1", "osc1.pos", "-0.250"]
    );
    assert_eq!(
        matrix.depth_presentation.neutral_display_text,
        "+0.000 · same as preset"
    );
    assert_eq!(
        matrix.depth_presentation.neutral_accessibility_value,
        "depth plus 0.000, same as preset depth"
    );
    assert_eq!(
        matrix.depth_presentation.overridden_display_text,
        "effective -0.250 · preset +0.000"
    );
    assert_eq!(
        matrix.depth_presentation.overridden_effective_line_text,
        "effective -0.250"
    );
    assert_eq!(
        matrix.depth_presentation.overridden_preset_line_text,
        "preset +0.000"
    );
    assert_eq!(
        matrix.depth_presentation.overridden_accessibility_value,
        "effective depth minus 0.250, preset depth plus 0.000"
    );
    assert!((matrix.negative_depth_normalized - 0.375).abs() < 1e-12);
    assert!(matrix.removal_cleared_route_and_override);
    assert!(matrix.cancel_restored_opening_patch);
    assert!(matrix.depth_cancel_restored_implicit_representation);
    assert_eq!(matrix.depth_cancel_restored_readout, "0.320");
    assert!(matrix.full_matrix_full);
    assert!(matrix.full_matrix_add_hidden);
    assert_eq!(matrix.full_matrix_last_remove_focus_order, 80);
    assert_eq!(matrix.full_matrix_add_after_removal_slot, Some(16));
    assert!(matrix.invalid_input_preserved_patch);
    assert!(matrix.compact_hit_geometry_valid);
    assert!(matrix.expanded_hit_geometry_valid);
    assert_eq!(matrix.compact_focus_orders, [1, 2, 3, 4, 5]);
    assert_eq!(matrix.unordered_file_slot_order, [1, 2]);
    assert!(matrix.unordered_file_focus_order_valid);
    let voice = rizz_vm::forge::vectors::validate_voice_section_vectors(target)
        .unwrap_or_else(|error| panic!("voice section vectors: {error}"));
    assert_eq!(voice.focus_order, vec![1, 2, 3, 4, 5, 6]);
    assert!(voice.modulated_zero_glide_controls_enabled);
    assert!(voice.negative_only_glide_modulation_stays_inactive);
    assert!(voice.glide_cancel_restored_opening_patch);
    assert!(voice.unrelated_routes_preserved);
    assert!(voice.compact_hit_geometry_valid);
    assert!(voice.expanded_hit_geometry_valid);
    let macro_strip = rizz_vm::forge::vectors::validate_macro_strip_vectors(target)
        .unwrap_or_else(|error| panic!("macro strip vectors: {error}"));
    assert_eq!(macro_strip.focus_keys.len(), 8);
    assert_eq!(macro_strip.focus_keys[0], "macro1");
    assert_eq!(macro_strip.focus_keys[7], "macro8");
    assert_eq!(macro_strip.empty_unmapped_count, 8);
    assert!(macro_strip.macro3_unmapped);
    assert!(macro_strip.malformed_macro_entry_nonmutating);
    assert!(macro_strip.macro_cancel_restored_opening_patch);
    assert!(macro_strip.committed_macro_edit_reverted_by_draft_cancel);
    assert!(macro_strip.compact_hit_geometry_valid);
    assert!(macro_strip.expanded_hit_geometry_valid);
    let performance = rizz_vm::forge::vectors::validate_performance_mapping_vectors(target)
        .unwrap_or_else(|error| panic!("performance mapping vectors: {error}"));
    assert_eq!(performance.lane_count, 4);
    assert_eq!(
        performance.labels,
        ["Wobble Rate", "Wobble Depth", "Grit", "Vowel/Table"]
    );
    assert!(performance.endpoints_increasing);
    assert!(performance.malformed_entry_nonmutating);
    assert!(performance.continuous_transaction_cancel_restored);
    assert!(performance.rate_pattern_cleared_by_rate_edit);
    assert!(performance.unsupported_mapping_disabled);
    assert!(performance.draft_cancel_restored_opening_patch);
    let replacement = rizz_vm::forge::vectors::validate_replacement_confirmation_vectors(target)
        .unwrap_or_else(|error| panic!("replacement confirmation vectors: {error}"));
    assert_eq!(replacement.case_count, 15);
    assert_eq!(
        replacement.same_clean_action,
        rizz_vm::forge::replacement::ReplacementAction::NoopSamePreset
    );
    assert_eq!(
        replacement.same_dirty_action,
        rizz_vm::forge::replacement::ReplacementAction::Confirm
    );
    assert!(replacement.dirty_cancel_preserves_patch);
    assert!(replacement.confirm_returns_candidate_once);
    assert!(replacement.confirmed_selection_applies_canonical_browser_choice);
    assert!(replacement.subject_reset_cancels_pending);
    assert!(replacement.missing_cancel_consumed_once);
    let peak = rizz_vm::forge::vectors::validate_peak_indicator_vectors()
        .unwrap_or_else(|error| panic!("peak indicator vectors: {error}"));
    assert!(peak.over_latch_survives_lower_current);
    assert_eq!(
        peak.over_then_low_clipping,
        rizz_vm::forge::peak::ClippingHoldState::Clipping
    );
    assert_eq!(peak.over_then_low_clipping_text, "clip held");
    assert!(peak.reset_cleared_over_latch);
    assert!(peak.reset_does_not_hide_current_over);
    assert!(peak.reset_over_baseline_survives_quieter_input);
    assert_eq!(
        peak.full_scale_status,
        rizz_vm::forge::peak::PeakIndicatorStatus::AtFullScale
    );
    assert_eq!(
        peak.full_scale_clipping,
        rizz_vm::forge::peak::ClippingHoldState::Idle
    );
    assert_eq!(
        peak.full_scale_status_text,
        "held +0.0 dBFS · at full scale"
    );
    assert!(peak.invalid_negative_rejected);
    assert!(peak.invalid_nonfinite_rejected);
    assert!(peak.invalid_input_preserved_state);
    assert!(peak.unavailable_after_mark);
    assert!(peak.unavailable_positions_zero);
    assert!(peak.narrow_width_rejected);
    assert!(peak.short_height_rejected);
    assert!(peak.compact_hit_geometry_valid);
    assert!(peak.expanded_hit_geometry_valid);
    assert_eq!(peak.reset_focus_order, 1);
    let accessibility = rizz_vm::forge::vectors::validate_accessibility_vectors(target)
        .unwrap_or_else(|error| panic!("accessibility vectors: {error}"));
    assert!(!accessibility.sections.is_empty());
    assert_eq!(accessibility.controls.len(), 8);
    assert_eq!(accessibility.typed_entry_vectors.len(), 5);
    assert_eq!(accessibility.editable_value_vectors.len(), 5);
    let rotary_keys = [
        "filter1.cutoff",
        "filter2.cutoff",
        "osc1.pos",
        "osc2.pos",
        "osc1.level",
        "osc2.level",
        "glide.time",
    ];
    assert_eq!(accessibility.rotary_surface.ordered_keys, rotary_keys);
    assert_eq!(accessibility.rotary_surface.controls.len(), 7);
    for (index, control) in accessibility.rotary_surface.controls.iter().enumerate() {
        assert_eq!(control.key, rotary_keys[index]);
        assert_eq!(control.focus_index, index);
        assert_eq!(
            control.previous_focus_key,
            rotary_keys[(index + rotary_keys.len() - 1) % rotary_keys.len()]
        );
        assert_eq!(
            control.next_focus_key,
            rotary_keys[(index + 1) % rotary_keys.len()]
        );
        assert!(!control.accessibility_label.is_empty());
        assert!(!control.accessibility_help.is_empty());
        assert!(!control.default_readout.is_empty());
        assert!(!control.value_announcement.is_empty());
        assert!(control.invalid_rejected);
        assert!(control.invalid_retry_committed);
        assert!(control.fine_step_is_tighter);
        assert!(control.escape_cancel_restored);
        assert!(control.reset_committed);
        assert!(control.reset_restored_default);
    }
}

#[test]
fn env1_local_scalar_edits_publish_patch_without_host_automation_events() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        assert_eq!(edit.getParameterCount(), PARAM_COUNT as i32);
        let view = recording_editor(&plugin);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.73), kResultOk);

        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["set"]["env1.attack"], serde_json::json!(0.025));
        assert_eq!(
            patch["set"]["osc1.pos"],
            serde_json::json!(0.73),
            "local ENV publication must preserve the current host-backed scalar overlay"
        );
        assert_eq!(
            view.test_factory_status(),
            Some((
                "Wobble 1/8T".into(),
                "Modified".into(),
                "Local changes".into()
            ))
        );

        assert_eq!(view.begin_scalar("env1.decay"), kResultOk);
        assert_eq!(view.change_plain_scalar(2.), kResultOk);
        assert_eq!(view.cancel_scalar(), kResultOk);
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert!(
            patch["set"].get("env1.decay").is_none(),
            "local cancellation must restore the original implicit decay entry"
        );

        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.step_active_scalar(1., true), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert!(
            (patch["set"]["env1.attack"].as_f64().unwrap() - 0.026).abs() < 1e-12,
            "Shift-fine ENV movement must use the canonical 0.001 normalized step"
        );

        assert_eq!(view.begin_scalar("env1.retrigger"), kResultOk);
        assert_eq!(view.step_active_scalar(1., false), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["set"]["env1.retrigger"], serde_json::json!("legato"));
        let events = recorder.0.borrow();
        assert_eq!(
            events.len(),
            3,
            "one dirty restart per commit: {:?}",
            events
        );
        assert!(
            events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "ENV1 local lanes must emit only dirty restarts, never host automation gestures: {:?}",
            events
        );
        drop(events);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn env1_local_patch_swap_preserves_pending_host_write_over_prior_writeback() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let audio = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        prepare(&component, &audio, 128);
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.2), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        {
            let outgoing = &mut *plugin.exchange.generation_ptr();
            outgoing.render.automation.count[index] = 1;
            outgoing.render.automation.points[index][0] = (0, 0.91);
            plugin
                .exchange
                .note_automation_writeback(&outgoing.render.automation);
            outgoing.params.values[index].store(0.91f64.to_bits(), Relaxed);
        }

        let view = recording_editor(&plugin);
        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);

        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.7), kResultOk);
        plugin.apply_published();
        assert_eq!(
            plugin.value(index),
            0.7,
            "writeback from before the ENV publication must not overwrite a newer pending host edit"
        );
        let session = decode_session_state(&save_state_bytes(&component)).unwrap();
        assert_eq!(session.params[index], 0.7);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn env1_edit_over_pending_preset_does_not_carry_prior_preset_automation() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let audio = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        prepare(&component, &audio, 128);
        let index = param_index(ID_OSC1_POS).unwrap();

        assert!(plugin.select_factory_preset("Rain Chain"));
        let preset_value = plugin.value(index);
        assert_ne!(preset_value, 0.91);
        {
            let outgoing = &mut *plugin.exchange.generation_ptr();
            outgoing.render.automation.count[index] = 1;
            outgoing.render.automation.points[index][0] = (0, 0.91);
            plugin
                .exchange
                .note_automation_writeback(&outgoing.render.automation);
            outgoing.params.values[index].store(0.91f64.to_bits(), Relaxed);
        }

        let view = recording_editor(&plugin);
        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        plugin.apply_published();

        assert_eq!(
            plugin.value(index),
            preset_value,
            "automation belonging to the prior preset must not contaminate the pending replacement"
        );
        let session = decode_session_state(&save_state_bytes(&component)).unwrap();
        assert_eq!(session.params[index], preset_value);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn env1_local_patch_swap_carries_racing_host_automation_writeback() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let audio = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        prepare(&component, &audio, 128);
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.2), kResultOk);
        let view = recording_editor(&plugin);

        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);

        let outgoing = &mut *plugin.exchange.generation_ptr();
        outgoing.render.automation.count[2] = 1;
        outgoing.render.automation.points[2][0] = (0, 0.91);
        outgoing.params.values[2].store(0.91f64.to_bits(), Relaxed);
        plugin
            .exchange
            .note_automation_writeback(&outgoing.render.automation);
        plugin.apply_published();

        let carried =
            f64::from_bits(plugin.control.lock().unwrap().current_params.values[2].load(Relaxed));
        assert_eq!(
            carried, 0.91,
            "automation written to the outgoing generation before adoption must survive the local ENV swap"
        );
        let session = decode_session_state(&save_state_bytes(&component)).unwrap();
        assert_eq!(
            session.params[2], 0.91,
            "the carried host value must also be the value serialized in session state"
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_env1_section_renders_canonical_curve_and_binds_native_lane_input() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let (expanded_centers, expanded_attack, expanded_retrigger) = view.test_env_geometry();
        assert_eq!(expanded_centers.len(), 7);
        let expanded_attack = expanded_attack.expect("expanded ENV1 attack hit region");
        assert_eq!(expanded_attack.width, 76.);
        assert!(expanded_retrigger.x > 0.);
        assert!(view.test_paint_has_text("ENV 1 / ADSR"));
        assert!(view.test_paint_has_text("Retrigger ·"));
        let curve_lines = view
            .last_paint_commands()
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::Line {
                        color: 0x0075_c7aa,
                        width: 1,
                        ..
                    }
                )
            })
            .count();
        assert!(
            curve_lines >= 150,
            "canonical 192-point envelope preview must paint as a dense polyline, got {curve_lines} qualifying segments"
        );

        recorder.0.borrow_mut().clear();
        let before = plugin.control.lock().unwrap().patch_json.clone();
        let attack_center = expanded_centers[0];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: attack_center.x.round() as i32,
            y: attack_center.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: attack_center.x.round() as i32,
            y: attack_center.y.round() as i32 - 30,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: attack_center.x.round() as i32,
            y: attack_center.y.round() as i32 - 30,
            button: 1,
            state: 0,
        });
        let after = plugin.control.lock().unwrap().patch_json.clone();
        assert_ne!(
            before, after,
            "native ENV1 attack hit/drag must reach the local canonical lane"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "native ENV1 lane input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 720,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);
        let (compact_centers, compact_attack, compact_retrigger) = view.test_env_geometry();
        assert_eq!(compact_centers.len(), 7);
        let compact_attack = compact_attack.expect("compact ENV1 attack hit region");
        assert_eq!(compact_attack.width, 60.);
        assert!(compact_retrigger.y < 532.);
        assert!(compact_centers.iter().all(|point| point.y < 532.));
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: compact_retrigger.x.round() as i32,
            y: compact_retrigger.y.round() as i32,
            button: 1,
            state: 0,
        });
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            patch["set"]["env1.retrigger"],
            serde_json::json!("legato"),
            "native retrigger choice input must cycle the DSP-backed canonical choice"
        );
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: compact_retrigger.x.round() as i32,
            y: compact_retrigger.y.round() as i32,
            button: 1,
            state: 1,
        });
        let reversed: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            reversed["set"]["env1.retrigger"],
            serde_json::json!("restart"),
            "Shift+click must reverse-cycle the retrigger choice"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_auxiliary_envelopes_select_independently_visualize_routes_and_scope_reset() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let click = |point: rizz_vm::forge::control::LogicalPoint, modifiers: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: modifiers,
            });
        };
        let patch_json = || {
            serde_json::from_str::<serde_json::Value>(&plugin.control.lock().unwrap().patch_json)
                .unwrap()
        };
        let replace_exact_text = |text: &str| {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
                kResultOk
            );
            for _ in 0..24 {
                assert_eq!(
                    view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
                    kResultOk
                );
            }
            for character in text.chars() {
                assert_eq!(
                    view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                    kResultOk
                );
            }
        };

        let (selectors, _, _, _, selection) = view.test_env_aux_geometry();
        assert_eq!(selectors.len(), 3);
        assert_eq!(selection, 1);
        assert!(view.test_paint_has_text("ENV 1 / ADSR"));
        let opening_patch = patch_json();
        recorder.0.borrow_mut().clear();
        click(selectors[1], 0);
        let (_, _, _, _, selection) = view.test_env_aux_geometry();
        assert_eq!(selection, 2);
        assert_eq!(
            patch_json(),
            opening_patch,
            "envelope target selection must remain editor-local navigation"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "editor-local envelope selection must not publish patch or automation events"
        );
        assert!(view.test_paint_has_text("ENV 2 / ADSR"));

        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.change_plain_scalar(0.5), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let env1_attack = patch_json()["set"]["env1.attack"].clone();
        assert_ne!(env1_attack, serde_json::Value::Null);

        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Source,
                &serde_json::json!("env2"),
            ),
            kResultOk
        );
        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Destination,
                &serde_json::json!("osc1.pos"),
            ),
            kResultOk
        );
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        assert!(view.test_paint_has_text("env2 assigned to 1 target"));
        assert!(view.test_paint_has_text("osc1.pos"));

        let (centers, _, _) = view.test_env_geometry();
        let attack_center = centers[0];
        recorder.0.borrow_mut().clear();
        click(attack_center, 0);
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: attack_center.x.round() as i32,
            y: attack_center.y.round() as i32 - 30,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: attack_center.x.round() as i32,
            y: attack_center.y.round() as i32 - 30,
            button: 1,
            state: 0,
        });
        let edited = patch_json();
        assert!(
            edited["set"].get("env2.attack").is_some(),
            "the same native lane must bind env2 after editor-local selection"
        );
        assert_eq!(edited["set"]["env1.attack"], env1_attack);
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .all(|(kind, id, _)| *kind == 3 && *id == 0),
            "env2 lane input must emit only patch-dirty restart notification, never host automation"
        );

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk,
            "Enter on the selected env2 lane must open canonical exact entry"
        );
        assert_eq!(
            view.test_exact_entry_state().map(|(control, _, _)| control),
            Some(editor::ENV_CONTROL_OFFSET),
            "exact entry must remain bound to the selected env2 lane"
        );
        let before_invalid = patch_json();
        replace_exact_text("bad");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert!(
            view.test_exact_entry_state()
                .is_some_and(|(_, _, error)| error.is_some())
        );
        assert_eq!(
            patch_json(),
            before_invalid,
            "malformed env2 exact input must be nonmutating and retryable"
        );
        replace_exact_text("0.5");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        let exact_edited = patch_json();
        assert!(
            (exact_edited["set"]["env2.attack"].as_f64().unwrap() - 0.05).abs() < 1e-9,
            "valid env2 exact input must write canonical normalized wire state"
        );
        let routes_before_reset = exact_edited["route"].clone();

        let (_, _, reset_center, reset_enabled, _) = view.test_env_aux_geometry();
        assert!(
            reset_enabled,
            "changed env2 controls must enable scoped reset"
        );
        let events_before_reset = recorder.0.borrow().len();
        click(reset_center, 0);
        let reset = patch_json();
        let env2_attack_default = {
            let descriptor = rizz_dsp::forge::params::V1::get("env2.attack").unwrap();
            f64::from((descriptor.default - descriptor.min) / (descriptor.max - descriptor.min))
        };
        assert!(
            (reset["set"]["env2.attack"].as_f64().unwrap() - env2_attack_default).abs() < 1e-9,
            "reset must restore env2 attack to its descriptor default while preserving the factory representation"
        );
        assert_eq!(
            reset["set"]["env1.attack"], env1_attack,
            "scoped reset must preserve independent env1 state"
        );
        assert_eq!(
            reset["route"], routes_before_reset,
            "scoped reset must preserve matrix target assignments"
        );
        assert!(
            recorder.0.borrow().len() > events_before_reset,
            "scoped reset must publish its semantic patch edit"
        );
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .all(|(kind, id, _)| *kind == 3 && *id == 0),
            "scoped envelope reset must never emit host automation"
        );

        let after_reset = patch_json();
        let events_after_reset = recorder.0.borrow().len();
        let (_, _, _, reset_enabled, _) = view.test_env_aux_geometry();
        assert!(!reset_enabled, "a second reset lane must be disabled");
        click(reset_center, 0);
        assert_eq!(patch_json(), after_reset);
        assert_eq!(recorder.0.borrow().len(), events_after_reset);

        let saved = save_state_bytes(&component);
        assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
        assert_eq!(view.change_plain_scalar(0.75), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(restore_state_bytes(&component, &saved), kResultOk);
        assert_eq!(
            patch_json()["set"]["env1.attack"],
            env1_attack,
            "session recall must restore independent envelope scalar state"
        );

        let before_env3 = patch_json();
        click(selectors[2], 0);
        let (_, _, _, _, selection) = view.test_env_aux_geometry();
        assert_eq!(selection, 3);
        assert_eq!(patch_json(), before_env3);
        assert!(view.test_paint_has_text("ENV 3 / ADSR"));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
    }
}

#[test]
fn editor_filter_sections_bind_canonical_controls_and_atomic_direct_drag() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let filter_geometry = view.test_filter_geometry();
        let page_button = filter_geometry.page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("FILTER 1 / RESPONSE"));
        assert!(view.test_paint_has_text("FILTER 2 / RESPONSE"));
        assert!(view.test_paint_has_text("Small-signal response peak"));
        let response_lines = view
            .last_paint_commands()
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::Line {
                        color: 0x0075_c7aa,
                        width: 1,
                        ..
                    }
                )
            })
            .count();
        assert!(
            response_lines >= 250,
            "both canonical 128-point response previews must paint as dense polylines, got {response_lines} qualifying segments"
        );

        let filter_geometry = view.test_filter_geometry();
        let cutoff_centers = filter_geometry.cutoff_centers;
        let resonance_centers = filter_geometry.resonance_centers;
        let previews = filter_geometry.preview_bounds;
        let choice_centers = filter_geometry.choice_centers;
        assert_eq!(cutoff_centers.len(), 2);
        assert_eq!(resonance_centers.len(), 2);
        assert_eq!(choice_centers.len(), 6);
        assert!(previews[0].width >= 600.);
        assert!(previews[1].width >= 600.);

        recorder.0.borrow_mut().clear();
        let before = plugin.control.lock().unwrap().patch_json.clone();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: choice_centers[1].x.round() as i32,
            y: choice_centers[1].y.round() as i32,
            button: 1,
            state: 0,
        });
        let cascade_patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            cascade_patch["set"]["filter1.cascade"],
            serde_json::json!(true),
            "native cascade choice input must cycle the canonical structural lane"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "filter choice input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        recorder.0.borrow_mut().clear();
        let resonance_before: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        let resonance_before = resonance_before["set"].get("filter1.resonance").cloned();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: resonance_centers[0].x.round() as i32,
            y: resonance_centers[0].y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: resonance_centers[0].x.round() as i32,
            y: resonance_centers[0].y.round() as i32 - 24,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: resonance_centers[0].x.round() as i32,
            y: resonance_centers[0].y.round() as i32 - 24,
            button: 1,
            state: 0,
        });
        let resonance_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_ne!(
            resonance_before,
            resonance_after["set"].get("filter1.resonance").cloned(),
            "native resonance rotary input must edit the structural canonical lane"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "resonance rotary input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        recorder.0.borrow_mut().clear();
        let direct_before: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        let direct_cutoff_before = direct_before["set"].get("filter1.cutoff").cloned();
        let direct_resonance_before = direct_before["set"].get("filter1.resonance").cloned();
        let start = previews[0].center();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: start.x.round() as i32 + 80,
            y: start.y.round() as i32 - 40,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: start.x.round() as i32 + 80,
            y: start.y.round() as i32 - 40,
            button: 1,
            state: 0,
        });
        let direct_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_ne!(
            direct_cutoff_before,
            direct_after["set"].get("filter1.cutoff").cloned(),
            "horizontal response drag must edit cutoff"
        );
        assert_ne!(
            direct_resonance_before,
            direct_after["set"].get("filter1.resonance").cloned(),
            "vertical response drag must edit resonance atomically in the same local patch edit"
        );
        assert_ne!(
            before,
            plugin.control.lock().unwrap().patch_json,
            "filter direct and choice input must publish complete patch replacements"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "direct response drag must not open cutoff host automation: {:?}",
            events
        );
        drop(events);
        let published_cutoff = direct_after["set"]["filter1.cutoff"]
            .as_f64()
            .expect("direct drag must publish cutoff into the patch");
        assert!(
            (edit.getParamNormalized(ID_FILTER1_CUTOFF) - published_cutoff).abs() < 1e-12,
            "direct local publication must refresh the host-visible cutoff value without an automation gesture"
        );

        recorder.0.borrow_mut().clear();
        let cancel_before = plugin.control.lock().unwrap().patch_json.clone();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: start.x.round() as i32 - 70,
            y: start.y.round() as i32 + 35,
            state: 1,
        });
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk,
            "Escape must cancel the active response drag"
        );
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            cancel_before,
            "cancelled response drags must restore exact opening state without publishing a replacement"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "cancelled response drags must emit neither automation nor dirty restarts"
        );

        let off_before = plugin.control.lock().unwrap().patch_json.clone();
        let off_start = previews[1].center();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: off_start.x.round() as i32,
            y: off_start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: off_start.x.round() as i32 + 70,
            y: off_start.y.round() as i32 - 35,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: off_start.x.round() as i32 + 70,
            y: off_start.y.round() as i32 - 35,
            button: 1,
            state: 0,
        });
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            off_before,
            "filter2 is off in the factory patch, so its flat response preview must reject direct manipulation"
        );

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: cutoff_centers[0].x.round() as i32,
            y: cutoff_centers[0].y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: cutoff_centers[0].x.round() as i32,
            y: cutoff_centers[0].y.round() as i32 - 12,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: cutoff_centers[0].x.round() as i32,
            y: cutoff_centers[0].y.round() as i32 - 12,
            button: 1,
            state: 0,
        });
        let events = recorder.0.borrow();
        assert_eq!(
            events
                .iter()
                .filter(|(kind, id, _)| *kind == 0 && *id == ID_FILTER1_CUTOFF)
                .count(),
            1,
            "independent cutoff rotary input must open host automation: {events:?}"
        );
        assert!(
            events
                .iter()
                .any(|(kind, id, _)| *kind == 1 && *id == ID_FILTER1_CUTOFF),
            "independent cutoff rotary input must perform host automation: {events:?}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|(kind, id, _)| *kind == 2 && *id == ID_FILTER1_CUTOFF)
                .count(),
            1,
            "independent cutoff rotary input must close host automation: {events:?}"
        );
        drop(events);

        let mut narrow = ViewRect {
            left: 0,
            top: 0,
            right: 500,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut narrow), kResultOk);
        let narrow_geometry = view.test_filter_geometry();
        let narrow_previews = narrow_geometry.preview_bounds;
        let selectors = narrow_geometry.selector_centers;
        assert_eq!(
            selectors.len(),
            2,
            "single-column narrow filter layout must expose the F1/F2 selector"
        );
        assert!(narrow_previews[0].width >= 280.);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: selectors[1].x.round() as i32,
            y: selectors[1].y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("FILTER 2 / RESPONSE"));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_oscillator_sections_bind_canonical_controls_and_host_backed_direct_position() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let page_button = view.test_oscillator_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("OSC 1 / SOURCE"));
        assert!(view.test_paint_has_text("OSC 2 / SOURCE"));
        assert_eq!(view.test_focused_control(), 2);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            4,
            "Tab must advance from oscillator position focus order 3 to level focus order 4"
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            25,
            "Tab must then reach warp amount focus order 5 before the tuning lanes"
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            4,
            "Shift+Tab must reverse the canonical oscillator focus order"
        );

        let waveform_lines = view
            .last_paint_commands()
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::Line {
                        color: 0x0075_c7aa,
                        width: 1,
                        ..
                    }
                )
            })
            .count();
        assert!(
            waveform_lines >= 400,
            "both canonical wavetable previews must paint as dense downsampled polylines, got {waveform_lines}"
        );

        let geometry = view.test_oscillator_geometry();
        let position_centers = geometry.position_centers;
        let level_centers = geometry.level_centers;
        let local_centers = geometry.local_centers;
        let previews = geometry.preview_bounds;
        let choice_centers = geometry.choice_centers;
        assert_eq!(position_centers.len(), 2);
        assert_eq!(level_centers.len(), 2);
        assert_eq!(local_centers.len(), 12);
        assert_eq!(geometry.integer_centers.len(), 2);
        assert_eq!(choice_centers.len(), 4);
        assert!(previews[0].width >= 600.);
        assert!(previews[1].width >= 600.);

        recorder.0.borrow_mut().clear();
        let warp_before: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        let warp_before = warp_before["set"].get("osc1.warp.mode").cloned();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: choice_centers[1].x.round() as i32,
            y: choice_centers[1].y.round() as i32,
            button: 1,
            state: 0,
        });
        let warp_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_ne!(
            warp_before,
            warp_after["set"].get("osc1.warp.mode").cloned(),
            "native warp-mode choice input must cycle the canonical structural choice"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "oscillator choice input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: choice_centers[0].x.round() as i32,
            y: choice_centers[0].y.round() as i32,
            button: 1,
            state: 0,
        });
        let table_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            table_after["set"]["osc1.table"].as_str(),
            Some("Felt Tooth"),
            "table choice input must cycle the canonical oscillator recipe"
        );
        assert!(view.test_paint_has_text("Wavetable · Felt Tooth"));
        assert!(
            view.last_paint_commands()
                .iter()
                .filter(|command| {
                    matches!(
                        command,
                        crate::native_view::PaintCommand::Line {
                            color: 0x0075_c7aa,
                            width: 1,
                            ..
                        }
                    )
                })
                .count()
                >= 400,
            "changing table must rebuild the cached canonical analysis frame bank"
        );
        recorder.0.borrow_mut().clear();

        recorder.0.borrow_mut().clear();
        let detune_before: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        let detune_before = detune_before["set"].get("osc1.detune").cloned();
        let detune = local_centers[1];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: detune.x.round() as i32,
            y: detune.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: detune.x.round() as i32,
            y: detune.y.round() as i32 - 24,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: detune.x.round() as i32,
            y: detune.y.round() as i32 - 24,
            button: 1,
            state: 0,
        });
        let detune_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_ne!(
            detune_before,
            detune_after["set"].get("osc1.detune").cloned(),
            "native detune rotary input must edit the structural canonical lane"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "oscillator tuning rotary input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        assert_eq!(view.begin_scalar("osc1.detune"), kResultOk);
        assert_eq!(view.type_scalar("25 cents"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let typed: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert!(
            (typed["set"]["osc1.detune"].as_f64().unwrap() - 0.25).abs() < 1e-12,
            "exact detune entry must use canonical physical-unit parsing and write normalized wire state"
        );
        assert_eq!(view.begin_scalar("osc1.detune"), kResultOk);
        assert_eq!(view.reset_scalar(), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        let reset: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert!(
            (reset["set"]["osc1.detune"].as_f64().unwrap() - 0.1).abs() < 1e-12,
            "canonical detune reset must restore 10 cents without disturbing independent oscillator state"
        );

        recorder.0.borrow_mut().clear();
        let unison_bounds = geometry.integer_bounds[0];
        let unison_center = unison_bounds.center();
        let click = |x: f32, y: f32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: x.round() as i32,
                y: y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        click(unison_center.x, unison_center.y);
        let center_unison: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            center_unison["set"]["osc1.unison"].as_u64().unwrap_or(1),
            1,
            "a center click on the integer stepper must focus without editing"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "a no-edit integer-stepper center click must not publish a structural replacement"
        );
        click(unison_center.x, unison_bounds.y + 21.);
        let stepped_unison: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            stepped_unison["set"]["osc1.unison"].as_u64(),
            Some(2),
            "the upper integer-stepper zone must step unison by exactly one voice"
        );
        click(unison_center.x, unison_center.y);
        click(unison_center.x, unison_center.y);
        let reset_unison: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            reset_unison["set"]["osc1.unison"].as_u64(),
            Some(1),
            "a rapid double-click in the integer-stepper center zone must reset canonically"
        );
        let events = recorder.0.borrow();
        assert!(
            !events.is_empty() && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "integer unison input must use structural dirty restarts only: {:?}",
            events
        );
        drop(events);

        recorder.0.borrow_mut().clear();
        let osc1_pos_before = edit.getParamNormalized(ID_OSC1_POS);
        let osc2_pos_before = edit.getParamNormalized(ID_OSC2_POS);
        let start = previews[0].center();
        let end_x = start.x + previews[0].width * 0.25;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: end_x.round() as i32,
            y: start.y.round() as i32,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: end_x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        let osc1_pos_after = edit.getParamNormalized(ID_OSC1_POS);
        assert!(osc1_pos_after > osc1_pos_before);
        assert_eq!(
            edit.getParamNormalized(ID_OSC2_POS),
            osc2_pos_before,
            "oscillator preview drags must remain independent per oscillator"
        );
        assert!(
            (edit.getParamNormalized(ID_OSC1_POS) - osc1_pos_after).abs() < 1e-12,
            "direct oscillator position input must publish through the host-backed parameter bank"
        );
        let events = recorder.0.borrow();
        assert_eq!(
            events
                .iter()
                .filter(|(kind, id, _)| *kind == 0 && *id == ID_OSC1_POS)
                .count(),
            1,
            "direct oscillator position input must open host automation: {events:?}"
        );
        assert!(
            events
                .iter()
                .any(|(kind, id, _)| *kind == 1 && *id == ID_OSC1_POS),
            "direct oscillator position input must perform host automation: {events:?}"
        );
        assert_eq!(
            events
                .iter()
                .filter(|(kind, id, _)| *kind == 2 && *id == ID_OSC1_POS)
                .count(),
            1,
            "direct oscillator position input must close host automation: {events:?}"
        );
        assert!(
            events.iter().all(|(_, id, _)| *id == ID_OSC1_POS),
            "direct oscillator position input must not create structural or unrelated host events: {events:?}"
        );
        drop(events);

        let center_osc1_before = edit.getParamNormalized(ID_OSC1_POS);
        let center_osc2_before = edit.getParamNormalized(ID_OSC2_POS);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            edit.getParamNormalized(ID_OSC1_POS),
            center_osc1_before,
            "a center click without travel must not edit oscillator position"
        );
        assert_eq!(edit.getParamNormalized(ID_OSC2_POS), center_osc2_before);

        recorder.0.borrow_mut().clear();
        let cancel_host_before = edit.getParamNormalized(ID_OSC1_POS);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: start.x.round() as i32,
            y: start.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: (start.x - previews[0].width * 0.2).round() as i32,
            y: start.y.round() as i32,
            state: 0,
        });
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk,
            "Escape must cancel the active oscillator preview drag"
        );
        assert!(
            (edit.getParamNormalized(ID_OSC1_POS) - cancel_host_before).abs() < 1e-12,
            "cancelled oscillator preview drags must restore the host-backed opening representation"
        );

        let mut narrow = ViewRect {
            left: 0,
            top: 0,
            right: 500,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut narrow), kResultOk);
        let narrow_geometry = view.test_oscillator_geometry();
        let selectors = narrow_geometry.selector_centers;
        assert_eq!(
            selectors.len(),
            2,
            "single-column narrow oscillator layout must expose the O1/O2 selector"
        );
        assert!(narrow_geometry.preview_bounds[0].width >= 280.);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: selectors[1].x.round() as i32,
            y: selectors[1].y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("OSC 2 / SOURCE"));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_oscillator_stack_display_tracks_shared_geometry_zero_detune_and_resize() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let page_button = view.test_oscillator_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("OSC 1 / SOURCE"));
        assert!(view.test_paint_has_text("1 lane"));
        assert!(view.test_paint_has_text("vertical ±100 ct · horizontal stereo spread"));

        let lane_points = |x_max: f32| {
            view.last_paint_commands()
                .iter()
                .filter_map(|command| match command {
                    crate::native_view::PaintCommand::FillArc {
                        x,
                        y,
                        width,
                        height,
                        color,
                        ..
                    } if *width <= 12
                        && *height <= 12
                        && (*color == 0x0075_c7aa || *color == 0x00b7_95ff) =>
                    {
                        Some((
                            *x as f32 + *width as f32 * 0.5,
                            *y as f32 + *height as f32 * 0.5,
                        ))
                    }
                    _ => None,
                })
                .filter(|(x, _)| *x < x_max)
                .collect::<Vec<_>>()
        };
        let expanded_osc1 = lane_points(640.);
        assert_eq!(
            expanded_osc1.len(),
            1,
            "the default expanded oscillator stack must paint one centered lane: {expanded_osc1:?}"
        );

        for (key, text) in [
            ("osc1.unison", "16"),
            ("osc1.detune", "25 cents"),
            ("osc1.curve", "2 r"),
        ] {
            assert_eq!(view.begin_scalar(key), kResultOk);
            assert_eq!(view.type_scalar(text), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
        }
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        assert!(view.test_paint_has_text("16 lanes"));
        let sixteen = lane_points(640.);
        assert_eq!(
            sixteen.len(),
            16,
            "expanded OSC1 must paint one shared stack point per unison lane: {sixteen:?}"
        );
        assert!(
            sixteen.windows(2).all(|pair| pair[1].0 > pair[0].0),
            "spread must retain distinct left-to-right lane positions: {sixteen:?}"
        );
        assert!(
            sixteen.first().unwrap().1 > sixteen.last().unwrap().1,
            "positive tuning must move upward while negative tuning moves downward: {sixteen:?}"
        );
        assert!(
            sixteen.first().unwrap().0 < sixteen[7].0 && sixteen[7].0 < sixteen.last().unwrap().0,
            "lane 8 must sit between the outer stereo positions: {sixteen:?}"
        );

        assert_eq!(view.begin_scalar("osc1.detune"), kResultOk);
        assert_eq!(view.type_scalar("0 cents"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        let zero_detune = lane_points(640.);
        assert_eq!(zero_detune.len(), 16);
        assert!(
            zero_detune.windows(2).all(|pair| pair[1].0 > pair[0].0),
            "zero detune must not collapse the horizontal spread positions: {zero_detune:?}"
        );
        assert!(
            zero_detune
                .windows(2)
                .all(|pair| (pair[1].1 - pair[0].1).abs() <= 2.),
            "zero detune must vertically center every lane: {zero_detune:?}"
        );

        recorder.0.borrow_mut().clear();
        let patch_before_stack_click = plugin.control.lock().unwrap().patch_json.clone();
        let lane_click = zero_detune[7];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: lane_click.0.round() as i32,
            y: lane_click.1.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: lane_click.0.round() as i32,
            y: lane_click.1.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            patch_before_stack_click,
            "stack lane points are explanatory presentation, not patch-editing hit targets"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "stack lane clicks must not emit host automation or structural restart events"
        );

        let patch_before_resize = plugin.control.lock().unwrap().patch_json.clone();
        let mut narrow = ViewRect {
            left: 0,
            top: 0,
            right: 500,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut narrow), kResultOk);
        assert!(view.test_paint_has_text("16 lanes"));
        assert!(view.test_paint_has_text("vertical ±100 ct · horizontal stereo spread"));
        let compact = lane_points(f32::INFINITY);
        assert_eq!(
            compact.len(),
            16,
            "the compact resized editor must keep the full shared stack visible: {compact:?}"
        );
        assert!(
            compact.windows(2).all(|pair| pair[1].0 > pair[0].0),
            "compact resize must preserve stereo spread positions: {compact:?}"
        );
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            patch_before_resize,
            "editor resize must repaint presentation geometry without mutating the canonical patch"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_lfo_sections_bind_conditional_choices_scalars_and_independent_instances() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let page_button = view.test_lfo_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));
        assert!(view.test_paint_has_text("transport · On"));
        assert_eq!(view.test_focused_control(), 41);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 42);
        for _ in 0..4 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(
            view.test_focused_control(),
            47,
            "default Tab order must skip inactive free-rate, width and step-count lanes"
        );

        let geometry = view.test_lfo_geometry();
        assert_eq!(geometry.choice_centers.len(), 5);
        assert_eq!(geometry.scalar_centers.len(), 6);
        assert!(geometry.integer_center.is_some());
        assert_eq!(geometry.selector_centers.len(), 4);
        let waveform_lines = view
            .last_paint_commands()
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::Line {
                        color: 0x0075_c7aa,
                        width: 1,
                        ..
                    }
                )
            })
            .count();
        assert!(
            waveform_lines >= 100,
            "the canonical LFO waveform preview must paint as a dense polyline, got {waveform_lines}"
        );

        let patch_value = |key: &str| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["set"]
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        let click = |point: rizz_vm::forge::control::LogicalPoint, modifiers: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: modifiers,
            });
        };

        recorder.0.borrow_mut().clear();
        assert_eq!(patch_value("lfo1.sync"), serde_json::json!("1/8T"));
        click(geometry.choice_centers[1], 0);
        assert_eq!(
            patch_value("lfo1.sync"),
            serde_json::json!("1/16"),
            "division choice input must use the next exact supplied wire value"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "LFO choice input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);
        click(geometry.choice_centers[1], 1);
        assert_eq!(patch_value("lfo1.sync"), serde_json::json!("1/8T"));

        assert_eq!(view.begin_scalar("lfo1.sync"), kResultOk);
        assert_eq!(view.type_scalar("free"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(patch_value("lfo1.sync"), serde_json::json!("free"));
        view.test_process_visual_timer();
        let free_geometry = view.test_lfo_geometry();
        click(free_geometry.selector_centers[0], 0);
        for _ in 0..5 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(
            view.test_focused_control(),
            46,
            "free sync must make the free-rate lane active in canonical focus order"
        );

        recorder.0.borrow_mut().clear();
        click(free_geometry.choice_centers[3], 0);
        assert_eq!(
            patch_value("lfo1.global"),
            serde_json::json!(false),
            "the boolean Global lane must toggle to its exact supplied wire value"
        );
        click(free_geometry.choice_centers[2], 0);
        assert_eq!(patch_value("lfo1.origin"), serde_json::json!("note"));
        click(free_geometry.choice_centers[2], 0);
        assert_eq!(
            patch_value("lfo1.origin"),
            serde_json::json!("free"),
            "free sync must make the exact free-origin wire value available"
        );
        let division_before = patch_value("lfo1.sync");
        let events_before = recorder.0.borrow().len();
        let _ = events_before;
        click(free_geometry.choice_centers[1], 0);
        assert_eq!(
            patch_value("lfo1.sync"),
            division_before,
            "musical divisions must remain blocked while free origin is selected"
        );

        recorder.0.borrow_mut().clear();
        let rate_before = patch_value("lfo1.rate");
        let rate = free_geometry.scalar_centers[0];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: rate.x.round() as i32,
            y: rate.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: rate.x.round() as i32,
            y: rate.y.round() as i32 - 24,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: rate.x.round() as i32,
            y: rate.y.round() as i32 - 24,
            button: 1,
            state: 0,
        });
        assert_ne!(
            rate_before,
            patch_value("lfo1.rate"),
            "active free-rate input must edit through the canonical scalar transaction"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "LFO scalar input must emit only its dirty restart, never host automation: {:?}",
            events
        );
        drop(events);

        recorder.0.borrow_mut().clear();
        let opening_phase_patch = plugin.control.lock().unwrap().patch_json.clone();
        let phase = free_geometry.scalar_centers[2];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: phase.x.round() as i32,
            y: phase.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: phase.x.round() as i32,
            y: phase.y.round() as i32 - 18,
            state: 1,
        });
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk,
            "Escape must cancel the active LFO scalar drag"
        );
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            opening_phase_patch,
            "cancelled LFO scalar input must restore the exact opening patch representation"
        );
        assert!(
            recorder.0.borrow().is_empty(),
            "cancelled LFO scalar input must not publish partial structural state"
        );

        recorder.0.borrow_mut().clear();
        let width_before = patch_value("lfo1.width");
        let opening_patch = plugin.control.lock().unwrap().patch_json.clone();
        let width = free_geometry.scalar_centers[5];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: width.x.round() as i32,
            y: width.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: width.x.round() as i32,
            y: width.y.round() as i32 - 24,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: width.x.round() as i32,
            y: width.y.round() as i32 - 24,
            button: 1,
            state: 0,
        });
        assert_eq!(patch_value("lfo1.width"), width_before);
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            opening_patch,
            "inactive width input must be visibly present but disabled for the sine shape"
        );
        assert!(recorder.0.borrow().is_empty());

        let inactive_patch_before = plugin.control.lock().unwrap().patch_json.clone();
        let inactive_focus_before = view.test_focused_control();
        recorder.0.borrow_mut().clear();
        click(free_geometry.integer_center.unwrap(), 0);
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            inactive_patch_before,
            "clicking inactive step count must not mutate the patch"
        );
        assert_eq!(
            view.test_focused_control(),
            inactive_focus_before,
            "inactive step count must not take keyboard focus"
        );
        assert!(recorder.0.borrow().is_empty());

        for _ in 0..5 {
            click(free_geometry.choice_centers[0], 0);
        }
        assert_eq!(patch_value("lfo1.shape"), serde_json::json!("pulse"));
        view.test_process_visual_timer();
        let pulse_geometry = view.test_lfo_geometry();
        recorder.0.borrow_mut().clear();
        let width = pulse_geometry.scalar_centers[5];
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: width.x.round() as i32,
            y: width.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: width.x.round() as i32,
            y: width.y.round() as i32 - 20,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: width.x.round() as i32,
            y: width.y.round() as i32 - 20,
            button: 1,
            state: 0,
        });
        assert_ne!(
            width_before,
            patch_value("lfo1.width"),
            "pulse shape must activate width through the same canonical scalar lane"
        );

        for _ in 0..3 {
            click(pulse_geometry.choice_centers[0], 0);
        }
        assert_eq!(patch_value("lfo1.shape"), serde_json::json!("steps"));
        view.test_process_visual_timer();
        let steps_geometry = view.test_lfo_geometry();
        let count_bounds = steps_geometry.integer_bounds;
        assert!(count_bounds.width > 0.);
        recorder.0.borrow_mut().clear();
        click(
            rizz_vm::forge::control::LogicalPoint::new(
                count_bounds.center().x,
                count_bounds.y + 21.,
            ),
            0,
        );
        assert_eq!(
            patch_value("lfo1.count"),
            serde_json::json!(3),
            "the step-count integer lane must step by exactly one when steps shape is active"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "step-count input must emit only structural restarts: {:?}",
            events
        );
        drop(events);
        recorder.0.borrow_mut().clear();
        let count_center = rizz_vm::forge::control::LogicalPoint::new(
            count_bounds.center().x,
            count_bounds.y + 53.,
        );
        click(count_center, 0);
        assert_eq!(
            patch_value("lfo1.count"),
            serde_json::json!(3),
            "one center click must focus rather than edit the step-count lane"
        );
        click(count_center, 0);
        assert_eq!(
            patch_value("lfo1.count"),
            serde_json::json!(2),
            "a rapid center double-click must reset step count canonically"
        );
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "step-count reset must emit exactly one structural restart: {:?}",
            events
        );
        drop(events);

        let lfo1_sync_before = patch_value("lfo1.sync");
        click(steps_geometry.selector_centers[1], 0);
        assert!(view.test_paint_has_text("LFO 2 / RATE + PHASE"));
        assert_ne!(
            patch_value("lfo2.sync"),
            patch_value("lfo1.sync"),
            "switching LFO sections must expose independent per-LFO patch state"
        );
        let lfo2_geometry = view.test_lfo_geometry();
        click(lfo2_geometry.choice_centers[1], 0);
        assert_eq!(patch_value("lfo2.sync"), serde_json::json!("1/4D"));
        assert_eq!(
            patch_value("lfo1.sync"),
            lfo1_sync_before,
            "editing LFO 2 must not rewrite LFO 1 state"
        );

        let mut narrow = ViewRect {
            left: 0,
            top: 0,
            right: 520,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut narrow), kResultOk);
        let narrow_geometry = view.test_lfo_geometry();
        assert_eq!(
            narrow_geometry.selector_centers.len(),
            4,
            "compact modulation layout must retain the LFO1-LFO4 selector"
        );
        assert!(
            view.test_paint_has_text("Modified"),
            "the compact 520 px header must retain factory-modification status after compacting page navigation"
        );
        let paint = view.last_paint_commands();
        let text_x = |needle: &str| {
            paint.iter().find_map(|command| match command {
                crate::native_view::PaintCommand::Text { x, text, .. } if text == needle => {
                    Some(*x)
                }
                _ => None,
            })
        };
        let factory_x = text_x("Modified").expect("factory-modification status text");
        let edit_x = text_x("Local changes").expect("local edit status text");
        let osc_x = text_x("Osc").expect("Osc page button text");
        assert!(
            factory_x + 48 + 4 <= edit_x,
            "factory status must not overlap edit status at 520 px: factory_x={factory_x}, edit_x={edit_x}"
        );
        assert!(
            edit_x + 78 + 8 <= osc_x - 13,
            "edit status must not overlap compact page navigation at 520 px: edit_x={edit_x}, osc_x={osc_x}"
        );
        click(narrow_geometry.selector_centers[0], 0);
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn oscillator_local_edits_restore_per_instance_without_host_ids_and_alter_pcm() {
    {
        let edit_unison = |view: &ComWrapper<editor::EditorView>, text: &str| {
            assert_eq!(view.begin_scalar("osc1.unison"), kResultOk);
            assert_eq!(view.type_scalar(text), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
        };
        let state_unison = |bytes: &[u8]| {
            let state: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let patch: serde_json::Value =
                serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
            patch["set"]["osc1.unison"].clone()
        };
        let rig_a = plugin_rig(1024);
        let rig_b = plugin_rig(1024);
        let view_a = recording_editor(&rig_a.plugin);
        let view_b = recording_editor(&rig_b.plugin);
        edit_unison(&view_a, "2");
        edit_unison(&view_b, "9");
        for (label, recorder) in [("A", &rig_a.recorder), ("B", &rig_b.recorder)] {
            let events = recorder.0.borrow();
            assert!(
                events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
                "instance {label} oscillator edit must emit only its dirty restart, never host automation: {:?}",
                events
            );
        }

        let saved_a = save_state_bytes(&rig_a.component);
        let saved_b = save_state_bytes(&rig_b.component);
        assert_eq!(state_unison(&saved_a), serde_json::json!(2));
        assert_eq!(state_unison(&saved_b), serde_json::json!(9));
        let partitions = [1024, 1024, 1024, 1024];
        let expected_a = process_note_partitioned_bits(&rig_a.processor, &partitions);
        let expected_b = process_note_partitioned_bits(&rig_b.processor, &partitions);
        assert_ne!(
            expected_a, expected_b,
            "distinct oscillator unison lanes must alter the shared-runtime audio"
        );
        rig_a.shutdown();
        rig_b.shutdown();

        let restored_b = instance();
        let restored_a = instance();
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        let processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &processor_a, 1024);
        prepare(&restored_b, &processor_b, 1024);
        assert_eq!(
            process_note_partitioned_bits(&processor_a, &partitions),
            expected_a,
            "reversed restore of instance A must reproduce its pre-save oscillator PCM"
        );
        assert_eq!(
            process_note_partitioned_bits(&processor_b, &partitions),
            expected_b,
            "reversed restore of instance B must reproduce its pre-save oscillator PCM"
        );
        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
    }
}

#[test]
fn editor_lfo_structural_rate_pattern_does_not_approximate_waveform_phase() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        assert!(plugin.select_factory_preset("Crosswalk"));
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let page_button = view.test_lfo_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));
        let waveform_lines = view
            .last_paint_commands()
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    crate::native_view::PaintCommand::Line {
                        color: 0x0075_c7aa,
                        width: 1,
                        ..
                    }
                )
            })
            .count();
        assert!(
            (1..40).contains(&waveform_lines),
            "structural rate patterns must paint coarse truthful segments, not a dense approximated waveform: {waveform_lines}"
        );
        assert!(!view.test_paint_has_text("Modulation preview unavailable"));

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn lfo_local_edits_restore_per_instance_without_host_ids_and_alter_pcm() {
    {
        let edit_shape = |view: &ComWrapper<editor::EditorView>, text: &str| {
            assert_eq!(view.begin_scalar("lfo1.shape"), kResultOk);
            assert_eq!(view.type_scalar(text), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
        };
        let state_shape = |bytes: &[u8]| {
            let state: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let patch: serde_json::Value =
                serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
            patch["set"]["lfo1.shape"].clone()
        };
        let rig_a = plugin_rig(1024);
        let rig_b = plugin_rig(1024);
        let view_a = recording_editor(&rig_a.plugin);
        let view_b = recording_editor(&rig_b.plugin);
        edit_shape(&view_a, "saw-up");
        edit_shape(&view_b, "steps");
        for (label, recorder) in [("A", &rig_a.recorder), ("B", &rig_b.recorder)] {
            let events = recorder.0.borrow();
            assert!(
                events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
                "instance {label} LFO edit must emit only its dirty restart, never host automation: {:?}",
                events
            );
        }

        let saved_a = save_state_bytes(&rig_a.component);
        let saved_b = save_state_bytes(&rig_b.component);
        assert_eq!(state_shape(&saved_a), serde_json::json!("saw-up"));
        assert_eq!(state_shape(&saved_b), serde_json::json!("steps"));
        let partitions = [1024, 1024, 1024, 1024];
        let expected_a = process_note_partitioned_bits(&rig_a.processor, &partitions);
        let expected_b = process_note_partitioned_bits(&rig_b.processor, &partitions);
        assert_ne!(
            expected_a, expected_b,
            "distinct LFO shape lanes must alter the shared-runtime audio"
        );
        rig_a.shutdown();
        rig_b.shutdown();

        let restored_b = instance();
        let restored_a = instance();
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        let processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &processor_a, 1024);
        prepare(&restored_b, &processor_b, 1024);
        assert_eq!(
            process_note_partitioned_bits(&processor_a, &partitions),
            expected_a,
            "reversed restore of instance A must reproduce its pre-save LFO PCM"
        );
        assert_eq!(
            process_note_partitioned_bits(&processor_b, &partitions),
            expected_b,
            "reversed restore of instance B must reproduce its pre-save LFO PCM"
        );
        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
    }
}

#[test]
fn editor_matrix_section_binds_exact_choices_depth_topology_and_row_major_focus() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        assert_eq!(edit.getParameterCount(), PARAM_COUNT as i32);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let page_button = view.test_matrix_geometry().page_button;
        let click = |point: rizz_vm::forge::control::LogicalPoint, modifiers: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: modifiers,
            });
        };
        click(page_button, 0);
        assert!(view.test_paint_has_text("Modulation matrix"));
        assert!(view.test_paint_has_text("1 of 16 modulation routes"));
        assert!(view.test_paint_has_text("effective +0.320"));
        assert!(view.test_paint_has_text("same as preset"));

        let patch_value = |key: &str| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["set"]
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        let route_row = |slot: u64| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["route"].as_array().and_then(|routes| {
                routes
                    .iter()
                    .find(|row| row["slot"].as_u64() == Some(slot))
                    .cloned()
            })
        };
        let route_count = || {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["route"].as_array().map_or(0, Vec::len)
        };

        let geometry = view.test_matrix_geometry();
        let depth_baseline = view
            .last_paint_commands()
            .iter()
            .find_map(|command| match command {
                native_view::PaintCommand::Text { y, text, .. } if text == "Depth" => Some(*y),
                _ => None,
            })
            .expect("matrix depth caption paint");
        let viewport_top = geometry.viewport_bounds.y.round() as i32;
        assert!(
            depth_baseline - viewport_top >= 9,
            "the first expanded matrix depth caption must use its canonical top edge instead of clipping above the viewport"
        );
        assert_eq!(geometry.choice_centers.len(), 3);
        assert_eq!(geometry.scalar_centers.len(), 1);
        assert_eq!(geometry.remove_centers.len(), 1);
        assert!(geometry.add_center.is_some());
        assert!(geometry.section_selector_centers.is_empty());
        for center in geometry
            .choice_centers
            .iter()
            .chain(geometry.scalar_centers.iter())
            .chain(geometry.remove_centers.iter())
        {
            assert!(
                geometry.viewport_bounds.contains(*center),
                "matrix hit target must remain inside the scrolling viewport: {center:?}"
            );
        }
        let initial = route_row(1).unwrap();
        assert_eq!(initial["source"], serde_json::json!("lfo1"));
        assert_eq!(initial["dest"], serde_json::json!("filter1.cutoff"));
        assert!(initial.get("via").is_none());

        recorder.0.borrow_mut().clear();
        click(geometry.choice_centers[1], 0);
        assert_eq!(
            route_row(1).unwrap()["via"],
            serde_json::json!("lfo1"),
            "via activation must use the next exact supplied canonical wire value"
        );
        click(geometry.choice_centers[1], 1);
        assert!(
            route_row(1).unwrap().get("via").is_none(),
            "via none must omit the optional route field rather than serializing a string"
        );
        click(geometry.choice_centers[0], 0);
        assert_eq!(route_row(1).unwrap()["source"], serde_json::json!("lfo2"));
        assert_eq!(
            view.test_factory_status(),
            Some((
                "Wobble 1/8T".into(),
                "Modified".into(),
                "Local changes".into()
            )),
            "matrix structural edits must use the same local-modification session state as other lanes"
        );
        let events = recorder.0.borrow();
        assert!(
            !events.is_empty() && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "matrix structural input must emit only dirty restarts, never host automation: {:?}",
            events
        );
        drop(events);

        assert_eq!(patch_value("matrix.1.depth"), serde_json::Value::Null);
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.60"), kResultOk);
        assert_eq!(view.cancel_scalar(), kResultOk);
        assert_eq!(
            patch_value("matrix.1.depth"),
            serde_json::Value::Null,
            "cancelling an unedited route depth must restore the implicit representation without a wire override"
        );
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("-0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.375));
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        assert!(view.test_paint_has_text("effective -0.250"));
        assert!(view.test_paint_has_text("preset +0.320"));
        assert!(!view.test_paint_has_text("same as preset"));
        let detail_click = view
            .last_paint_commands()
            .iter()
            .find_map(|command| match command {
                native_view::PaintCommand::Text { x, y, text, .. }
                    if text == "effective -0.250" =>
                {
                    Some(rizz_vm::forge::control::LogicalPoint::new(
                        *x as f32 + 1.,
                        *y as f32,
                    ))
                }
                _ => None,
            })
            .expect("matrix depth detail text paint");
        let focus_before = view.test_focused_control();
        click(detail_click, 0);
        assert_eq!(
            view.test_focused_control(),
            focus_before,
            "depth detail explanatory chrome must not be a hit target or focus stop"
        );
        assert!(!view.test_pointer_capture_active());
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.375));
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.60"), kResultOk);
        assert_eq!(view.cancel_scalar(), kResultOk);
        assert_eq!(
            patch_value("matrix.1.depth"),
            serde_json::json!(0.375),
            "matrix depth cancellation must restore the exact opening host representation"
        );

        click(geometry.choice_centers[0], 0);
        assert_eq!(view.test_focused_control(), 90);
        for expected in [91, 92, 93, 94, 170] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
            assert_eq!(
                view.test_focused_control(),
                expected,
                "matrix focus must remain row-major source/via/destination/depth/remove then Add"
            );
        }
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            90,
            "matrix keyboard focus must wrap inside the matrix section"
        );

        let geometry = view.test_matrix_geometry();
        click(geometry.add_center.unwrap(), 0);
        assert_eq!(route_count(), 2);
        let added = route_row(2).unwrap();
        assert_eq!(added["source"], serde_json::json!("lfo1"));
        assert_eq!(added["dest"], serde_json::json!("filter1.cutoff"));
        assert_eq!(added["depth"], serde_json::json!(0.));
        assert_eq!(view.begin_scalar("matrix.2.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(patch_value("matrix.2.depth"), serde_json::json!(0.625));

        let geometry = view.test_matrix_geometry();
        assert_eq!(geometry.remove_centers.len(), 2);
        click(geometry.remove_centers[1], 0);
        assert_eq!(route_count(), 1);
        assert!(route_row(2).is_none());
        assert_eq!(
            patch_value("matrix.2.depth"),
            serde_json::Value::Null,
            "removal must clear only the removed slot's depth override"
        );
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.375));
        assert_eq!(
            view.test_focused_control(),
            93,
            "removing a focused row must move focus to a safe control on the neighboring row"
        );

        recorder.0.borrow_mut().clear();
        let geometry = view.test_matrix_geometry();
        click(geometry.add_center.unwrap(), 0);
        assert_eq!(route_count(), 2);
        let events = recorder.0.borrow();
        assert!(
            events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
            "matrix topology input must emit one dirty restart and no host parameter events: {:?}",
            events
        );
        drop(events);
        assert_eq!(view.test_focused_control(), 170);
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            99,
            "Shift+Tab from Add must focus the second row's Remove route button"
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ENTER as int16, 0),
            kResultOk
        );
        assert_eq!(
            route_count(),
            1,
            "keyboard activation must remove the focused matrix route"
        );
        assert!(route_row(2).is_none());
        assert_eq!(
            view.test_focused_control(),
            93,
            "keyboard removal must not leave focus on an invisible row or on another destructive button"
        );
    }
}

#[test]
fn editor_perform_section_separates_macros_shortcuts_gestures_scroll_and_recall() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);

        let patch_value = |key: &str| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["set"]
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        let click = |point: rizz_vm::forge::control::LogicalPoint, modifiers: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: modifiers,
            });
        };
        let replace_exact_text = |text: &str| {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
                kResultOk
            );
            for _ in 0..32 {
                assert_eq!(
                    view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
                    kResultOk
                );
            }
            for character in text.chars() {
                assert_eq!(
                    view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                    kResultOk
                );
            }
        };

        click(view.test_perform_geometry().page_button, 0);
        assert!(view.test_paint_has_text("PERFORM / MACROS + FACTORY SHORTCUTS"));
        assert!(view.test_paint_has_text("Macro 1"));
        assert!(view.test_paint_has_text("Wobble Rate"));
        assert!(view.test_paint_has_text("Wobble Depth"));
        assert!(view.test_paint_has_text("Unmapped"));
        let geometry = view.test_perform_geometry();
        assert_eq!(geometry.macro_hit_centers.len(), 8);
        assert!(geometry.macro_hit_centers.iter().all(Option::is_some));
        assert_eq!(geometry.performance_row_centers.len(), 4);
        assert_eq!(geometry.performance_slider_centers.len(), 4);
        assert_eq!(geometry.performance_exact_centers.len(), 4);
        assert_eq!(view.test_focused_control(), editor::macro_control_index(0));
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), editor::macro_control_index(1));
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16,
            ),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), editor::macro_control_index(0));
        for _ in 0..8 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(
            view.test_focused_control(),
            editor::performance_control_index(0),
            "macro lanes must precede factory shortcut lanes in the canonical focus order"
        );

        recorder.0.borrow_mut().clear();
        click(geometry.macro_readout_centers[0].unwrap(), 4);
        assert_eq!(
            view.test_exact_entry_state().map(|(control, _, _)| control),
            Some(editor::macro_control_index(0))
        );
        replace_exact_text("0.625");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(patch_value("macro1"), serde_json::json!(0.625));
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .all(|(kind, id, _)| *kind == 3 && *id == 0),
            "macro exact entry must emit only patch-dirty restart notification, never host automation"
        );

        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Source,
                &serde_json::json!("macro1"),
            ),
            kResultOk
        );
        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Destination,
                &serde_json::json!("filter1.cutoff"),
            ),
            kResultOk
        );
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        assert!(view.test_paint_has_text("1 direct route"));

        let geometry = view.test_perform_geometry();
        let depth_before = patch_value("matrix.1.depth");
        let macro_before = patch_value("macro1");
        let depth_slider = geometry.performance_slider_centers[1];
        recorder.0.borrow_mut().clear();
        click(depth_slider, 0);
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: depth_slider.x.round() as i32 + 40,
            y: depth_slider.y.round() as i32,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: depth_slider.x.round() as i32 + 40,
            y: depth_slider.y.round() as i32,
            button: 1,
            state: 0,
        });
        let depth_after = patch_value("matrix.1.depth");
        assert_ne!(
            depth_before, depth_after,
            "dragging the Wobble Depth shortcut must edit its canonical matrix depth destination"
        );
        assert_eq!(
            patch_value("macro1"),
            macro_before,
            "factory shortcut edits must not write patch-owned macro source values"
        );
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .all(|(kind, id, _)| *kind == 3 && *id == 0),
            "factory shortcut gestures must not create host automation IDs/events"
        );

        let geometry = view.test_perform_geometry();
        let committed_depth = patch_value("matrix.1.depth");
        click(geometry.performance_slider_centers[1], 0);
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: geometry.performance_slider_centers[1].x.round() as i32 - 48,
            y: geometry.performance_slider_centers[1].y.round() as i32,
            state: 1,
        });
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_ESCAPE as int16, 0),
            kResultOk
        );
        assert_eq!(
            patch_value("matrix.1.depth"),
            committed_depth,
            "Escape during a factory-shortcut drag must cancel the local transaction exactly"
        );
        assert!(!view.test_pointer_capture_active());

        let geometry = view.test_perform_geometry();
        let osc_index = param_index(ID_OSC1_POS).unwrap();
        let osc_before = plugin.value(osc_index);
        let vowel_slider = geometry.performance_slider_centers[3];
        recorder.0.borrow_mut().clear();
        click(vowel_slider, 0);
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x: vowel_slider.x.round() as i32 + 40,
            y: vowel_slider.y.round() as i32,
            state: 1,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: vowel_slider.x.round() as i32 + 40,
            y: vowel_slider.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_ne!(
            plugin.value(osc_index),
            osc_before,
            "Vowel/Table targets existing host-backed osc1.pos and must remain continuous"
        );
        let vowel_events = recorder.0.borrow().clone();
        assert!(
            vowel_events
                .iter()
                .any(|(kind, id, _)| *kind == 1 && *id == ID_OSC1_POS),
            "Vowel/Table must reuse the existing osc1.pos host automation ID: {:?}",
            vowel_events
        );
        assert!(
            vowel_events
                .iter()
                .all(|(_, id, _)| *id == 0 || *id == ID_OSC1_POS),
            "Vowel/Table must not create any new host parameter ID: {:?}",
            vowel_events
        );
        assert!(
            vowel_events.iter().all(|(kind, _, _)| *kind != 3),
            "host-backed performance targets must not use structural patch replacement: {:?}",
            vowel_events
        );
        drop(vowel_events);

        let geometry = view.test_perform_geometry();
        click(geometry.performance_exact_centers[0], 4);
        assert_eq!(
            view.test_exact_entry_state().map(|(control, _, _)| control),
            Some(editor::performance_control_index(0))
        );
        replace_exact_text("1/16");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(patch_value("lfo1.sync"), serde_json::json!("1/16"));

        let saved_macro = patch_value("macro1");
        let saved_depth = patch_value("matrix.1.depth");
        let saved_rate = patch_value("lfo1.sync");
        let saved_osc = plugin.value(osc_index);
        let saved = save_state_bytes(&component);
        assert_eq!(view.begin_scalar("macro1"), kResultOk);
        assert_eq!(view.type_scalar("0"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_ne!(patch_value("macro1"), saved_macro);
        assert_eq!(restore_state_bytes(&component, &saved), kResultOk);
        assert_eq!(patch_value("macro1"), saved_macro);
        assert_eq!(patch_value("matrix.1.depth"), saved_depth);
        assert_eq!(patch_value("lfo1.sync"), saved_rate);
        assert_eq!(plugin.value(osc_index), saved_osc);

        let mut short = ViewRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 300,
        };
        assert_eq!(view_ptr.onSize(&mut short), kResultOk);
        let geometry = view.test_perform_geometry();
        assert!(
            geometry.content_height > geometry.viewport_bounds.height,
            "short hosts must require perform-page scrolling"
        );
        assert_eq!(geometry.scroll, 0.);
        view.handle_native_event(native_view::NativeInputEvent::Wheel {
            x: geometry.viewport_bounds.center().x.round() as i32,
            y: geometry.viewport_bounds.center().y.round() as i32,
            delta: -1.,
            state: 0,
        });
        assert!(
            view.test_perform_geometry().scroll > 0.,
            "wheel input inside the clipped perform viewport must scroll macro/shortcut content"
        );
        view.handle_native_event(native_view::NativeInputEvent::Wheel {
            x: geometry.viewport_bounds.center().x.round() as i32,
            y: geometry.viewport_bounds.center().y.round() as i32,
            delta: 1.,
            state: 0,
        });
        assert_eq!(view.test_perform_geometry().scroll, 0.);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert!(
            view.test_perform_geometry().scroll > 0.,
            "cyclic keyboard focus must scroll the focused factory shortcut lane into view"
        );

        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_voice_section_binds_canonical_choices_integer_glide_focus_and_recall() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);

        let patch_value = |key: &str| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["set"]
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        let route_row = |slot: u64| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["route"].as_array().and_then(|routes| {
                routes
                    .iter()
                    .find(|row| row["slot"].as_u64() == Some(slot))
                    .cloned()
            })
        };
        let polyphony_value = || match patch_value("polyphony") {
            serde_json::Value::Null => serde_json::json!(32),
            value => value,
        };
        let click = |point: rizz_vm::forge::control::LogicalPoint, modifiers: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: modifiers,
            });
        };

        assert_eq!(view.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view.type_scalar("0.70"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert!((plugin.value(2) - 0.70).abs() < 1e-12);

        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Destination,
                &serde_json::json!("glide.time"),
            ),
            kResultOk
        );
        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Source,
                &serde_json::json!("constant"),
            ),
            kResultOk
        );
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.625));
        assert_eq!(
            route_row(1).unwrap()["dest"],
            serde_json::json!("glide.time")
        );

        click(view.test_voice_geometry().page_button, 0);
        assert!(view.test_paint_has_text("Voice / routing"));
        assert!(view.test_paint_has_text("Poly · up to 32 voices"));
        assert!(
            view.test_voice_lane_enabled(4),
            "positive static modulation travel must keep zero-base glide trigger editable"
        );
        let geometry = view.test_voice_geometry();
        assert_eq!(geometry.choice_centers.len(), 4);
        assert_eq!(geometry.scalar_centers.len(), 1);
        assert!(geometry.integer_center.is_some());

        recorder.0.borrow_mut().clear();
        click(geometry.choice_centers[2], 0);
        assert_eq!(patch_value("glide.trigger"), serde_json::json!("legato"));
        assert!(
            (plugin.value(2) - 0.70).abs() < 1e-12,
            "voice structural replacement must preserve unrelated host-backed scalar state"
        );
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.625));

        click(geometry.choice_centers[0], 0);
        assert_eq!(patch_value("mode"), serde_json::json!("mono"));
        assert!(!view.test_voice_lane_enabled(1));
        click(geometry.integer_center.unwrap(), 0);
        assert_eq!(
            polyphony_value(),
            serde_json::json!(32),
            "mono polyphony must remain visible but inert"
        );
        click(geometry.exact_readout_bounds.center(), 4);
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "disabled integer lanes must not open transactional exact entry"
        );
        let _ = view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0);
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "keyboard exact entry must also leave a disabled integer lane inert"
        );
        click(geometry.choice_centers[0], 0);
        click(geometry.choice_centers[0], 0);
        assert_eq!(patch_value("mode"), serde_json::json!("poly"));
        click(geometry.choice_centers[1], 0);
        assert_eq!(patch_value("routing"), serde_json::json!("parallel"));
        click(geometry.choice_centers[3], 0);
        assert_eq!(patch_value("glide.type"), serde_json::json!("rate"));
        let structural_events = recorder.0.borrow();
        assert!(
            !structural_events.is_empty()
                && structural_events
                    .iter()
                    .all(|(kind, id, _)| *kind == 3 && *id == 0),
            "voice structural input must emit only dirty restarts and no host automation: {:?}",
            structural_events
        );
        drop(structural_events);

        click(geometry.choice_centers[0], 0);
        assert_eq!(view.test_focused_control(), 171);
        for expected in [172, 173, 6, 174, 175, 171] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
            assert_eq!(
                view.test_focused_control(),
                expected,
                "voice focus must follow the canonical six-lane order and wrap inside the section"
            );
        }
        click(geometry.choice_centers[0], 0);
        click(geometry.choice_centers[0], 0);
        assert_eq!(patch_value("mode"), serde_json::json!("poly"));

        let geometry = view.test_voice_geometry();
        let integer = geometry.integer_bounds;
        click(
            rizz_vm::forge::control::LogicalPoint::new(
                integer.x + integer.width / 2.,
                integer.y + 24.,
            ),
            0,
        );
        assert_eq!(polyphony_value(), serde_json::json!(32));
        click(
            rizz_vm::forge::control::LogicalPoint::new(
                integer.x + integer.width / 2.,
                integer.bottom() - 8.,
            ),
            0,
        );
        assert_eq!(polyphony_value(), serde_json::json!(31));
        let integer_center = rizz_vm::forge::control::LogicalPoint::new(
            integer.x + integer.width / 2.,
            integer.y + integer.height * 0.5,
        );
        click(integer_center, 0);
        click(integer_center, 0);
        assert_eq!(
            polyphony_value(),
            serde_json::json!(32),
            "rapid center double-click must reset polyphony to the canonical default"
        );
        click(
            rizz_vm::forge::control::LogicalPoint::new(
                integer.x + integer.width / 2.,
                integer.y + 24.,
            ),
            0,
        );
        assert_eq!(polyphony_value(), serde_json::json!(32));

        let replace_exact_text = |text: &str| {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_HOME as int16, 0),
                kResultOk
            );
            for _ in 0..24 {
                assert_eq!(
                    view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_DELETE as int16, 0),
                    kResultOk
                );
            }
            for character in text.chars() {
                assert_eq!(
                    view_ptr.onKeyDown(character as u32 as char16, 0, 0),
                    kResultOk
                );
            }
        };

        let geometry = view.test_voice_geometry();
        click(geometry.exact_readout_bounds.center(), 4);
        assert_eq!(view.test_exact_entry_state().unwrap().0, 172);
        replace_exact_text("bad");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert!(
            view.test_exact_entry_state().unwrap().2.is_some(),
            "invalid integer exact input must remain visibly retryable"
        );
        assert_eq!(polyphony_value(), serde_json::json!(32));
        replace_exact_text("17");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert_eq!(patch_value("polyphony"), serde_json::json!(17));

        click(geometry.exact_readout_bounds.center(), 4);
        replace_exact_text("9");
        click(rizz_vm::forge::control::LogicalPoint::new(1265., 705.), 0);
        assert_eq!(
            view.test_exact_entry_state(),
            None,
            "click-away before confirmation must cancel integer exact entry"
        );
        assert_eq!(patch_value("polyphony"), serde_json::json!(17));

        assert_eq!(view.test_focused_control(), 172);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 173);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 6);
        recorder.0.borrow_mut().clear();
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state().unwrap().0, 6);
        replace_exact_text("250 ms");
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_exact_entry_state(), None);
        assert!((plugin.value(6) - 0.125).abs() < 1e-12);
        let exact_events = recorder.0.borrow();
        assert!(
            exact_events
                .iter()
                .any(|(kind, id, _)| *kind == 1 && *id == ID_GLIDE_TIME),
            "glide exact entry must use the existing host-backed parameter: {:?}",
            exact_events
        );
        assert!(
            exact_events
                .iter()
                .all(|(_, id, _)| *id == 0 || *id == ID_GLIDE_TIME),
            "voice editing must not create or use any new host parameter ID: {:?}",
            exact_events
        );
        drop(exact_events);

        let saved = save_state_bytes(&plugin.to_com_ptr::<IComponent>().unwrap());
        click(view.test_voice_geometry().choice_centers[0], 0);
        assert_eq!(patch_value("mode"), serde_json::json!("mono"));
        assert_eq!(
            restore_state_bytes(&plugin.to_com_ptr::<IComponent>().unwrap(), &saved),
            kResultOk
        );
        assert_eq!(patch_value("mode"), serde_json::json!("poly"));
        assert_eq!(patch_value("routing"), serde_json::json!("parallel"));
        assert_eq!(patch_value("polyphony"), serde_json::json!(17));
        assert_eq!(patch_value("glide.trigger"), serde_json::json!("legato"));
        assert_eq!(patch_value("glide.type"), serde_json::json!("rate"));
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.625));
        assert!((plugin.value(6) - 0.125).abs() < 1e-12);
        assert!((plugin.value(2) - 0.70).abs() < 1e-12);

        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("-0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(patch_value("matrix.1.depth"), serde_json::json!(0.375));
        assert_eq!(
            route_row(1).unwrap()["source"],
            serde_json::json!("constant")
        );
        assert_eq!(view.begin_scalar("glide.time"), kResultOk);
        assert_eq!(view.type_scalar("0"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(plugin.value(6), 0.);
        view.test_process_visual_timer();
        assert!(!view.test_voice_lane_enabled(4));
        click(view.test_voice_geometry().choice_centers[2], 0);
        assert_eq!(
            patch_value("glide.trigger"),
            serde_json::json!("legato"),
            "negative-only glide modulation travel must leave the visible lane inert"
        );
    }
}

#[test]
fn editor_voice_structural_replacement_does_not_transfer_active_notes() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        prepare(&component, &processor, 64);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (before_left, before_right) = process(&processor, events.as_ptr(), 64);
        assert!(
            before_left
                .iter()
                .chain(before_right.iter())
                .any(|sample| sample.abs() > 1e-6),
            "test setup must produce an actively sounding note before replacement"
        );

        let click = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        click(view.test_voice_geometry().page_button);
        click(view.test_voice_geometry().choice_centers[0]);
        let patch: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["set"]["mode"], serde_json::json!("mono"));

        let (after_left, after_right) = process(&processor, null_mut(), 64);
        assert!(
            after_left
                .iter()
                .chain(after_right.iter())
                .all(|sample| *sample == 0.),
            "explicit policy: structural generation replacement does not transfer or continue active voices"
        );
        let _ = processor.setProcessing(0);
        assert_eq!(component.setActive(0), kResultOk);
    }
}

#[test]
fn voice_zeroed_host_glide_survives_matrix_structural_replacements() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let patch_value = |key: &str| {
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            patch["set"]
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        assert_eq!(view.begin_scalar("glide.time"), kResultOk);
        assert_eq!(view.type_scalar("250 ms"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(plugin.value(6), 0.125);
        assert_eq!(view.begin_scalar("glide.time"), kResultOk);
        assert_eq!(view.type_scalar("0"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(plugin.value(6), 0.);
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.25"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(plugin.value(6), 0.);
        assert_eq!(patch_value("glide.time"), serde_json::json!(0.));
        assert_eq!(
            view.test_set_matrix_route_field(
                1,
                rizz_vm::forge::modulation::RouteField::Source,
                &serde_json::json!("constant"),
            ),
            kResultOk
        );
        assert_eq!(plugin.value(6), 0.);
        assert_eq!(patch_value("glide.time"), serde_json::json!(0.));
    }
}

#[test]
fn editor_voice_section_compact_layout_wraps_without_shrinking_targets() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);
        let page_button = view.test_voice_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("Voice / routing"));
        assert!(view.test_paint_has_text("Poly · up to 32 voices · glide off"));
        let geometry = view.test_voice_geometry();
        assert_eq!(geometry.choice_centers.len(), 4);
        assert_eq!(geometry.scalar_centers.len(), 1);
        assert!(geometry.integer_center.is_some());
        assert!(
            geometry.integer_bounds.width >= 60. && geometry.integer_bounds.height >= 94.,
            "compact wrapping must not shrink the integer hit target: {:?}",
            geometry.integer_bounds
        );
        let rows = geometry
            .choice_centers
            .iter()
            .chain(geometry.scalar_centers.iter())
            .chain(geometry.integer_center.iter())
            .map(|point| (point.y / 20.).round() as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            rows.len() > 1,
            "compact voice geometry must wrap instead of overflowing horizontally: {:?}",
            geometry.choice_centers
        );
    }
}

#[test]
fn editor_voice_section_short_host_viewport_scrolls_and_keyboard_focus_reveals_items() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut short = ViewRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 200,
        };
        assert_eq!(view_ptr.onSize(&mut short), kResultOk);
        let page_button = view.test_voice_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        let geometry = view.test_voice_geometry();
        assert!(geometry.viewport_bounds.height > 0.);
        assert!(
            geometry.content_height > geometry.viewport_bounds.height,
            "short test geometry must require host-owned scrolling"
        );
        let (clips, unclips) = view.last_paint_commands().iter().fold(
            (0usize, 0usize),
            |(clips, unclips), command| match command {
                native_view::PaintCommand::PushClip { .. } => (clips + 1, unclips),
                native_view::PaintCommand::PopClip => (clips, unclips + 1),
                _ => (clips, unclips),
            },
        );
        assert_eq!((clips, unclips), (1, 1));

        let clipped_choice = geometry
            .choice_centers
            .iter()
            .copied()
            .find(|point| point.y > geometry.viewport_bounds.bottom())
            .expect("short voice viewport must clip at least one choice lane");
        let patch_before_clipped_click = plugin.control.lock().unwrap().patch_json.clone();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: clipped_choice.x.round() as i32,
            y: clipped_choice.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            plugin.control.lock().unwrap().patch_json,
            patch_before_clipped_click,
            "clipped voice geometry outside the visible viewport must not receive input"
        );

        let wheel_point = geometry.viewport_bounds.center();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: wheel_point.x.round() as i32,
            y: wheel_point.y.round() as i32,
            button: 5,
            state: 0,
        });
        assert!(
            view.test_voice_geometry().scroll > 0.,
            "wheel input inside the voice viewport must scroll logical content"
        );
        for _ in 0..6 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(view.test_focused_control(), 171);
        assert_eq!(
            view.test_voice_geometry().scroll,
            0.,
            "cyclic keyboard focus back to the first voice lane must reveal it at the viewport top"
        );
    }
}

#[test]
fn editor_audition_pointer_is_momentary_and_keyboard_latch_is_non_repeat() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut size = ViewRect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut size), kResultOk);
        let click = |point: rizz_vm::forge::control::LogicalPoint, button: u32| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button,
                state: 0,
            });
        };
        click(view.test_audition_geometry().page_button, 1);
        let hold = view.test_audition_geometry().control_centers[4];

        for expected_key in [61, 62] {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
                kResultOk
            );
            assert_eq!(
                view.test_audition_state().0,
                expected_key,
                "arrow-key auto-repeat must continue adjusting selection"
            );
        }

        for _ in 0..4 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_audition_state().2, 1);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk,
            "host auto-repeat without a key-up must not toggle the non-repeat latch"
        );
        assert_eq!(view.test_audition_state().2, 1);
        let _ = view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RETURN as int16, 0);

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_audition_state().2,
            0,
            "pointer activation must release an existing keyboard latch rather than layering"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 2,
            state: 0,
        });
        assert_eq!(
            view.test_audition_state().2,
            0,
            "non-primary pointer activation must not open a hold"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(view.test_audition_state().2, 1);
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_audition_state().2,
            0,
            "pointer activation is momentary and releases on button release"
        );

        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(view.test_audition_state().2, 1);
        view.handle_native_event(native_view::NativeInputEvent::CaptureLost);
        assert_eq!(
            view.test_audition_state().2,
            0,
            "capture/touch cancellation must release the active hold"
        );
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_audition_state().2,
            0,
            "stale emulated primary input after cancellation must not reopen the hold"
        );
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: hold.x.round() as i32,
            y: hold.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_audition_state().2,
            1,
            "a fresh press after the cancelled primary sequence must work"
        );
        assert!(view.test_audition_release_all());
        let _ = view_ptr.removed();
    }
}

#[test]
fn editor_audition_short_viewport_clips_input_and_scrolls_focus() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut short = ViewRect {
            left: 0,
            top: 0,
            right: 420,
            bottom: 120,
        };
        assert_eq!(view_ptr.onSize(&mut short), kResultOk);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: view.test_audition_geometry().page_button.x.round() as i32,
            y: view.test_audition_geometry().page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        let geometry = view.test_audition_geometry();
        assert_eq!(geometry.control_centers.len(), 6);
        assert_eq!(geometry.control_bounds.len(), 6);
        assert!(
            geometry
                .control_bounds
                .iter()
                .all(|bounds| bounds.width >= 72. && bounds.height >= 36.),
            "compact audition controls must preserve hit-target size: {:?}",
            geometry.control_bounds
        );
        assert!(geometry.viewport_bounds.height > 0.);
        assert!(
            geometry.content_height > geometry.viewport_bounds.height,
            "short audition test geometry must require logical scrolling: {:?}",
            geometry.viewport_bounds
        );
        let rows = geometry
            .control_centers
            .iter()
            .map(|point| (point.y / 20.).round() as i32)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(
            rows.len() > 1,
            "compact audition controls must wrap without shrinking away"
        );
        let (clips, unclips) = view.last_paint_commands().iter().fold(
            (0usize, 0usize),
            |(clips, unclips), command| match command {
                native_view::PaintCommand::PushClip { .. } => (clips + 1, unclips),
                native_view::PaintCommand::PopClip => (clips, unclips + 1),
                _ => (clips, unclips),
            },
        );
        assert_eq!((clips, unclips), (1, 1));

        if let Some(clipped) = geometry
            .control_centers
            .iter()
            .copied()
            .find(|point| point.y > geometry.viewport_bounds.bottom())
        {
            let pending = plugin.audition_router.test_pending_len();
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: clipped.x.round() as i32,
                y: clipped.y.round() as i32,
                button: 1,
                state: 0,
            });
            assert_eq!(
                plugin.audition_router.test_pending_len(),
                pending,
                "clipped audition geometry must not receive input"
            );
        }

        let wheel = geometry.viewport_bounds.center();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: wheel.x.round() as i32,
            y: wheel.y.round() as i32,
            button: 5,
            state: 0,
        });
        assert!(
            view.test_audition_geometry().scroll > 0.,
            "wheel input inside the audition viewport must scroll logical content"
        );
        for _ in 0..6 {
            assert_eq!(
                view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
                kResultOk
            );
        }
        assert_eq!(
            view.test_audition_geometry().scroll,
            0.,
            "cyclic keyboard focus back to the first audition control must reveal it"
        );
        let _ = view_ptr.removed();
    }
}

#[test]
fn editor_matrix_narrow_selector_and_full_matrix_hide_add() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut narrow = ViewRect {
            left: 0,
            top: 0,
            right: 520,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut narrow), kResultOk);
        let click = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        click(view.test_matrix_geometry().page_button);
        let geometry = view.test_matrix_geometry();
        assert_eq!(
            geometry.section_selector_centers.len(),
            2,
            "narrow modulation layout must expose the LFO/Matrix subsection selector"
        );
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));
        assert!(!view.test_paint_has_text("Modulation matrix"));

        click(geometry.section_selector_centers[1]);
        assert!(view.test_paint_has_text("Modulation matrix"));
        assert_eq!(
            view.test_focused_control(),
            90,
            "switching to the narrow matrix subsection must focus a visible matrix control"
        );
        let geometry = view.test_matrix_geometry();
        assert_eq!(geometry.choice_centers.len(), 3);
        assert_eq!(geometry.scalar_centers.len(), 1);
        assert!(geometry.add_center.is_some());

        let saved = save_state_bytes(&component);
        let mut state: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        let mut patch: serde_json::Value =
            serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
        patch["route"] = serde_json::json!(
            (1..=16u64)
                .rev()
                .map(|slot| {
                    serde_json::json!({
                        "slot": slot,
                        "source": "lfo1",
                        "dest": "filter1.cutoff",
                        "depth": 0.
                    })
                })
                .collect::<Vec<_>>()
        );
        state["patch"] = serde_json::Value::String(patch.to_string());
        assert_eq!(
            restore_state_bytes(&component, &serde_json::to_vec(&state).unwrap()),
            kResultOk
        );
        view.test_process_visual_timer();
        assert!(view.test_paint_has_text("16 of 16 modulation routes · matrix full"));
        let geometry = view.test_matrix_geometry();
        assert_eq!(geometry.choice_centers.len(), 48);
        assert_eq!(geometry.scalar_centers.len(), 16);
        assert_eq!(geometry.remove_centers.len(), 16);
        assert!(
            geometry.add_center.is_none(),
            "a full matrix must hide Add rather than shrinking or overflowing hit targets"
        );
        assert_eq!(geometry.scroll, 0.);
        click(geometry.choice_centers[0]);
        assert_eq!(view.test_focused_control(), 90);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_focused_control(),
            91,
            "an unordered saved route array must still present and focus slot 1 first"
        );
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16
            ),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 90);
        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_TAB as int16,
                KeyModifier_::kShiftKey as int16
            ),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 169);
        assert!(
            view.test_matrix_geometry().scroll > 0.,
            "wrapping to the final full-matrix row must auto-scroll the host viewport downward"
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_TAB as int16, 0),
            kResultOk
        );
        assert_eq!(view.test_focused_control(), 90);
        assert_eq!(
            view.test_matrix_geometry().scroll,
            0.,
            "cycling back to the first matrix row must restore the top of the host viewport"
        );
        let wheel_point = geometry.viewport_bounds.center();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: wheel_point.x.round() as i32,
            y: wheel_point.y.round() as i32,
            button: 5,
            state: 0,
        });
        assert!(
            view.test_matrix_geometry().scroll > 0.,
            "the host-owned matrix viewport must scroll full logical content"
        );
        let (clips, unclips) = view.last_paint_commands().iter().fold(
            (0usize, 0usize),
            |(clips, unclips), command| match command {
                native_view::PaintCommand::PushClip { .. } => (clips + 1, unclips),
                native_view::PaintCommand::PopClip => (clips, unclips + 1),
                _ => (clips, unclips),
            },
        );
        assert_eq!(
            (clips, unclips),
            (1, 1),
            "scrolled matrix rows must use balanced native clipping instead of shrinking logical hit targets"
        );

        click(view.test_matrix_geometry().section_selector_centers[0]);
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));
    }
}

#[test]
fn editor_matrix_two_column_compact_layout_coexists_with_lfo() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 532,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);
        let page_button = view.test_matrix_geometry().page_button;
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: page_button.x.round() as i32,
            y: page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("LFO 1 / RATE + PHASE"));
        assert!(view.test_paint_has_text("Modulation matrix"));
        assert!(view.test_paint_has_text("effective +0.320"));
        assert!(view.test_paint_has_text("same as preset"));
        assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
        assert_eq!(view.type_scalar("0.3201"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        view.handle_native_event(native_view::NativeInputEvent::Expose);
        assert!(view.test_paint_has_text("effective +0.320"));
        assert!(view.test_paint_has_text("preset +0.320"));
        assert!(
            !view.test_paint_has_text("same as preset"),
            "a visually equal override must remain distinguishable from the stored route depth"
        );
        let geometry = view.test_matrix_geometry();
        assert!(
            geometry.section_selector_centers.is_empty(),
            "two-column compact width must show LFO and matrix without subsection navigation"
        );
        assert_eq!(geometry.choice_centers.len(), 3);
        assert_eq!(geometry.scalar_centers.len(), 1);
        assert!(
            geometry
                .choice_centers
                .iter()
                .all(|center| center.x >= 320.),
            "matrix controls must remain in the right-hand column: {:?}",
            geometry.choice_centers
        );
    }
}

#[test]
fn matrix_local_edits_restore_per_instance_without_host_ids_and_alter_pcm() {
    {
        let edit_depth = |view: &ComWrapper<editor::EditorView>, text: &str| {
            assert_eq!(view.begin_scalar("matrix.1.depth"), kResultOk);
            assert_eq!(view.type_scalar(text), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
        };
        let state_depth = |bytes: &[u8]| {
            let state: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let patch: serde_json::Value =
                serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
            patch["set"]["matrix.1.depth"].clone()
        };
        let rig_a = plugin_rig(1024);
        let rig_b = plugin_rig(1024);
        let view_a = recording_editor(&rig_a.plugin);
        let view_b = recording_editor(&rig_b.plugin);
        edit_depth(&view_a, "0.75");
        edit_depth(&view_b, "-0.75");
        for (label, recorder) in [("A", &rig_a.recorder), ("B", &rig_b.recorder)] {
            let events = recorder.0.borrow();
            assert!(
                events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
                "instance {label} matrix edit must emit only its dirty restart, never host automation: {:?}",
                events
            );
        }

        let saved_a = save_state_bytes(&rig_a.component);
        let saved_b = save_state_bytes(&rig_b.component);
        assert_eq!(state_depth(&saved_a), serde_json::json!(0.875));
        assert_eq!(state_depth(&saved_b), serde_json::json!(0.125));
        let partitions = [1024, 1024, 1024, 1024];
        let expected_a = process_note_partitioned_bits(&rig_a.processor, &partitions);
        let expected_b = process_note_partitioned_bits(&rig_b.processor, &partitions);
        assert_ne!(
            expected_a, expected_b,
            "distinct matrix depth lanes must alter the shared-runtime audio"
        );
        rig_a.shutdown();
        rig_b.shutdown();

        let restored_b = instance();
        let restored_a = instance();
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        let processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &processor_a, 1024);
        prepare(&restored_b, &processor_b, 1024);
        assert_eq!(
            process_note_partitioned_bits(&processor_a, &partitions),
            expected_a,
            "reversed restore of instance A must reproduce its pre-save matrix PCM"
        );
        assert_eq!(
            process_note_partitioned_bits(&processor_b, &partitions),
            expected_b,
            "reversed restore of instance B must reproduce its pre-save matrix PCM"
        );
        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
    }
}

fn wait_for_peak_meter(
    plugin: &ComWrapper<Plugin>,
    label: &str,
    predicate: impl Fn(OutputPeakMeter) -> bool,
) -> OutputPeakMeter {
    for _ in 0..160 {
        let meter = *plugin.output_peak_meter.lock().unwrap();
        if predicate(meter) {
            return meter;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("timed out waiting for output peak meter condition: {label}");
}

#[test]
fn output_peak_feed_accumulates_blocks_and_rejects_nonfinite_input() {
    let feed = OutputPeakFeed::new();
    feed.publish_output_block(&[0.2, -0.4], &[0.1, 0.3]);
    feed.publish_output_block(&[0.25, -0.1], &[-0.5, 0.2]);
    let first = feed.take_measurement().unwrap();
    let measurement = first.measurement.unwrap();
    assert_eq!(measurement.left_peak, 0.4);
    assert_eq!(measurement.right_peak, 0.5);
    assert_ne!(first.sequence, 0);

    feed.publish_output_block(&[0.05], &[0.075]);
    let quieter = feed.take_measurement().unwrap();
    let measurement = quieter.measurement.unwrap();
    assert_eq!(measurement.left_peak, 0.05);
    assert_eq!(measurement.right_peak, 0.075);

    let before = quieter.sequence;
    feed.publish_output_block(&[f32::NAN], &[0.25]);
    let unchanged = feed.take_measurement().unwrap();
    assert_eq!(unchanged.sequence, before);
    let measurement = unchanged.measurement.unwrap();
    assert_eq!(measurement.left_peak, 0.);
    assert_eq!(measurement.right_peak, 0.);
}

#[test]
fn output_peak_service_marks_absent_host_measurement_unavailable() {
    let feed = OutputPeakFeed::new();
    let meter = Arc::new(Mutex::new(OutputPeakMeter::default()));
    let revision = Arc::new(AtomicU64::new(0));
    let mut last_sequence = 0;
    let mut stale_polls = 0;

    feed.publish_output_block(&[0.25, -0.5], &[0.125]);
    service_output_peak_meter(
        &feed,
        &meter,
        &revision,
        &mut last_sequence,
        &mut stale_polls,
    );
    assert!(meter.lock().unwrap().available());
    let available_revision = revision.load(SeqCst);

    for _ in 0..50 {
        service_output_peak_meter(
            &feed,
            &meter,
            &revision,
            &mut last_sequence,
            &mut stale_polls,
        );
    }
    assert!(!meter.lock().unwrap().available());
    assert!(revision.load(SeqCst) > available_revision);
}

#[test]
fn measured_plugin_output_reaches_one_per_instance_peak_meter() {
    let rig = plugin_rig(64);
    let silent = plugin_rig(64);
    let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let (left, right) = process(&rig.processor, events.as_ptr(), 64);
    let expected_left = left.iter().copied().map(f32::abs).fold(0f32, f32::max);
    let expected_right = right.iter().copied().map(f32::abs).fold(0f32, f32::max);
    assert!(expected_left > 0. || expected_right > 0.);

    let meter = wait_for_peak_meter(&rig.plugin, "measured process output", |meter| {
        meter.current().is_some_and(|current| {
            (current.left_peak - expected_left).abs() < 1e-7
                && (current.right_peak - expected_right).abs() < 1e-7
        })
    });
    let current = meter.current().unwrap();
    assert!(meter.held().unwrap().left_peak >= current.left_peak);
    assert!(meter.held().unwrap().right_peak >= current.right_peak);
    assert!(
        silent
            .plugin
            .output_peak_meter
            .lock()
            .unwrap()
            .current()
            .is_none(),
        "an unprocessed independent instance must remain explicitly unavailable"
    );
    rig.shutdown();
    silent.shutdown();
}

#[test]
fn measured_exact_full_scale_is_at_full_scale_without_clip_latch() {
    let rig = plugin_rig(64);
    rig.plugin
        .output_peak_feed
        .publish_output_block(&[1.0, -1.0], &[1.0, 0.5]);
    let meter = wait_for_peak_meter(&rig.plugin, "exact full-scale measurement", |meter| {
        meter
            .current()
            .is_some_and(|current| current.left_peak == 1.0 && current.right_peak == 1.0)
    });
    assert_eq!(
        meter.status(),
        rizz_vm::forge::peak::PeakIndicatorStatus::AtFullScale
    );
    assert_eq!(
        meter.clipping_hold_state(),
        rizz_vm::forge::peak::ClippingHoldState::Idle,
        "exact full scale is a boundary measurement, not an over-range latch"
    );
    rig.shutdown();
}

#[test]
fn editor_output_peak_page_paints_measurements_and_reset_is_indicator_only() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let rig = plugin_rig(64);
        let view = recording_editor(&rig.plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut wide = ViewRect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        };
        assert_eq!(view_ptr.onSize(&mut wide), kResultOk);
        let geometry = view.test_output_peak_geometry();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: geometry.page_button.x.round() as i32,
            y: geometry.page_button.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert!(view.test_paint_has_text("OUTPUT / MEASURED PEAK"));
        assert!(view.test_paint_has_text("measurement unavailable"));
        let patch_before = rig.plugin.control.lock().unwrap().patch_json.clone();

        rig.plugin
            .output_peak_feed
            .publish_output_block(&[0.3, -0.2], &[1.2, 0.1]);
        wait_for_peak_meter(&rig.plugin, "over-range measurement", |meter| {
            meter
                .current()
                .is_some_and(|current| current.maximum() == 1.2)
                && meter.status() == rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale
        });
        view.test_process_visual_timer();
        assert!(view.test_paint_has_text("over full scale"));
        assert!(view.test_paint_has_text("+1.6 dBFS"));

        rig.plugin
            .output_peak_feed
            .publish_output_block(&[0.2], &[0.1]);
        wait_for_peak_meter(&rig.plugin, "quieter current measurement", |meter| {
            meter.current().is_some_and(|current| {
                (current.left_peak - 0.2).abs() < 1e-7 && (current.right_peak - 0.1).abs() < 1e-7
            })
        });
        let geometry = view.test_output_peak_geometry();
        assert!(geometry.reset_bounds.width > 0.);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: geometry.reset_center.x.round() as i32,
            y: geometry.reset_center.y.round() as i32,
            button: 1,
            state: 0,
        });
        let meter = *rig.plugin.output_peak_meter.lock().unwrap();
        assert_eq!(
            meter.status(),
            rizz_vm::forge::peak::PeakIndicatorStatus::WithinFullScale
        );
        assert!((meter.held().unwrap().maximum() - 0.2).abs() < 1e-7);
        assert!(view.test_paint_has_text("within full scale"));
        assert_eq!(
            rig.plugin.control.lock().unwrap().patch_json,
            patch_before,
            "peak reset must never write patch or document state"
        );
        assert!(
            rig.recorder.0.borrow().is_empty(),
            "peak display/reset must never write host automation or restart patch state: {:?}",
            rig.recorder.0.borrow()
        );

        rig.plugin
            .output_peak_feed
            .publish_output_block(&[1.1], &[0.2]);
        wait_for_peak_meter(&rig.plugin, "second over-range measurement", |meter| {
            meter.status() == rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale
        });
        rig.plugin
            .output_peak_feed
            .publish_output_block(&[1.05], &[0.2]);
        wait_for_peak_meter(&rig.plugin, "lower over-range current", |meter| {
            meter
                .current()
                .is_some_and(|current| current.left_peak == 1.05)
                && meter.held().is_some_and(|held| held.left_peak == 1.1)
        });
        view.test_process_visual_timer();
        assert_eq!(view.test_focused_control(), editor::PEAK_RESET_CONTROL);
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        let meter = *rig.plugin.output_peak_meter.lock().unwrap();
        assert_eq!(
            meter.status(),
            rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale,
            "reset during an over-range current measurement keeps the corrected truthful baseline"
        );
        assert!(
            meter.held().is_some_and(|held| held.left_peak == 1.05),
            "the keyboard reset must replace the older 1.1 held peak with the measured 1.05 baseline: {:?}",
            meter.held()
        );
        assert!(rig.recorder.0.borrow().is_empty());

        let mut compact = ViewRect {
            left: 0,
            top: 0,
            right: 640,
            bottom: 540,
        };
        assert_eq!(view_ptr.onSize(&mut compact), kResultOk);
        let geometry = view.test_output_peak_geometry();
        assert!(geometry.reset_bounds.width > 0.);
        assert!(
            geometry.reset_bounds.right() <= 640.,
            "the reset control must remain inside the visible editor width rather than expanded content width"
        );
        assert_eq!(view_ptr.removed(), kResultOk);
        assert_eq!(rig.plugin.terminate(), kResultOk);
    }
}

#[test]
fn output_peak_meters_are_independent_per_plugin_instance() {
    let first = plugin_rig(64);
    let second = plugin_rig(64);
    first
        .plugin
        .output_peak_feed
        .publish_output_block(&[0.75], &[0.5]);
    wait_for_peak_meter(&first.plugin, "first instance measurement", |meter| {
        meter
            .current()
            .is_some_and(|current| current.left_peak == 0.75)
    });
    assert!(
        second
            .plugin
            .output_peak_meter
            .lock()
            .unwrap()
            .current()
            .is_none(),
        "the second instance must not observe the first instance's measured output"
    );

    first
        .plugin
        .output_peak_feed
        .publish_output_block(&[1.2], &[0.5]);
    second
        .plugin
        .output_peak_feed
        .publish_output_block(&[1.1], &[0.5]);
    wait_for_peak_meter(
        &first.plugin,
        "first instance over-range measurement",
        |meter| meter.status() == rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale,
    );
    wait_for_peak_meter(
        &second.plugin,
        "second instance over-range measurement",
        |meter| meter.status() == rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale,
    );
    first
        .plugin
        .output_peak_feed
        .publish_output_block(&[0.2], &[0.1]);
    wait_for_peak_meter(&first.plugin, "first instance quieter current", |meter| {
        meter
            .current()
            .is_some_and(|current| current.left_peak == 0.2 && current.right_peak == 0.1)
            && meter.status() == rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale
    });

    first.plugin.output_peak_meter.lock().unwrap().reset_held();
    assert_eq!(
        first.plugin.output_peak_meter.lock().unwrap().status(),
        rizz_vm::forge::peak::PeakIndicatorStatus::WithinFullScale
    );
    assert_eq!(
        second.plugin.output_peak_meter.lock().unwrap().status(),
        rizz_vm::forge::peak::PeakIndicatorStatus::OverFullScale,
        "reset on one instance must not clear another instance's clipping hold"
    );
    first.shutdown();
    second.shutdown();
}

#[test]
fn env1_local_edits_restore_per_instance_without_host_ids_and_preserve_pcm() {
    {
        let edit_attack = |view: &ComWrapper<editor::EditorView>, text: &str| {
            assert_eq!(view.begin_scalar("env1.attack"), kResultOk);
            assert_eq!(view.type_scalar(text), kResultOk);
            assert_eq!(view.commit_scalar(), kResultOk);
        };
        let state_attack = |bytes: &[u8]| {
            let state: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            let patch: serde_json::Value =
                serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
            patch["set"]["env1.attack"].clone()
        };
        let rig_a = plugin_rig(1024);
        let rig_b = plugin_rig(1024);
        let view_a = recording_editor(&rig_a.plugin);
        let view_b = recording_editor(&rig_b.plugin);
        edit_attack(&view_a, "0.01");
        edit_attack(&view_b, "1");
        for (label, recorder) in [("A", &rig_a.recorder), ("B", &rig_b.recorder)] {
            let events = recorder.0.borrow();
            assert!(
                events.len() == 1 && events.iter().all(|(kind, id, _)| *kind == 3 && *id == 0),
                "instance {label} ENV edit must emit only its dirty restart, never host automation: {:?}",
                events
            );
        }

        let saved_a = save_state_bytes(&rig_a.component);
        let saved_b = save_state_bytes(&rig_b.component);
        assert_eq!(state_attack(&saved_a), serde_json::json!(0.001));
        assert_eq!(state_attack(&saved_b), serde_json::json!(0.1));
        assert_ne!(
            state_attack(&saved_a),
            state_attack(&saved_b),
            "the two ENV1 edits must remain instance-local"
        );
        let partitions = [1024, 1024, 1024, 1024];
        let expected_a = process_note_partitioned_bits(&rig_a.processor, &partitions);
        let expected_b = process_note_partitioned_bits(&rig_b.processor, &partitions);
        assert_ne!(
            expected_a, expected_b,
            "distinct ENV1 attack lanes must alter the shared-runtime audio"
        );
        rig_a.shutdown();
        rig_b.shutdown();

        let restored_b = instance();
        let restored_a = instance();
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        assert_eq!(
            state_attack(&save_state_bytes(&restored_a)),
            serde_json::json!(0.001)
        );
        assert_eq!(
            state_attack(&save_state_bytes(&restored_b)),
            serde_json::json!(0.1)
        );
        let processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &processor_a, 1024);
        prepare(&restored_b, &processor_b, 1024);
        assert_eq!(
            process_note_partitioned_bits(&processor_a, &partitions),
            expected_a,
            "reversed restore of instance A must reproduce its pre-save ENV PCM"
        );
        assert_eq!(
            process_note_partitioned_bits(&processor_b, &partitions),
            expected_b,
            "reversed restore of instance B must reproduce its pre-save ENV PCM"
        );
        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
    }
}

#[test]
fn overlapping_arrows_and_focus_loss_keep_release_ownership() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk,
            "the overlapping Left press must not steal the consumed Right release"
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert!((plugin.value(index) - 0.25).abs() < 1e-12);

        assert_eq!(
            view_ptr.onKeyDown(
                0,
                VirtualKeyCodes_::KEY_RIGHT as int16,
                KeyModifier_::kControlKey as int16,
            ),
            kResultFalse
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse,
            "the host-reserved Right release remains host-available"
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk,
            "an unrelated host-reserved release must not clear the consumed Left release"
        );

        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultOk
        );
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultOk
        );
        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_RIGHT as int16, 0),
            kResultFalse,
            "focus loss clears stale consumed key ownership"
        );
        assert_eq!(
            view_ptr.onKeyUp(0, VirtualKeyCodes_::KEY_LEFT as int16, 0),
            kResultFalse
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_teardown_closes_open_scalar_gesture_without_writeback() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let index = param_index(ID_OSC1_POS).unwrap();

        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.68), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);

        assert_eq!(plugin.value(index), 0.68);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.68),
                (2, ID_OSC1_POS, 0.),
            ]
        );
    }
}

#[test]
fn editor_native_parent_resize_detach_reopen_and_ui_thread_confinement() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        assert!(edit.createView(c"not-editor".as_ptr()).is_null());
        let raw_view = edit.createView(ViewType::kEditor);
        assert!(!raw_view.is_null());
        let production_view = ComPtr::<IPlugView>::from_raw(raw_view).unwrap();
        assert_eq!(
            production_view.isPlatformTypeSupported(editor_platform()),
            kResultOk
        );
        drop(production_view);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        let parent_handle = parent.handle() as *mut c_void;
        assert_eq!(
            view_ptr.isPlatformTypeSupported(editor_platform()),
            kResultOk
        );
        let unsupported = c"UnsupportedPlatform".as_ptr().cast();
        assert_eq!(view_ptr.isPlatformTypeSupported(unsupported), kResultFalse);
        assert_eq!(
            view_ptr.attached(std::ptr::null_mut(), editor_platform()),
            kResultFalse
        );
        assert_eq!(
            view_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view_ptr.attached(parent_handle, editor_platform()),
            kResultFalse
        );
        let first_native = view.native_handle();
        assert_ne!(first_native, 0);
        assert!(parent.has_child(first_native));
        assert_eq!(parent.child_size(first_native), Some((1280, 720)));
        #[cfg(all(unix, not(target_os = "macos")))]
        assert_eq!(parent.child_xembed_info(first_native), Some((0, 1)));

        let mut size: ViewRect = zeroed();
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!(
            (size.left, size.top, size.right, size.bottom),
            (0, 0, 1280, 720)
        );
        let scale = view_ptr
            .cast::<IPlugViewContentScaleSupport>()
            .expect("editor must expose VST3 content scale support");
        assert_eq!(scale.setContentScaleFactor(1.5), kResultOk);
        assert_eq!(parent.child_size(first_native), Some((1920, 1080)));
        assert_eq!(scale.setContentScaleFactor(0.), kResultOk);
        assert_eq!(parent.child_size(first_native), Some((1280, 720)));
        let mut resized = ViewRect {
            left: 10,
            top: 20,
            right: 810,
            bottom: 520,
        };
        assert_eq!(view_ptr.onSize(&mut resized), kResultOk);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!(
            (size.left, size.top, size.right, size.bottom),
            (10, 20, 810, 520)
        );
        assert_eq!(parent.child_size(first_native), Some((800, 500)));
        let mut invalid = ViewRect {
            left: 5,
            top: 5,
            right: 5,
            bottom: 20,
        };
        assert_eq!(view_ptr.onSize(&mut invalid), kInvalidArgument);
        let mut constrained = ViewRect {
            left: 3,
            top: 4,
            right: 20,
            bottom: 9000,
        };
        assert_eq!(view_ptr.checkSizeConstraint(&mut constrained), kResultOk);
        assert_eq!((constrained.right, constrained.bottom), (423, 4100));
        assert_eq!(view_ptr.canResize(), kResultOk);
        assert_eq!(view_ptr.setFrame(null_mut()), kResultOk);
        assert_eq!(view_ptr.removed(), kResultOk);
        assert!(!parent.has_child(first_native));
        assert_eq!(view_ptr.removed(), kResultFalse);
        assert_eq!(
            view_ptr.attached(parent_handle, editor_platform()),
            kResultOk
        );
        let second_native = view.native_handle();
        assert_ne!(second_native, 0);
        assert!(parent.has_child(second_native));

        let cross_thread = {
            let view_ptr = view_ptr.clone();
            std::thread::spawn(move || {
                let mut rect = ViewRect {
                    left: 0,
                    top: 0,
                    right: 700,
                    bottom: 400,
                };
                view_ptr.onSize(&mut rect)
            })
            .join()
            .unwrap()
        };
        assert_eq!(cross_thread, kResultFalse);
        assert_eq!(view_ptr.getSize(&mut size), kResultOk);
        assert_eq!((size.right, size.bottom), (810, 520));
        assert_eq!(view_ptr.removed(), kResultOk);
        assert!(!parent.has_child(second_native));
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn editor_lifecycle_resize_detach_reattach_and_queued_input_are_bounded() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let frame = ComWrapper::new(RecordingPlugFrame::default());
        let frame_ptr = frame.to_com_ptr::<IPlugFrame>().unwrap();
        assert_eq!(view_ptr.setFrame(frame_ptr.as_ptr()), kResultOk);
        let parent_a = native_test_parent();
        let parent_b = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent_a.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(frame.registered_events.borrow().len(), 1);
        assert_eq!(frame.registered_timers.borrow().len(), 1);
        let first_child = view.native_handle();
        assert_ne!(first_child, 0);
        let index = param_index(ID_OSC1_POS).unwrap();
        let scale = rizz_vm::forge::embedding::FALLBACK_SCALE_FACTOR;

        let control_center = |width: i32, height: i32| {
            let logical_width = width as f32 / scale;
            let logical_height = height as f32 / scale;
            let center =
                editor::scalar_control_bounds(2, 7, logical_width, logical_height).center();
            (
                (center.x * scale).round() as i32,
                (center.y * scale).round() as i32,
            )
        };
        let (x, y) = control_center(1280, 720);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        assert!(view.test_pointer_capture_active());
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 36,
            state: 0,
        });
        assert_ne!(plugin.value(index), 0.5);

        let mut resized = ViewRect {
            left: 0,
            top: 0,
            right: 800,
            bottom: 500,
        };
        assert_eq!(view_ptr.onSize(&mut resized), kResultOk);
        assert_eq!(parent_a.child_size(first_child), Some((800, 500)));
        assert!(
            view.test_pointer_capture_active(),
            "resize while dragging must not strand or implicitly cancel capture"
        );
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 54,
            state: 0,
        });
        let resized_value = plugin.value(index);
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x,
            y: y + 54,
            button: 1,
            state: 0,
        });
        assert_eq!(plugin.value(index), resized_value);
        assert!(!view.test_pointer_capture_active());
        let events = recorder.0.borrow();
        assert_eq!(events.first().map(|event| event.0), Some(0));
        assert_eq!(events.last().map(|event| event.0), Some(2));
        assert_eq!(events.iter().filter(|event| event.0 == 0).count(), 1);
        assert_eq!(events.iter().filter(|event| event.0 == 2).count(), 1);
        assert!(events.iter().any(|event| event.0 == 1));
        drop(events);

        recorder.0.borrow_mut().clear();
        let (x, y) = control_center(800, 500);
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 36,
            state: 0,
        });
        let detached_value = plugin.value(index);
        assert_ne!(detached_value, resized_value);
        let events_before_detach = recorder.0.borrow().len();
        assert!(view.test_pointer_capture_active());

        assert_eq!(view_ptr.removed(), kResultOk);
        assert!(!parent_a.has_child(first_child));
        assert!(
            !view.test_pointer_capture_active(),
            "detach must release pointer capture instead of leaving it stuck"
        );
        assert_eq!(frame.unregistered_events.borrow().len(), 1);
        assert_eq!(frame.unregistered_timers.borrow().len(), 1);
        let events_after_detach = recorder.0.borrow().len();
        assert_eq!(
            events_after_detach,
            events_before_detach + 1,
            "detach may only close the open host gesture, not write values"
        );
        assert_eq!(recorder.0.borrow().last().map(|event| event.0), Some(2));

        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 90,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x,
            y: y + 90,
            button: 1,
            state: 0,
        });
        assert_eq!(plugin.value(index), detached_value);
        assert_eq!(
            recorder.0.borrow().len(),
            events_after_detach,
            "queued input belonging to the detached native view must not write late"
        );

        assert_eq!(
            view_ptr.attached(parent_b.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let second_child = view.native_handle();
        assert_ne!(second_child, 0);
        assert!(parent_b.has_child(second_child));
        assert_eq!(parent_b.child_size(second_child), Some((800, 500)));
        assert_eq!(
            frame.registered_events.borrow().len(),
            2,
            "reattach must re-register input using the still-live host frame"
        );
        assert_eq!(
            frame.registered_timers.borrow().len(),
            2,
            "reattach must re-register the visual timer using the still-live host frame"
        );
        assert_eq!(frame.unregistered_events.borrow().len(), 1);
        assert_eq!(frame.unregistered_timers.borrow().len(), 1);

        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.5), kResultOk);
        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x,
            y,
            button: 1,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::Motion {
            x,
            y: y + 24,
            state: 0,
        });
        view.handle_native_event(native_view::NativeInputEvent::ButtonRelease {
            x,
            y: y + 24,
            button: 1,
            state: 0,
        });
        let events = recorder.0.borrow();
        assert_eq!(events.first().map(|event| event.0), Some(0));
        assert_eq!(events.last().map(|event| event.0), Some(2));
        assert!(events.iter().any(|event| event.0 == 1));
        drop(events);

        assert_eq!(view_ptr.removed(), kResultOk);
        assert!(!parent_b.has_child(second_child));
        assert_eq!(frame.unregistered_events.borrow().len(), 2);
        assert_eq!(frame.unregistered_timers.borrow().len(), 2);
        assert_eq!(view_ptr.setFrame(null_mut()), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_parent_destroyed_before_view_drop_does_not_crash_host() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        {
            let parent = native_test_parent();
            assert_eq!(
                view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
                kResultOk
            );
            assert_ne!(view.native_handle(), 0);
            drop(parent);
        }
        drop(view_ptr);
        drop(view);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_queued_host_automation_supersedes_stale_cancel() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 256);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let view = recording_editor(&plugin);
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.3), kResultOk);
        let automation = changes(ID_OSC1_POS, &[(0, 0.9)]);
        let mut data = ProcessData {
            numSamples: 0,
            numOutputs: 0,
            outputs: null_mut(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(processor.process(&mut data), kResultOk);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(view.cancel_osc1_pos(), kResultFalse);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.)
            ],
            "queued host automation superseded the gesture; cancel must not restore its baseline"
        );
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
    }
}

#[test]
fn scalar_begin_probe_retries_a_queued_host_update_before_revision_capture() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let mut injected = false;
        let mut probe = |_stage: &'static str| {
            if injected {
                return;
            }
            injected = true;
            let automation = changes(ID_OSC1_POS, &[(0, 0.9)]);
            let mut data = ProcessData {
                numSamples: 0,
                numOutputs: 0,
                outputs: null_mut(),
                inputParameterChanges: automation.as_ptr(),
                symbolicSampleSize: FLOAT,
                ..zeroed()
            };
            assert_eq!(processor.process(&mut data), kResultOk);
        };
        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin_with_probe("osc1.pos", &mut probe), kResultOk);
        assert!(injected);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);

        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (1, ID_OSC1_POS, 0.9),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_exact_host_echo_does_not_invalidate_cumulative_drag() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -10., true), kResultOk);
        assert_eq!(plugin.value(index), 0.5055555555555555);
        let revision_before_echo = plugin.param_revisions[index].load(SeqCst);
        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.5055555555555555)]);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "an exact host echo of the editor-published value must not supersede the open drag"
        );
        assert_eq!(scalar.drag_osc1_position(0., -20., true), kResultOk);
        assert_eq!(plugin.value(index), 0.5111111111111111);
        assert_eq!(scalar.commit(), kResultOk);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.5055555555555555),
                (1, ID_OSC1_POS, 0.5111111111111111),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_adapter_rotary_modifier_continuity_matches_shared_vector_and_balanced_cancel() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        recorder.0.borrow_mut().clear();
        let plain = rizz_vm::forge::control::rotary_input_modifiers(false, false, false, false);
        let fine = rizz_vm::forge::control::rotary_input_modifiers(true, false, false, false);
        let reserved = rizz_vm::forge::control::rotary_input_modifiers(false, true, false, false);

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_rotary(18., 0., plain), kResultOk);
        assert!((plugin.value(index) - 0.60).abs() < 1e-12);
        assert_eq!(scalar.drag_rotary(18., 0., fine), kResultOk);
        assert_eq!(
            plugin.value(index),
            0.60,
            "pressing Shift must re-anchor without retroactively rescaling accepted travel"
        );
        assert_eq!(scalar.drag_rotary(36., 0., fine), kResultOk);
        assert!((plugin.value(index) - 0.61).abs() < 1e-12);
        assert_eq!(scalar.drag_rotary(72., 0., reserved), kResultOk);
        assert_eq!(
            plugin.value(index),
            0.61,
            "host-reserved drag noise must be ignored"
        );
        assert_eq!(scalar.drag_rotary(72., 0., plain), kResultOk);
        assert_eq!(
            plugin.value(index),
            0.61,
            "the first unreserved position must re-anchor skipped travel"
        );
        assert_eq!(scalar.drag_rotary(90., 0., plain), kResultOk);
        assert!((plugin.value(index) - 0.71).abs() < 1e-12);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), 0.50);

        let events = recorder.0.borrow();
        let kinds = events.iter().map(|(kind, _, _)| *kind).collect::<Vec<_>>();
        assert_eq!(kinds, [0, 1, 1, 1, 1, 2]);
        assert!(events.iter().all(|(_, id, _)| *id == ID_OSC1_POS));
        assert_eq!(
            events.iter().filter(|(kind, _, _)| *kind == 0).count(),
            1,
            "modifier continuity must not duplicate beginEdit"
        );
        assert_eq!(
            events.iter().filter(|(kind, _, _)| *kind == 2).count(),
            1,
            "cancellation must close exactly one host gesture"
        );
        drop(events);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_delayed_host_echo_does_not_invalidate_cumulative_drag() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -10., true), kResultOk);
        let first = plugin.value(index);
        assert_eq!(scalar.drag_osc1_position(0., -20., true), kResultOk);
        let second = plugin.value(index);
        assert_ne!(first.to_bits(), second.to_bits());
        let revision_before_echo = plugin.param_revisions[index].load(SeqCst);
        assert_eq!(plugin.editor_gestures_active[index].load(SeqCst), 1);
        assert!(plugin.is_tracked_editor_echo(index, first));

        let first_points = Box::leak(Box::new([(0, first)]));
        flush_zero_frame_param(&processor, ID_OSC1_POS, first_points);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "a delayed echo of an earlier editor-published drag value must not supersede the newer drag"
        );
        assert_eq!(plugin.value(index).to_bits(), second.to_bits());
        assert_eq!(scalar.drag_osc1_position(0., -30., true), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_mixed_host_queue_with_echo_endpoint_invalidates_drag() {
    static MIXED: [(i32, f64); 2] = [(0, 0.10), (63, 0.40)];
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.40), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        let automation = changes(ID_OSC1_POS, &MIXED);
        let _ = process_with(&processor, null_mut(), automation.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "a mixed host queue must invalidate the drag even when its endpoint matches an editor echo"
        );
        assert_eq!(plugin.value(index), 0.40);
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(plugin.value(index), 0.40);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_prior_gesture_history_does_not_filter_restarted_zero_frame_host_edit() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        for value in [0.40, 0.50, 0.62] {
            assert_eq!(scalar.begin("osc1.pos"), kResultOk);
            assert_eq!(scalar.change_position(value), kResultOk);
            assert_eq!(scalar.commit(), kResultOk);
        }
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.62)]);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_host,
            "the final in-flight perform echo may arrive just after endEdit without becoming authoritative"
        );
        assert_eq!(plugin.value(index), 0.62);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.40)]);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "a value echoed only by a prior gesture is authoritative host input in the restarted gesture"
        );
        assert_eq!(plugin.value(index), 0.40);
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_prior_gesture_history_does_not_filter_active_multipoint_ramp() {
    static RAMP: [(i32, f64); 2] = [(0, 0.40), (63, 0.50)];
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        for value in [0.40, 0.50, 0.62] {
            assert_eq!(scalar.begin("osc1.pos"), kResultOk);
            assert_eq!(scalar.change_position(value), kResultOk);
            assert_eq!(scalar.commit(), kResultOk);
        }
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        let automation = changes(ID_OSC1_POS, &RAMP);
        let _ = process_with(&processor, null_mut(), automation.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "an authoritative multi-point ramp must remain host input even when its values appeared in prior gestures"
        );
        assert_eq!(plugin.value(index), 0.50);
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_same_order_time_varying_queue_is_authoritative_host_input() {
    static ECHO_QUEUE: [(i32, f64); 4] = [(0, 0.50), (21, 0.51), (42, 0.55), (63, 0.60)];
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        for value in [0.51, 0.55, 0.60] {
            assert_eq!(scalar.change_position(value), kResultOk);
        }
        let revision_before_echo = plugin.param_revisions[index].load(SeqCst);

        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes(ID_OSC1_POS, &ECHO_QUEUE);
        let rendered = process_with(&processor, notes.as_ptr(), automation.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_echo,
            "a sample-timed multi-point queue is authoritative even when its values match ordered editor notifications"
        );
        assert_eq!(plugin.value(index), 0.60);
        let direct = direct_forge_automated_control(64, index, 0.60, &ECHO_QUEUE);
        assert_eq!(
            stereo_bits(&rendered),
            stereo_bits(&direct),
            "the accepted same-order queue must retain its sample-timed ramp rather than collapse to the endpoint"
        );
        let constant = direct_forge_automated_control(64, index, 0.60, &[]);
        assert_ne!(stereo_bits(&rendered), stereo_bits(&constant));
        assert_eq!(scalar.change_position(0.62), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(plugin.value(index), 0.60);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_active_reverse_time_ramp_is_authoritative_and_sample_accurate() {
    static REVERSE_RAMP: [(i32, f64); 2] = [(0, 0.50), (63, 0.40)];
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.40), kResultOk);
        assert_eq!(scalar.change_position(0.50), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes(ID_OSC1_POS, &REVERSE_RAMP);
        let rendered = process_with(&processor, notes.as_ptr(), automation.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "a time-varying host ramp must be authoritative even when all values are in the active echo ring"
        );
        assert_eq!(plugin.value(index), 0.40);
        let direct = direct_forge_automated_control(64, index, 0.62, &REVERSE_RAMP);
        assert_eq!(
            stereo_bits(&rendered),
            stereo_bits(&direct),
            "the accepted reverse ramp must drive midpoint PCM/control values sample-accurately"
        );
        let constant = direct_forge_automated_control(64, index, 0.62, &[]);
        assert_ne!(
            stereo_bits(&rendered),
            stereo_bits(&constant),
            "the render must not remain at the pre-ramp editor value"
        );
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(plugin.value(index), 0.40);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_active_endpoint_reverse_time_ramp_is_authoritative() {
    static REVERSE_RAMP: [(i32, f64); 2] = [(0, 0.62), (63, 0.40)];
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.40), kResultOk);
        assert_eq!(scalar.change_position(0.50), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        let automation = changes(ID_OSC1_POS, &REVERSE_RAMP);
        let _ = process_with(&processor, null_mut(), automation.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "a reverse ramp from the exact current editor value must remain authoritative"
        );
        assert_eq!(plugin.value(index), 0.40);
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_inactive_baseline_lifecycle_echo_does_not_overwrite_commit() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 1024);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        let revision_before_echo = plugin.param_revisions[index].load(SeqCst);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.50)]);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "a zero-frame restoration of the just-ended gesture baseline is a lifecycle echo"
        );
        assert_eq!(plugin.value(index), 0.62);

        let constant_baseline = changes(ID_OSC1_POS, &[(0, 0.50), (1023, 0.50)]);
        let _ = process_with(&processor, null_mut(), constant_baseline.as_ptr(), 1024);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "a constant full-block restoration of the just-ended gesture baseline is also a lifecycle echo"
        );
        assert_eq!(plugin.value(index), 0.62);

        // The same lifecycle pattern can also arrive as an immediate direct
        // controller synchronization. It is bounded by both host process
        // callbacks and wall time, so quiet processing expires it even when the
        // offline test finishes in far less than the wall-clock bound.
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.50), kResultOk);
        assert_eq!(plugin.value(index), 0.62);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo
        );
        for _ in 0..1024 {
            let _ = process_with(&processor, null_mut(), null_mut(), 64);
        }
        let revision_after_quiet = plugin.param_revisions[index].load(SeqCst);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.50), kResultOk);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_after_quiet,
            "after quiet processing, a direct return to the baseline is ordinary undo/reset input"
        );
        assert_eq!(plugin.value(index), 0.50);

        let revision_before_timed = plugin.param_revisions[index].load(SeqCst);
        let timed_baseline = changes(ID_OSC1_POS, &[(31, 0.50)]);
        let _ = process_with(&processor, null_mut(), timed_baseline.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_timed,
            "a nonzero-offset baseline point is sample-accurate host automation even when it repeats the current value"
        );
        assert_eq!(plugin.value(index), 0.50);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_repeated_endpoint_echo_preserves_commit_and_lifecycle_window() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.change_position(0.50), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        let revision_before_echo = plugin.param_revisions[index].load(SeqCst);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.62)]);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "a repeated final endpoint must resolve to the newest perform notification, not an older ring entry"
        );
        assert_eq!(plugin.value(index), 0.62);
        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.50)]);
        assert_eq!(
            plugin.param_revisions[index].load(SeqCst),
            revision_before_echo,
            "because the final endpoint echo was consumed, the immediate baseline restoration remains lifecycle synchronization"
        );
        assert_eq!(plugin.value(index), 0.62);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_lifecycle_baseline_window_expires_while_stopped() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);
        std::thread::sleep(Duration::from_millis(EDITOR_LIFECYCLE_MILLISECONDS + 20));
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.50), kResultOk);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "without process callbacks, wall-clock expiry preserves a later stopped-host undo/reset write"
        );
        assert_eq!(plugin.value(index), 0.50);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_preset_replacement_invalidates_stale_endpoint_echoes() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert!(plugin.select_factory_preset("Wobble 1/8T"));
        assert_eq!(plugin.value(index), 0.50);
        let revision_before_automation = plugin.param_revisions[index].load(SeqCst);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.62)]);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_automation,
            "post-preset automation matching a stale drag endpoint is authoritative, not an editor echo"
        );
        assert_eq!(plugin.value(index), 0.62);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_stopped_or_restarted_baseline_write_is_not_lifecycle_echo() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        assert_eq!(processor.setProcessing(0), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        let revision_before_flush = plugin.param_revisions[index].load(SeqCst);
        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.50)]);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_flush,
            "a zero-frame baseline flush while processing is stopped is authoritative reset input"
        );
        assert_eq!(plugin.value(index), 0.50);
        drop(scalar);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);

        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 64);
        assert_eq!(processor.setProcessing(0), kResultOk);

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        assert_eq!(processor.setProcessing(1), kResultOk);
        let revision_before_restart = plugin.param_revisions[index].load(SeqCst);
        let baseline = changes(ID_OSC1_POS, &[(0, 0.50)]);
        let _ = process_with(&processor, null_mut(), baseline.as_ptr(), 64);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_restart,
            "the first restarted-epoch baseline block is authoritative reset input, not stale pre-stop synchronization"
        );
        assert_eq!(plugin.value(index), 0.50);
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_active_direct_baseline_host_write_is_authoritative() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.50), kResultOk);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "an active host return to the gesture baseline is authoritative input, not lifecycle synchronization"
        );
        assert_eq!(plugin.value(index), 0.50);
        assert_eq!(scalar.change_position(0.55), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(plugin.value(index), 0.50);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_post_contention_baseline_process_write_remains_authoritative() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.40)]);
        assert!(plugin.editor_channel().write_value_only(index, 0.5255));
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(
            plugin.value(index),
            0.40,
            "a superseded local draft left by a perform race must not remain serialized state"
        );

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.50)]);
        assert_eq!(
            plugin.value(index),
            0.50,
            "after authoritative contention, returning to the original baseline is not a lifecycle echo"
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_inactive_prior_echo_value_is_authoritative_host_input() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.40), kResultOk);
        assert_eq!(scalar.change_position(0.62), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);

        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.40)]);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "once the gesture is inactive the same value is ordinary authoritative host automation"
        );
        assert_eq!(plugin.value(index), 0.40);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_different_host_automation_still_invalidates_cumulative_drag() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -10., true), kResultOk);
        let revision_before_host = plugin.param_revisions[index].load(SeqCst);
        flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.9)]);
        assert!(
            plugin.param_revisions[index].load(SeqCst) > revision_before_host,
            "a different host-originated value must remain authoritative"
        );
        assert_eq!(scalar.drag_osc1_position(0., -20., true), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        assert_eq!(plugin.value(index), 0.9);
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_cancel_probe_preserves_a_queued_host_update_after_freshness_check() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        let mut injected = false;
        let mut probe = |_stage: &'static str| {
            if injected {
                return;
            }
            injected = true;
            let automation = changes(ID_OSC1_POS, &[(0, 0.9)]);
            let mut data = ProcessData {
                numSamples: 0,
                numOutputs: 0,
                outputs: null_mut(),
                inputParameterChanges: automation.as_ptr(),
                symbolicSampleSize: FLOAT,
                ..zeroed()
            };
            assert_eq!(processor.process(&mut data), kResultOk);
        };
        assert_eq!(scalar.cancel_with_probe(&mut probe), kResultFalse);
        assert!(injected);

        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_reconcile_probe_retries_a_newer_host_mirror_before_repair() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        let mut injected_a = false;
        let mut injected_b = false;
        let mut probe = |stage: &'static str| {
            if stage == "perform_after_write_before_validate" && !injected_a {
                injected_a = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.8)]);
            }
            if stage == "reconcile_after_mirror_before_write" && injected_a && !injected_b {
                injected_b = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.9)]);
            }
        };
        assert_eq!(scalar.cancel_with_probe(&mut probe), kResultFalse);
        assert!(injected_a && injected_b);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.),
            ]
        );

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.4), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.),
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.4),
                (1, ID_OSC1_POS, 0.9),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_reconcile_probe_guarded_cas_rejects_host_bank_write_before_repair() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        let mut injected_a = false;
        let mut injected_b = false;
        let mut mirror_reads = 0usize;
        let mut probe = |stage: &'static str| {
            if stage == "perform_after_write_before_validate" && !injected_a {
                injected_a = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.8)]);
            }
            if stage == "reconcile_after_mirror_before_write" {
                if mirror_reads == 1 {
                    assert_eq!(
                        plugin.value(index),
                        0.9,
                        "the first repair attempt must not store stale mirror 0.8 over host 0.9"
                    );
                }
                mirror_reads += 1;
            }
            if stage == "reconcile_after_validation_before_write" && injected_a && !injected_b {
                injected_b = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.9)]);
            }
        };
        assert_eq!(scalar.cancel_with_probe(&mut probe), kResultFalse);
        assert!(injected_a && injected_b);
        assert_eq!(mirror_reads, 2);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn scalar_reconcile_retry_exhaustion_leaves_latest_host_value_in_bank_snapshot_and_audio() {
    unsafe {
        const HOST_VALUES: [f64; 4] = [0.4, 0.5, 0.6, 0.7];
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 256);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        let mut injected_initial = false;
        let mut reconcile_reads = 0usize;
        let mut probe = |stage: &'static str| {
            if stage == "perform_after_write_before_validate" && !injected_initial {
                injected_initial = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.35)]);
            }
            if stage == "reconcile_after_mirror_before_write" && reconcile_reads < 4 {
                if reconcile_reads > 0 {
                    assert_eq!(
                        plugin.value(index),
                        HOST_VALUES[reconcile_reads - 1],
                        "retry {} must begin with the prior host value intact",
                        reconcile_reads + 1
                    );
                }
                let value = HOST_VALUES[reconcile_reads];
                reconcile_reads += 1;
                match reconcile_reads {
                    1 => flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.4)]),
                    2 => flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.5)]),
                    3 => flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.6)]),
                    4 => flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.7)]),
                    _ => unreachable!(),
                }
                assert_eq!(plugin.value(index), value);
            }
        };
        assert_eq!(scalar.cancel_with_probe(&mut probe), kResultFalse);
        assert!(injected_initial);
        assert_eq!(reconcile_reads, 4);
        assert_eq!(plugin.value(index), 0.7);

        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.2), kResultOk);
        assert_eq!(scalar.cancel(), kResultOk);
        assert_eq!(plugin.value(index), 0.7);

        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let rendered = process(&processor, on.as_ptr(), 256);
        let direct = direct_forge_automated_control(256, index, 0.7, &[]);
        assert_eq!(stereo_bits(&rendered), stereo_bits(&direct));
        drop(scalar);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
    }
}

#[test]
fn scalar_cancel_probe_repairs_but_cannot_unsend_late_perform_edit() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(edit.setParamNormalized(ID_OSC1_POS, 0.25), kResultOk);
        recorder.0.borrow_mut().clear();

        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.change_position(0.3), kResultOk);
        let mut injected = false;
        let mut probe = |stage: &'static str| {
            if stage == "perform_after_validation_before_notify" && !injected {
                injected = true;
                flush_zero_frame_param(&processor, ID_OSC1_POS, &[(0, 0.9)]);
            }
        };
        assert_eq!(scalar.cancel_with_probe(&mut probe), kResultFalse);
        assert!(injected);
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            [
                (0, ID_OSC1_POS, 0.),
                (1, ID_OSC1_POS, 0.3),
                (1, ID_OSC1_POS, 0.25),
                (2, ID_OSC1_POS, 0.),
            ]
        );
        drop(scalar);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn overlapping_host_writes_stay_active_when_write_sequence_is_even() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let index = param_index(ID_OSC1_POS).unwrap();
        let channel = plugin.editor_channel();

        plugin.begin_host_value_write(index, 0.8);
        plugin.begin_host_value_write(index, 0.9);
        assert_eq!(channel.host_write_sequence(index), 2);
        assert!(channel.host_write_in_progress(index));
        let adapter = plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultFalse);
        drop(scalar);

        {
            let control = plugin.control.lock().unwrap();
            control.current_params.values[index].store(0.8f64.to_bits(), Relaxed);
        }
        plugin.end_host_value_write(index);
        assert!(channel.host_write_in_progress(index));
        {
            let control = plugin.control.lock().unwrap();
            control.current_params.values[index].store(0.9f64.to_bits(), Relaxed);
        }
        plugin.end_host_value_write(index);
        assert_eq!(channel.host_write_sequence(index), 4);
        assert!(!channel.host_write_in_progress(index));
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn editor_native_committed_osc1_pos_survives_session_round_trip() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let index = param_index(ID_OSC1_POS).unwrap();
        let view = recording_editor(&plugin);
        assert_eq!(view.begin_osc1_pos(), kResultOk);
        assert_eq!(view.change_osc1_pos(0.62), kResultOk);
        assert_eq!(view.commit_osc1_pos(), kResultOk);
        let saved = save_state_bytes(&component);
        assert_eq!(
            edit.setParamNormalized(ID_OSC1_POS, 0.2),
            kResultOk,
            "host write before restore"
        );
        assert_eq!(restore_state_bytes(&component, &saved), kResultOk);
        assert_eq!(plugin.value(index), 0.62);
        terminate_instance(&component);
    }
}

fn note_on(offset: i32, pitch: i16, velocity: f32) -> Event {
    note_on_id(offset, pitch, 1, velocity)
}

fn note_on_id(offset: i32, pitch: i16, note_id: i32, velocity: f32) -> Event {
    note_on_id_channel(offset, pitch, note_id, velocity, 0)
}

fn note_on_id_channel(offset: i32, pitch: i16, note_id: i32, velocity: f32, channel: i16) -> Event {
    let mut event: Event = unsafe { zeroed() };
    event.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
    event.sampleOffset = offset;
    event.__field0.noteOn = NoteOnEvent {
        channel,
        pitch,
        velocity,
        noteId: note_id,
        tuning: 0.,
        length: 0,
    };
    event
}

fn note_off(offset: i32, pitch: i16) -> Event {
    note_off_id(offset, pitch, 1)
}

fn note_off_id(offset: i32, pitch: i16, note_id: i32) -> Event {
    note_off_id_channel(offset, pitch, note_id, 0)
}

fn note_off_id_channel(offset: i32, pitch: i16, note_id: i32, channel: i16) -> Event {
    let mut event: Event = unsafe { zeroed() };
    event.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
    event.sampleOffset = offset;
    event.__field0.noteOff = NoteOffEvent {
        channel,
        pitch,
        velocity: 0.,
        noteId: note_id,
        tuning: 0.,
    };
    event
}

fn process_into(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    frames: i32,
    left: &mut [f32],
    right: &mut [f32],
) {
    unsafe {
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: frames,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
    }
}

fn process_into_context(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    frames: i32,
    left: &mut [f32],
    right: &mut [f32],
    context: &mut ProcessContext,
) {
    unsafe {
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: frames,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events,
            processContext: context,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
    }
}

fn process(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    frames: i32,
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.; frames as usize];
    let mut right = vec![0.; frames as usize];
    process_into(p, events, frames, &mut left, &mut right);
    (left, right)
}

fn stereo_bits(stereo: &(Vec<f32>, Vec<f32>)) -> (Vec<u32>, Vec<u32>) {
    assert!(stereo.0.iter().chain(&stereo.1).all(|x| x.is_finite()));
    (
        stereo.0.iter().map(|x| x.to_bits()).collect(),
        stereo.1.iter().map(|x| x.to_bits()).collect(),
    )
}

fn stereo_fingerprint(left: &[f32], right: &[f32]) -> String {
    assert!(left.iter().chain(right).all(|x| x.is_finite()));
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for sample in left.iter().chain(right) {
        for byte in sample.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn utf16_text(text: &[u16]) -> String {
    let len = text
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(text.len());
    String::from_utf16_lossy(&text[..len])
}

fn wide_text(text: &String128) -> String {
    utf16_text(text)
}

#[test]
fn stable_parameter_ids_are_append_only_and_unique() {
    let mut ids = PARAM_IDS;
    ids.sort_unstable();
    assert!(ids.windows(2).all(|w| w[0] != w[1]));
    assert_eq!(param_index(ID_FILTER1_CUTOFF), Some(0));
    assert_eq!(param_index(ID_GLIDE_TIME), Some(6));
    assert_eq!(param_index(ID_PANIC), Some(PANIC));
    assert_eq!(
        DESCRIPTORS[..7].iter().map(|d| d.key).collect::<Vec<_>>(),
        [
            "filter1.cutoff",
            "filter2.cutoff",
            "osc1.pos",
            "osc2.pos",
            "osc1.level",
            "osc2.level",
            "glide.time"
        ]
    );
}

#[test]
fn factory_patch_expands_and_exposes_live_values() {
    let raw = factory_patch();
    assert!(raw.contains("Wobble 1/8T"));
    let values = patch_parameters(&raw);
    assert!(values[0] > 0.5);
    assert_eq!(values[BEND], 0.5);
    assert_eq!(values[SUSTAIN], 0.);
}

#[test]
fn factory_bus_mapping_and_parameter_contracts() {
    unsafe {
        let base_factory = ComPtr::from_raw(GetPluginFactory()).unwrap();
        let factory = base_factory.cast::<IPluginFactory2>().unwrap();
        let factory3 = base_factory.cast::<IPluginFactory3>().unwrap();
        let mut factory_info: PFactoryInfo = zeroed();
        assert_eq!(factory.getFactoryInfo(&mut factory_info), kResultOk);
        assert_ne!(
            factory_info.flags & PFactoryInfo_::FactoryFlags_::kUnicode as i32,
            0
        );
        assert_eq!(factory.countClasses(), 1);
        let mut class: PClassInfo2 = zeroed();
        assert_eq!(factory.getClassInfo2(0, &mut class), kResultOk);
        assert_eq!(class.subCategories, ascii("Instrument|Synth"));
        assert_eq!(class.cid, CLASS_ID);
        let mut unicode: PClassInfoW = zeroed();
        assert_eq!(factory3.getClassInfoUnicode(0, &mut unicode), kResultOk);
        assert_eq!(unicode.cid, CLASS_ID);
        assert_eq!(unicode.category, ascii("Audio Module Class"));
        assert_eq!(unicode.subCategories, ascii("Instrument|Synth"));
        assert_eq!(utf16_text(&unicode.name), "Forge");
        assert_eq!(utf16_text(&unicode.vendor), "RizzDAW");
        assert_eq!(utf16_text(&unicode.version), env!("CARGO_PKG_VERSION"));
        assert_eq!(utf16_text(&unicode.sdkVersion), "VST 3.8.0");
        assert_eq!(factory3.setHostContext(null_mut()), kResultOk);
        assert_eq!(
            factory3.getClassInfoUnicode(1, &mut unicode),
            kInvalidArgument
        );
        let c = instance();
        assert_eq!(c.getBusCount(AUDIO, INPUT), 0);
        assert_eq!(c.getBusCount(AUDIO, OUTPUT), 1);
        assert_eq!(c.getBusCount(EVENT, INPUT), 1);
        assert_eq!(c.getBusCount(EVENT, OUTPUT), 0);
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.getParameterCount(), PARAM_COUNT as i32);
        for index in 0..PARAM_COUNT as i32 {
            let mut info: ParameterInfo = zeroed();
            assert_eq!(ctrl.getParameterInfo(index, &mut info), kResultOk);
            assert_eq!(info.id, PARAM_IDS[index as usize]);
            if index == 0 {
                assert_eq!(
                    info.defaultNormalizedValue,
                    ctrl.getParamNormalized(info.id)
                );
            }
        }
        let midi = c.cast::<IMidiMapping>().unwrap();
        let mut id = 0;
        for (controller, expected) in [
            (ControllerNumbers_::kCtrlModWheel, ID_WHEEL),
            (ControllerNumbers_::kAfterTouch, ID_PRESSURE),
            (ControllerNumbers_::kPitchBend, ID_BEND),
            (ControllerNumbers_::kCtrlSustainOnOff, ID_SUSTAIN),
            (ControllerNumbers_::kCtrlAllNotesOff, ID_ALL_NOTES_OFF),
            (ControllerNumbers_::kCtrlAllSoundsOff, ID_PANIC),
        ] {
            assert_eq!(
                midi.getMidiControllerAssignment(0, 0, controller as i16, &mut id),
                kResultOk
            );
            assert_eq!(id, expected);
        }
        let remap = c.cast::<IRemapParamID>().unwrap();
        for expected in PARAM_IDS {
            let mut remapped = 0;
            assert_eq!(
                remap.getCompatibleParamID((&CLASS_ID) as *const TUID, expected, &mut remapped),
                kResultTrue
            );
            assert_eq!(remapped, expected);
        }
        let mut remapped = 0;
        let foreign_uid: TUID = zeroed();
        assert_eq!(
            remap.getCompatibleParamID((&foreign_uid) as *const TUID, PARAM_IDS[0], &mut remapped),
            kResultFalse
        );
        assert_eq!(
            remap.getCompatibleParamID((&CLASS_ID) as *const TUID, u32::MAX, &mut remapped),
            kResultFalse
        );
        assert_eq!(
            remap.getCompatibleParamID(null_mut(), PARAM_IDS[0], &mut remapped),
            kInvalidArgument
        );
        assert_eq!(
            remap.getCompatibleParamID((&CLASS_ID) as *const TUID, PARAM_IDS[0], null_mut()),
            kInvalidArgument
        );
        for (id, text, expected) in [
            (ID_BEND, "+0.0%", 0.5),
            (ID_BEND, "+50.0%", 0.75),
            (ID_BEND, "-50.0%", 0.25),
            (ID_SUSTAIN, "Off", 0.),
            (ID_SUSTAIN, "On", 1.),
            (ID_ALL_NOTES_OFF, "Off", 0.),
            (ID_PANIC, "On", 1.),
            (ID_SUSTAIN, "1", 1.),
        ] {
            let mut input = wide(text);
            let mut value = 0.;
            assert_eq!(
                ctrl.getParamValueByString(id, input.as_mut_ptr(), &mut value),
                kResultOk,
                "parse {text}"
            );
            assert_eq!(value, expected, "parse {text}");
        }
        let prefetch = c.cast::<IPrefetchableSupport>().unwrap();
        let mut support = 0;
        assert_eq!(prefetch.getPrefetchableSupport(&mut support), kResultOk);
        assert_eq!(
            support,
            ePrefetchableSupport_::kIsYetPrefetchable as PrefetchableSupport
        );
        assert_eq!(
            prefetch.getPrefetchableSupport(null_mut()),
            kInvalidArgument
        );
        let requirements = c.cast::<IProcessContextRequirements>().unwrap();
        assert_ne!(
            requirements.getProcessContextRequirements()
                & crate::processor::process_context_flags_to_ffi(
                    IProcessContextRequirements_::Flags_::kNeedCycleMusic
                ),
            0
        );
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn scalar_parameter_strings_use_canonical_units_and_host_compatibility() {
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        let mut text: String128 = zeroed();
        let mut input;
        let mut value;

        let cutoff_1k = DESCRIPTORS[0].normalize(1000.).unwrap();
        assert_eq!(
            ctrl.getParamStringByValue(ID_FILTER1_CUTOFF, cutoff_1k, &mut text),
            kResultOk
        );
        assert_eq!(wide_text(&text), "1.000 kHz");
        for source in ["1.000 kHz", "1000 Hz"] {
            input = wide(source);
            value = 0.;
            assert_eq!(
                ctrl.getParamValueByString(ID_FILTER1_CUTOFF, input.as_mut_ptr(), &mut value),
                kResultOk,
                "parse {source}"
            );
            assert!((value - cutoff_1k).abs() < 1e-12, "parse {source}");
        }
        input = wide("0.5");
        value = 0.;
        assert_eq!(
            ctrl.getParamValueByString(ID_FILTER1_CUTOFF, input.as_mut_ptr(), &mut value),
            kResultOk,
            "bare normalized host input remains compatible"
        );
        assert_eq!(value, 0.5);

        let glide_250ms = DESCRIPTORS[6].normalize(0.25).unwrap();
        assert_eq!(
            ctrl.getParamStringByValue(ID_GLIDE_TIME, glide_250ms, &mut text),
            kResultOk
        );
        assert_eq!(wide_text(&text), "250.0 ms");
        input = wide("250 ms");
        value = 0.;
        assert_eq!(
            ctrl.getParamValueByString(ID_GLIDE_TIME, input.as_mut_ptr(), &mut value),
            kResultOk
        );
        assert!((value - glide_250ms).abs() < 1e-12);

        input = wide("50%");
        value = 0.;
        assert_eq!(
            ctrl.getParamValueByString(ID_OSC1_POS, input.as_mut_ptr(), &mut value),
            kResultOk,
            "ratio percentage input remains host-compatible"
        );
        assert_eq!(value, 0.5);

        input = wide("-6.0 dB");
        value = 0.;
        assert_eq!(
            ctrl.getParamValueByString(ID_OSC1_LEVEL, input.as_mut_ptr(), &mut value),
            kResultOk,
            "oscillator level accepts decibel input at the host boundary"
        );
        assert!((value - 10f64.powf(-6. / 20.)).abs() < 1e-12);

        for (id, source) in [
            (ID_OSC1_POS, "1.000 kHz"),
            (ID_OSC1_POS, "1000 Hz"),
            (ID_FILTER1_CUTOFF, "21 kHz"),
            (ID_FILTER1_CUTOFF, "50%"),
            (ID_FILTER2_CUTOFF, "50%"),
            (ID_GLIDE_TIME, "50%"),
        ] {
            input = wide(source);
            value = 0.;
            assert_eq!(
                ctrl.getParamValueByString(id, input.as_mut_ptr(), &mut value),
                kResultFalse,
                "wrong or out-of-range unit {source} must not parse"
            );
        }
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn factory_program_parameter_and_unit_info_expose_canonical_presets() {
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let rain_normalized = normalized_program(rain);
        let mut info: ParameterInfo = zeroed();
        assert_eq!(ctrl.getParameterInfo(PROGRAM as i32, &mut info), kResultOk);
        assert_eq!(info.id, ID_PROGRAM_CHANGE);
        assert_eq!(info.stepCount, program_steps());
        assert_ne!(
            info.flags & ParameterInfo_::ParameterFlags_::kIsProgramChange,
            0
        );
        assert_ne!(info.flags & ParameterInfo_::ParameterFlags_::kIsList, 0);
        assert_eq!(
            info.flags & ParameterInfo_::ParameterFlags_::kCanAutomate,
            0,
            "factory program selection is manual/stepped but not host-automatable in Option A"
        );
        for index in (0..=6).chain([WHEEL, PRESSURE, BEND]) {
            assert_eq!(ctrl.getParameterInfo(index as i32, &mut info), kResultOk);
            assert_ne!(
                info.flags & ParameterInfo_::ParameterFlags_::kCanAutomate,
                0,
                "continuous control index {index} lost automation exposure"
            );
        }
        assert_eq!(ctrl.getParameterInfo(PROGRAM as i32, &mut info), kResultOk);
        assert_eq!(
            ctrl.normalizedParamToPlain(ID_PROGRAM_CHANGE, rain_normalized),
            rain as f64
        );
        assert_eq!(
            ctrl.plainParamToNormalized(ID_PROGRAM_CHANGE, rain as f64),
            rain_normalized
        );
        let mut text: String128 = zeroed();
        assert_eq!(
            ctrl.getParamStringByValue(ID_PROGRAM_CHANGE, rain_normalized, &mut text),
            kResultOk
        );
        assert_eq!(wide_text(&text), "Rain Chain");
        let mut input = wide("Rain Chain");
        let mut value = 0.;
        assert_eq!(
            ctrl.getParamValueByString(ID_PROGRAM_CHANGE, input.as_mut_ptr(), &mut value),
            kResultOk
        );
        assert_eq!(value, rain_normalized);

        let units = c.cast::<IUnitInfo>().unwrap();
        assert_eq!(units.getUnitCount(), 1);
        let mut unit: UnitInfo = zeroed();
        assert_eq!(units.getUnitInfo(0, &mut unit), kResultOk);
        assert_eq!(unit.id, kRootUnitId);
        assert_eq!(unit.programListId, PROGRAM_LIST_ID);
        assert_eq!(units.getProgramListCount(), 1);
        let mut list: ProgramListInfo = zeroed();
        assert_eq!(units.getProgramListInfo(0, &mut list), kResultOk);
        assert_eq!(list.id, PROGRAM_LIST_ID);
        assert_eq!(list.programCount, program_count() as i32);
        let mut name: String128 = zeroed();
        assert_eq!(
            units.getProgramName(PROGRAM_LIST_ID, rain as i32, &mut name),
            kResultOk
        );
        assert_eq!(wide_text(&name), "Rain Chain");
        let mut attribute: String128 = zeroed();
        assert_eq!(
            units.getProgramInfo(
                PROGRAM_LIST_ID,
                rain as i32,
                PresetAttributes::kInstrument,
                &mut attribute
            ),
            kResultOk
        );
        assert_eq!(wide_text(&attribute), "Synth");
        assert_eq!(
            units.hasProgramPitchNames(PROGRAM_LIST_ID, rain as i32),
            kResultFalse
        );
        assert_eq!(units.getSelectedUnit(), kRootUnitId);
        assert_eq!(units.selectUnit(kRootUnitId), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn wait_for_program(ctrl: &ComPtr<IEditController>, expected: f64) -> bool {
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        if unsafe { ctrl.getParamNormalized(ID_PROGRAM_CHANGE) }.to_bits() == expected.to_bits() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

#[test]
fn program_change_parameter_selects_factory_preset_off_audio() {
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let rain_normalized = normalized_program(rain);
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, rain_normalized),
            kResultOk
        );
        assert_eq!(ctrl.getParamNormalized(ID_PROGRAM_CHANGE), rain_normalized);
        let stream = ComWrapper::new(Stream::new());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(c.getState(ptr), kResultOk);
        let state: serde_json::Value = serde_json::from_slice(&stream.bytes.borrow()).unwrap();
        assert_eq!(state["params"][PROGRAM], rain_normalized);
        let patch: serde_json::Value =
            serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
        assert_eq!(patch["preset"], "Rain Chain");
        assert_eq!(ctrl.setParamNormalized(ID_PROGRAM_CHANGE, 0.), kResultOk);
        stream.position.set(0);
        assert_eq!(ctrl.setComponentState(ptr), kResultOk);
        assert_eq!(ctrl.getParamNormalized(ID_PROGRAM_CHANGE), rain_normalized);

        // A host must not turn the structural program selector into continuous
        // audio automation. A queue-only value instead reserves ordering in the
        // audio lane and is prepared by the bounded control worker.
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        static ZERO: &[(i32, f64)] = &[(0, 0.)];
        static ONE: &[(i32, f64)] = &[(0, 1.)];
        let (points, queued_program) = if rain == 0 {
            (ONE, program_count() - 1)
        } else {
            (ZERO, 0)
        };
        let queued_normalized = normalized_program(queued_program);
        let automation = changes(ID_PROGRAM_CHANGE, points);
        let _ = process_with(&p, null_mut(), automation.as_ptr(), 128);
        assert!(
            wait_for_program(&ctrl, queued_normalized),
            "queue-only program change was not prepared by the control worker"
        );
        let updated = ComWrapper::new(Stream::new());
        let updated_ptr = updated.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(c.getState(updated_ptr), kResultOk);
        let state: serde_json::Value = serde_json::from_slice(&updated.bytes.borrow()).unwrap();
        let patch: serde_json::Value =
            serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
        assert_eq!(patch["preset"], presets::ALL[queued_program].name);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn queued_program_change_yields_to_newer_controller_structural_selection() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        plugin.program_worker_gate.store(false, SeqCst);
        let ctrl = plugin.to_com_ptr::<IEditController>().unwrap();
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        plugin.request_program_change(normalized_program(rain));
        let newer = (rain + 7) % program_count();
        let newer_normalized = normalized_program(newer);
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, newer_normalized),
            kResultOk
        );
        plugin.program_worker_gate.store(true, SeqCst);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(
            ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            newer_normalized.to_bits(),
            "stale queue-only program preparation overwrote the newer controller selection"
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn duplicate_queue_only_program_selection_is_a_noop() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let ctrl = plugin.to_com_ptr::<IEditController>().unwrap();
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(rain)),
            kResultOk
        );
        assert_eq!(ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.37), kResultOk);
        let before = plugin.control.lock().unwrap().current_params.clone();
        let sequence = plugin.structural.next_sequence();
        assert!(
            !plugin
                .structural
                .select_factory_program(rain, Some(sequence)),
            "duplicate queue-only selection was treated as a new structural replacement"
        );
        let after = plugin.control.lock().unwrap().current_params.clone();
        assert!(
            Arc::ptr_eq(&before, &after),
            "duplicate queue-only program selection replaced the active generation"
        );
        assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.37);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn genuine_forge_audio_note_on_tail_and_panic() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (left, right) = process(&p, on.as_ptr(), 512);
        assert!(left.iter().all(|x| x.is_finite()));
        assert!(right.iter().all(|x| x.is_finite()));
        assert!(left.iter().any(|x| x.abs() > 0.001));
        assert!(right.iter().any(|x| x.abs() > 0.001));

        let off = ComWrapper::new(Events(vec![note_off(0, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (tail, _) = process(&p, off.as_ptr(), 512);
        assert!(tail.iter().any(|x| x.abs() > 0.0001));

        let panic = ComWrapper::new(Events(vec![]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.setParamNormalized(ID_PANIC, 1.), kResultOk);
        let (muted_l, muted_r) = process(&p, panic.as_ptr(), 512);
        let peak = muted_l[256..]
            .iter()
            .chain(&muted_r[256..])
            .fold(0f32, |a, b| a.max(b.abs()));
        assert!(peak < 0.0001, "post-panic peak {peak}");
        assert_eq!(ctrl.setParamNormalized(ID_PANIC, 0.), kResultOk);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn restore_patch_on_instance(c: &ComPtr<IComponent>, patch: &str) {
    unsafe {
        let params = patch_parameters(patch);
        let state = serde_json::json!({
            "version": 1,
            "patch": patch,
            "params": params,
        });
        let stream = ComWrapper::new(Stream::new());
        stream
            .bytes
            .borrow_mut()
            .extend_from_slice(serde_json::to_string(&state).unwrap().as_bytes());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.setComponentState(ptr), kResultOk);
    }
}

#[allow(clippy::too_many_arguments)]
fn direct_forge_live_with_banks(
    raw: &str,
    frames: i32,
    base: i64,
    sample_rate: u32,
    key: u8,
    velocity: f32,
    banks: &mut RecipeBanks,
    reset: bool,
) -> (Vec<f32>, Vec<f32>) {
    let patch = banks.bind(raw).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, sample_rate).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    if reset {
        node.reset_live();
    }
    let positions: Vec<_> = (base..base + i64::from(frames)).collect();
    let events = [LiveEvent {
        sample: 1,
        gate: LiveGate::NoteOn {
            lane: 0,
            key,
            velocity,
        },
    }];
    let mut left = vec![0.; frames as usize];
    let mut right = vec![0.; frames as usize];
    node.render_live(&positions, &events, &mut left, &mut right, &mut ());
    (left, right)
}

fn direct_forge_live(
    raw: &str,
    frames: i32,
    base: i64,
    sample_rate: u32,
    key: u8,
    velocity: f32,
) -> (Vec<f32>, Vec<f32>) {
    let mut banks = RecipeBanks::default();
    direct_forge_live_with_banks(
        raw,
        frames,
        base,
        sample_rate,
        key,
        velocity,
        &mut banks,
        false,
    )
}

fn direct_forge_patch_at(raw: &str, frames: i32, base: i64) -> (Vec<f32>, Vec<f32>) {
    direct_forge_live(raw, frames, base, 48000, 60, 1.)
}

fn direct_forge_at(frames: i32, base: i64) -> (Vec<f32>, Vec<f32>) {
    direct_forge_patch_at(&factory_patch(), frames, base)
}

fn direct_forge(frames: i32) -> (Vec<f32>, Vec<f32>) {
    direct_forge_at(frames, 0)
}

fn direct_forge_automated_control(
    frames: i32,
    control: usize,
    initial: f64,
    points: &[(i32, f64)],
) -> (Vec<f32>, Vec<f32>) {
    direct_forge_automated_patch_control(&factory_patch(), frames, control, initial, points)
}

fn direct_forge_automated_patch_control(
    raw: &str,
    frames: i32,
    control: usize,
    initial: f64,
    points: &[(i32, f64)],
) -> (Vec<f32>, Vec<f32>) {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(raw).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..i64::from(frames)).collect();
    let events = [LiveEvent {
        sample: 1,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 1.,
        },
    }];
    let mut automation = AutomationBlock::new();
    automation.initial = patch_parameters(raw);
    automation.initial[control] = initial;
    for &(offset, value) in points {
        automation.push(control, offset, value, frames);
    }
    automation.points[control][..automation.count[control]].sort_unstable_by_key(|point| point.0);
    let mut hook = ControlHook::new(&automation);
    let mut left = vec![0.; frames as usize];
    let mut right = vec![0.; frames as usize];
    node.render_live(&positions, &events, &mut left, &mut right, &mut hook);
    (left, right)
}

#[test]
fn actual_plugin_matches_shared_forge_node_bit_exactly() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let plugin = process(&p, on.as_ptr(), 512);
        assert_eq!(stereo_bits(&plugin), stereo_bits(&direct_forge(512)));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn parity_matrix_cases() -> Vec<(&'static str, u8, f32, u32)> {
    const RATES: [u32; 5] = [44100, 48000, 88200, 96000, 192000];
    presets::ALL
        .iter()
        .enumerate()
        .map(|(index, preset)| {
            let [low, high] = preset.key_range;
            let key = low + (high - low) / 2;
            let velocity = [0.25, 0.5, 0.75, 1.][index % 4];
            (preset.name, key, velocity, RATES[index % RATES.len()])
        })
        .collect()
}

fn render_matrix_batch(cases: &[(&'static str, u8, f32, u32)]) -> Vec<bool> {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let mut banks = RecipeBanks::default();
        let mut passed = Vec::with_capacity(cases.len());
        for (case_index, &(preset, key, velocity, rate)) in cases.iter().enumerate() {
            let raw = presets::find(preset).unwrap().patch_json();
            restore_patch_on_instance(&c, &raw);
            prepare_custom(&c, &p, 256, f64::from(rate), ProcessModes_::kRealtime);
            let on = ComWrapper::new(Events(vec![note_on(1, key as i16, velocity)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let plugin = process(&p, on.as_ptr(), 256);
            // The first activation starts a fresh node. Later cases intentionally
            // reuse the instance across processing teardown/reactivation, so the
            // adapter applies its host-requested live reset before rendering;
            // model that same canonical reset in the reference node.
            let direct = direct_forge_live_with_banks(
                &raw,
                256,
                0,
                rate,
                key,
                velocity,
                &mut banks,
                case_index > 0,
            );
            passed.push(stereo_bits(&plugin) == stereo_bits(&direct));
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
        }
        assert_eq!(c.terminate(), kResultOk);
        passed
    }
}

fn historical_matrix_cases() -> [(&'static str, u8, f32, u32); 5] {
    [
        ("Wobble 1/8T", 60, 1., 48000),
        ("Floor Pillow", 36, 0.75, 44100),
        ("Copper Kite", 72, 0.5, 96000),
        ("Cloud Map", 60, 0.25, 88200),
        ("Rain Chain", 64, 0.9, 192000),
    ]
}

fn render_historical_matrix_batch(cases: &[(&'static str, u8, f32, u32)]) -> Vec<bool> {
    unsafe {
        let mut banks = RecipeBanks::default();
        let mut passed = Vec::with_capacity(cases.len());
        for &(preset, key, velocity, rate) in cases {
            let raw = presets::find(preset).unwrap().patch_json();
            let c = instance();
            restore_patch_on_instance(&c, &raw);
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare_custom(&c, &p, 256, f64::from(rate), ProcessModes_::kRealtime);
            let on = ComWrapper::new(Events(vec![note_on(1, key as i16, velocity)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let plugin = process(&p, on.as_ptr(), 256);
            let direct =
                direct_forge_live_with_banks(&raw, 256, 0, rate, key, velocity, &mut banks, false);
            passed.push(stereo_bits(&plugin) == stereo_bits(&direct));
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
        }
        passed
    }
}

#[test]
fn historical_preset_parity_controls_are_bit_exact() {
    let cases = historical_matrix_cases();
    for (&(preset, key, velocity, rate), passed) in
        cases.iter().zip(render_historical_matrix_batch(&cases))
    {
        assert!(
            passed,
            "historical {preset} key {key} velocity {velocity} rate {rate}"
        );
    }
}

fn key_velocity_matrix_cases() -> Vec<(&'static str, u8, f32, u32)> {
    let mut cases = Vec::new();
    for preset_name in ["Wobble 1/8T", "Copper Kite", "Rain Chain"] {
        let preset = presets::find(preset_name).unwrap();
        let [low, high] = preset.key_range;
        let mut keys = vec![low, low + (high - low) / 2, high];
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            for velocity in [0.1, 0.5, 1.] {
                cases.push((preset_name, key, velocity, 48000));
            }
        }
    }
    cases
}

#[test]
fn focused_key_velocity_parity_matrix_is_bit_exact() {
    let cases = key_velocity_matrix_cases();
    assert!(cases.len() >= 18);
    for (&(preset, key, velocity, rate), passed) in
        cases.iter().zip(render_historical_matrix_batch(&cases))
    {
        assert!(
            passed,
            "key/velocity {preset} key {key} velocity {velocity} rate {rate}"
        );
    }
}

#[test]
fn preset_key_velocity_and_sample_rate_parity_matrix_is_bit_exact() {
    let cases = parity_matrix_cases();
    assert_eq!(cases.len(), presets::ALL.len());
    for (&(preset, key, velocity, rate), passed) in cases.iter().zip(render_matrix_batch(&cases)) {
        assert!(passed, "{preset} key {key} velocity {velocity} rate {rate}");
    }
}

fn automation_matrix_presets() -> [&'static str; 3] {
    ["Wobble 1/8T", "Copper Kite", "Rain Chain"]
}

fn render_live_destination_automation_batch(preset: &str) -> Vec<bool> {
    unsafe {
        static POINTS: &[(i32, f64)] = &[(32, 0.2), (160, 0.8), (300, 0.35)];
        let raw = presets::find(preset).unwrap().patch_json();
        let mut passed = Vec::with_capacity(7);
        for (control, &id) in PARAM_IDS.iter().enumerate().take(7) {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            restore_patch_on_instance(&c, &raw);
            prepare(&c, &p, 512);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let automation = changes(id, POINTS);
            let plugin = process_with(&p, on.as_ptr(), automation.as_ptr(), 512);
            let initial = patch_parameters(&raw)[control];
            let direct = direct_forge_automated_patch_control(&raw, 512, control, initial, POINTS);
            passed.push(stereo_bits(&plugin) == stereo_bits(&direct));
            if preset == "Wobble 1/8T" && control == 0 {
                assert_ne!(
                    plugin,
                    direct_forge(512),
                    "cutoff automation had no audible effect"
                );
            }
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
        }
        passed
    }
}

#[test]
fn sample_offset_live_destination_automation_matches_shared_runtime_bit_exactly() {
    for preset in automation_matrix_presets() {
        for (control, passed) in render_live_destination_automation_batch(preset)
            .into_iter()
            .enumerate()
        {
            assert!(
                passed,
                "{preset} {} automation diverged",
                DESCRIPTORS[control].key
            );
        }
    }
}

fn render_performance_automation_batch() -> Vec<bool> {
    unsafe {
        static POINTS: &[(i32, f64)] = &[(32, 0.25), (160, 0.9), (300, 0.5)];
        let mut passed = Vec::with_capacity(3);
        for control in [WHEEL, PRESSURE, BEND] {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let automation = changes(PARAM_IDS[control], POINTS);
            let plugin = process_with(&p, on.as_ptr(), automation.as_ptr(), 512);
            let initial = patch_parameters(&factory_patch())[control];
            let direct = direct_forge_automated_control(512, control, initial, POINTS);
            passed.push(stereo_bits(&plugin) == stereo_bits(&direct));
            if control == BEND {
                let center = direct_forge_automated_control(512, control, initial, &[]);
                assert_ne!(plugin, center, "bend automation had no audible effect");
            }
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
        }
        passed
    }
}

fn render_dense_cutoff_automation_comparison() -> bool {
    unsafe {
        static POINTS: &[(i32, f64)] = &[
            (0, 0.92),
            (17, 0.12),
            (31, 0.84),
            (47, 0.08),
            (64, 0.78),
            (97, 0.16),
            (128, 0.7),
            (149, 0.24),
            (191, 0.62),
            (224, 0.32),
            (256, 0.54),
            (289, 0.4),
            (320, 0.48),
            (351, 0.36),
            (384, 0.44),
            (447, 0.3),
            (511, 0.5),
        ];
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes(ID_FILTER1_CUTOFF, POINTS);
        let plugin = process_with(&p, on.as_ptr(), automation.as_ptr(), 512);
        let initial = patch_parameters(&factory_patch())[0];
        let direct = direct_forge_automated_control(512, 0, initial, POINTS);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        stereo_bits(&plugin) == stereo_bits(&direct)
    }
}

#[test]
fn dense_sample_offset_automation_matches_shared_runtime_bit_exactly() {
    assert!(render_dense_cutoff_automation_comparison());
}

#[test]
fn sample_offset_performance_automation_matches_shared_runtime_bit_exactly() {
    for (control, passed) in [WHEEL, PRESSURE, BEND]
        .into_iter()
        .zip(render_performance_automation_batch())
    {
        assert!(passed, "performance control {control} automation diverged");
    }
}

#[test]
fn plugin_render_is_block_size_independent() {
    unsafe {
        let render = |block| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, block);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let mut left = Vec::new();
            let mut right = Vec::new();
            for chunk in 0..(1024 / block) {
                let (l, r) = process(&p, if chunk == 0 { on.as_ptr() } else { null_mut() }, block);
                left.extend(l);
                right.extend(r);
            }
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            (left, right)
        };
        let wide = render(1024);
        for block in [32, 64, 128, 256, 512] {
            assert_eq!(
                stereo_bits(&render(block)),
                stereo_bits(&wide),
                "block {block}"
            );
        }

        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = Vec::new();
        let mut right = Vec::new();
        let mut done = 0;
        let mut first = true;
        while done < 1024 {
            let block = [31, 65, 1, 127, 33, 251, 7][(done / 31) % 7].min(1024 - done) as i32;
            let (l, r) = process(&p, if first { on.as_ptr() } else { null_mut() }, block);
            first = false;
            done += block as usize;
            left.extend(l);
            right.extend(r);
        }
        assert_eq!((left, right), wide, "irregular changing block sizes");
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

struct Stream {
    bytes: RefCell<Vec<u8>>,
    position: Cell<usize>,
}

impl Stream {
    fn new() -> Self {
        Self {
            bytes: RefCell::new(Vec::new()),
            position: Cell::new(0),
        }
    }
}

impl Class for Stream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, buf: *mut c_void, n: i32, count: *mut i32) -> tresult {
        if buf.is_null() || n < 0 || count.is_null() {
            return kInvalidArgument;
        }
        let bytes = self.bytes.borrow();
        let available = bytes.len().saturating_sub(self.position.get());
        let n = (n as usize).min(available);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes[self.position.get()..].as_ptr(), buf.cast(), n);
            count.write(n as i32);
        }
        self.position.set(self.position.get() + n);
        if n == 0 && available == 0 {
            kResultFalse
        } else {
            kResultOk
        }
    }

    unsafe fn write(&self, buf: *mut c_void, n: i32, count: *mut i32) -> tresult {
        if buf.is_null() || n < 0 || count.is_null() {
            return kInvalidArgument;
        }
        let pos = self.position.get();
        let n = n as usize;
        let mut bytes = self.bytes.borrow_mut();
        if bytes.len() < pos + n {
            bytes.resize(pos + n, 0);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(buf.cast::<u8>(), bytes[pos..pos + n].as_mut_ptr(), n);
            count.write(n as i32);
        }
        self.position.set(pos + n);
        kResultOk
    }

    unsafe fn seek(&self, pos: i64, mode: i32, result: *mut i64) -> tresult {
        let len = self.bytes.borrow().len() as i64;
        let base = match mode {
            0 => 0,
            1 => self.position.get() as i64,
            2 => len,
            _ => return kInvalidArgument,
        };
        let next = base + pos;
        if !(0..=len).contains(&next) {
            return kResultFalse;
        }
        self.position.set(next as usize);
        if !result.is_null() {
            unsafe { result.write(next) };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut i64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        unsafe { pos.write(self.position.get() as i64) };
        kResultOk
    }
}

fn class_id_hex() -> String {
    #[cfg(not(target_os = "windows"))]
    {
        CLASS_ID
            .iter()
            .map(|byte| format!("{:02X}", *byte as u8))
            .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let bytes = CLASS_ID.map(|byte| byte as u8);
        let data1 = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let data2 = u16::from_le_bytes(bytes[4..6].try_into().unwrap());
        let data3 = u16::from_le_bytes(bytes[6..8].try_into().unwrap());
        let tail = bytes[8..]
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<String>();
        format!("{data1:08X}{data2:04X}{data3:04X}{tail}")
    }
}

fn write_vstpreset_container(component_state: &[u8], controller_state: &[u8]) -> Vec<u8> {
    const HEADER_LEN: usize = 48;
    let class_id = class_id_hex();
    assert_eq!(class_id.len(), 32);
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"VST3");
    bytes.extend_from_slice(&1i32.to_le_bytes());
    bytes.extend_from_slice(class_id.as_bytes());
    bytes.extend_from_slice(&0i64.to_le_bytes());
    assert_eq!(bytes.len(), HEADER_LEN);

    let component_offset = bytes.len() as i64;
    bytes.extend_from_slice(component_state);
    let component_size = bytes.len() as i64 - component_offset;
    let controller_offset = bytes.len() as i64;
    bytes.extend_from_slice(controller_state);
    let controller_size = bytes.len() as i64 - controller_offset;

    let list_offset = bytes.len() as i64;
    bytes[40..48].copy_from_slice(&list_offset.to_le_bytes());
    bytes.extend_from_slice(b"List");
    bytes.extend_from_slice(&2i32.to_le_bytes());
    for (id, offset, size) in [
        (*b"Comp", component_offset, component_size),
        (*b"Cont", controller_offset, controller_size),
    ] {
        bytes.extend_from_slice(&id);
        bytes.extend_from_slice(&offset.to_le_bytes());
        bytes.extend_from_slice(&size.to_le_bytes());
    }
    bytes
}

fn parse_vstpreset_container(bytes: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    if bytes.len() < 48 || &bytes[..4] != b"VST3" {
        return Err("missing VST3 preset header".into());
    }
    if i32::from_le_bytes(bytes[4..8].try_into().unwrap()) != 1 {
        return Err("unsupported preset container version".into());
    }
    if bytes[8..40] != *class_id_hex().as_bytes() {
        return Err("preset class ID does not match Forge".into());
    }
    let list_offset = i64::from_le_bytes(bytes[40..48].try_into().unwrap());
    if list_offset < 48 || list_offset as usize + 8 > bytes.len() {
        return Err("invalid chunk-list offset".into());
    }
    let list_offset = list_offset as usize;
    if &bytes[list_offset..list_offset + 4] != b"List" {
        return Err("missing chunk list".into());
    }
    let count = i32::from_le_bytes(bytes[list_offset + 4..list_offset + 8].try_into().unwrap());
    if !(1..=32).contains(&count) {
        return Err("invalid chunk count".into());
    }
    let entries_offset = list_offset + 8;
    let entries_len = count as usize * 20;
    if entries_offset + entries_len > bytes.len() {
        return Err("truncated chunk entries".into());
    }
    let mut component = None;
    let mut controller = None;
    for index in 0..count as usize {
        let entry = &bytes[entries_offset + index * 20..entries_offset + (index + 1) * 20];
        let offset = i64::from_le_bytes(entry[4..12].try_into().unwrap());
        let size = i64::from_le_bytes(entry[12..20].try_into().unwrap());
        let (Ok(offset), Ok(size)) = (usize::try_from(offset), usize::try_from(size)) else {
            return Err("chunk range is outside the preset".into());
        };
        let Some(end) = offset.checked_add(size) else {
            return Err("chunk range is outside the preset".into());
        };
        if end > bytes.len() {
            return Err("chunk range is outside the preset".into());
        }
        let chunk = bytes[offset..end].to_vec();
        match &entry[..4] {
            b"Comp" => component = Some(chunk),
            b"Cont" => controller = Some(chunk),
            _ => {}
        }
    }
    component
        .map(|component| (component, controller))
        .ok_or_else(|| "missing component state chunk".into())
}

fn stream_from_bytes(bytes: &[u8]) -> ComWrapper<Stream> {
    let stream = ComWrapper::new(Stream::new());
    stream.bytes.borrow_mut().extend_from_slice(bytes);
    stream
}

unsafe fn restore_vstpreset_container(
    component: &ComPtr<IComponent>,
    controller: &ComPtr<IEditController>,
    bytes: &[u8],
) -> Result<(), String> {
    let (component_state, controller_state) = parse_vstpreset_container(bytes)?;
    let component_stream = stream_from_bytes(&component_state);
    let component_ptr = component_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
    if unsafe { component.setState(component_ptr) } != kResultOk {
        return Err("component state rejected".into());
    }
    component_stream.position.set(0);
    if unsafe { controller.setComponentState(component_ptr) } != kResultOk {
        return Err("controller component-state handoff rejected".into());
    }
    if let Some(controller_state) = controller_state {
        let controller_stream = stream_from_bytes(&controller_state);
        let controller_ptr = controller_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        if unsafe { controller.setState(controller_ptr) } != kResultOk {
            return Err("controller state rejected".into());
        }
    }
    Ok(())
}

#[test]
fn vst3_preset_container_round_trip_restores_fresh_instance_bit_exactly() {
    unsafe {
        let source = instance();
        let source_ctrl = source.cast::<IEditController>().unwrap();
        assert_eq!(
            source_ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.25),
            kResultOk
        );
        assert_eq!(source_ctrl.setParamNormalized(ID_BEND, 0.75), kResultOk);

        let component_stream = ComWrapper::new(Stream::new());
        let component_ptr = component_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(source.getState(component_ptr), kResultOk);
        let controller_stream = ComWrapper::new(Stream::new());
        let controller_ptr = controller_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(source_ctrl.getState(controller_ptr), kResultOk);
        let component_state = component_stream.bytes.borrow().clone();
        let controller_state = controller_stream.bytes.borrow().clone();
        assert_eq!(component_state, controller_state);

        let preset = write_vstpreset_container(&component_state, &controller_state);
        assert_eq!(&preset[..4], b"VST3");
        assert_eq!(class_id_hex(), "52495A5A464F52474553594E00000001");
        assert_eq!(&preset[8..40], class_id_hex().as_bytes());
        let mut wrong_class = preset.clone();
        wrong_class[8] = b'0';
        assert!(parse_vstpreset_container(&wrong_class).is_err());
        let (parsed_component, parsed_controller) = parse_vstpreset_container(&preset).unwrap();
        assert_eq!(parsed_component, component_state);
        assert_eq!(
            parsed_controller.as_deref(),
            Some(controller_state.as_slice())
        );

        let restored = instance();
        let restored_ctrl = restored.cast::<IEditController>().unwrap();
        restore_vstpreset_container(&restored, &restored_ctrl, &preset).unwrap();
        assert_eq!(restored_ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        assert_eq!(restored_ctrl.getParamNormalized(ID_BEND), 0.75);

        let source_processor = source.cast::<IAudioProcessor>().unwrap();
        let restored_processor = restored.cast::<IAudioProcessor>().unwrap();
        prepare(&source, &source_processor, 256);
        prepare(&restored, &restored_processor, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let expected = process(&source_processor, on.as_ptr(), 256);
        let actual = process(&restored_processor, on.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&actual),
            stereo_bits(&expected),
            "VST3 preset-container restore diverged audibly"
        );

        let invalid = write_vstpreset_container(b"not json", &controller_state);
        let negative = instance();
        let negative_ctrl = negative.cast::<IEditController>().unwrap();
        assert_eq!(
            negative_ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.8),
            kResultOk
        );
        assert!(restore_vstpreset_container(&negative, &negative_ctrl, &invalid).is_err());
        assert_eq!(negative_ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.8);

        assert_eq!(source_processor.setProcessing(0), kResultOk);
        assert_eq!(restored_processor.setProcessing(0), kResultOk);
        assert_eq!(source.setActive(0), kResultOk);
        assert_eq!(restored.setActive(0), kResultOk);
        assert_eq!(negative.terminate(), kResultOk);
        assert_eq!(restored.terminate(), kResultOk);
        assert_eq!(source.terminate(), kResultOk);
    }
}

#[test]
fn checked_in_linux_vstpreset_fixture_restores_bit_exactly() {
    unsafe {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/preset-exchange/rain-chain-linux.vstpreset"
        );
        let preset = std::fs::read(path).unwrap();
        assert_eq!(preset.len(), 1624);
        assert_eq!(
            sha256_hex(&preset),
            "fb28b79ff4cf0a0096cceb693f9ec3f9994d1e830d59132441d6ce5bd0dea37e"
        );
        assert_eq!(&preset[..4], b"VST3");
        assert_eq!(&preset[8..40], class_id_hex().as_bytes());
        let (component_state, controller_state) = parse_vstpreset_container(&preset).unwrap();
        assert_eq!(component_state.len(), 764);
        assert_eq!(
            sha256_hex(&component_state),
            "c938c498ea7474c5873282f954a8f5af560963db787102da117b610771330ab7"
        );
        assert_eq!(
            controller_state.as_deref(),
            Some(component_state.as_slice())
        );

        let through_preset = instance();
        let preset_ctrl = through_preset.cast::<IEditController>().unwrap();
        restore_vstpreset_container(&through_preset, &preset_ctrl, &preset).unwrap();

        let direct = instance();
        let direct_ctrl = direct.cast::<IEditController>().unwrap();
        let direct_stream = stream_from_bytes(&component_state);
        let direct_ptr = direct_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(direct.setState(direct_ptr), kResultOk);
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        assert_eq!(
            preset_ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            direct_ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits()
        );
        assert_eq!(
            preset_ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            normalized_program(rain).to_bits()
        );

        let preset_processor = through_preset.cast::<IAudioProcessor>().unwrap();
        let direct_processor = direct.cast::<IAudioProcessor>().unwrap();
        prepare(&through_preset, &preset_processor, 256);
        prepare(&direct, &direct_processor, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let through_preset_audio = process(&preset_processor, on.as_ptr(), 256);
        let direct_audio = process(&direct_processor, on.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&through_preset_audio),
            stereo_bits(&direct_audio),
            "checked-in Linux VST3 preset fixture diverged from direct state restore"
        );

        assert_eq!(preset_processor.setProcessing(0), kResultOk);
        assert_eq!(direct_processor.setProcessing(0), kResultOk);
        assert_eq!(through_preset.setActive(0), kResultOk);
        assert_eq!(direct.setActive(0), kResultOk);
        assert_eq!(direct.terminate(), kResultOk);
        assert_eq!(through_preset.terminate(), kResultOk);
    }
}

#[test]
fn checked_in_legacy_flood_lock_vstpreset_matches_exact_and_legacy_state_audio() {
    unsafe {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/preset-exchange/flood-lock-legacy-linux.vstpreset"
        );
        let preset = std::fs::read(path).unwrap();
        assert_eq!(preset.len(), 1238);
        assert_eq!(
            sha256_hex(&preset),
            "906d0c973c0ee0d8e75c546cb91e0b7180562d1fcf002e4efc982a7457d3246a"
        );
        assert_eq!(&preset[..4], b"VST3");
        assert_eq!(&preset[8..40], class_id_hex().as_bytes());

        let exact_state = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/portable-state/states/presets/exact/001-flood-lock.json"
        ))
        .unwrap();
        let legacy_state = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/portable-state/states/presets/legacy/001-flood-lock.json"
        ))
        .unwrap();
        let (component_state, controller_state) = parse_vstpreset_container(&preset).unwrap();
        assert_eq!(component_state.len(), 571);
        assert_eq!(
            sha256_hex(&component_state),
            "698675b6b0dc49906c73cbba6b1fe7609e8e1f7902218a47593c409a61aef799"
        );
        assert_eq!(component_state, legacy_state);
        assert_eq!(
            controller_state.as_deref(),
            Some(legacy_state.as_slice()),
            "the legacy container must carry the same legacy component/controller chunks"
        );

        let through_preset = instance();
        let preset_ctrl = through_preset.cast::<IEditController>().unwrap();
        restore_vstpreset_container(&through_preset, &preset_ctrl, &preset).unwrap();
        let exact_direct = instance();
        assert_eq!(restore_state_bytes(&exact_direct, &exact_state), kResultOk);
        let legacy_direct = instance();
        assert_eq!(
            restore_state_bytes(&legacy_direct, &legacy_state),
            kResultOk
        );

        let flood = presets::ALL
            .iter()
            .position(|preset| preset.name == "Flood Lock")
            .unwrap();
        assert_eq!(
            preset_ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            normalized_program(flood).to_bits()
        );

        let preset_processor = through_preset.cast::<IAudioProcessor>().unwrap();
        let exact_processor = exact_direct.cast::<IAudioProcessor>().unwrap();
        let legacy_processor = legacy_direct.cast::<IAudioProcessor>().unwrap();
        prepare(&through_preset, &preset_processor, 256);
        prepare(&exact_direct, &exact_processor, 256);
        prepare(&legacy_direct, &legacy_processor, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let preset_audio = process(&preset_processor, on.as_ptr(), 256);
        let exact_audio = process(&exact_processor, on.as_ptr(), 256);
        let legacy_audio = process(&legacy_processor, on.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&preset_audio),
            stereo_bits(&exact_audio),
            "legacy Flood Lock .vstpreset diverged from exact session-state rendering"
        );
        assert_eq!(
            stereo_bits(&preset_audio),
            stereo_bits(&legacy_audio),
            "legacy Flood Lock .vstpreset diverged from legacy session-state rendering"
        );

        let mut wrong_class = preset.clone();
        wrong_class[8] = b'0';
        assert!(parse_vstpreset_container(&wrong_class).is_err());
        assert!(parse_vstpreset_container(&preset[..preset.len() - 1]).is_err());
        let mut invalid_chunk_count = preset.clone();
        let list_offset = i64::from_le_bytes(preset[40..48].try_into().unwrap()) as usize;
        invalid_chunk_count[list_offset + 4..list_offset + 8].copy_from_slice(&0i32.to_le_bytes());
        assert!(parse_vstpreset_container(&invalid_chunk_count).is_err());
        let malformed_component = write_vstpreset_container(b"not json", &legacy_state);
        let negative = instance();
        let negative_ctrl = negative.cast::<IEditController>().unwrap();
        assert_eq!(
            negative_ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.8),
            kResultOk
        );
        assert!(
            restore_vstpreset_container(&negative, &negative_ctrl, &malformed_component).is_err()
        );
        assert_eq!(
            negative_ctrl.getParamNormalized(ID_FILTER1_CUTOFF),
            0.8,
            "malformed preset-container component JSON must not partially restore"
        );

        assert_eq!(preset_processor.setProcessing(0), kResultOk);
        assert_eq!(exact_processor.setProcessing(0), kResultOk);
        assert_eq!(legacy_processor.setProcessing(0), kResultOk);
        assert_eq!(through_preset.setActive(0), kResultOk);
        assert_eq!(exact_direct.setActive(0), kResultOk);
        assert_eq!(legacy_direct.setActive(0), kResultOk);
        assert_eq!(negative.terminate(), kResultOk);
        assert_eq!(legacy_direct.terminate(), kResultOk);
        assert_eq!(exact_direct.terminate(), kResultOk);
        assert_eq!(through_preset.terminate(), kResultOk);
    }
}

#[test]
fn factory_selection_during_active_scalar_gesture_preserves_replacement() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        assert_eq!(
            edit.setComponentHandler(recorder.to_com_ptr::<IComponentHandler>().unwrap().as_ptr()),
            kResultOk
        );
        let wobble = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();
        let wobble_params = patch_parameters(&presets::ALL[wobble].patch_json());
        assert_eq!(plugin.host_select_factory_preset("Rain Chain"), kResultOk);
        recorder.0.borrow_mut().clear();

        let view = recording_editor(&plugin);
        assert_eq!(view.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view.change_scalar(0.62), kResultOk);
        assert_eq!(plugin.host_select_factory_preset("Wobble 1/8T"), kResultOk);
        assert_eq!(
            view.change_scalar(0.8),
            kResultFalse,
            "post-replacement drag motion must not write into the new factory patch"
        );
        assert_eq!(
            view.commit_scalar(),
            kResultFalse,
            "the pre-replacement transaction is stale, but it still must close its host gesture"
        );

        let scalar_events = recorder
            .0
            .borrow()
            .iter()
            .filter(|(_, id, _)| *id == ID_OSC1_POS)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(
            scalar_events
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 1, 2],
            "factory replacement must not strand or duplicate the active host gesture"
        );
        assert_eq!(scalar_events[1].2, 0.62);
        assert_eq!(
            scalar_events
                .iter()
                .filter(|(kind, _, _)| *kind == 2)
                .count(),
            1
        );
        assert_eq!(
            plugin.value(2).to_bits(),
            wobble_params[2].to_bits(),
            "stale pre-replacement drag state must not roll back or overwrite the selected patch"
        );
        assert_eq!(plugin.value(PROGRAM), normalized_program(wobble));
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn stale_gesture_host_race_matrix_keeps_one_balanced_gesture_and_authoritative_sound() {
    static SAME_BLOCK_UPDATE: [(i32, f64); 2] = [(0, 0.40), (32, 0.70)];
    static RESTART_BASELINE: [(i32, f64); 1] = [(0, 0.50)];
    unsafe {
        let rig = plugin_rig(64);
        let reference = plugin_rig(64);
        let index = param_index(ID_OSC1_POS).unwrap();
        let adapter = rig.plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultOk);
        let drag_value = rig.plugin.value(index);
        assert!((drag_value - 0.62).abs() < 1e-6);
        assert_eq!(
            rig.plugin.host_select_factory_preset("Rain Chain"),
            kResultOk
        );
        assert_eq!(
            reference.plugin.host_select_factory_preset("Rain Chain"),
            kResultOk
        );
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_one_balanced_osc1_gesture(&rig.recorder, drag_value);
        let rain = presets::ALL
            .iter()
            .find(|preset| preset.name == "Rain Chain")
            .unwrap();
        let rain_params = patch_parameters(&rain.patch_json());
        assert_eq!(
            rig.plugin.value(index).to_bits(),
            rain_params[index].to_bits()
        );
        assert_eq!(
            rig.render_note_bits(),
            reference.render_note_bits(),
            "replacement during an active drag must leave only the selected patch audible"
        );
        rig.shutdown();
        reference.shutdown();

        let rig = plugin_rig(64);
        let reference = plugin_rig(64);
        let adapter = rig.plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultOk);
        let drag_value = rig.plugin.value(index);
        let automation = changes(ID_OSC1_POS, &SAME_BLOCK_UPDATE);
        let reference_automation = changes(ID_OSC1_POS, &SAME_BLOCK_UPDATE);
        let _ = process_with(&rig.processor, null_mut(), automation.as_ptr(), 64);
        let _ = process_with(
            &reference.processor,
            null_mut(),
            reference_automation.as_ptr(),
            64,
        );
        assert_eq!(rig.plugin.value(index), 0.70);
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_one_balanced_osc1_gesture(&rig.recorder, drag_value);
        assert_eq!(
            rig.render_note_bits(),
            reference.render_note_bits(),
            "a same-block host update must own the audible value after the stale drag closes"
        );
        rig.shutdown();
        reference.shutdown();

        let rig = plugin_rig(64);
        let reference = plugin_rig(64);
        assert_eq!(rig.processor.setProcessing(0), kResultOk);
        assert_eq!(reference.processor.setProcessing(0), kResultOk);
        let adapter = rig.plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        assert_eq!(scalar.begin("osc1.pos"), kResultOk);
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultOk);
        let drag_value = rig.plugin.value(index);
        assert_eq!(rig.processor.setProcessing(1), kResultOk);
        assert_eq!(reference.processor.setProcessing(1), kResultOk);
        let automation = changes(ID_OSC1_POS, &RESTART_BASELINE);
        let reference_automation = changes(ID_OSC1_POS, &RESTART_BASELINE);
        let _ = process_with(&rig.processor, null_mut(), automation.as_ptr(), 64);
        let _ = process_with(
            &reference.processor,
            null_mut(),
            reference_automation.as_ptr(),
            64,
        );
        assert_eq!(rig.plugin.value(index), 0.50);
        assert_eq!(scalar.drag_osc1_position(0., -21.6, false), kResultFalse);
        assert_eq!(scalar.commit(), kResultFalse);
        drop(scalar);
        assert_one_balanced_osc1_gesture(&rig.recorder, drag_value);
        assert_eq!(
            rig.render_note_bits(),
            reference.render_note_bits(),
            "the first restarted host block must own the audible baseline over stopped-drag state"
        );
        rig.shutdown();
        reference.shutdown();
    }
}

#[test]
fn two_instance_session_reopen_reverse_order_partitions_match_same_history_pcm() {
    unsafe {
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let flood = presets::ALL
            .iter()
            .position(|preset| preset.name == "Flood Lock")
            .unwrap();
        let rain_params = patch_parameters(&presets::ALL[rain].patch_json());
        let flood_params = patch_parameters(&presets::ALL[flood].patch_json());
        let rig_a = plugin_rig(128);
        let rig_b = plugin_rig(128);
        assert_eq!(
            rig_a.plugin.host_select_factory_preset("Rain Chain"),
            kResultOk
        );
        assert_eq!(
            rig_b.plugin.host_select_factory_preset("Flood Lock"),
            kResultOk
        );
        let edit_b = rig_b.plugin.to_com_ptr::<IEditController>().unwrap();
        assert_eq!(
            edit_b.setParamNormalized(ID_FILTER1_CUTOFF, 0.35),
            kResultOk
        );
        assert_eq!(edit_b.setParamNormalized(ID_OSC2_LEVEL, 0.73), kResultOk);

        let saved_a = save_state_bytes(&rig_a.component);
        let saved_b = save_state_bytes(&rig_b.component);
        let partition_a = [17, 31, 64, 16];
        let partition_b = [128];
        assert_eq!(partition_a.iter().sum::<i32>(), 128);
        let expected_a = process_note_partitioned_bits(&rig_a.processor, &partition_a);
        let expected_b = process_note_partitioned_bits(&rig_b.processor, &partition_b);
        rig_a.shutdown();
        rig_b.shutdown();

        let restored_b = instance();
        let restored_a = instance();
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        let restored_edit_a = restored_a.cast::<IEditController>().unwrap();
        let restored_edit_b = restored_b.cast::<IEditController>().unwrap();
        assert_eq!(
            restored_edit_a
                .getParamNormalized(ID_PROGRAM_CHANGE)
                .to_bits(),
            normalized_program(rain).to_bits()
        );
        assert_eq!(
            restored_edit_b
                .getParamNormalized(ID_PROGRAM_CHANGE)
                .to_bits(),
            normalized_program(flood).to_bits()
        );
        assert_eq!(
            restored_edit_a
                .getParamNormalized(ID_FILTER1_CUTOFF)
                .to_bits(),
            rain_params[0].to_bits(),
            "the clean instance must reopen without the other instance's edit"
        );
        assert_eq!(
            restored_edit_b
                .getParamNormalized(ID_FILTER1_CUTOFF)
                .to_bits(),
            0.35f64.to_bits()
        );
        assert_eq!(
            restored_edit_b.getParamNormalized(ID_OSC2_LEVEL).to_bits(),
            0.73f64.to_bits()
        );
        assert_ne!(
            restored_edit_a.getParamNormalized(ID_OSC1_POS),
            restored_edit_b.getParamNormalized(ID_OSC1_POS),
            "clean Rain Chain and edited Flood Lock must remain independent"
        );
        assert_eq!(
            restored_edit_a.getParamNormalized(ID_OSC1_POS),
            rain_params[2]
        );
        assert_eq!(
            restored_edit_b.getParamNormalized(ID_OSC1_POS),
            flood_params[2]
        );

        let restored_processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let restored_processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &restored_processor_a, 64);
        prepare(&restored_b, &restored_processor_b, 128);
        assert_eq!(
            process_note_partitioned_bits(&restored_processor_a, &partition_a),
            expected_a,
            "reversed-order clean-instance restore must reproduce its same-history PCM"
        );
        assert_eq!(
            process_note_partitioned_bits(&restored_processor_b, &partition_b),
            expected_b,
            "reversed-order edited-instance restore must reproduce its same-history PCM"
        );

        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
    }
}

fn assert_canonical_reset_fade(actual: &(Vec<u32>, Vec<u32>), expected: &(Vec<u32>, Vec<u32>)) {
    const RESET_FRAMES: usize = 48; // 48 kHz / 1000, the canonical one-ms reset fade.
    for channel in 0..2 {
        let actual = if channel == 0 { &actual.0 } else { &actual.1 };
        let expected = if channel == 0 {
            &expected.0
        } else {
            &expected.1
        };
        assert_eq!(actual.len(), expected.len());
        assert!(actual.len() > RESET_FRAMES);
        for frame in 0..RESET_FRAMES {
            let incoming = f32::from_bits(expected[frame]);
            let predicted = if frame + 1 == RESET_FRAMES {
                incoming
            } else {
                (f64::from(incoming) * ((frame + 1) as f64 / RESET_FRAMES as f64)) as f32
            };
            assert_eq!(
                actual[frame],
                predicted.to_bits(),
                "channel {channel} frame {frame} must be the canonical zero-based reset fade"
            );
        }
        assert_eq!(
            actual[RESET_FRAMES..],
            expected[RESET_FRAMES..],
            "channel {channel} must be bit-exact after the bounded reset transition"
        );
    }
}

#[test]
fn warm_reverse_restore_after_deactivation_uses_canonical_reset_transition() {
    unsafe {
        let clean_source = plugin_rig(64);
        let clean_state = save_state_bytes(&clean_source.component);
        clean_source.shutdown();

        let edited_source = plugin_rig(64);
        let edited_edit = edited_source
            .plugin
            .to_com_ptr::<IEditController>()
            .unwrap();
        assert_eq!(
            edited_edit.setParamNormalized(ID_FILTER1_CUTOFF, 0.35),
            kResultOk
        );
        assert_eq!(edited_edit.setParamNormalized(ID_OSC1_POS, 0.72), kResultOk);
        assert_eq!(
            edited_edit.setParamNormalized(ID_OSC2_LEVEL, 0.73),
            kResultOk
        );
        let edited_state = save_state_bytes(&edited_source.component);
        edited_source.shutdown();

        let fresh_clean = instance();
        assert_eq!(restore_state_bytes(&fresh_clean, &clean_state), kResultOk);
        let fresh_clean_processor = fresh_clean.cast::<IAudioProcessor>().unwrap();
        prepare(&fresh_clean, &fresh_clean_processor, 64);
        let expected_clean = process_note_partitioned_bits(&fresh_clean_processor, &[64, 64]);
        terminate_instance(&fresh_clean);

        let fresh_edited = instance();
        assert_eq!(restore_state_bytes(&fresh_edited, &edited_state), kResultOk);
        let fresh_edited_processor = fresh_edited.cast::<IAudioProcessor>().unwrap();
        prepare(&fresh_edited, &fresh_edited_processor, 64);
        let expected_edited = process_note_partitioned_bits(&fresh_edited_processor, &[64, 64]);
        terminate_instance(&fresh_edited);

        let warm_clean = instance();
        let warm_clean_processor = warm_clean.cast::<IAudioProcessor>().unwrap();
        prepare(&warm_clean, &warm_clean_processor, 64);
        process_note_partitioned_bits(&warm_clean_processor, &[64, 64]);
        assert_eq!(warm_clean_processor.setProcessing(0), kResultOk);
        assert_eq!(warm_clean.setActive(0), kResultOk);
        assert_eq!(restore_state_bytes(&warm_clean, &edited_state), kResultOk);
        prepare(&warm_clean, &warm_clean_processor, 64);
        assert_canonical_reset_fade(
            &process_note_partitioned_bits(&warm_clean_processor, &[64, 64]),
            &expected_edited,
        );
        terminate_instance(&warm_clean);

        let warm_edited = instance();
        assert_eq!(restore_state_bytes(&warm_edited, &edited_state), kResultOk);
        let warm_edited_processor = warm_edited.cast::<IAudioProcessor>().unwrap();
        prepare(&warm_edited, &warm_edited_processor, 64);
        process_note_partitioned_bits(&warm_edited_processor, &[64, 64]);
        assert_eq!(warm_edited_processor.setProcessing(0), kResultOk);
        assert_eq!(warm_edited.setActive(0), kResultOk);
        assert_eq!(restore_state_bytes(&warm_edited, &clean_state), kResultOk);
        prepare(&warm_edited, &warm_edited_processor, 64);
        assert_canonical_reset_fade(
            &process_note_partitioned_bits(&warm_edited_processor, &[64, 64]),
            &expected_clean,
        );
        terminate_instance(&warm_edited);
    }
}

#[test]
fn two_instance_factory_modified_sessions_recall_independent_patches_and_audio() {
    unsafe {
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let flood = presets::ALL
            .iter()
            .position(|preset| preset.name == "Flood Lock")
            .unwrap();
        let wobble = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();

        let plugin_a = ComWrapper::new(Plugin::new());
        let plugin_b = ComWrapper::new(Plugin::new());
        let component_a = plugin_a.to_com_ptr::<IComponent>().unwrap();
        let component_b = plugin_b.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component_a.initialize(null_mut()), kResultOk);
        assert_eq!(component_b.initialize(null_mut()), kResultOk);
        let processor_a = plugin_a.to_com_ptr::<IAudioProcessor>().unwrap();
        let processor_b = plugin_b.to_com_ptr::<IAudioProcessor>().unwrap();
        prepare(&component_a, &processor_a, 256);
        prepare(&component_b, &processor_b, 256);
        let edit_a = plugin_a.to_com_ptr::<IEditController>().unwrap();
        let edit_b = plugin_b.to_com_ptr::<IEditController>().unwrap();
        let recorder_a = ComWrapper::new(RecordingComponentHandler::default());
        let recorder_b = ComWrapper::new(RecordingComponentHandler::default());
        assert_eq!(
            edit_a.setComponentHandler(
                recorder_a
                    .to_com_ptr::<IComponentHandler>()
                    .unwrap()
                    .as_ptr()
            ),
            kResultOk
        );
        assert_eq!(
            edit_b.setComponentHandler(
                recorder_b
                    .to_com_ptr::<IComponentHandler>()
                    .unwrap()
                    .as_ptr()
            ),
            kResultOk
        );

        assert_eq!(plugin_a.host_select_factory_preset("Rain Chain"), kResultOk);
        assert_eq!(plugin_b.host_select_factory_preset("Flood Lock"), kResultOk);
        let rain_params = patch_parameters(&presets::ALL[rain].patch_json());
        let flood_params = patch_parameters(&presets::ALL[flood].patch_json());
        assert_eq!(plugin_a.value(PROGRAM), normalized_program(rain));
        assert_eq!(plugin_b.value(PROGRAM), normalized_program(flood));
        assert_eq!(plugin_a.value(2), rain_params[2]);
        assert_eq!(plugin_b.value(0), flood_params[0]);
        recorder_a.0.borrow_mut().clear();
        recorder_b.0.borrow_mut().clear();

        let view_a = recording_editor(&plugin_a);
        let view_b = recording_editor(&plugin_b);
        assert_eq!(view_a.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view_a.change_scalar(0.62), kResultOk);
        assert_eq!(view_a.commit_scalar(), kResultOk);
        assert_eq!(view_b.begin_scalar("filter1.cutoff"), kResultOk);
        assert_eq!(view_b.change_scalar(0.35), kResultOk);
        assert_eq!(view_b.commit_scalar(), kResultOk);
        assert_eq!(
            recorder_a
                .0
                .borrow()
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 1, 2],
            "instance A scalar edit must be one balanced host gesture"
        );
        assert_eq!(
            recorder_b
                .0
                .borrow()
                .iter()
                .map(|(kind, _, _)| *kind)
                .collect::<Vec<_>>(),
            [0, 1, 2],
            "instance B scalar edit must be one balanced host gesture"
        );
        assert!(
            recorder_a
                .0
                .borrow()
                .iter()
                .all(|(_, id, _)| *id == ID_OSC1_POS)
        );
        assert!(
            recorder_b
                .0
                .borrow()
                .iter()
                .all(|(_, id, _)| *id == ID_FILTER1_CUTOFF)
        );
        assert_eq!(
            edit_b.setParamNormalized(ID_OSC2_LEVEL, 0.73),
            kResultOk,
            "host automation must be able to modify the independent factory patch"
        );

        assert_eq!(
            plugin_a.host_select_factory_preset("Wobble 1/8T"),
            kResultOk
        );
        let wobble_params = patch_parameters(&presets::ALL[wobble].patch_json());
        assert_eq!(plugin_a.value(PROGRAM), normalized_program(wobble));
        assert_eq!(
            plugin_a.value(2).to_bits(),
            wobble_params[2].to_bits(),
            "switching factory selections must replace the prior edited patch"
        );
        assert_eq!(view_a.begin_scalar("osc1.pos"), kResultOk);
        assert_eq!(view_a.change_scalar(0.66), kResultOk);
        assert_eq!(view_a.commit_scalar(), kResultOk);

        let saved_a = save_state_bytes(&component_a);
        let saved_b = save_state_bytes(&component_b);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let expected_a = stereo_bits(&process(&processor_a, on.as_ptr(), 256));
        let expected_b = stereo_bits(&process(&processor_b, on.as_ptr(), 256));

        let restored_a = instance();
        let restored_b = instance();
        assert_eq!(restore_state_bytes(&restored_a, &saved_a), kResultOk);
        assert_eq!(restore_state_bytes(&restored_b, &saved_b), kResultOk);
        let restored_edit_a = restored_a.cast::<IEditController>().unwrap();
        let restored_edit_b = restored_b.cast::<IEditController>().unwrap();
        assert_eq!(
            restored_edit_a
                .getParamNormalized(ID_PROGRAM_CHANGE)
                .to_bits(),
            normalized_program(wobble).to_bits()
        );
        assert_eq!(
            restored_edit_b
                .getParamNormalized(ID_PROGRAM_CHANGE)
                .to_bits(),
            normalized_program(flood).to_bits()
        );
        assert_eq!(restored_edit_a.getParamNormalized(ID_OSC1_POS), 0.66);
        assert_eq!(restored_edit_b.getParamNormalized(ID_FILTER1_CUTOFF), 0.35);
        assert_eq!(restored_edit_b.getParamNormalized(ID_OSC2_LEVEL), 0.73);
        assert_ne!(
            restored_edit_a.getParamNormalized(ID_OSC1_POS),
            restored_edit_b.getParamNormalized(ID_OSC1_POS),
            "independent instances must not share modified scalar state"
        );

        let restored_processor_a = restored_a.cast::<IAudioProcessor>().unwrap();
        let restored_processor_b = restored_b.cast::<IAudioProcessor>().unwrap();
        prepare(&restored_a, &restored_processor_a, 256);
        prepare(&restored_b, &restored_processor_b, 256);
        let recalled_a = stereo_bits(&process(&restored_processor_a, on.as_ptr(), 256));
        let recalled_b = stereo_bits(&process(&restored_processor_b, on.as_ptr(), 256));
        assert_eq!(recalled_a, expected_a, "instance A recalled audio diverged");
        assert_eq!(recalled_b, expected_b, "instance B recalled audio diverged");
        assert_ne!(
            recalled_a, recalled_b,
            "independent recalled patches rendered identically"
        );

        assert_eq!(processor_a.setProcessing(0), kResultOk);
        assert_eq!(processor_b.setProcessing(0), kResultOk);
        assert_eq!(restored_processor_a.setProcessing(0), kResultOk);
        assert_eq!(restored_processor_b.setProcessing(0), kResultOk);
        terminate_instance(&restored_a);
        terminate_instance(&restored_b);
        terminate_instance(&component_a);
        terminate_instance(&component_b);
    }
}

#[test]
fn factory_browser_status_survives_two_instance_session_reopen() {
    unsafe {
        let clean_source = ComWrapper::new(Plugin::new());
        let modified_source = ComWrapper::new(Plugin::new());
        let clean_component = clean_source.to_com_ptr::<IComponent>().unwrap();
        let modified_component = modified_source.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(clean_component.initialize(null_mut()), kResultOk);
        assert_eq!(modified_component.initialize(null_mut()), kResultOk);
        let clean_edit = clean_source.to_com_ptr::<IEditController>().unwrap();
        let modified_edit = modified_source.to_com_ptr::<IEditController>().unwrap();
        let handler_recorders = [clean_edit.clone(), modified_edit.clone()]
            .into_iter()
            .map(|edit| {
                let recorder = ComWrapper::new(RecordingComponentHandler::default());
                assert_eq!(
                    edit.setComponentHandler(
                        recorder.to_com_ptr::<IComponentHandler>().unwrap().as_ptr()
                    ),
                    kResultOk
                );
                recorder
            })
            .collect::<Vec<_>>();

        assert_eq!(
            clean_source.host_select_factory_preset("Rain Chain"),
            kResultOk
        );
        assert_eq!(
            modified_source.host_select_factory_preset("Flood Lock"),
            kResultOk
        );
        assert_eq!(
            modified_edit.setParamNormalized(ID_FILTER1_CUTOFF, 0.35),
            kResultOk
        );
        assert_eq!(
            modified_edit.setParamNormalized(ID_OSC2_LEVEL, 0.73),
            kResultOk
        );

        let clean_state = save_state_bytes(&clean_component);
        let modified_state = save_state_bytes(&modified_component);
        terminate_instance(&clean_component);
        terminate_instance(&modified_component);

        let clean = ComWrapper::new(Plugin::new());
        let modified = ComWrapper::new(Plugin::new());
        let clean_component = clean.to_com_ptr::<IComponent>().unwrap();
        let modified_component = modified.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(clean_component.initialize(null_mut()), kResultOk);
        assert_eq!(modified_component.initialize(null_mut()), kResultOk);
        assert_eq!(
            restore_state_bytes(&clean_component, &clean_state),
            kResultOk
        );
        assert_eq!(
            restore_state_bytes(&modified_component, &modified_state),
            kResultOk
        );
        let clean_view = recording_editor(&clean);
        let modified_view = recording_editor(&modified);
        assert_eq!(
            clean_view
                .test_factory_status()
                .map(|(_, factory, edit)| (factory, edit)),
            Some(("Factory".to_string(), "Saved patch".to_string()))
        );
        assert_eq!(
            modified_view
                .test_factory_status()
                .map(|(_, factory, edit)| (factory, edit)),
            Some(("Modified".to_string(), "Saved patch".to_string()))
        );
        terminate_instance(&clean_component);
        terminate_instance(&modified_component);
        drop(handler_recorders);
    }
}

fn automation_id_value_snapshot(edit: &ComPtr<IEditController>) -> Vec<(ParamID, u64)> {
    unsafe {
        assert_eq!(edit.getParameterCount(), PARAM_COUNT as i32);
        (0..PARAM_COUNT as i32)
            .map(|index| {
                let mut info: ParameterInfo = zeroed();
                assert_eq!(edit.getParameterInfo(index, &mut info), kResultOk);
                (info.id, edit.getParamNormalized(info.id).to_bits())
            })
            .collect()
    }
}

#[cfg(target_os = "linux")]
struct HiddenRestoreTwoViewValidation {
    preopen_ids_match_source: bool,
    preopen_values_match_source: bool,
    postopen_ids_match_source: bool,
    postopen_values_match_source: bool,
    postplay_values_match_source: bool,
    view_open_host_event_count: usize,
    distinct_view_handles: bool,
    first_notes_audible: bool,
    first_notes_bit_exact: bool,
    source_fingerprint: String,
    restored_fingerprint: String,
    frames: usize,
}

#[cfg(target_os = "linux")]
fn validate_hidden_restore_two_views() -> HiddenRestoreTwoViewValidation {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let frames = 256;
        let source = ComWrapper::new(Plugin::new());
        let source_component = source.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(source_component.initialize(null_mut()), kResultOk);
        let source_edit = source.to_com_ptr::<IEditController>().unwrap();
        let flood = presets::ALL
            .iter()
            .position(|preset| preset.name == "Flood Lock")
            .unwrap();
        assert_eq!(
            source_edit.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(flood)),
            kResultOk
        );
        for (id, value) in [
            (ID_FILTER1_CUTOFF, 0.35),
            (ID_OSC2_LEVEL, 0.73),
            (ID_WHEEL, 0.40),
            (ID_PRESSURE, 0.60),
            (ID_BEND, 0.75),
        ] {
            assert_eq!(source_edit.setParamNormalized(id, value), kResultOk);
        }
        let source_snapshot = automation_id_value_snapshot(&source_edit);
        let saved = save_state_bytes(&source_component);

        let source_processor = source.to_com_ptr::<IAudioProcessor>().unwrap();
        prepare(&source_component, &source_processor, frames);
        let source_events = ComWrapper::new(Events(vec![note_on(1, 60, 0.8), note_on(1, 64, 0.9)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let source_output = process(&source_processor, source_events.as_ptr(), frames);
        let source_fingerprint = stereo_fingerprint(&source_output.0, &source_output.1);
        terminate_instance(&source_component);

        let restored = ComWrapper::new(Plugin::new());
        let restored_component = restored.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(restored_component.initialize(null_mut()), kResultOk);
        let restored_edit = restored.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(
            restored_edit.setComponentHandler(handler.as_ptr()),
            kResultOk
        );

        let restore_stream = stream_from_bytes(&saved);
        let restore_ptr = restore_stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(
            restored_component.setState(restore_ptr),
            kResultOk,
            "hidden component restore must succeed before any editor view exists"
        );
        restore_stream.position.set(0);
        assert_eq!(
            restored_edit.setComponentState(restore_ptr),
            kResultOk,
            "hidden controller component-state handoff must succeed before any editor view exists"
        );
        let preopen_snapshot = automation_id_value_snapshot(&restored_edit);
        let preopen_ids_match_source = preopen_snapshot
            .iter()
            .map(|(id, _)| *id)
            .eq(source_snapshot.iter().map(|(id, _)| *id));
        let preopen_values_match_source = preopen_snapshot
            .iter()
            .map(|(_, value)| *value)
            .eq(source_snapshot.iter().map(|(_, value)| *value));

        let restored_processor = restored.to_com_ptr::<IAudioProcessor>().unwrap();
        prepare(&restored_component, &restored_processor, frames);
        let raw_view1 = restored_edit.createView(ViewType::kEditor);
        let raw_view2 = restored_edit.createView(ViewType::kEditor);
        assert!(!raw_view1.is_null());
        assert!(!raw_view2.is_null());
        assert_ne!(raw_view1, raw_view2);
        let view1 = ComPtr::<IPlugView>::from_raw(raw_view1).unwrap();
        let view2 = ComPtr::<IPlugView>::from_raw(raw_view2).unwrap();
        let parent = native_test_parent();
        let parent_handle = parent.handle() as *mut c_void;
        assert_eq!(view1.attached(parent_handle, editor_platform()), kResultOk);
        assert_eq!(view2.attached(parent_handle, editor_platform()), kResultOk);
        let postopen_snapshot = automation_id_value_snapshot(&restored_edit);
        let postopen_ids_match_source = postopen_snapshot
            .iter()
            .map(|(id, _)| *id)
            .eq(source_snapshot.iter().map(|(id, _)| *id));
        let postopen_values_match_source = postopen_snapshot
            .iter()
            .map(|(_, value)| *value)
            .eq(source_snapshot.iter().map(|(_, value)| *value));
        let view_open_host_event_count = recorder.0.borrow().len();

        let restored_events =
            ComWrapper::new(Events(vec![note_on(1, 60, 0.8), note_on(1, 64, 0.9)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
        let restored_output = process(&restored_processor, restored_events.as_ptr(), frames);
        let restored_fingerprint = stereo_fingerprint(&restored_output.0, &restored_output.1);
        let first_notes_audible = restored_output
            .0
            .iter()
            .chain(&restored_output.1)
            .any(|sample| sample.abs() > 1e-6);
        let first_notes_bit_exact = stereo_bits(&source_output) == stereo_bits(&restored_output);
        let postplay_snapshot = automation_id_value_snapshot(&restored_edit);
        let postplay_values_match_source = postplay_snapshot
            .iter()
            .map(|(_, value)| *value)
            .eq(source_snapshot.iter().map(|(_, value)| *value));

        assert_eq!(view2.removed(), kResultOk);
        assert_eq!(view1.removed(), kResultOk);
        terminate_instance(&restored_component);
        HiddenRestoreTwoViewValidation {
            preopen_ids_match_source,
            preopen_values_match_source,
            postopen_ids_match_source,
            postopen_values_match_source,
            postplay_values_match_source,
            view_open_host_event_count,
            distinct_view_handles: true,
            first_notes_audible,
            first_notes_bit_exact,
            source_fingerprint,
            restored_fingerprint,
            frames: frames as usize,
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn hidden_session_restore_then_two_views_preserve_automation_ids_and_first_notes() {
    let validation = validate_hidden_restore_two_views();
    assert!(
        validation.preopen_ids_match_source && validation.postopen_ids_match_source,
        "hidden restore or two-view open changed the host automation ID map"
    );
    assert!(
        validation.preopen_values_match_source
            && validation.postopen_values_match_source
            && validation.postplay_values_match_source,
        "hidden restore, two-view open or first playback changed restored parameter values"
    );
    assert_eq!(
        validation.view_open_host_event_count, 0,
        "opening restored views must not emit automation writeback or undo gestures"
    );
    assert!(validation.distinct_view_handles);
    assert!(
        validation.first_notes_audible,
        "restored first-note chord was not audible"
    );
    assert!(
        validation.first_notes_bit_exact,
        "restored first-note chord diverged: source {} restored {}",
        validation.source_fingerprint, validation.restored_fingerprint
    );
}

#[test]
fn session_state_round_trip_preserves_patch_and_parameters() {
    unsafe {
        let stream = ComWrapper::new(Stream::new());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.25), kResultOk);
        assert_eq!(ctrl.setParamNormalized(ID_BEND, 0.75), kResultOk);
        assert_eq!(c.getState(ptr), kResultOk);
        assert_eq!(ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.8), kResultOk);
        assert_eq!(ctrl.setParamNormalized(ID_BEND, 0.5), kResultOk);
        stream.position.set(0);
        assert_eq!(ctrl.setComponentState(ptr), kResultOk);
        assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        assert_eq!(ctrl.getParamNormalized(ID_BEND), 0.75);

        stream.position.set(0);
        let other = instance();
        assert_eq!(other.setState(ptr), kResultOk);
        let other_ctrl = other.cast::<IEditController>().unwrap();
        assert_eq!(other_ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        assert_eq!(other_ctrl.getParamNormalized(ID_BEND), 0.75);

        let pa = c.cast::<IAudioProcessor>().unwrap();
        let pb = other.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &pa, 256);
        prepare(&other, &pb, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let a = process(&pa, on.as_ptr(), 256);
        let b = process(&pb, on.as_ptr(), 256);
        assert_eq!(a, b, "restored session audio differs");
        assert_eq!(pa.setProcessing(0), kResultOk);
        assert_eq!(pb.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(other.setActive(0), kResultOk);
        assert_eq!(other.terminate(), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn session_state_is_self_contained_when_preset_reference_disappears() {
    unsafe {
        let mut json: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
        json["preset"] = serde_json::json!("Factory reference removed or renamed");
        json["set"]["filter1.cutoff"] = serde_json::json!(0.2);
        let patch = serde_json::to_string(&json).unwrap();
        let params = patch_parameters(&patch);
        let migrated_params = params;
        let state = serde_json::json!({
            "version": 1,
            "patch": patch,
            "params": migrated_params[..PARAM_COUNT - 1],
        });
        let stream = ComWrapper::new(Stream::new());
        stream
            .bytes
            .borrow_mut()
            .extend_from_slice(serde_json::to_string(&state).unwrap().as_bytes());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();

        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.setComponentState(ptr), kResultOk);
        assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.2);
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let plugin = process(&p, on.as_ptr(), 256);
        let direct = direct_forge_patch_at(&serde_json::to_string(&json).unwrap(), 256, 0);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&direct),
            "self-contained restored patch diverged"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn raw_self_contained_patch_missing_reference_and_invalid_envelope_audit() {
    unsafe {
        let mut patch_value = serde_json::json!({
            "version": 1,
            "set": {
                "osc1.table": "Basic",
                "osc1.pos": 0.72,
                "osc1.level": 0.4,
                "filter1.cutoff": 0.5,
                "filter1.resonance": 0.2,
                "env1.sustain": 1.0
            },
            "route": [{
                "slot": 3,
                "source": "velocity",
                "dest": "osc1.pos",
                "depth": 0.2
            }]
        });
        assert!(patch_value.get("preset").is_none());
        let raw_patch = patch_value.to_string();
        let params = patch_parameters(&raw_patch);
        let raw_state = encode_session_state(&raw_patch, params, RecipeStateClass::Exact)
            .unwrap()
            .into_bytes();
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(restore_state_bytes(&c, &raw_state), kResultOk);
        assert_eq!(
            save_state_bytes(&c),
            raw_state,
            "a raw self-contained patch without provenance must round-trip byte-exactly"
        );
        let processor = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &processor, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let direct = direct_forge_patch_at(&raw_patch, 256, 0);
        assert_eq!(
            stereo_bits(&process(&processor, on.as_ptr(), 256)),
            stereo_bits(&direct),
            "the raw embedded sound must render without any named-program lookup"
        );

        patch_value["preset"] = serde_json::json!("No Such Program");
        let missing_reference_patch = patch_value.to_string();
        let missing_reference_state =
            encode_session_state(&missing_reference_patch, params, RecipeStateClass::Exact)
                .unwrap()
                .into_bytes();
        assert_eq!(
            restore_state_bytes(&c, &missing_reference_state),
            kResultOk,
            "an absent catalog reference must not reject or replace the embedded sound"
        );
        assert_eq!(save_state_bytes(&c), missing_reference_state);
        let before_negative = save_state_bytes(&c);

        let mut invalid_envelope: serde_json::Value =
            serde_json::from_slice(&missing_reference_state).unwrap();
        invalid_envelope.as_object_mut().unwrap().remove("params");
        assert_eq!(
            restore_state_bytes(
                &c,
                serde_json::to_vec(&invalid_envelope).unwrap().as_slice()
            ),
            kResultFalse,
            "an invalid session envelope must reject before mutation"
        );
        assert_eq!(save_state_bytes(&c), before_negative);

        let label_only_patch = serde_json::json!({
            "version": 1,
            "preset": "No Such Program"
        })
        .to_string();
        let label_only_state = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "patch": label_only_patch,
            "params": params,
        }))
        .unwrap();
        assert_eq!(
            restore_state_bytes(&c, &label_only_state),
            kResultFalse,
            "a named program label without embedded program data must not be synthesized"
        );
        assert_eq!(save_state_bytes(&c), before_negative);

        for (key, value) in [
            ("env1.attack", serde_json::json!(1.5)),
            ("env1.decay", serde_json::json!("fast")),
            ("env1.retrigger", serde_json::json!("never")),
        ] {
            let mut invalid_envelope_patch = patch_value.clone();
            invalid_envelope_patch["set"][key] = value;
            let invalid_envelope_state = serde_json::to_vec(&serde_json::json!({
                "version": 1,
                "patch": invalid_envelope_patch.to_string(),
                "params": params,
            }))
            .unwrap();
            assert_eq!(
                restore_state_bytes(&c, &invalid_envelope_state),
                kResultFalse,
                "invalid envelope control {key} must reject before mutation"
            );
            assert_eq!(save_state_bytes(&c), before_negative);
        }
        assert_eq!(
            ctrl.getParamNormalized(ID_OSC1_POS),
            params[2],
            "negative envelope/program inputs must preserve the embedded scalar state"
        );
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn component_state_restore_is_allowed_while_active_and_processing() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 256);

        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let patch = presets::ALL[rain].patch_json();
        let mut params = patch_parameters(&patch);
        params[PROGRAM] = normalized_program(rain);
        let state = encode_session_state(&patch, params, RecipeStateClass::Exact).unwrap();
        let stream = ComWrapper::new(Stream::new());
        stream
            .bytes
            .borrow_mut()
            .extend_from_slice(state.as_bytes());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();

        assert_eq!(c.setState(ptr), kResultOk);
        assert_eq!(
            ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            normalized_program(rain).to_bits()
        );
        assert_eq!(
            ctrl.getParamNormalized(ID_FILTER1_CUTOFF).to_bits(),
            patch_parameters(&patch)[0].to_bits()
        );

        let reference = instance();
        let reference_processor = reference.cast::<IAudioProcessor>().unwrap();
        let reference_ctrl = reference.cast::<IEditController>().unwrap();
        assert_eq!(
            reference_ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(rain)),
            kResultOk
        );
        prepare(&reference, &reference_processor, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let restored = process(&p, on.as_ptr(), 256);
        let expected = process(&reference_processor, on.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&restored),
            stereo_bits(&expected),
            "active/processing state restore diverged from direct factory recall"
        );

        stream.bytes.borrow_mut().clear();
        stream.bytes.borrow_mut().extend_from_slice(b"not json");
        stream.position.set(0);
        assert_eq!(c.setState(ptr), kResultFalse);
        assert_eq!(
            ctrl.getParamNormalized(ID_PROGRAM_CHANGE).to_bits(),
            normalized_program(rain).to_bits(),
            "invalid active/processing state replaced the current program"
        );

        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(reference_processor.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(reference.setActive(0), kResultOk);
        assert_eq!(reference.terminate(), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn invalid_session_state_is_rejected_without_replacing_current_patch() {
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.25), kResultOk);
        for bytes in [
            b"not json".as_slice(),
            br#"{"version":2,"patch":"{}","params":[]}"#.as_slice(),
            br#"{"version":1,"patch":"not json","params":[0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.5,0.0,0.0]}"#.as_slice(),
        ] {
            let stream = ComWrapper::new(Stream::new());
            stream.bytes.borrow_mut().extend_from_slice(bytes);
            let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
            assert_eq!(ctrl.setComponentState(ptr), kResultFalse);
            assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        }
        let stream = ComWrapper::new(Stream::new());
        stream
            .bytes
            .borrow_mut()
            .extend_from_slice(vec![b'x'; 160_000].as_slice());
        let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
        assert_eq!(ctrl.setComponentState(ptr), kResultFalse);
        assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn compiled_shared_object_loads_and_renders_through_host_abi() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let build = std::process::Command::new("cargo")
        .args(["build", "--locked"])
        .current_dir(manifest)
        .output()
        .expect("run cargo build");
    assert!(
        build.status.success(),
        "cargo build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let path = nested_cargo_target_dir().join("debug/libforge_vst3.so");
    unsafe {
        let library = libloading::Library::new(path).expect("load Forge shared object");
        let entry: libloading::Symbol<unsafe extern "system" fn() -> *mut IPluginFactory> =
            library.get(b"GetPluginFactory\0").expect("factory export");
        let factory = ComPtr::from_raw(entry()).expect("factory object");
        let c = instance_from_factory(factory);
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (left, right) = process(&p, on.as_ptr(), 256);
        assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

struct Queue(u32, Vec<(i32, f64)>);
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 {
        self.0
    }
    unsafe fn getPointCount(&self) -> i32 {
        self.1.len() as i32
    }
    unsafe fn getPoint(&self, i: i32, offset: *mut i32, value: *mut f64) -> tresult {
        let Some(&(frame, v)) = self.1.get(i as usize) else {
            return kResultFalse;
        };
        unsafe {
            offset.write(frame);
            value.write(v);
        }
        kResultOk
    }
    unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
        kNotImplemented
    }
}

struct Changes(Vec<ComPtr<IParamValueQueue>>);
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue {
        self.0
            .get(usize::try_from(i).unwrap_or(usize::MAX))
            .map_or(null_mut(), |queue| queue.as_ptr())
    }
    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut i32) -> *mut IParamValueQueue {
        null_mut()
    }
}

fn changes_many(queues: &[(u32, &'static [(i32, f64)])]) -> ComPtr<IParameterChanges> {
    let queues = queues
        .iter()
        .map(|&(id, points)| {
            ComWrapper::new(Queue(id, points.to_vec()))
                .to_com_ptr()
                .unwrap()
        })
        .collect();
    ComWrapper::new(Changes(queues)).to_com_ptr().unwrap()
}

fn changes(id: u32, points: &'static [(i32, f64)]) -> ComPtr<IParameterChanges> {
    changes_many(&[(id, points)])
}

fn owned_changes(id: u32, points: Vec<(i32, f64)>) -> ComPtr<IParameterChanges> {
    let queues = vec![ComWrapper::new(Queue(id, points)).to_com_ptr().unwrap()];
    ComWrapper::new(Changes(queues)).to_com_ptr().unwrap()
}

unsafe fn flush_zero_frame_param(
    processor: &ComPtr<IAudioProcessor>,
    id: u32,
    points: &'static [(i32, f64)],
) {
    unsafe {
        let automation = changes(id, points);
        let mut data = ProcessData {
            numSamples: 0,
            numOutputs: 0,
            outputs: null_mut(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(processor.process(&mut data), kResultOk);
    }
}

fn process_with(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    input_changes: *mut IParameterChanges,
    frames: i32,
) -> (Vec<f32>, Vec<f32>) {
    unsafe {
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: frames,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events,
            inputParameterChanges: input_changes,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        (left, right)
    }
}

fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32
}

#[test]
fn parameter_queue_drives_sample_accurate_sustain_and_panic() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 512);
        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.), note_off(64, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let sustain_on = changes(ID_SUSTAIN, &[(0, 1.)]);
        let (left, right) = process_with(&p, notes.as_ptr(), sustain_on.as_ptr(), 512);
        assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));
        assert_eq!(ctrl.getParamNormalized(ID_SUSTAIN), 1.);

        let sustained_early = energy(&left[100..150]);
        let sustained_late = energy(&left[400..500]);
        assert!(
            sustained_late > sustained_early * 0.5,
            "sustained energy fell early: {sustained_early} -> {sustained_late}"
        );

        let sustain_off = changes(ID_SUSTAIN, &[(0, 0.)]);
        let _ = process_with(&p, null_mut(), sustain_off.as_ptr(), 128);
        let panic = changes(ID_PANIC, &[(0, 0.)]);
        let (muted_l, muted_r) = process_with(&p, null_mut(), panic.as_ptr(), 512);
        let peak = muted_l[256..]
            .iter()
            .chain(&muted_r[256..])
            .fold(0f32, |a, b| a.max(b.abs()));
        assert!(peak < 0.0001, "post-panic peak {peak}");
        assert_eq!(ctrl.getParamNormalized(ID_PANIC), 0.);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn automation_flush_preserves_mid_block_control_write_without_queued_point() {
    let params = std::array::from_fn::<AtomicU64, PARAM_COUNT, _>(|_| AtomicU64::new(0));
    let index = param_index(ID_OSC1_POS).unwrap();
    params[index].store(0.2f64.to_bits(), Relaxed);
    let mut automation = AutomationBlock::new();
    automation.reset(&params);

    // Simulate the control-thread write arriving after the audio block captured
    // its initial values. Unqueued parameters have no writeback load/store pair
    // at all, so no interleaving can overwrite the gesture; it becomes the next
    // block's baseline.
    params[index].store(0.8f64.to_bits(), Relaxed);
    crate::flush_automation_params(&params, &automation, 128);
    assert_eq!(f64::from_bits(params[index].load(Relaxed)), 0.8);

    // Explicit host automation still wins for the block it describes.
    params[index].store(0.2f64.to_bits(), Relaxed);
    automation.reset(&params);
    automation.push(index, 0, 0.9, 128);
    params[index].store(0.8f64.to_bits(), Relaxed);
    crate::flush_automation_params(&params, &automation, 128);
    assert_eq!(f64::from_bits(params[index].load(Relaxed)), 0.9);
}

#[test]
fn replacement_generation_never_receives_outgoing_automation_writeback() {
    for frames in [0, 128] {
        let plugin = ComWrapper::new(Plugin::new());
        let index = param_index(ID_FILTER1_CUTOFF).unwrap();
        let outgoing = unsafe { &*plugin.exchange.generation_ptr() }.params.clone();
        let mut automation = AutomationBlock::new();
        automation.reset(&outgoing.values);
        automation.push(index, 0, 0.9375, frames);

        // Publication can happen while the outgoing render generation is in the
        // middle of a block. The controller immediately sees the replacement bank,
        // but this block's writeback remains captured with the outgoing render.
        assert!(plugin.select_factory_preset("Rain Chain"));
        let replacement = plugin.control.lock().unwrap().current_params.clone();
        assert!(!Arc::ptr_eq(&outgoing, &replacement));
        // A deliberate control edit after publication belongs to the replacement
        // generation even before audio reaches the swap boundary.
        assert_eq!(plugin.host_perform_edit(index, 0.62), kResultFalse);

        crate::flush_automation_params(&outgoing.values, &automation, frames);
        assert_eq!(f64::from_bits(outgoing.values[index].load(Relaxed)), 0.9375);
        assert_ne!(0.62, 0.9375);
        assert_eq!(
            f64::from_bits(replacement.values[index].load(Relaxed)),
            0.62,
            "outgoing frames={frames} writeback reached replacement generation"
        );
    }
}

#[test]
fn zero_frame_bufferless_process_flushes_parameter_queues() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 256);
        let automation = changes(ID_FILTER1_CUTOFF, &[(0, 0.25)]);
        let mut data = ProcessData {
            numSamples: 0,
            numOutputs: 0,
            outputs: null_mut(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        assert_eq!(ctrl.getParamNormalized(ID_FILTER1_CUTOFF), 0.25);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn zero_frame_bufferless_process_queues_program_change_off_audio() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 256);
        let automation = changes(ID_PROGRAM_CHANGE, &[(0, 1.)]);
        let mut data = ProcessData {
            numSamples: 0,
            numOutputs: 0,
            outputs: null_mut(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        let last = normalized_program(program_count() - 1);
        assert!(
            wait_for_program(&ctrl, last),
            "zero-frame queue-only program change was not prepared"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn zero_frame_bufferless_process_applies_zero_valued_panic() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (left, _) = process(&p, notes.as_ptr(), 512);
        assert!(left.iter().any(|x| x.abs() > 0.001));

        let panic = changes(ID_PANIC, &[(0, 0.)]);
        let mut data = ProcessData {
            numSamples: 0,
            numOutputs: 0,
            outputs: null_mut(),
            inputParameterChanges: panic.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        let (muted_l, muted_r) = process(&p, null_mut(), 512);
        let peak = muted_l[256..]
            .iter()
            .chain(&muted_r[256..])
            .fold(0f32, |a, b| a.max(b.abs()));
        assert!(peak < 0.0001, "post-flush panic peak {peak}");
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn unsorted_host_events_are_ordered_without_changing_same_sample_order() {
    unsafe {
        let render = |ordered: bool| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 256);
            let mut events = vec![note_on(1, 60, 1.), note_off(64, 60)];
            if !ordered {
                events.reverse();
            }
            let list = ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let rendered = process(&p, list.as_ptr(), 256);
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            rendered
        };
        assert_eq!(stereo_bits(&render(false)), stereo_bits(&render(true)));
    }
}

#[test]
fn same_sample_host_event_order_is_preserved() {
    unsafe {
        let render = |events| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 256);
            let list = ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let rendered = process(&p, list.as_ptr(), 256);
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            rendered
        };
        let off_then_on = render(vec![note_off(1, 60), note_on(1, 60, 1.)]);
        let on_then_off = render(vec![note_on(1, 60, 1.), note_off(1, 60)]);
        assert_ne!(off_then_on, on_then_off);
        assert!(
            energy(&off_then_on.0[100..]) > energy(&on_then_off.0[100..]),
            "same-sample input order was not preserved"
        );
    }
}

#[test]
fn all_notes_off_releases_but_all_sound_off_panics() {
    unsafe {
        let render_action = |id, include_action: bool| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let _ = process(&p, notes.as_ptr(), 64);
            let rendered = if include_action {
                let action = changes(id, &[(0, 0.)]);
                process_with(&p, null_mut(), action.as_ptr(), 512)
            } else {
                process(&p, null_mut(), 512)
            };
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            rendered
        };
        let held = render_action(ID_ALL_NOTES_OFF, false);
        let released = render_action(ID_ALL_NOTES_OFF, true);
        let panicked = render_action(ID_PANIC, true);
        assert_ne!(held, released, "all-notes-off did not release the voice");
        let released_tail = energy(&released.0[100..300]);
        let panic_tail = energy(&panicked.0[300..500]);
        assert!(
            released_tail > 0.000001,
            "missing release tail {released_tail}"
        );
        assert!(
            panic_tail < 0.000001,
            "all-sound-off tail remained {panic_tail}"
        );
    }
}

#[test]
fn oversize_events_are_instance_local_and_suspend_resume_restores_normal_operation() {
    unsafe {
        let stressed = instance();
        let peer = instance();
        let stressed_processor = stressed.cast::<IAudioProcessor>().unwrap();
        let peer_processor = peer.cast::<IAudioProcessor>().unwrap();
        prepare(&stressed, &stressed_processor, 256);
        prepare(&peer, &peer_processor, 256);

        let note = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let stressed_start = process(&stressed_processor, note.as_ptr(), 256);
        let peer_start = process(&peer_processor, note.as_ptr(), 256);
        assert!(stressed_start.0.iter().any(|sample| sample.abs() > 0.001));

        let oversize = ComWrapper::new(Events(
            (0..300)
                .map(|index| note_off_id(1 + index % 128, 64, 1_000 + index))
                .collect(),
        ))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let _stressed_overflow = process(&stressed_processor, oversize.as_ptr(), 256);
        let peer_during_overflow = process(&peer_processor, null_mut(), 256);

        let mut peer_left = peer_start.0.clone();
        peer_left.extend_from_slice(&peer_during_overflow.0);
        let mut peer_right = peer_start.1.clone();
        peer_right.extend_from_slice(&peer_during_overflow.1);
        let reference = direct_forge(512);
        assert_eq!(
            stereo_bits(&(peer_left, peer_right)),
            stereo_bits(&reference),
            "an oversize event list on one instance must not alter or reset its peer"
        );
        assert!(
            peer_during_overflow
                .0
                .iter()
                .chain(&peer_during_overflow.1)
                .any(|sample| sample.abs() > 0.001),
            "peer voice must remain live while the other instance handles overflow"
        );

        for (component, processor) in [(&stressed, &stressed_processor), (&peer, &peer_processor)] {
            assert_eq!(processor.setProcessing(0), kResultOk);
            assert_eq!(component.setActive(0), kResultOk);
        }
        prepare(&stressed, &stressed_processor, 256);
        prepare(&peer, &peer_processor, 256);

        let stressed_resumed = process(&stressed_processor, note.as_ptr(), 256);
        let peer_resumed = process(&peer_processor, note.as_ptr(), 256);
        for (name, audio) in [("stressed", &stressed_resumed), ("peer", &peer_resumed)] {
            assert!(
                audio
                    .0
                    .iter()
                    .chain(&audio.1)
                    .all(|sample| sample.is_finite())
                    && audio
                        .0
                        .iter()
                        .chain(&audio.1)
                        .any(|sample| sample.abs() > 0.001),
                "{name} instance must render normal finite audio after suspend/resume"
            );
        }
        let mut banks = RecipeBanks::default();
        let resumed_reference =
            direct_forge_live_with_banks(&factory_patch(), 256, 0, 48000, 60, 1., &mut banks, true);
        assert_eq!(
            stereo_bits(&peer_resumed),
            stereo_bits(&resumed_reference),
            "peer must remain bit-identical after suspend/resume"
        );

        for (component, processor) in [(&stressed, &stressed_processor), (&peer, &peer_processor)] {
            assert_eq!(processor.setProcessing(0), kResultOk);
            assert_eq!(component.setActive(0), kResultOk);
            assert_eq!(component.terminate(), kResultOk);
        }
    }
}

#[test]
fn distinct_note_ids_overlap_and_instances_are_independent() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let events = ComWrapper::new(Events(vec![
            note_on_id(1, 60, 11, 1.),
            note_on_id(1, 60, 12, 0.5),
            note_off_id(96, 60, 11),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let released_overlap = process(&p, events.as_ptr(), 512);
        let (left, right) = released_overlap.clone();
        assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));
        let late = energy(&left[300..500]);
        assert!(late > 0.000001, "second note-id voice missing: {late}");
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(p.setProcessing(1), kResultOk);
        let held_events = ComWrapper::new(Events(vec![
            note_on_id(1, 60, 11, 1.),
            note_on_id(1, 60, 12, 0.5),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let held_overlap = process(&p, held_events.as_ptr(), 512);
        assert_ne!(
            released_overlap, held_overlap,
            "note-ID-specific release did not alter the overlapping voices"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let a = instance();
        let b = instance();
        let pa = a.cast::<IAudioProcessor>().unwrap();
        let pb = b.cast::<IAudioProcessor>().unwrap();
        prepare(&a, &pa, 256);
        prepare(&b, &pb, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let first = process(&pa, on.as_ptr(), 256);
        let silent = process(&pb, null_mut(), 256);
        assert!(first.0.iter().any(|x| x.abs() > 0.001));
        assert!(silent.0.iter().chain(&silent.1).all(|x| *x == 0.));
        assert_eq!(pa.setProcessing(0), kResultOk);
        assert_eq!(pb.setProcessing(0), kResultOk);
        assert_eq!(a.setActive(0), kResultOk);
        assert_eq!(b.setActive(0), kResultOk);
        assert_eq!(a.terminate(), kResultOk);
        assert_eq!(b.terminate(), kResultOk);
    }
}

fn process_with_context_and_changes(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    input_changes: *mut IParameterChanges,
    frames: i32,
    context: &mut ProcessContext,
) -> (Vec<f32>, Vec<f32>) {
    unsafe {
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: frames,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events,
            inputParameterChanges: input_changes,
            processContext: context,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        assert_eq!(p.process(&mut data), kResultOk);
        (left, right)
    }
}

fn process_with_context(
    p: &ComPtr<IAudioProcessor>,
    events: *mut IEventList,
    frames: i32,
    context: &mut ProcessContext,
) -> (Vec<f32>, Vec<f32>) {
    process_with_context_and_changes(p, events, null_mut(), frames, context)
}

const OFFLINE_RANGE_STEPS: &[(i64, u32, f64)] = &[
    (20, ID_FILTER1_CUTOFF, 0.2),
    (150, ID_OSC1_POS, 0.25),
    (299, ID_OSC1_POS, 0.7),
    (300, ID_FILTER1_CUTOFF, 0.85),
    (301, ID_OSC1_POS, 0.45),
    (723, ID_OSC1_POS, 0.9),
    (724, ID_FILTER1_CUTOFF, 0.3),
];

const OFFLINE_RANGE_NOTES: &[(i64, bool, i16, i32, f32)] = &[
    (40, true, 60, 21, 0.8),
    (300, true, 64, 22, 0.6),
    (500, false, 64, 22, 0.),
    (900, false, 60, 21, 0.),
];

struct OfflineStepAutomation<'a> {
    current: [f64; PARAM_COUNT],
    steps: &'a [(i64, u32, f64)],
}

impl OfflineStepAutomation<'_> {
    fn new(steps: &[(i64, u32, f64)]) -> OfflineStepAutomation<'_> {
        OfflineStepAutomation {
            current: patch_parameters(&factory_patch()),
            steps,
        }
    }

    fn changes_for(&mut self, start: i64, frames: i32) -> Option<ComPtr<IParameterChanges>> {
        let end = start + i64::from(frames);
        let mut queues: Vec<(u32, Vec<(i32, f64)>)> = Vec::new();
        for &(at, id, value) in self
            .steps
            .iter()
            .filter(|(at, ..)| (start..end).contains(at))
        {
            let Some(index) = param_index(id) else {
                continue;
            };
            let offset = (at - start) as i32;
            let queue_index = queues
                .iter()
                .position(|(queue_id, _)| *queue_id == id)
                .unwrap_or_else(|| {
                    queues.push((id, Vec::new()));
                    queues.len() - 1
                });
            let points = &mut queues[queue_index].1;
            let prior = self.current[index];
            // Match the native host's exact step conversion: preserve the
            // prior value through the sample before the edge, never ramp it.
            if offset > 0 && prior.is_finite() && prior != value {
                points.push((offset - 1, prior));
            }
            points.push((offset, value));
            self.current[index] = value;
        }
        if queues.is_empty() {
            return None;
        }
        let queues: Vec<(u32, &'static [(i32, f64)])> = queues
            .into_iter()
            .map(|(id, points)| (id, Box::leak(points.into_boxed_slice()) as &'static _))
            .collect();
        Some(changes_many(&queues))
    }
}

fn offline_range_events(start: i64, frames: i32) -> Option<ComPtr<IEventList>> {
    let end = start + i64::from(frames);
    let events: Vec<_> = OFFLINE_RANGE_NOTES
        .iter()
        .filter(|(at, ..)| (start..end).contains(at))
        .map(|&(at, on, pitch, note_id, velocity)| {
            let offset = (at - start) as i32;
            if on {
                note_on_id(offset, pitch, note_id, velocity)
            } else {
                note_off_id(offset, pitch, note_id)
            }
        })
        .collect();
    if events.is_empty() {
        None
    } else {
        Some(
            ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap(),
        )
    }
}

fn render_offline_range_segments(
    segments: &[(i64, i32)],
    capture_start: i64,
    steps: &[(i64, u32, f64)],
) -> Stereo {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare_custom(&c, &p, 128, 48000., ProcessModes_::kOffline);
        let mut automation = OfflineStepAutomation::new(steps);
        let mut all_left = Vec::new();
        let mut all_right = Vec::new();
        let mut expected = 0;
        for &(start, frames) in segments {
            assert_eq!(start, expected, "offline range segments must be contiguous");
            let events = offline_range_events(start, frames);
            let changes = automation.changes_for(start, frames);
            let mut context =
                continuous_transport_context(start, transport_music_at(start, 120.), 120.);
            let output = process_with_context_and_changes(
                &p,
                events.as_ref().map_or(null_mut(), |events| events.as_ptr()),
                changes
                    .as_ref()
                    .map_or(null_mut(), |changes| changes.as_ptr()),
                frames,
                &mut context,
            );
            if start >= capture_start {
                all_left.extend(output.0);
                all_right.extend(output.1);
            }
            expected = start + i64::from(frames);
        }
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        (all_left, all_right)
    }
}

fn offline_complete_segments() -> Vec<(i64, i32)> {
    (0..1024).step_by(128).map(|start| (start, 128)).collect()
}

fn offline_shifted_segments(start: i64, end: i64) -> Vec<(i64, i32)> {
    let mut segments: Vec<(i64, i32)> = vec![(0, 128), (128, 128)];
    segments.push((256, (start - 256) as i32));
    let mut at = start;
    while at < end {
        let frames = (end - at).min(128) as i32;
        segments.push((at, frames));
        at += i64::from(frames);
    }
    segments
}

#[test]
fn offline_nonzero_render_ranges_match_complete_song_at_automation_boundaries() {
    let complete =
        render_offline_range_segments(&offline_complete_segments(), 0, OFFLINE_RANGE_STEPS);
    assert!(
        complete
            .0
            .iter()
            .chain(&complete.1)
            .any(|sample| sample.abs() > 0.001),
        "the complete offline comparison must render audible output"
    );
    let mut without_start_step = OFFLINE_RANGE_STEPS.to_vec();
    for step in &mut without_start_step {
        if step.0 == 300 && step.1 == ID_FILTER1_CUTOFF {
            step.2 = 0.2;
        }
    }
    let without_start =
        render_offline_range_segments(&offline_complete_segments(), 0, &without_start_step);
    assert_ne!(
        stereo_bits(&(complete.0[300..724].to_vec(), complete.1[300..724].to_vec(),)),
        stereo_bits(&(
            without_start.0[300..724].to_vec(),
            without_start.1[300..724].to_vec(),
        )),
        "the exact range-start cutoff step must be audible in the comparison"
    );

    for &(start, end) in &[(300, 724), (301, 725)] {
        let range = render_offline_range_segments(
            &offline_shifted_segments(start, end),
            start,
            OFFLINE_RANGE_STEPS,
        );
        let len = usize::try_from(end - start).unwrap();
        let expected = (
            complete.0[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()].to_vec(),
            complete.1[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()].to_vec(),
        );
        assert_eq!(range.0.len(), len);
        assert_eq!(
            stereo_bits(&range),
            stereo_bits(&expected),
            "nonzero offline range {start}..{end} diverged at an automation boundary"
        );
    }
}

fn render_process_mode_batch() -> Vec<bool> {
    unsafe {
        let direct = direct_forge(256);
        [
            ProcessModes_::kRealtime,
            ProcessModes_::kOffline,
            ProcessModes_::kPrefetch,
        ]
        .into_iter()
        .map(|mode| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare_custom(&c, &p, 256, 48000., mode);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let plugin = process(&p, on.as_ptr(), 256);
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            stereo_bits(&plugin) == stereo_bits(&direct)
        })
        .collect()
    }
}

#[test]
fn realtime_prefetch_and_offline_modes_match_shared_runtime_bit_exactly() {
    for (mode, passed) in ["realtime", "offline", "prefetch"]
        .into_iter()
        .zip(render_process_mode_batch())
    {
        assert!(passed, "{mode} mode diverged");
    }
}

#[test]
fn sample_rate_changes_and_offline_mode_render_finite_forge_audio() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        for (index, (rate, mode)) in [
            (44100., ProcessModes_::kRealtime),
            (88200., ProcessModes_::kOffline),
            (96000., ProcessModes_::kRealtime),
            (192000., ProcessModes_::kPrefetch),
        ]
        .into_iter()
        .enumerate()
        {
            if index != 0 {
                assert_eq!(p.setProcessing(0), kResultOk);
                assert_eq!(c.setActive(0), kResultOk);
            }
            prepare_custom(&c, &p, 256, rate, mode);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let (left, right) = process(&p, on.as_ptr(), 256);
            assert!(
                left.iter().chain(&right).all(|x| x.is_finite()),
                "non-finite at {rate} mode {mode}"
            );
            assert!(
                left.iter().chain(&right).any(|x| x.abs() > 0.0001),
                "silent at {rate} mode {mode}"
            );
        }
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn host_tempo_changes_tempo_synced_modulation() {
    unsafe {
        let render = |tempo| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let mut context: ProcessContext = zeroed();
            context.state = states_and_flags_to_ffi(
                ProcessContext_::StatesAndFlags_::kPlaying
                    | ProcessContext_::StatesAndFlags_::kTempoValid,
            );
            context.sampleRate = 48000.;
            context.tempo = tempo;
            let rendered = process_with_context(&p, on.as_ptr(), 512, &mut context);
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            rendered
        };
        assert_ne!(render(120.), render(240.));
    }
}

#[test]
fn plugin_tempo_change_transport_matches_shared_runtime_bit_exactly() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        let mut first_context = continuous_transport_context(0, 0., 120.);
        let (first_left, first_right) =
            process_with_context(&p, null_mut(), 64, &mut first_context);
        let music64 = 64. * 120. / (60. * 48000.);
        let on = ComWrapper::new(Events(vec![note_on(11, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut second_context = continuous_transport_context(64, music64, 140.);
        let (second_left, second_right) =
            process_with_context(&p, on.as_ptr(), 64, &mut second_context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let plugin = (
            [first_left, second_left].concat(),
            [first_right, second_right].concat(),
        );

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&factory_patch()).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        node.set_live_transport(120., 0, 0.);
        let positions: Vec<_> = (0..64).collect();
        let mut direct_left = vec![0.; 64];
        let mut direct_right = vec![0.; 64];
        node.render_live(
            &positions,
            &[],
            &mut direct_left,
            &mut direct_right,
            &mut (),
        );
        node.set_live_transport(140., 64, music64);
        let positions: Vec<_> = (64..128).collect();
        let events = [LiveEvent {
            sample: 11,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        }];
        let mut next_left = vec![0.; 64];
        let mut next_right = vec![0.; 64];
        node.render_live(
            &positions,
            &events,
            &mut next_left,
            &mut next_right,
            &mut (),
        );
        direct_left.extend(next_left);
        direct_right.extend(next_right);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&(direct_left, direct_right))
        );
    }
}

#[test]
fn audio_callback_performs_no_heap_allocation_or_deallocation() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.), note_off(128, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes(
            ID_FILTER1_CUTOFF,
            &[(0, 0.2), (64, 0.9), (128, 0.4), (192, 0.8)],
        );
        let program_automation = changes(ID_PROGRAM_CHANGE, &[(0, 0.)]);
        let mut left = vec![0.; 256];
        let mut right = vec![0.; 256];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 256,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: notes.as_ptr(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(p.process(&mut data), kResultOk);
            data.inputEvents = null_mut();
            data.inputParameterChanges = program_automation.as_ptr();
            assert_eq!(p.process(&mut data), kResultOk);
        });
        assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));
        drop(program_automation);
        drop(automation);
        drop(notes);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn audition_audio_callback_performs_no_heap_allocation_or_deallocation() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let rig = plugin_rig(256);
        let view = recording_editor(&rig.plugin);
        let token = view
            .test_audition_begin_latch()
            .expect("audition no-allocation fixture must open a hold");
        assert!(view.test_audition_release_token(token));
        assert!(view.test_audition_compare());

        let mut left = vec![0.; 256];
        let mut right = vec![0.; 256];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 256,
            numOutputs: 1,
            outputs: &mut output,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            for _ in 0..3 {
                assert_eq!(rig.processor.process(&mut data), kResultOk);
            }
        });
        rig.shutdown();
    }
}

#[test]
fn prepared_handoff_is_applied_on_callback_and_retired_off_callback() {
    unsafe {
        let plugin = Plugin::new();
        let mut setup: ProcessSetup = zeroed();
        setup.symbolicSampleSize = FLOAT;
        setup.maxSamplesPerBlock = 256;
        setup.sampleRate = 48000.;
        assert_eq!(plugin.setupProcessing(&mut setup), kResultOk);
        assert!(plugin.exchange.has_published());
        assert_eq!(plugin.setActive(1), kResultOk);
        assert_eq!(plugin.setProcessing(1), kResultOk);
        let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = vec![0.; 256];
        let mut right = vec![0.; 256];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 256,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(plugin.process(&mut data), kResultOk);
        });
        assert!(!plugin.exchange.has_published());
        assert_eq!(
            plugin.exchange.retired_count(),
            1,
            "exactly one outgoing generation awaited retirement"
        );
        assert_eq!(plugin.setProcessing(0), kResultOk);
        assert_eq!(plugin.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
        assert_eq!(plugin.exchange.retired_count(), 0);
    }
}

#[test]
fn dense_generation_replacements_apply_without_callback_allocation_and_reclaim_off_callback() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        prepare(&component, &processor, 64);
        let events = ComWrapper::new(Events(vec![
            note_on(1, 60, 1.),
            note_on(17, 64, 0.75),
            note_off(33, 60),
            note_off(49, 64),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let automation = changes(
            ID_FILTER1_CUTOFF,
            &[(0, 0.2), (16, 0.9), (32, 0.4), (48, 0.8)],
        );
        let mut left = vec![0.; 64];
        let mut right = vec![0.; 64];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 64,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: events.as_ptr(),
            inputParameterChanges: automation.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };

        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(processor.process(&mut data), kResultOk);
        });
        assert!(!plugin.exchange.has_published());
        assert_eq!(plugin.exchange.retired_count(), 1);

        for round in 0..12 {
            let first = if round % 2 == 0 {
                "Rain Chain"
            } else {
                "Flood Lock"
            };
            assert!(plugin.select_factory_preset(first));
            if round == 0 {
                assert!(plugin.select_factory_preset("Wobble 1/8T"));
            }
            assert!(
                plugin.exchange.has_published(),
                "control selection must leave a prepared generation for the next block"
            );
            assert_eq!(
                plugin.exchange.retired_count(),
                0,
                "control selection must reclaim the prior retired generation before publishing"
            );
            rizz_engine::alloc_guard::assert_no_alloc(|| {
                assert_eq!(processor.process(&mut data), kResultOk);
            });
            assert!(left.iter().chain(&right).all(|x| x.is_finite()));
            assert!(!plugin.exchange.has_published());
            assert_eq!(
                plugin.exchange.retired_count(),
                1,
                "each dense adoption must queue exactly one outgoing generation"
            );
            let expected = if round == 0 { "Wobble 1/8T" } else { first };
            let patch: serde_json::Value =
                serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
            assert_eq!(
                patch["preset"],
                serde_json::json!(expected),
                "control-visible patch must remain the newest prepared selection"
            );
            let program = presets::ALL
                .iter()
                .position(|preset| preset.name == expected)
                .unwrap();
            let active_generation = &*plugin.exchange.generation_ptr();
            let active_program =
                f64::from_bits(active_generation.params.values[PROGRAM].load(Relaxed));
            assert_eq!(
                active_program.to_bits(),
                normalized_program(program).to_bits(),
                "a superseded unconsumed prepared generation must not be adopted later"
            );
        }
        drop(automation);
        drop(events);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
        assert_eq!(plugin.exchange.retired_count(), 0);
    }
}

#[test]
fn generation_retirement_ring_stays_bounded_through_reclaim_publication_interleaving() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        prepare(&component, &processor, 64);
        let mut left = vec![0.; 64];
        let mut right = vec![0.; 64];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 64,
            numOutputs: 1,
            outputs: &mut output,
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(processor.process(&mut data), kResultOk);
        });
        assert_eq!(plugin.exchange.retired_count(), 1);

        let prepare_program = |control: &mut ControlState, program: usize| {
            let preset = &presets::ALL[program];
            let patch = preset.patch_json();
            let mut params = patch_parameters(&patch);
            params[PROGRAM] = normalized_program(program);
            let values = std::array::from_fn(|index| normalized(index, params[index]));
            let prepared = control
                .prepare_generation(&patch, values)
                .expect("factory replacement generation");
            (patch, prepared)
        };
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let wobble = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();
        let ((rain_patch, rain_prepared), (wobble_patch, wobble_prepared)) = {
            let mut control = plugin.control.lock().unwrap();
            (
                prepare_program(&mut control, rain),
                prepare_program(&mut control, wobble),
            )
        };
        {
            let mut control = plugin.control.lock().unwrap();
            control.patch_json = rain_patch;
            control.dirty = true;
            plugin.exchange.publish(&mut control, rain_prepared);
        }

        // A serialized control operation reclaims before its expensive preparation.
        // While that preparation is conceptually still off the audio lane, the
        // already-published Rain Chain generation is adopted at a block boundary.
        plugin.exchange.reclaim_retired();
        assert_eq!(plugin.exchange.retired_count(), 0);
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(processor.process(&mut data), kResultOk);
        });
        assert_eq!(plugin.exchange.retired_count(), 1);

        // The newer publication can then be adopted before any further control
        // operation runs, filling both bounded retirement slots without an
        // audio-thread drop. The next control operation must reclaim them first.
        {
            let mut control = plugin.control.lock().unwrap();
            control.patch_json = wobble_patch;
            control.dirty = true;
            plugin.exchange.publish(&mut control, wobble_prepared);
        }
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(processor.process(&mut data), kResultOk);
        });
        assert_eq!(plugin.exchange.retired_count(), 2);
        assert!(plugin.select_factory_preset("Flood Lock"));
        assert_eq!(
            plugin.exchange.retired_count(),
            0,
            "the next serialized control publication must reclaim both slots before preparing"
        );
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(processor.process(&mut data), kResultOk);
        });
        assert_eq!(plugin.exchange.retired_count(), 1);
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
        assert_eq!(plugin.exchange.retired_count(), 0);
    }
}

#[test]
fn processing_teardown_retires_held_notes_before_restart() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (left, _) = process(&p, on.as_ptr(), 256);
        assert!(left.iter().any(|x| x.abs() > 0.001));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(p.setProcessing(1), kResultOk);
        let (silent_l, silent_r) = process(&p, null_mut(), 256);
        assert!(
            silent_l[64..]
                .iter()
                .chain(&silent_r[64..])
                .all(|x| x.abs() < 0.0001),
            "held note survived processing reset"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn sustained_route_recall_replacement_restart_matches_clean_instance() {
    unsafe {
        let patch = sparse_adjacent_mapping_patch("Wobble 1/8T");
        let bound = RecipeBanks::default().bind(&patch).unwrap();
        let route = bound.routes[4].expect("edited route-bearing patch slot 5");
        assert!(matches!(route.source, Source::Env(3)));
        assert!(matches!(route.via, Some(Source::Macro(8))));
        assert_eq!(route.dest, control_id("osc2.pos").unwrap());
        assert_eq!(route.depth, 0.5);
        let state_bytes = interchange_state_bytes(&patch);
        let expected_osc2 = patch_parameters(&patch)[param_index(ID_OSC2_POS).unwrap()];

        let history_events = || {
            ComWrapper::new(Events(vec![
                note_on_id(1, 60, 10, 0.8),
                note_off_id(128, 60, 10),
                note_on_id(160, 64, 11, 0.9),
                note_off_id(224, 64, 11),
            ]))
        };
        let render_restart = |p: &ComPtr<IAudioProcessor>| {
            let events = history_events();
            let events = events.to_com_ptr::<IEventList>().unwrap();
            let mut first_context = continuous_transport_context(0, 0., 120.);
            let first = process_with_context(p, events.as_ptr(), 256, &mut first_context);
            let mut second_context =
                continuous_transport_context(256, transport_music_at(256, 120.), 120.);
            let second = process_with_context(p, null_mut(), 256, &mut second_context);
            ([first.0, second.0].concat(), [first.1, second.1].concat())
        };

        let recalled = instance();
        let recalled_processor = recalled.cast::<IAudioProcessor>().unwrap();
        let recalled_controller = recalled.cast::<IEditController>().unwrap();
        prepare(&recalled, &recalled_processor, 256);
        let sustained_note = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let osc2_automation = changes(ID_OSC2_POS, &[(0, 0.9), (192, 0.2)]);
        let mut first_context = continuous_transport_context(0, 0., 120.);
        let first = process_with_context_and_changes(
            &recalled_processor,
            sustained_note.as_ptr(),
            osc2_automation.as_ptr(),
            256,
            &mut first_context,
        );
        assert!(
            first.0.iter().chain(&first.1).any(|x| x.abs() > 0.001),
            "test setup must produce sustained audio before recall"
        );
        let mut sustained_context =
            continuous_transport_context(256, transport_music_at(256, 120.), 120.);
        let sustained =
            process_with_context(&recalled_processor, null_mut(), 256, &mut sustained_context);
        assert!(
            sustained.0[32..]
                .iter()
                .chain(&sustained.1[32..])
                .any(|x| x.abs() > 0.0001),
            "test setup must keep the note sustained into the recall block"
        );

        assert_eq!(restore_state_bytes(&recalled, &state_bytes), kResultOk);
        assert_eq!(
            recalled_controller
                .getParamNormalized(ID_OSC2_POS)
                .to_bits(),
            expected_osc2.to_bits(),
            "recall did not publish the edited patch osc2.pos baseline"
        );
        let mut replaced_context =
            continuous_transport_context(512, transport_music_at(512, 120.), 120.);
        let replaced =
            process_with_context(&recalled_processor, null_mut(), 256, &mut replaced_context);
        assert!(
            replaced.0.iter().chain(&replaced.1).all(|x| *x == 0.),
            "structural recall must not transfer or continue the pre-recall sustained voice"
        );
        assert_eq!(
            recalled_controller
                .getParamNormalized(ID_OSC2_POS)
                .to_bits(),
            expected_osc2.to_bits(),
            "stale pre-recall osc2.pos write reached the active replacement bank"
        );

        let release = ComWrapper::new(Events(vec![note_off(0, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut stopped_context =
            stopped_transport_context(768, transport_music_at(768, 120.), 120.);
        let stopped = process_with_context(
            &recalled_processor,
            release.as_ptr(),
            256,
            &mut stopped_context,
        );
        assert!(
            stopped.0.iter().chain(&stopped.1).all(|x| *x == 0.),
            "stranded audio survived transport stop after recall"
        );
        let mut stopped_tail_context =
            stopped_transport_context(1024, transport_music_at(1024, 120.), 120.);
        let stopped_tail = process_with_context(
            &recalled_processor,
            null_mut(),
            256,
            &mut stopped_tail_context,
        );
        assert!(
            stopped_tail
                .0
                .iter()
                .chain(&stopped_tail.1)
                .all(|x| *x == 0.),
            "stranded note tail survived transport stop after recall"
        );

        let restarted = render_restart(&recalled_processor);
        assert!(
            restarted
                .0
                .iter()
                .chain(&restarted.1)
                .any(|x| x.abs() > 0.001),
            "restart history did not produce audible output on the recalled instance"
        );
        assert_eq!(recalled_processor.setProcessing(0), kResultOk);
        terminate_instance(&recalled);

        let clean = instance();
        assert_eq!(restore_state_bytes(&clean, &state_bytes), kResultOk);
        let clean_processor = clean.cast::<IAudioProcessor>().unwrap();
        prepare(&clean, &clean_processor, 256);
        let clean_restart = render_restart(&clean_processor);
        assert_eq!(clean_processor.setProcessing(0), kResultOk);
        terminate_instance(&clean);

        assert_eq!(
            stereo_bits(&restarted),
            stereo_bits(&clean_restart),
            "post-recall restart retained stale route, lane or generation state"
        );
    }
}

#[test]
fn velocity_pitch_bend_work_and_voice_stealing_is_exercised() {
    unsafe {
        let render_note = |velocity, bend: Option<&'static [(i32, f64)]>| {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let on = ComWrapper::new(Events(vec![note_on(1, 60, velocity)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let rendered = if let Some(points) = bend {
                let bend = changes(ID_BEND, points);
                process_with(&p, on.as_ptr(), bend.as_ptr(), 512)
            } else {
                process(&p, on.as_ptr(), 512)
            };
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            rendered
        };
        let soft = render_note(0.25, None);
        let hard = render_note(1., None);
        assert_ne!(soft, hard, "velocity did not affect canonical voice gain");
        let center = render_note(1., Some(&[(0, 0.5)]));
        let up = render_note(1., Some(&[(0, 1.)]));
        assert_ne!(center, up, "pitch bend did not affect shared voice pitch");

        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let many: Vec<_> = (0..40)
            .map(|key| note_on_id(1, 36 + key, i32::from(key) + 1, 0.8))
            .collect();
        let events = ComWrapper::new(Events(many))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (left, right) = process(&p, events.as_ptr(), 512);
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        assert!(left.iter().chain(&right).any(|x| x.abs() > 0.001));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn current_target_dir() -> std::path::PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile = exe
        .ancestors()
        .find(|path| {
            matches!(
                path.file_name().and_then(|x| x.to_str()),
                Some("debug" | "release")
            )
        })
        .unwrap();
    profile.parent().unwrap().to_path_buf()
}

#[cfg(target_os = "linux")]
fn nested_cargo_target_dir() -> std::path::PathBuf {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        let dir = std::path::PathBuf::from(dir);
        if dir.is_absolute() {
            dir
        } else {
            manifest.join(dir)
        }
    } else {
        current_target_dir()
    }
}

fn build_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

fn parity_report_file_name_for_profile(profile: &str) -> &'static str {
    if profile == "release" {
        "forge-parity-report.json"
    } else {
        "forge-parity-report-debug.json"
    }
}

#[test]
fn parity_report_paths_are_profile_scoped() {
    assert_eq!(
        parity_report_file_name_for_profile("release"),
        "forge-parity-report.json"
    );
    assert_eq!(
        parity_report_file_name_for_profile("debug"),
        "forge-parity-report-debug.json"
    );
}

#[cfg(target_os = "linux")]
fn linux_module_source(
    target: &std::path::Path,
    profile: &str,
    override_module: Option<&std::ffi::OsStr>,
) -> std::path::PathBuf {
    override_module
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| target.join(profile).join("libforge_vst3.so"))
}

#[cfg(target_os = "linux")]
fn linux_module_is_cargo_output(source: &std::path::Path, cargo_output: &std::path::Path) -> bool {
    if source == cargo_output {
        return true;
    }
    match (
        std::fs::canonicalize(source),
        std::fs::canonicalize(cargo_output),
    ) {
        (Ok(source), Ok(cargo_output)) => source == cargo_output,
        _ => false,
    }
}

#[cfg(target_os = "linux")]
fn linux_module_build_required(override_module: Option<&std::ffi::OsStr>) -> bool {
    override_module.is_none()
}

#[cfg(target_os = "linux")]
#[test]
fn linux_module_source_preserves_default_and_explicit_override() {
    let target = std::path::Path::new("/target");
    assert_eq!(
        linux_module_source(target, "release", None),
        target.join("release/libforge_vst3.so")
    );
    assert_eq!(
        linux_module_source(
            target,
            "release",
            Some(std::ffi::OsStr::new("/exact/reproducible/libforge_vst3.so")),
        ),
        std::path::PathBuf::from("/exact/reproducible/libforge_vst3.so")
    );
    assert!(linux_module_build_required(None));
    assert!(!linux_module_build_required(Some(std::ffi::OsStr::new(
        "/exact/reproducible/libforge_vst3.so"
    ))));
    let cargo_output = target.join("release/libforge_vst3.so");
    assert!(linux_module_is_cargo_output(&cargo_output, &cargo_output));
    assert!(!linux_module_is_cargo_output(
        std::path::Path::new("/exact/reproducible/libforge_vst3.so"),
        &cargo_output,
    ));
}

#[cfg(target_os = "linux")]
fn stage_linux_bundle() -> std::path::PathBuf {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let profile = build_profile();
    let override_module = std::env::var_os("FORGE_VST3_LINUX_MODULE");
    if linux_module_build_required(override_module.as_deref()) {
        let mut args = vec!["build", "--locked"];
        if profile == "release" {
            args.push("--release");
        }
        let build = std::process::Command::new("cargo")
            .args(args)
            .current_dir(manifest)
            .output()
            .expect("run cargo build");
        assert!(
            build.status.success(),
            "cargo build failed: {}",
            String::from_utf8_lossy(&build.stderr)
        );
    }
    let target = nested_cargo_target_dir();
    let binary = target.join("Forge.vst3/Contents/x86_64-linux/Forge.so");
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    static COPY_INDEX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let temporary = binary.with_file_name(format!(
        "Forge.so.tmp.{}.{}",
        std::process::id(),
        COPY_INDEX.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let source = linux_module_source(&target, profile, override_module.as_deref());
    assert!(
        source.is_file(),
        "Linux module input does not exist: {}",
        source.display()
    );
    if override_module.is_some() {
        let cargo_output = target.join(profile).join("libforge_vst3.so");
        assert!(
            !linux_module_is_cargo_output(&source, &cargo_output),
            "FORGE_VST3_LINUX_MODULE must not be Cargo's replaceable build output: {}",
            source.display()
        );
    }
    std::fs::copy(&source, &temporary).unwrap();
    std::fs::rename(&temporary, &binary).unwrap();
    binary
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_renders_actual_bundle() {
    let binary = stage_linux_bundle();
    let frames = rizz_plugin_clap::render_instrument(
        std::path::Path::new(&binary),
        "vst3:52495a5a464f52474553594e00000001",
        &[(0, 240, 60, 100)],
        480,
        120.,
        48000,
    )
    .expect("RizzDAW native VST3 host render");
    assert!(!frames.is_empty());
    assert!(frames.iter().all(|f| f.iter().all(|x| x.is_finite())));
    assert!(
        frames.iter().flatten().any(|x| x.abs() > 0.001),
        "native host render was silent"
    );
}

#[cfg(target_os = "linux")]
fn monitor_note_id(channel: u8, pitch: u8) -> i32 {
    0x20000 + i32::from(channel) * 128 + i32::from(pitch)
}

#[cfg(target_os = "linux")]
fn native_channel_events() -> rizz_plugin_clap::InstrumentEvents {
    let channel0 = monitor_note_id(0, 60);
    let channel15 = monitor_note_id(15, 60);
    assert_eq!(channel0 & 0x7f, channel15 & 0x7f);
    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(16);
    events.parameter(0, ID_SUSTAIN, 1.);
    events.note_channel(1, channel0 as u32, 0, 60, 85);
    events.note_channel(3, channel15 as u32, 15, 60, 127);
    events.note_channel(8, channel0 as u32, 0, 60, 0);
    events.note_channel(10, channel15 as u32, 15, 60, 0);
    events.note_channel(12, channel0 as u32, 1, 60, 0);
    events.note_channel(14, channel15 as u32, 14, 60, 0);
    events.parameter(32, ID_SUSTAIN, 0.);
    events.note_channel(40, channel0 as u32, 0, 60, 90);
    events.note_channel(42, channel15 as u32, 15, 60, 100);
    events.note_channel(44, channel0 as u32, 1, 60, 0);
    events.note_channel(46, channel15 as u32, 14, 60, 0);
    events.note_channel(52, channel15 as u32, 15, 60, 0);
    events.note_channel(56, channel0 as u32, 0, 60, 0);
    events.note_channel(60, channel15 as u32, 15, 60, 0);
    events.note_channel(62, channel0 as u32, 0, 60, 0);
    events
}

#[cfg(target_os = "linux")]
fn native_channel_live_events() -> Vec<LiveEvent> {
    let velocity = |value: u8| (f64::from(value) / 127.) as f32;
    vec![
        LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: velocity(85),
            },
        },
        LiveEvent {
            sample: 3,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 60,
                velocity: velocity(127),
            },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 40,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: velocity(90),
            },
        },
        LiveEvent {
            sample: 42,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 60,
                velocity: velocity(100),
            },
        },
        LiveEvent {
            sample: 52,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 56,
            gate: LiveGate::NoteOff { lane: 0 },
        },
    ]
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_preserves_channels_for_low_bit_note_ids_pedal_and_late_offs() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 256;
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    assert!(
        cache.trusted_instrument(FORGE_ID).is_ok(),
        "staged Forge scan must be a current supported instrument"
    );
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    host.instantiate_with_id(FORGE_ID, instance).unwrap();
    let (mut processor, _) = host.checkout_processor(instance, 48_000, FRAMES).unwrap();
    let events = native_channel_events();
    let mut left = [0.; FRAMES];
    let mut right = [0.; FRAMES];
    processor.play(&mut left, &mut right, &events);
    drop(processor);
    host.poll();
    assert!(!host.is_active(instance));
    host.remove_instance(instance);

    let plugin = (left.to_vec(), right.to_vec());
    let live = native_channel_live_events();
    let direct = direct_live_blocks(&[(0, &live)], FRAMES);
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&direct),
        "native host channel routing diverged from shared Forge lane rendering"
    );
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "native host channel validation must render audible output"
    );
}

fn pressure_slur_patch() -> String {
    let mut patch: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
    let set = patch["set"].as_object_mut().unwrap();
    set.insert("mode".into(), serde_json::json!("legato"));
    set.insert("glide.trigger".into(), serde_json::json!("legato"));
    set.insert("glide.time".into(), serde_json::json!(0.));
    set.insert("osc1.level".into(), serde_json::json!(0.3));
    patch["route"] = serde_json::json!([{
        "slot": 1,
        "source": "pressure",
        "dest": "osc1.level",
        "depth": -0.5,
    }]);
    let patch = patch.to_string();
    let bound = RecipeBanks::default().bind(&patch).unwrap();
    let route = bound.routes[0].expect("pressure slur route");
    assert!(matches!(route.source, Source::Pressure));
    assert_eq!(route.dest, control_id("osc1.level").unwrap());
    assert_eq!(route.depth, -0.5);
    patch
}

fn midi_unit_velocity(value: u8) -> f32 {
    (f64::from(value) / 127.) as f32
}

fn pressure_slur_live_events() -> Vec<LiveEvent> {
    vec![
        LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: midi_unit_velocity(96),
            },
        },
        LiveEvent {
            sample: 96,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 64,
                velocity: midi_unit_velocity(115),
            },
        },
        LiveEvent {
            sample: 256,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 288,
            gate: LiveGate::NoteOff { lane: 0 },
        },
    ]
}

fn pressure_slur_host_events() -> Vec<Event> {
    vec![
        note_on_id_channel(1, 60, 31, midi_unit_velocity(96), 0),
        note_on_id_channel(96, 64, 32, midi_unit_velocity(115), 0),
        note_off_id_channel(256, 64, 32, 0),
        note_off_id_channel(288, 60, 31, 0),
    ]
}

static PRESSURE_SLUR_GLIDE_POINTS: &[(i32, f64)] = &[(0, 0.), (64, 0.71), (192, 0.)];
static PRESSURE_SLUR_PRESSURE_POINTS: &[(i32, f64)] = &[(0, 0.), (80, 0.25), (128, 0.9), (240, 0.)];
static PRESSURE_SLUR_BEND_POINTS: &[(i32, f64)] = &[(0, 0.5), (88, 0.75), (144, 0.25), (224, 0.5)];

fn pressure_slur_automation_queues() -> [(u32, &'static [(i32, f64)]); 3] {
    [
        (ID_GLIDE_TIME, PRESSURE_SLUR_GLIDE_POINTS),
        (ID_PRESSURE, PRESSURE_SLUR_PRESSURE_POINTS),
        (ID_BEND, PRESSURE_SLUR_BEND_POINTS),
    ]
}

fn pressure_slur_direct_queues() -> Vec<(usize, &'static [(i32, f64)])> {
    vec![
        (
            param_index(ID_GLIDE_TIME).unwrap(),
            PRESSURE_SLUR_GLIDE_POINTS,
        ),
        (PRESSURE, PRESSURE_SLUR_PRESSURE_POINTS),
        (BEND, PRESSURE_SLUR_BEND_POINTS),
    ]
}

fn direct_pressure_slur_step_render(
    patch: &str,
    live: &[LiveEvent],
    frames: usize,
    queues: &[(usize, &[(i32, f64)])],
) -> Stereo {
    let expanded: Vec<_> = queues
        .iter()
        .map(|&(control, points)| {
            let mut stepped = Vec::new();
            let mut previous = None;
            for &(at, value) in points {
                if at > 0
                    && let Some(previous_value) = previous
                    && previous_value != value
                {
                    stepped.push((at - 1, previous_value));
                }
                stepped.push((at, value));
                previous = Some(value);
            }
            (control, stepped)
        })
        .collect();
    let expanded_refs: Vec<_> = expanded
        .iter()
        .map(|(control, points)| (*control, points.as_slice()))
        .collect();
    direct_pressure_slur_render(patch, live, frames, &expanded_refs)
}

fn direct_pressure_slur_render(
    patch: &str,
    live: &[LiveEvent],
    frames: usize,
    queues: &[(usize, &[(i32, f64)])],
) -> Stereo {
    let mut banks = RecipeBanks::default();
    let bound = banks.bind(patch).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, bound, &[]).unwrap();
    let positions: Vec<_> = (0..frames as i64).collect();
    let mut automation = AutomationBlock::new();
    automation.initial = patch_parameters(patch);
    for &(control, points) in queues {
        for &(offset, value) in points {
            automation.push(control, offset, value, frames as i32);
        }
        automation.points[control][..automation.count[control]].sort_by_key(|point| point.0);
    }
    let mut hook = ControlHook::new(&automation);
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    node.render_live(&positions, live, &mut left, &mut right, &mut hook);
    (left, right)
}

#[test]
fn pressure_bend_manual_glide_slur_matches_shared_runtime_bit_exactly() {
    const FRAMES: usize = 512;
    let patch = pressure_slur_patch();
    let state = interchange_state_bytes(&patch);
    let plugin = ComWrapper::new(Plugin::new());
    let component = plugin.to_com_ptr::<IComponent>().unwrap();
    assert_eq!(unsafe { component.initialize(null_mut()) }, kResultOk);
    assert_eq!(restore_state_bytes(&component, &state), kResultOk);
    let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
    prepare(&component, &processor, FRAMES as i32);

    let input = ComWrapper::new(Events(pressure_slur_host_events()))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let automation = changes_many(&pressure_slur_automation_queues());
    let output = process_with(
        &processor,
        input.as_ptr(),
        automation.as_ptr(),
        FRAMES as i32,
    );
    let expected_live = pressure_slur_live_events();
    let live = unsafe { &(*plugin.exchange.generation_ptr()).render.live_events }.clone();
    assert_eq!(live, expected_live, "two-note slur lane conversion drifted");

    let queues = pressure_slur_direct_queues();
    let direct = direct_pressure_slur_render(&patch, &expected_live, FRAMES, &queues);
    assert_eq!(
        stereo_bits(&output),
        stereo_bits(&direct),
        "pressure/bend under the manual glide change diverged from shared Forge"
    );

    let glide_only = direct_pressure_slur_render(
        &patch,
        &expected_live,
        FRAMES,
        &[(6, PRESSURE_SLUR_GLIDE_POINTS)],
    );
    assert_ne!(
        stereo_bits(&output),
        stereo_bits(&glide_only),
        "pressure/bend automation had no audible effect in the slur"
    );
    let performance_only = direct_pressure_slur_render(
        &patch,
        &expected_live,
        FRAMES,
        &[
            (PRESSURE, PRESSURE_SLUR_PRESSURE_POINTS),
            (BEND, PRESSURE_SLUR_BEND_POINTS),
        ],
    );
    assert_ne!(
        stereo_bits(&output),
        stereo_bits(&performance_only),
        "manual glide automation had no audible effect in the slur"
    );
    let without_glide_reset = direct_pressure_slur_render(
        &patch,
        &expected_live,
        FRAMES,
        &[
            (6, &[(0, 0.), (64, 0.71)][..]),
            (PRESSURE, PRESSURE_SLUR_PRESSURE_POINTS),
            (BEND, PRESSURE_SLUR_BEND_POINTS),
        ],
    );
    assert_ne!(
        stereo_bits(&output),
        stereo_bits(&without_glide_reset),
        "manual glide reset had no audible effect in the slur"
    );

    unsafe {
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[cfg(target_os = "linux")]
fn native_vst3_state_envelope(component: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + component.len());
    out.extend_from_slice(b"RZV3ST\0\x01");
    out.extend_from_slice(&(component.len() as u32).to_le_bytes());
    out.extend_from_slice(&u32::MAX.to_le_bytes());
    out.extend_from_slice(component);
    out
}

fn restored_pressure_slur_plugin(
    state: &[u8],
    frames: i32,
) -> (
    ComWrapper<Plugin>,
    ComPtr<IComponent>,
    ComPtr<IAudioProcessor>,
) {
    let plugin = ComWrapper::new(Plugin::new());
    let component = plugin.to_com_ptr::<IComponent>().unwrap();
    assert_eq!(unsafe { component.initialize(null_mut()) }, kResultOk);
    assert_eq!(restore_state_bytes(&component, state), kResultOk);
    let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
    prepare(&component, &processor, frames);
    (plugin, component, processor)
}

#[test]
fn pressure_bend_manual_glide_processing_reset_matches_clean_instance() {
    const PRE_FRAMES: i32 = 128;
    const FLUSH_FRAMES: i32 = 64;
    const FRAMES: i32 = 512;
    let patch = pressure_slur_patch();
    let state = interchange_state_bytes(&patch);
    let (subject_plugin, subject_component, subject_processor) =
        restored_pressure_slur_plugin(&state, FRAMES);
    let (_clean_plugin, clean_component, clean_processor) =
        restored_pressure_slur_plugin(&state, FRAMES);

    let pre_events = ComWrapper::new(Events(vec![note_on_id_channel(
        1,
        60,
        31,
        midi_unit_velocity(96),
        0,
    )]))
    .to_com_ptr::<IEventList>()
    .unwrap();
    let pre_automation = changes_many(&[
        (ID_GLIDE_TIME, &[(0, 0.), (64, 0.71)][..]),
        (ID_PRESSURE, &[(0, 0.), (80, 0.25)][..]),
        (ID_BEND, &[(0, 0.5), (88, 0.75)][..]),
    ]);
    let pre = process_with(
        &subject_processor,
        pre_events.as_ptr(),
        pre_automation.as_ptr(),
        PRE_FRAMES,
    );
    assert!(
        pre.0
            .iter()
            .chain(&pre.1)
            .any(|sample| sample.abs() > 0.001),
        "pre-reset slur must be audible before testing reset"
    );

    let empty_events = ComWrapper::new(Events(Vec::new()))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let _ = process(&clean_processor, empty_events.as_ptr(), PRE_FRAMES);
    unsafe {
        assert_eq!(subject_processor.setProcessing(0), kResultOk);
        assert_eq!(subject_processor.setProcessing(1), kResultOk);
    }
    let _ = process(&subject_processor, empty_events.as_ptr(), FLUSH_FRAMES);
    let _ = process(&clean_processor, empty_events.as_ptr(), FLUSH_FRAMES);

    let events = ComWrapper::new(Events(pressure_slur_host_events()))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let automation = changes_many(&pressure_slur_automation_queues());
    let subject = process_with(
        &subject_processor,
        events.as_ptr(),
        automation.as_ptr(),
        FRAMES,
    );
    let events = ComWrapper::new(Events(pressure_slur_host_events()))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let automation = changes_many(&pressure_slur_automation_queues());
    let clean = process_with(
        &clean_processor,
        events.as_ptr(),
        automation.as_ptr(),
        FRAMES,
    );
    assert_eq!(
        stereo_bits(&subject),
        stereo_bits(&clean),
        "manual-glide pressure/bend restart after processing reset diverged from a clean instance"
    );
    assert!(
        subject
            .0
            .iter()
            .chain(&subject.1)
            .any(|sample| sample.abs() > 0.001),
        "post-reset clean slur comparison must be audible"
    );
    let live = unsafe {
        &(*subject_plugin.exchange.generation_ptr())
            .render
            .live_events
    }
    .clone();
    assert_eq!(
        live,
        pressure_slur_live_events(),
        "processing reset must clear pre-reset lanes before the clean slur"
    );

    unsafe {
        assert_eq!(subject_processor.setProcessing(0), kResultOk);
        assert_eq!(subject_component.setActive(0), kResultOk);
        assert_eq!(subject_plugin.terminate(), kResultOk);
        assert_eq!(clean_processor.setProcessing(0), kResultOk);
        assert_eq!(clean_component.setActive(0), kResultOk);
        assert_eq!(_clean_plugin.terminate(), kResultOk);
    }
}

static PRESSURE_SLUR_RESET_PULSE_POINTS: &[(i32, f64)] = &[(0, 0.), (32, 0.71), (128, 0.)];
static PRESSURE_SLUR_ZERO_GLIDE_POINTS: &[(i32, f64)] = &[(0, 0.)];
static PRESSURE_SLUR_HELD_GLIDE_POINTS: &[(i32, f64)] = &[(0, 0.), (32, 0.71)];

#[test]
fn manual_glide_reset_before_slur_matches_clean_instance() {
    const FRAMES: i32 = 1024;
    let patch = pressure_slur_patch();
    let state = interchange_state_bytes(&patch);
    let render = |glide_points: &'static [(i32, f64)]| {
        let (plugin, component, processor) = restored_pressure_slur_plugin(&state, FRAMES);
        let events = ComWrapper::new(Events(vec![
            note_on_id_channel(1, 60, 31, midi_unit_velocity(96), 0),
            note_on_id_channel(512, 64, 32, midi_unit_velocity(115), 0),
            note_off_id_channel(768, 64, 32, 0),
            note_off_id_channel(800, 60, 31, 0),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let automation = changes_many(&[
            (ID_GLIDE_TIME, glide_points),
            (ID_PRESSURE, PRESSURE_SLUR_PRESSURE_POINTS),
            (ID_BEND, PRESSURE_SLUR_BEND_POINTS),
        ]);
        let output = process_with(&processor, events.as_ptr(), automation.as_ptr(), FRAMES);
        unsafe {
            assert_eq!(processor.setProcessing(0), kResultOk);
            assert_eq!(component.setActive(0), kResultOk);
            assert_eq!(plugin.terminate(), kResultOk);
        }
        output
    };

    let reset = render(PRESSURE_SLUR_RESET_PULSE_POINTS);
    let clean = render(PRESSURE_SLUR_ZERO_GLIDE_POINTS);
    let held = render(PRESSURE_SLUR_HELD_GLIDE_POINTS);
    assert!(
        reset
            .0
            .iter()
            .chain(&reset.1)
            .any(|sample| sample.abs() > 0.001),
        "manual-glide reset slur comparison must be audible"
    );
    assert_eq!(
        stereo_bits(&reset),
        stereo_bits(&clean),
        "manual glide reset before the second slur note diverged from a clean zero-glide instance"
    );
    assert_ne!(
        stereo_bits(&reset),
        stereo_bits(&held),
        "the manual glide pulse/reset was not distinguished from holding glide open"
    );
}

#[cfg(target_os = "linux")]
fn glide_octave_track(patch: &str, glide: f64) -> Track {
    // Studio expands the stock M7 range to the full two seconds for an
    // explicit 1.42 s glide edit, so 0.71 is the corresponding macro value.
    let fields = serde_json::json!({
        (MusicRack::KEY): {
            "version":1,"name":"Monitor","instrument":true,"bypass":false,
            "labels":["A","B","C","D","E","F","Glide","H"],
            "macros":[0,0,0,0,0,0,glide,0],
            "chains":[{"name":"Forge","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]
        },
        (RACK_KEY): {"version":1,"mappings":[
            {"macro":7,"target":"forge.glide.time","start":0,"end":2}
        ]}
    });
    Track::new(TrackId::new(), "Monitor", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: patch.into(),
        }))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

#[cfg(target_os = "linux")]
fn glide_octave_live_events() -> Vec<LiveEvent> {
    vec![
        LiveEvent {
            sample: 0,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 48,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 400,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 72,
                velocity: 1.,
            },
        },
    ]
}

#[cfg(target_os = "linux")]
struct StepPressureHook {
    frame: usize,
    at: usize,
    value: f32,
}

#[cfg(target_os = "linux")]
impl rizz_engine::forge_node::Hooks for StepPressureHook {
    // Do not use ControlHook here: its first seven control bases would
    // overwrite the rack-owned glide base that this Studio comparison tests.
    fn performance(&mut self) -> [f32; 3] {
        let pressure = if self.frame >= self.at {
            self.value
        } else {
            0.
        };
        self.frame += 1;
        [0., 0., pressure]
    }
}

#[cfg(target_os = "linux")]
fn direct_glide_octave_render(raw: &str, track: &Track, pressure: f64, frames: usize) -> Stereo {
    let mut banks = RecipeBanks::default();
    let mut patch = banks.bind(raw).unwrap();
    let rack = RackInputs::read(track)
        .unwrap()
        .expect("glide rack mapping");
    assert!(rack.drives("forge.glide.time"));
    patch.rack = Some(rack);
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..frames as i64).collect();
    let mut hook = StepPressureHook {
        frame: 0,
        at: 200,
        value: pressure as f32,
    };
    let events = glide_octave_live_events();
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    node.render_live(&positions, &events, &mut left, &mut right, &mut hook);
    (left, right)
}

#[cfg(target_os = "linux")]
fn exact_input_glide_states(patch: &str) -> (Vec<u8>, Vec<u8>) {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        restore_patch_on_instance(&component, patch);
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        assert_eq!(view.begin_scalar("glide.time"), kResultOk);
        assert_eq!(view.type_scalar("1.42 s"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert!(
            (plugin.value(param_index(ID_GLIDE_TIME).unwrap()) - 0.71).abs() < 1e-12,
            "exact 1.42 s input must normalize to 0.71 over the two-second host range"
        );
        let slow = save_state_bytes(&component);
        assert_eq!(view.begin_scalar("glide.time"), kResultOk);
        assert_eq!(view.type_scalar("0"), kResultOk);
        assert_eq!(view.commit_scalar(), kResultOk);
        assert_eq!(plugin.value(param_index(ID_GLIDE_TIME).unwrap()), 0.);
        let zero = save_state_bytes(&component);
        assert_ne!(
            slow, zero,
            "the two exact-entry sessions must persist distinct glide values"
        );
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .any(|(kind, id, _)| *kind == 1 && *id == ID_GLIDE_TIME),
            "exact glide input must use the existing host-backed parameter"
        );
        assert_eq!(component.terminate(), kResultOk);
        (slow, zero)
    }
}

fn step_macro_track() -> (String, Track) {
    let fields = serde_json::json!({
        (MusicRack::KEY): {
            "version":1,"name":"Monitor","instrument":true,"bypass":false,
            "labels":["A","B","C","D","Level","F","G","H"],"macros":[0,0,0,0,0,0,0,0],
            "chains":[{"name":"Forge","mute":false,"gain_db":0,"pan":0,"tone":"Silk",
                "keys":[0,127],"velocities":[1,127],"transpose":0,"swing":0,"beats":1,"stages":[]}]
        },
        (RACK_KEY): {"version":1,"mappings":[
            {"macro":5,"target":"forge.osc1.level","start":0,"end":1}
        ]},
        (macro_lanes::KEY): {"version":1,"lanes":[{"target":"rack.macro.5","points":[
            {"tick":0,"value":0,"shape":"step"},
            {"tick":960,"value":0.5,"shape":"step"},
            {"tick":1088,"value":0,"shape":"step"}
        ]}]}
    });
    let patch = serde_json::json!({
        "version":1,
        "set":{"osc1.level":0,"osc2.level":0,"filter1.mode":"off",
            "env1.sustain":1,"lfo1.global":true,"lfo1.sync":"1/32"},
        "route":[{"slot":1,"source":"lfo1","dest":"osc1.level","depth":0}]
    })
    .to_string();
    let track = Track::new(TrackId::new(), "Monitor", Rgb::new(1, 2, 3))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: patch.clone(),
        }))
        .with_passthrough(Passthrough::from_json(fields.to_string()));
    (patch, track)
}

fn direct_studio_step_render(raw: &str, track: &Track, frames: usize) -> Stereo {
    let mut banks = RecipeBanks::default();
    let mut patch = banks.bind(raw).unwrap();
    patch.rack = RackInputs::read(track).unwrap();
    let tempo = TempoBpm::new(100.).unwrap();
    let map = ConstantTempoMap::new(tempo, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..frames as i64).collect();
    let events = vec![LiveEvent {
        sample: 0,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 69,
            velocity: 1.,
        },
    }];
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    node.render_live(&positions, &events, &mut left, &mut right, &mut ());
    (left, right)
}

#[cfg(target_os = "linux")]
fn native_rate_reconfigure_patch() -> String {
    let mut patch: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
    let set = patch["set"].as_object_mut().unwrap();
    set.insert("env1.attack".into(), serde_json::json!(0.));
    set.insert("env1.decay".into(), serde_json::json!(0.001));
    set.insert("env1.sustain".into(), serde_json::json!(1.0));
    // Forge v1 envelope release is a normalized patch control.
    set.insert("env1.release".into(), serde_json::json!(0.2));
    set.insert("osc1.random".into(), serde_json::json!(0.));
    set.insert("osc2.random".into(), serde_json::json!(0.));
    patch.to_string()
}

#[cfg(target_os = "linux")]
fn native_rate_note_events(note_id: u32) -> rizz_plugin_clap::InstrumentEvents {
    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(2);
    events.note(0, note_id, 60, 96);
    events.note(64, note_id, 60, 0);
    events
}

#[cfg(target_os = "linux")]
fn native_play_block(
    processor: &mut rizz_plugin_clap::host_service::ManagedProcessor,
    events: &rizz_plugin_clap::InstrumentEvents,
    frames: usize,
) -> Stereo {
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    processor.play(&mut left, &mut right, events);
    (left, right)
}

#[cfg(target_os = "linux")]
fn restore_native_rate_instance(
    host: &mut rizz_plugin_clap::host_service::PluginHostService,
    instance: rizz_core::PluginInstanceId,
    state: &[u8],
) {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(state)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
}

#[cfg(target_os = "linux")]
fn native_rate_reference_block(
    host: &mut rizz_plugin_clap::host_service::PluginHostService,
    state: &[u8],
    rate: u32,
    leading_silence: usize,
    note_frames: usize,
) -> Stereo {
    let instance = rizz_core::PluginInstanceId::new();
    restore_native_rate_instance(host, instance, state);
    let (mut processor, _) = host.checkout_processor(instance, rate, 256).unwrap();
    let empty = rizz_plugin_clap::InstrumentEvents::with_capacity(0);
    let note = native_rate_note_events(90);
    let mut output = if leading_silence == 0 {
        (Vec::new(), Vec::new())
    } else {
        native_play_block(&mut processor, &empty, leading_silence)
    };
    let notes = native_play_block(&mut processor, &note, note_frames);
    output.0.extend(notes.0);
    output.1.extend(notes.1);
    drop(processor);
    host.poll();
    host.remove_instance(instance);
    output
}

#[cfg(target_os = "linux")]
fn native_rate_duration_reference(
    host: &mut rizz_plugin_clap::host_service::PluginHostService,
    state: &[u8],
    rate: u32,
) -> Stereo {
    let instance = rizz_core::PluginInstanceId::new();
    restore_native_rate_instance(host, instance, state);
    let (mut processor, _) = host.checkout_processor(instance, rate, 256).unwrap();
    let empty = rizz_plugin_clap::InstrumentEvents::with_capacity(0);
    let note = native_rate_note_events(91);
    let mut output = native_play_block(&mut processor, &note, 256);
    for _ in 0..5 {
        let block = native_play_block(&mut processor, &empty, 256);
        output.0.extend(block.0);
        output.1.extend(block.1);
    }
    drop(processor);
    host.poll();
    host.remove_instance(instance);
    output
}

#[cfg(target_os = "linux")]
fn audible_end(stereo: &Stereo) -> usize {
    stereo
        .0
        .iter()
        .zip(&stereo.1)
        .rposition(|(left, right)| left.abs() > 0.00002 || right.abs() > 0.00002)
        .map_or(0, |index| index + 1)
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_rate_reconfigure_during_release_retires_tail_and_restores_state() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    let patch = native_rate_reconfigure_patch();
    let state = native_loader_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);

    let subject = rizz_core::PluginInstanceId::new();
    restore_native_rate_instance(&mut host, subject, &state);
    let empty = rizz_plugin_clap::InstrumentEvents::with_capacity(0);

    let (mut processor, _) = host.checkout_processor(subject, 44_100, 256).unwrap();
    let first_441 = native_play_block(&mut processor, &native_rate_note_events(80), 256);
    assert!(
        first_441.0[80..]
            .iter()
            .chain(&first_441.1[80..])
            .any(|sample| sample.abs() > 0.0001),
        "test setup must enter the release tail before the 44.1 kHz deactivation"
    );
    drop(processor);

    let (mut processor, _) = host.checkout_processor(subject, 96_000, 256).unwrap();
    let silent_96 = native_play_block(&mut processor, &empty, 128);
    assert!(
        silent_96
            .0
            .iter()
            .chain(&silent_96.1)
            .all(|sample| *sample == 0.),
        "the 44.1 kHz release tail survived reconfiguration to 96 kHz"
    );
    let subject_96 = native_play_block(&mut processor, &native_rate_note_events(81), 256);
    assert!(
        subject_96.0[200..]
            .iter()
            .chain(&subject_96.1[200..])
            .any(|sample| sample.abs() > 0.0001),
        "test setup must re-enter release before the 96 kHz deactivation"
    );
    drop(processor);

    let (mut processor, _) = host.checkout_processor(subject, 48_000, 256).unwrap();
    let silent_48 = native_play_block(&mut processor, &empty, 128);
    assert!(
        silent_48
            .0
            .iter()
            .chain(&silent_48.1)
            .all(|sample| *sample == 0.),
        "the 96 kHz release tail survived reconfiguration to 48 kHz"
    );
    let subject_48 = native_play_block(&mut processor, &native_rate_note_events(82), 256);
    drop(processor);
    host.poll();

    let reference_441 = native_rate_reference_block(&mut host, &state, 44_100, 0, 256);
    let reference_96 = native_rate_reference_block(&mut host, &state, 96_000, 128, 256);
    let reference_48 = native_rate_reference_block(&mut host, &state, 48_000, 128, 256);
    assert_eq!(
        stereo_bits(&first_441),
        stereo_bits(&(
            reference_441.0[..256].to_vec(),
            reference_441.1[..256].to_vec(),
        )),
        "the initial 44.1 kHz render diverged from a fresh restored instance"
    );
    assert_eq!(
        stereo_bits(&subject_96),
        stereo_bits(&(
            reference_96.0[128..].to_vec(),
            reference_96.1[128..].to_vec(),
        )),
        "the reconfigured 96 kHz render diverged from a fresh restored instance"
    );
    assert_eq!(
        stereo_bits(&subject_48),
        stereo_bits(&(
            reference_48.0[128..].to_vec(),
            reference_48.1[128..].to_vec(),
        )),
        "the reconfigured 48 kHz render diverged from a fresh restored instance"
    );

    let mut durations = Vec::new();
    for rate in [44_100, 96_000, 48_000] {
        let rendered = native_rate_duration_reference(&mut host, &state, rate);
        durations.push((rate, audible_end(&rendered).saturating_sub(64)));
    }
    let duration44 = durations[0].1 as f64;
    let duration96 = durations[1].1 as f64;
    let duration48 = durations[2].1 as f64;
    assert!(
        (duration96 - duration44 * 96_000. / 44_100.).abs() <= 12.,
        "96 kHz envelope duration did not scale from 44.1 kHz: {durations:?}"
    );
    assert!(
        (duration48 - duration44 * 48_000. / 44_100.).abs() <= 12.,
        "48 kHz envelope duration did not scale from 44.1 kHz: {durations:?}"
    );

    let captured = host
        .capture_state(subject)
        .unwrap()
        .expect("active reconfigured subject must capture state");
    assert_eq!(
        captured, state,
        "44.1→96→48 reconfiguration must preserve the restored portable state byte-exactly"
    );
    host.remove_instance(subject);
    host.poll();
}

#[cfg(target_os = "linux")]
fn native_idle_host() -> rizz_plugin_clap::host_service::PluginHostService {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache)
}

#[cfg(target_os = "linux")]
fn native_idle_note_events(note_id: u32) -> rizz_plugin_clap::InstrumentEvents {
    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(1);
    events.note(0, note_id, 60, 100);
    events
}

#[cfg(target_os = "linux")]
fn native_idle_live_events() -> Vec<LiveEvent> {
    vec![LiveEvent {
        sample: 0,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: (100. / 127.) as f32,
        },
    }]
}

#[cfg(target_os = "linux")]
fn native_idle_measure_batches(
    processor: &mut rizz_plugin_clap::host_service::ManagedProcessor,
    events: &rizz_plugin_clap::InstrumentEvents,
    frames: usize,
) -> u64 {
    const REPETITIONS: usize = 5;
    const BLOCKS_PER_BATCH: usize = 4;
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    let mut best = u64::MAX;
    for _ in 0..REPETITIONS {
        let start = Instant::now();
        for _ in 0..BLOCKS_PER_BATCH {
            left.fill(0.);
            right.fill(0.);
            processor.play(&mut left, &mut right, events);
        }
        best = best.min(start.elapsed().as_nanos() as u64);
    }
    best / (BLOCKS_PER_BATCH * frames) as u64
}

#[cfg(target_os = "linux")]
struct NativeIdleValidation {
    bit_exact: bool,
    prefix_exactly_silent: bool,
    attack_audible: bool,
    wake_time_dependent: bool,
    reported_tail_samples: u32,
    silent_output_flags: u64,
    active_output_flags: u64,
    stopped_output_flags: u64,
    silent_ns_per_sample: u64,
    held_ns_per_sample: u64,
    release_ns_per_sample: u64,
    frames: usize,
    silent_blocks: usize,
    fingerprint: String,
}

#[cfg(target_os = "linux")]
fn embedded_idle_flags_and_tail() -> (u32, u64, u64, u64) {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        let tail = p.getTailSamples();

        let capture = |events: *mut IEventList, frames: i32| {
            let mut left = vec![0.; frames as usize];
            let mut right = vec![0.; frames as usize];
            let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
            let mut output = bus(&mut channels);
            let mut data = ProcessData {
                numSamples: frames,
                numOutputs: 1,
                outputs: &mut output,
                inputEvents: events,
                symbolicSampleSize: FLOAT,
                ..zeroed()
            };
            assert_eq!(p.process(&mut data), kResultOk);
            (left, right, output.silenceFlags)
        };

        let (silent_left, silent_right, silent_flags) = capture(null_mut(), 128);
        assert!(
            silent_left
                .iter()
                .chain(&silent_right)
                .all(|sample| *sample == 0.),
            "embedded silent-input fixture unexpectedly rendered audio"
        );
        let note = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (active_left, active_right, active_flags) = capture(note.as_ptr(), 128);
        assert!(
            active_left
                .iter()
                .chain(&active_right)
                .any(|sample| sample.abs() > 0.001),
            "embedded idle validation must include an audible active reference"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        let (_, _, stopped_flags) = capture(null_mut(), 128);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        (tail, silent_flags, active_flags, stopped_flags)
    }
}

#[cfg(target_os = "linux")]
fn validate_native_idle_tail_and_wake() -> NativeIdleValidation {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 128;
    const SILENT_BLOCKS: usize = 8;
    let mut host = native_idle_host();
    let empty = rizz_plugin_clap::InstrumentEvents::with_capacity(0);
    let note = native_idle_note_events(600);
    let attack_sample = (SILENT_BLOCKS * FRAMES) as u32;

    let correctness = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(correctness, FORGE_ID).unwrap();
    host.instantiate_with_id(FORGE_ID, correctness).unwrap();
    let (mut processor, _) = host
        .checkout_processor(correctness, 48_000, FRAMES)
        .unwrap();
    let mut native = (Vec::new(), Vec::new());
    for _ in 0..SILENT_BLOCKS {
        let block = native_play_block(&mut processor, &empty, FRAMES);
        native.0.extend(block.0);
        native.1.extend(block.1);
    }
    let attack = native_play_block(&mut processor, &note, FRAMES);
    native.0.extend(attack.0);
    native.1.extend(attack.1);
    drop(processor);
    host.poll();
    host.remove_instance(correctness);

    let live = native_idle_live_events();
    let direct = direct_live_blocks(
        &[
            (0, &[]),
            (128, &[]),
            (256, &[]),
            (384, &[]),
            (512, &[]),
            (640, &[]),
            (768, &[]),
            (896, &[]),
            (i64::from(attack_sample), live.as_slice()),
        ],
        FRAMES,
    );
    let immediate = native_idle_live_events();
    let immediate_attack = direct_live_blocks(&[(0, immediate.as_slice())], FRAMES);
    let native_attack = (
        native.0[SILENT_BLOCKS * FRAMES..].to_vec(),
        native.1[SILENT_BLOCKS * FRAMES..].to_vec(),
    );
    let wake_time_dependent = stereo_bits(&native_attack) != stereo_bits(&immediate_attack);
    let prefix_exactly_silent = native.0[..SILENT_BLOCKS * FRAMES]
        .iter()
        .chain(&native.1[..SILENT_BLOCKS * FRAMES])
        .all(|sample| *sample == 0.);
    let attack_audible = native_attack
        .0
        .iter()
        .chain(&native_attack.1)
        .any(|sample| sample.abs() > 0.001);
    let fingerprint = stereo_fingerprint(&native.0, &native.1);

    let measurement = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(measurement, FORGE_ID).unwrap();
    host.instantiate_with_id(FORGE_ID, measurement).unwrap();
    let (mut processor, _) = host
        .checkout_processor(measurement, 48_000, FRAMES)
        .unwrap();
    // Warm the lazy processing-state transition before measuring callback cost.
    let _ = native_play_block(&mut processor, &empty, FRAMES);
    let silent_ns_per_sample = native_idle_measure_batches(&mut processor, &empty, FRAMES);
    let measurement_note = native_idle_note_events(601);
    let _ = native_play_block(&mut processor, &measurement_note, FRAMES);
    let held_ns_per_sample = native_idle_measure_batches(&mut processor, &empty, FRAMES);
    let mut release_events = rizz_plugin_clap::InstrumentEvents::with_capacity(1);
    release_events.note(0, 601, 60, 0);
    let _ = native_play_block(&mut processor, &release_events, FRAMES);
    let release_ns_per_sample = native_idle_measure_batches(&mut processor, &empty, FRAMES);
    drop(processor);
    host.poll();
    host.remove_instance(measurement);

    let (reported_tail_samples, silent_output_flags, active_output_flags, stopped_output_flags) =
        embedded_idle_flags_and_tail();
    NativeIdleValidation {
        bit_exact: stereo_bits(&native) == stereo_bits(&direct),
        prefix_exactly_silent,
        attack_audible,
        wake_time_dependent,
        reported_tail_samples,
        silent_output_flags,
        active_output_flags,
        stopped_output_flags,
        silent_ns_per_sample,
        held_ns_per_sample,
        release_ns_per_sample,
        frames: FRAMES,
        silent_blocks: SILENT_BLOCKS,
        fingerprint,
    }
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_silent_idle_tail_flags_and_wake_match_continuous_reference() {
    let validation = validate_native_idle_tail_and_wake();
    assert!(
        validation.bit_exact,
        "silent-input native-host wake attack diverged from the continuously processing reference"
    );
    assert!(
        validation.prefix_exactly_silent,
        "silent-input native-host prefix was not exact digital silence"
    );
    assert!(
        validation.attack_audible,
        "wake attack after silent input must remain audible"
    );
    assert!(
        validation.wake_time_dependent,
        "silent-input processing must advance the time state heard by the wake attack"
    );
    assert_eq!(
        validation.reported_tail_samples, 960_000,
        "Forge must report the canonical twenty-second maximum tail at 48 kHz"
    );
    assert_eq!(
        validation.active_output_flags, 0,
        "audible active output must not be marked silent"
    );
    assert_eq!(
        validation.stopped_output_flags, 3,
        "stopped processing must mark both stereo output channels silent"
    );
    assert!(
        validation.silent_ns_per_sample > 0
            && validation.held_ns_per_sample > 0
            && validation.release_ns_per_sample > 0,
        "native idle CPU measurements must be nonzero"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_oscillator_level_steps_match_studio_lane() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 34_000;
    let (patch, track) = step_macro_track();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
    let (mut processor, _) = host.checkout_processor(instance, 48_000, 1024).unwrap();

    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(8);
    events.note(0, 1, 69, 127);
    events.parameter(28_800, ID_OSC1_LEVEL, 0.5);
    events.parameter(32_640, ID_OSC1_LEVEL, 0.);
    let mut left = vec![0.; FRAMES];
    let mut right = vec![0.; FRAMES];
    let tempo = TempoBpm::new(100.).unwrap();
    let map = ConstantTempoMap::new(tempo, 48000).unwrap();
    let time = rizz_plugin_clap::PluginTransport::new(&map, 0, true, None);
    processor.play_at(&mut left, &mut right, &events, time);
    drop(processor);
    host.poll();
    assert!(!host.is_active(instance));
    host.remove_instance(instance);

    let plugin = (left, right);
    let studio = direct_studio_step_render(&patch, &track, FRAMES);
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&studio),
        "native host oscillator-level steps diverged from the corresponding Studio lane"
    );
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "native oscillator-level step comparison must render audible output"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_exact_input_glide_persistence_pressure_octave_matches_studio_lane() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 1024;
    const PRESSURE: f64 = 0.25;
    let patch = pressure_slur_patch();
    let (slow_state, zero_state) = exact_input_glide_states(&patch);
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let mut render = |state: &[u8]| {
        let instance = rizz_core::PluginInstanceId::new();
        host.authorize_instrument(instance, FORGE_ID).unwrap();
        let state = native_vst3_state_envelope(state);
        assert_eq!(
            host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
            rizz_plugin_clap::host_service::RestoreOutcome::Restored
        );
        let (mut processor, _) = host.checkout_processor(instance, 48_000, 256).unwrap();
        let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(8);
        events.parameter(0, ID_PRESSURE, 0.);
        events.note(0, 48, 48, 127);
        events.parameter(200, ID_PRESSURE, PRESSURE);
        events.note(400, 72, 72, 127);
        let mut left = vec![0.; FRAMES];
        let mut right = vec![0.; FRAMES];
        processor.play(&mut left, &mut right, &events);
        drop(processor);
        host.poll();
        assert!(!host.is_active(instance));
        host.remove_instance(instance);
        (left, right)
    };
    let slow = render(&slow_state);
    let zero = render(&zero_state);

    let slow_track = glide_octave_track(&patch, 0.71);
    let zero_track = glide_octave_track(&patch, 0.);
    let direct_slow = direct_glide_octave_render(&patch, &slow_track, PRESSURE, FRAMES);
    let direct_zero = direct_glide_octave_render(&patch, &zero_track, PRESSURE, FRAMES);
    let slow_mismatch = (0..FRAMES).find(|&index| {
        slow.0[index].to_bits() != direct_slow.0[index].to_bits()
            || slow.1[index].to_bits() != direct_slow.1[index].to_bits()
    });
    assert_eq!(
        stereo_bits(&slow),
        stereo_bits(&direct_slow),
        "persisted exact 1.42 s glide diverged from the corresponding Studio lane at {slow_mismatch:?}"
    );
    assert_eq!(
        stereo_bits(&zero),
        stereo_bits(&direct_zero),
        "persisted exact zero glide diverged from the corresponding Studio lane"
    );
    assert_eq!(slow.0[..400], zero.0[..400]);
    assert_eq!(slow.1[..400], zero.1[..400]);
    assert_ne!(
        stereo_bits_from(&slow, 400),
        stereo_bits_from(&zero, 400),
        "the held-octave retarget did not distinguish 1.42 s glide from zero"
    );
    let unpressed = direct_glide_octave_render(&patch, &slow_track, 0., FRAMES);
    assert_ne!(
        stereo_bits_from(&direct_slow, 200),
        stereo_bits_from(&unpressed, 200),
        "the pressure step must be audible in the comparison fixture"
    );
    assert!(
        slow.0
            .iter()
            .chain(&slow.1)
            .any(|sample| sample.abs() > 0.001),
        "exact-input glide persistence comparison must render audible output"
    );
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
enum StudioMonitorStep {
    NoteOn {
        sample: u32,
        pitch: u8,
        note_id: i32,
        velocity: f32,
    },
    NoteOff {
        sample: u32,
        pitch: u8,
        note_id: i32,
    },
    Pressure {
        sample: u32,
        value: f32,
    },
    Wheel {
        sample: u32,
        value: f32,
    },
    Bend {
        sample: u32,
        value: f32,
    },
}

#[cfg(target_os = "linux")]
impl StudioMonitorStep {
    fn sample(self) -> u32 {
        match self {
            Self::NoteOn { sample, .. }
            | Self::NoteOff { sample, .. }
            | Self::Pressure { sample, .. }
            | Self::Wheel { sample, .. }
            | Self::Bend { sample, .. } => sample,
        }
    }
}

#[cfg(target_os = "linux")]
fn studio_monitor_segment(render: &mut RenderState, left: &mut [f32], right: &mut [f32]) {
    if left.is_empty() {
        return;
    }
    render.merge_and_convert(left.len() as i32);
    render.adapter_events.clear();
    render.automation.initial[SUSTAIN] = f64::from(render.lanes.sustain);
    let base = render.frame;
    assert!(render.render_live_block(base, left, right));
}

// Test-local projection of input X's Studio monitor contract: control steps
// become constant levels at their event boundary, and same-sample gates enter
// the following segment together. The staged native plug-in is the adapter under test.
#[cfg(target_os = "linux")]
fn studio_monitor_prepare_render(patch: &str, frames: usize) -> RenderState {
    let mut banks = RecipeBanks::default();
    let bound = banks.bind(patch).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let node = ForgeNode::prepare(map, bound, &[]).unwrap();
    let mut render = RenderState::prepared(node, frames);
    render.automation.initial = patch_parameters(patch);
    render
}

fn studio_monitor_process(
    render: &mut RenderState,
    steps: &[StudioMonitorStep],
    frames: usize,
) -> Stereo {
    let mut ordered = steps.to_vec();
    ordered.sort_by_key(|step| step.sample());
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    let mut start = 0usize;
    for group in ordered.chunk_by(|a, b| a.sample() == b.sample()) {
        let at = group[0].sample() as usize;
        assert!(at < frames);
        if start < at {
            studio_monitor_segment(render, &mut left[start..at], &mut right[start..at]);
        }
        for &step in group {
            match step {
                StudioMonitorStep::NoteOn {
                    pitch,
                    note_id,
                    velocity,
                    ..
                } => push_adapter(
                    render,
                    AdapterEvent::NoteOn {
                        sample: 0,
                        channel: 0,
                        pitch,
                        note_id,
                        velocity,
                    },
                ),
                StudioMonitorStep::NoteOff { pitch, note_id, .. } => push_adapter(
                    render,
                    AdapterEvent::NoteOff {
                        sample: 0,
                        channel: 0,
                        pitch,
                        note_id,
                    },
                ),
                StudioMonitorStep::Pressure { value, .. } => {
                    render.automation.initial[PRESSURE] = f64::from(value);
                }
                StudioMonitorStep::Wheel { value, .. } => {
                    render.automation.initial[WHEEL] = f64::from(value);
                }
                StudioMonitorStep::Bend { value, .. } => {
                    render.automation.initial[BEND] = (f64::from(value) + 1.) * 0.5;
                }
            }
        }
        start = at;
    }
    studio_monitor_segment(render, &mut left[start..], &mut right[start..]);
    (left, right)
}

fn studio_monitor_reference_render(
    patch: &str,
    steps: &[StudioMonitorStep],
    frames: usize,
) -> Stereo {
    let mut render = studio_monitor_prepare_render(patch, frames);
    studio_monitor_process(&mut render, steps, frames)
}

#[cfg(target_os = "linux")]
fn studio_monitor_boundary_steps(
    expression_at: u32,
    note_at: u32,
    note_off: u32,
) -> Vec<StudioMonitorStep> {
    vec![
        StudioMonitorStep::Pressure {
            sample: expression_at,
            value: 0.25,
        },
        StudioMonitorStep::Bend {
            sample: expression_at,
            value: 0.5,
        },
        StudioMonitorStep::NoteOn {
            sample: note_at,
            pitch: 60,
            note_id: 31,
            velocity: midi_unit_velocity(96),
        },
        StudioMonitorStep::NoteOff {
            sample: note_off,
            pitch: 60,
            note_id: 31,
        },
    ]
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_pressure_bend_note_on_boundary_matches_studio_monitor_adapter() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 384;
    const NOTE_AT: u32 = 64;
    const NOTE_OFF: u32 = 256;
    let patch = pressure_slur_patch();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);

    let native_render = |host: &mut rizz_plugin_clap::host_service::PluginHostService,
                         expression_at: u32,
                         note_at: u32,
                         note_off: u32,
                         expression_first: bool| {
        let instance = rizz_core::PluginInstanceId::new();
        host.authorize_instrument(instance, FORGE_ID).unwrap();
        assert_eq!(
            host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
            rizz_plugin_clap::host_service::RestoreOutcome::Restored
        );
        let (mut processor, _) = host.checkout_processor(instance, 48_000, FRAMES).unwrap();
        let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(8);
        if expression_first {
            events.parameter(expression_at, ID_PRESSURE, 0.25);
            events.parameter(expression_at, ID_BEND, 0.75);
        }
        events.note_channel(note_at, 31, 0, 60, 96);
        if !expression_first {
            events.parameter(expression_at, ID_PRESSURE, 0.25);
            events.parameter(expression_at, ID_BEND, 0.75);
        }
        events.note_channel(note_off, 31, 0, 60, 0);
        let mut left = [0.; FRAMES];
        let mut right = [0.; FRAMES];
        processor.play(&mut left, &mut right, &events);
        drop(processor);
        host.poll();
        host.remove_instance(instance);
        (left.to_vec(), right.to_vec())
    };

    let mut outputs = Vec::new();
    for (name, expression_at, note_at, note_off) in [
        ("exact zero", 0, 0, 192),
        ("one sample before", NOTE_AT - 1, NOTE_AT, NOTE_OFF),
        ("exact note-on", NOTE_AT, NOTE_AT, NOTE_OFF),
        ("one sample after", NOTE_AT + 1, NOTE_AT, NOTE_OFF),
    ] {
        let native = native_render(&mut host, expression_at, note_at, note_off, true);
        let reference = studio_monitor_reference_render(
            &patch,
            &studio_monitor_boundary_steps(expression_at, note_at, note_off),
            FRAMES,
        );
        assert_eq!(
            stereo_bits(&native),
            stereo_bits(&reference),
            "{name}: native pressure/bend phase diverged from the Studio monitor adapter"
        );
        assert!(
            native
                .0
                .iter()
                .chain(&native.1)
                .any(|sample| sample.abs() > 0.001),
            "{name}: boundary comparison must render audible output"
        );
        outputs.push((name, native));
    }

    let before = stereo_bits(&outputs[1].1);
    let exact = stereo_bits(&outputs[2].1);
    let after = stereo_bits(&outputs[3].1);
    assert_eq!(
        before, exact,
        "a step already active one sample before note-on must match a step exactly at note-on"
    );
    assert_ne!(
        exact, after,
        "the exact-boundary step must not be delayed until one sample after note-on"
    );
    let exact_note_first = native_render(&mut host, NOTE_AT, NOTE_AT, NOTE_OFF, false);
    assert_eq!(
        exact,
        stereo_bits(&exact_note_first),
        "same-sample note/parameter input order must not change the boundary phase"
    );
    host.poll();
}

#[cfg(target_os = "linux")]
fn expression_first_attack_patch() -> String {
    let mut patch: serde_json::Value = serde_json::from_str(&pressure_slur_patch()).unwrap();
    let set = patch["set"].as_object_mut().unwrap();
    set.insert("osc1.random".into(), serde_json::json!(0.));
    set.insert("osc2.random".into(), serde_json::json!(0.));
    set.insert("filter1.mode".into(), serde_json::json!("low"));
    set.insert("filter1.cutoff".into(), serde_json::json!(0.45));
    patch["route"] = serde_json::json!([
        {
            "slot": 1,
            "source": "pressure",
            "dest": "osc1.level",
            "depth": -0.5,
        },
        {
            "slot": 2,
            "source": "wheel",
            "dest": "filter1.cutoff",
            "depth": 0.35,
        },
    ]);
    let patch = patch.to_string();
    let bound = RecipeBanks::default().bind(&patch).unwrap();
    let pressure = bound.routes[0].expect("pressure expression route");
    assert!(matches!(pressure.source, Source::Pressure));
    assert_eq!(pressure.dest, control_id("osc1.level").unwrap());
    let wheel = bound.routes[1].expect("wheel expression route");
    assert!(matches!(wheel.source, Source::Wheel));
    assert_eq!(wheel.dest, control_id("filter1.cutoff").unwrap());
    patch
}

#[cfg(target_os = "linux")]
fn expression_first_attack_steps(at: u32) -> Vec<StudioMonitorStep> {
    let wheel_low = 5f32 / 127.;
    vec![
        StudioMonitorStep::Bend {
            sample: at,
            value: 0.5,
        },
        StudioMonitorStep::Wheel {
            sample: at,
            value: wheel_low,
        },
        StudioMonitorStep::Wheel {
            sample: at,
            value: 1.,
        },
        StudioMonitorStep::Pressure {
            sample: at,
            value: 1.,
        },
        StudioMonitorStep::Bend {
            sample: at,
            value: 0.,
        },
        StudioMonitorStep::Pressure {
            sample: at,
            value: 0.,
        },
        StudioMonitorStep::NoteOn {
            sample: at,
            pitch: 60,
            note_id: 31,
            velocity: midi_unit_velocity(96),
        },
        StudioMonitorStep::NoteOff {
            sample: 320,
            pitch: 60,
            note_id: 31,
        },
    ]
}

#[cfg(target_os = "linux")]
fn queue_expression_first_attack(
    events: &mut rizz_plugin_clap::InstrumentEvents,
    at: u32,
    final_wheel: bool,
    resets: bool,
) {
    let wheel_low = 5f32 / 127.;
    events.parameter(at, ID_BEND, 0.75);
    events.parameter(at, ID_WHEEL, f64::from(wheel_low));
    if final_wheel {
        events.parameter(at, ID_WHEEL, 1.);
    }
    events.parameter(at, ID_PRESSURE, 1.);
    if resets {
        events.parameter(at, ID_BEND, 0.5);
        events.parameter(at, ID_PRESSURE, 0.);
    }
}

#[cfg(target_os = "linux")]
fn warm_expression_state(patch: &str) -> Vec<u8> {
    let mut params = patch_parameters(patch);
    params[WHEEL] = 1.;
    params[PRESSURE] = 0.;
    params[BEND] = 0.5;
    native_vst3_state_envelope(
        &serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "patch": patch,
            "params": params,
        }))
        .unwrap(),
    )
}

#[cfg(target_os = "linux")]
fn warm_studio_expression_render(
    patch: &str,
    steps: &[StudioMonitorStep],
    frames: usize,
) -> Stereo {
    let mut render = studio_monitor_prepare_render(patch, frames);
    render.automation.initial[WHEEL] = 1.;
    render.automation.initial[PRESSURE] = 0.;
    render.automation.initial[BEND] = 0.5;
    studio_monitor_process(&mut render, steps, frames)
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_first_attack_expression_last_writer_reset_matches_warm_studio() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 384;
    let patch = expression_first_attack_patch();
    let cold_state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let warm_state = warm_expression_state(&patch);
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);

    let native_render = |host: &mut rizz_plugin_clap::host_service::PluginHostService,
                         state: &[u8],
                         at: u32,
                         final_wheel: bool,
                         resets: bool,
                         cold: bool| {
        let instance = rizz_core::PluginInstanceId::new();
        host.authorize_instrument(instance, FORGE_ID).unwrap();
        assert_eq!(
            host.restore_instance(FORGE_ID, "Forge", instance, Some(state)),
            rizz_plugin_clap::host_service::RestoreOutcome::Restored
        );
        let (mut processor, _) = host.checkout_processor(instance, 48_000, FRAMES).unwrap();
        let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(12);
        if cold {
            queue_expression_first_attack(&mut events, at, final_wheel, resets);
        }
        events.note_channel(at, 31, 0, 60, 96);
        events.note_channel(320, 31, 0, 60, 0);
        let mut left = [0.; FRAMES];
        let mut right = [0.; FRAMES];
        processor.play(&mut left, &mut right, &events);
        drop(processor);
        host.poll();
        host.remove_instance(instance);
        (left.to_vec(), right.to_vec())
    };

    for at in [0, 1] {
        let cold_steps = expression_first_attack_steps(at);
        let cold_native = native_render(&mut host, &cold_state, at, true, true, true);
        let cold_reference = studio_monitor_reference_render(&patch, &cold_steps, FRAMES);
        assert_eq!(
            stereo_bits(&cold_native),
            stereo_bits(&cold_reference),
            "offset {at}: cold first attack diverged from the input-H Studio monitor projection"
        );

        let warm_steps = [
            StudioMonitorStep::NoteOn {
                sample: at,
                pitch: 60,
                note_id: 31,
                velocity: midi_unit_velocity(96),
            },
            StudioMonitorStep::NoteOff {
                sample: 320,
                pitch: 60,
                note_id: 31,
            },
        ];
        let warm_native = native_render(&mut host, &warm_state, at, true, true, false);
        let warm_reference = warm_studio_expression_render(&patch, &warm_steps, FRAMES);
        assert_eq!(
            stereo_bits(&warm_native),
            stereo_bits(&warm_reference),
            "offset {at}: warm steady attack diverged from the input-H Studio monitor projection"
        );
        assert_eq!(
            stereo_bits(&cold_native),
            stereo_bits(&warm_native),
            "offset {at}: cold duplicate/reset scheduling did not reach the warm steady state"
        );
        assert!(
            cold_native
                .0
                .iter()
                .chain(&cold_native.1)
                .any(|sample| sample.abs() > 0.001),
            "offset {at}: expression comparison must render audible output"
        );

        let continuous_native = {
            let instance = rizz_core::PluginInstanceId::new();
            host.authorize_instrument(instance, FORGE_ID).unwrap();
            assert_eq!(
                host.restore_instance(FORGE_ID, "Forge", instance, Some(&cold_state)),
                rizz_plugin_clap::host_service::RestoreOutcome::Restored
            );
            let (mut processor, _) = host.checkout_processor(instance, 48_000, FRAMES).unwrap();
            let mut warm_events = rizz_plugin_clap::InstrumentEvents::with_capacity(4);
            warm_events.parameter(0, ID_BEND, 0.5);
            warm_events.parameter(0, ID_WHEEL, 1.);
            warm_events.parameter(0, ID_PRESSURE, 0.);
            let mut warm_left = [0.; FRAMES];
            let mut warm_right = [0.; FRAMES];
            processor.play(&mut warm_left, &mut warm_right, &warm_events);

            let mut attack_events = rizz_plugin_clap::InstrumentEvents::with_capacity(8);
            attack_events.parameter(0, ID_BEND, 0.5);
            attack_events.parameter(0, ID_WHEEL, 1.);
            attack_events.parameter(0, ID_PRESSURE, 0.);
            attack_events.note_channel(at, 31, 0, 60, 96);
            attack_events.note_channel(320, 31, 0, 60, 0);
            let mut left = [0.; FRAMES];
            let mut right = [0.; FRAMES];
            processor.play(&mut left, &mut right, &attack_events);
            drop(processor);
            host.poll();
            host.remove_instance(instance);
            (left.to_vec(), right.to_vec())
        };
        let continuous_reference = {
            let mut render = studio_monitor_prepare_render(&patch, FRAMES);
            let warm_steps = [
                StudioMonitorStep::Bend {
                    sample: 0,
                    value: 0.,
                },
                StudioMonitorStep::Wheel {
                    sample: 0,
                    value: 1.,
                },
                StudioMonitorStep::Pressure {
                    sample: 0,
                    value: 0.,
                },
            ];
            let _ = studio_monitor_process(&mut render, &warm_steps, FRAMES);
            let mut attack_steps = warm_steps.to_vec();
            attack_steps.extend_from_slice(&[
                StudioMonitorStep::NoteOn {
                    sample: at,
                    pitch: 60,
                    note_id: 31,
                    velocity: midi_unit_velocity(96),
                },
                StudioMonitorStep::NoteOff {
                    sample: 320,
                    pitch: 60,
                    note_id: 31,
                },
            ]);
            studio_monitor_process(&mut render, &attack_steps, FRAMES)
        };
        assert_eq!(
            stereo_bits(&continuous_native),
            stereo_bits(&continuous_reference),
            "offset {at}: continuously warm attack diverged from the input-H Studio monitor projection"
        );
        assert_eq!(
            stereo_bits(&cold_native),
            stereo_bits(&continuous_native),
            "offset {at}: cold first attack diverged from the continuously warm steady state"
        );

        let no_reset = native_render(&mut host, &cold_state, at, true, false, true);
        assert_ne!(
            stereo_bits(&cold_native),
            stereo_bits(&no_reset),
            "offset {at}: the fixture cannot detect a missing bend/pressure reset"
        );
        let low_wheel = native_render(&mut host, &cold_state, at, false, true, true);
        assert_ne!(
            stereo_bits(&cold_native),
            stereo_bits(&low_wheel),
            "offset {at}: the fixture cannot detect first-writer wheel precedence"
        );
    }
    host.poll();
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_simultaneous_duplicate_steps_match_split_and_contiguous_abi() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 128;
    const AT: u32 = 64;
    let patch = expression_first_attack_patch();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);

    let run = |host: &mut rizz_plugin_clap::host_service::PluginHostService,
               maxblock: usize,
               final_writers: bool| {
        let instance = rizz_core::PluginInstanceId::new();
        host.authorize_instrument(instance, FORGE_ID).unwrap();
        assert_eq!(
            host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
            rizz_plugin_clap::host_service::RestoreOutcome::Restored
        );
        let (mut processor, _) = host.checkout_processor(instance, 48_000, maxblock).unwrap();
        let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(8);
        events.note_channel(0, 31, 0, 60, 96);
        events.parameter(AT, ID_FILTER1_CUTOFF, 0.2);
        events.parameter(AT, ID_WHEEL, 0.25);
        if final_writers {
            events.parameter(AT, ID_FILTER1_CUTOFF, 0.8);
            events.parameter(AT, ID_WHEEL, 1.);
        }
        events.note_channel(120, 31, 0, 60, 0);
        let mut left = [0.; FRAMES];
        let mut right = [0.; FRAMES];
        processor.play(&mut left, &mut right, &events);
        drop(processor);
        host.poll();
        let captured = host.capture_state(instance).unwrap().unwrap();
        host.remove_instance(instance);
        ((left.to_vec(), right.to_vec()), captured)
    };

    let (contiguous, contiguous_state) = run(&mut host, FRAMES, true);
    let (split, split_state) = run(&mut host, 64, true);
    assert_eq!(
        contiguous_state, split_state,
        "split and contiguous state captures diverged"
    );
    let (component, _) = native_loader_state_payloads(&contiguous_state);
    let captured: serde_json::Value = serde_json::from_slice(component).unwrap();
    assert_eq!(
        captured["params"][param_index(ID_FILTER1_CUTOFF).unwrap()]
            .as_f64()
            .unwrap(),
        0.8,
        "cutoff state capture did not use the last writer"
    );
    assert_eq!(
        captured["params"][WHEEL].as_f64().unwrap(),
        1.,
        "wheel state capture did not use the last writer"
    );

    let initial_cutoff = patch_parameters(&patch)[param_index(ID_FILTER1_CUTOFF).unwrap()];
    let direct = direct_pressure_slur_render(
        &patch,
        &[
            LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: midi_unit_velocity(96),
                },
            },
            LiveEvent {
                sample: 120,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ],
        FRAMES,
        &[
            (
                param_index(ID_FILTER1_CUTOFF).unwrap(),
                &[(63, initial_cutoff), (64, 0.8)][..],
            ),
            (WHEEL, &[(63, 0.), (64, 1.)][..]),
        ],
    );
    let preecho = direct_pressure_slur_render(
        &patch,
        &[
            LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: midi_unit_velocity(96),
                },
            },
            LiveEvent {
                sample: 120,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ],
        FRAMES,
        &[
            (
                param_index(ID_FILTER1_CUTOFF).unwrap(),
                &[(63, 0.2), (64, 0.8)][..],
            ),
            (WHEEL, &[(63, 0.25), (64, 1.)][..]),
        ],
    );
    assert_eq!(
        stereo_bits(&contiguous),
        stereo_bits(&direct),
        "contiguous duplicate steps diverged from exact shared Forge steps"
    );
    assert_eq!(
        stereo_bits(&split),
        stereo_bits(&direct),
        "split duplicate steps diverged from exact shared Forge steps"
    );
    assert_ne!(
        stereo_bits(&contiguous),
        stereo_bits(&preecho),
        "the fixture cannot detect duplicate first-writer leakage before the step"
    );
    assert_eq!(
        stereo_bits(&contiguous),
        stereo_bits(&split),
        "duplicate step encoding depended on whether the ABI run split at the event"
    );
    assert!(
        contiguous
            .0
            .iter()
            .chain(&contiguous.1)
            .any(|sample| sample.abs() > 0.001),
        "simultaneous duplicate-step comparison must render audible output"
    );

    let (first_writer, _) = run(&mut host, FRAMES, false);
    assert_ne!(
        stereo_bits(&contiguous),
        stereo_bits(&first_writer),
        "the fixture cannot detect first-writer duplicate precedence"
    );
    host.poll();
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug)]
struct DryHookNote {
    start: u32,
    end: u32,
    key: u8,
    velocity: u8,
    note_id: i32,
}

#[cfg(target_os = "linux")]
fn dry_hook_fixture() -> (Vec<DryHookNote>, usize) {
    let pattern = rizz_engine::compose::generate(&serde_json::json!({
        "style": "hook",
        "root": 62,
        "scale": "minor",
        "bars": 1,
    }))
    .unwrap();
    assert_eq!(pattern["root"], 2);
    assert_eq!(pattern["scale"], "Minor");
    let notes = pattern["notes"].as_array().unwrap();
    assert_eq!(
        notes
            .iter()
            .map(|note| (
                note["key"].as_u64().unwrap(),
                note["velocity"].as_u64().unwrap()
            ))
            .collect::<Vec<_>>(),
        [(62, 100), (65, 84), (69, 96), (65, 94), (64, 80), (62, 102)]
    );
    let map = ConstantTempoMap::new(TempoBpm::new(124.).unwrap(), 48000).unwrap();
    let mut converted = Vec::new();
    for (index, note) in notes.iter().enumerate() {
        let start_tick = note["start"].as_u64().unwrap() as i64;
        let end_tick = start_tick + note["duration"].as_u64().unwrap() as i64;
        let start = map.ticks_to_samples(Ticks(start_tick)).get();
        let end = map.ticks_to_samples(Ticks(end_tick)).get();
        assert!(0 <= start && start < end);
        converted.push(DryHookNote {
            start: start as u32,
            end: end as u32,
            key: note["key"].as_u64().unwrap() as u8,
            velocity: note["velocity"].as_u64().unwrap() as u8,
            note_id: 40 + index as i32,
        });
    }
    let frames = map.ticks_to_samples(Ticks::BAR + Ticks::BEAT).get() as usize;
    assert_eq!(frames, 116_129);
    (converted, frames)
}

#[cfg(target_os = "linux")]
fn dry_hook_schedule(notes: &[DryHookNote]) -> Vec<(u32, bool, DryHookNote)> {
    let mut schedule = Vec::new();
    for &note in notes {
        schedule.push((note.start, true, note));
        schedule.push((note.end, false, note));
    }
    schedule.sort_by_key(|(sample, _, _)| *sample);
    schedule
}

#[cfg(target_os = "linux")]
fn direct_dry_hook_render(patch: &str, notes: &[DryHookNote], frames: usize) -> Stereo {
    let mut banks = RecipeBanks::default();
    let bound = banks.bind(patch).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::new(124.).unwrap(), 48000).unwrap();
    let mut node = ForgeNode::prepare(map, bound, &[]).unwrap();
    node.set_live_transport(124., 0, 0.);
    let mut render = RenderState::prepared(node, frames);
    render.automation.initial = patch_parameters(patch);
    for &(sample, on, note) in &dry_hook_schedule(notes) {
        let event = if on {
            AdapterEvent::NoteOn {
                sample,
                channel: 0,
                pitch: note.key,
                note_id: note.note_id,
                velocity: f32::from(note.velocity) / 127.,
            }
        } else {
            AdapterEvent::NoteOff {
                sample,
                channel: 0,
                pitch: note.key,
                note_id: note.note_id,
            }
        };
        push_adapter(&mut render, event);
    }
    render.sort_adapter_events();
    render.merge_and_convert(frames as i32);
    render.adapter_events.clear();
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    assert!(render.render_live_block(0, &mut left, &mut right));
    (left, right)
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_loader_d_minor_short_hook_dry_float_fingerprint_matches_shared_runtime() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    let patch = factory_patch();
    let (notes, frames) = dry_hook_fixture();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
    let (mut processor, _) = host.checkout_processor(instance, 48_000, frames).unwrap();
    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(16);
    for &(sample, on, note) in &dry_hook_schedule(&notes) {
        events.note_channel(
            sample,
            note.note_id as u32,
            0,
            note.key,
            if on { note.velocity } else { 0 },
        );
    }
    let map = ConstantTempoMap::new(TempoBpm::new(124.).unwrap(), 48000).unwrap();
    let transport = rizz_plugin_clap::PluginTransport::new(&map, 0, true, None);
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    processor.play_at(&mut left, &mut right, &events, transport);
    drop(processor);
    host.poll();
    host.remove_instance(instance);

    let native = (left, right);
    let direct = direct_dry_hook_render(&patch, &notes, frames);
    assert_eq!(
        stereo_bits(&native),
        stereo_bits(&direct),
        "124 BPM D minor short-hook native-loader render diverged from shared Forge"
    );
    assert!(
        native
            .0
            .iter()
            .chain(&native.1)
            .any(|sample| sample.abs() > 0.001),
        "dry short-hook fingerprint source must render audible output"
    );
    let fingerprint = stereo_fingerprint(&native.0, &native.1);
    assert_eq!(fingerprint, stereo_fingerprint(&direct.0, &direct.1));
    println!("dry_d_minor_short_hook_124bpm_fnv1a64={fingerprint}");
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_pressure_bend_manual_glide_slur_matches_shared_runtime() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    const FRAMES: usize = 512;
    let patch = pressure_slur_patch();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
    let (mut processor, _) = host.checkout_processor(instance, 48_000, FRAMES).unwrap();

    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(16);
    events.parameter(0, ID_GLIDE_TIME, 0.);
    events.parameter(0, ID_PRESSURE, 0.);
    events.parameter(0, ID_BEND, 0.5);
    events.note_channel(1, 31, 0, 60, 96);
    events.parameter(64, ID_GLIDE_TIME, 0.71);
    events.parameter(80, ID_PRESSURE, 0.25);
    events.parameter(88, ID_BEND, 0.75);
    events.note_channel(96, 32, 0, 64, 115);
    events.parameter(128, ID_PRESSURE, 0.9);
    events.parameter(144, ID_BEND, 0.25);
    events.parameter(192, ID_GLIDE_TIME, 0.);
    events.parameter(224, ID_BEND, 0.5);
    events.parameter(240, ID_PRESSURE, 0.);
    events.note_channel(256, 32, 0, 64, 0);
    events.note_channel(288, 31, 0, 60, 0);
    let mut left = [0.; FRAMES];
    let mut right = [0.; FRAMES];
    processor.play(&mut left, &mut right, &events);
    drop(processor);
    host.poll();
    assert!(!host.is_active(instance));
    host.remove_instance(instance);

    let plugin = (left.to_vec(), right.to_vec());
    let live = pressure_slur_live_events();
    let queues = pressure_slur_direct_queues();
    let direct = direct_pressure_slur_step_render(&patch, &live, FRAMES, &queues);
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&direct),
        "native host pressure/bend manual-glide slur diverged from shared Forge"
    );
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "native host pressure/bend slur must render audible output"
    );
}

#[cfg(target_os = "linux")]
fn byte_fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(target_os = "linux")]
fn run_pluginval_validation() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_PLUGINVAL") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_PLUGINVAL is not set"
            }),
            false,
            "FORGE_PLUGINVAL is not set".into(),
        );
    };
    let binary = stage_linux_bundle();
    let binary_bytes = std::fs::read(&binary).expect("read staged Forge.so");
    let bundle = binary
        .ancestors()
        .find(|path| path.extension().is_some_and(|x| x == "vst3"))
        .unwrap()
        .to_path_buf();
    let output_dir = nested_cargo_target_dir().join("pluginval");
    std::fs::create_dir_all(&output_dir).unwrap();
    let output_file = output_dir.join("forge-pluginval.log");
    let output = std::process::Command::new(&exe)
        .args(["--strictness-level", "5", "--output-dir"])
        .arg(&output_dir)
        .args(["--output-filename", "forge-pluginval.log", "--validate"])
        .arg(&bundle)
        .output()
        .expect("run pluginval");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let success_marker = stdout.contains("SUCCESS");
    let editor_marker = stdout.contains("Starting tests in: pluginval / Editor");
    let open_editor_marker =
        stdout.contains("Starting tests in: pluginval / Open editor whilst processing");
    let editor_automation_marker =
        stdout.contains("Starting tests in: pluginval / Editor Automation");
    let passed = output.status.success()
        && success_marker
        && editor_marker
        && open_editor_marker
        && editor_automation_marker;
    let evidence = serde_json::json!({
        "status": if passed { "passed" } else { "failed" },
        "classification": if passed {
            "independently_observed_pass"
        } else {
            "independently_observed_failure"
        },
        "executable": exe.to_string_lossy(),
        "strictness_level": 5,
        "skip_gui_tests": false,
        "exit_code": output.status.code(),
        "success_marker": success_marker,
        "editor_marker": editor_marker,
        "open_editor_marker": open_editor_marker,
        "editor_automation_marker": editor_automation_marker,
        "validated_bundle": bundle.to_string_lossy(),
        "validated_binary": binary.to_string_lossy(),
        "validated_binary_len": binary_bytes.len(),
        "validated_binary_fnv1a64": byte_fingerprint(&binary_bytes),
        "log_file": output_file.to_string_lossy()
    });
    (
        evidence,
        passed,
        format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
    )
}

#[cfg(target_os = "linux")]
fn run_steinberg_validator_validation() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_VST3_VALIDATOR") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_VST3_VALIDATOR is not set"
            }),
            false,
            "FORGE_VST3_VALIDATOR is not set".into(),
        );
    };
    let binary = stage_linux_bundle();
    let binary_bytes = std::fs::read(&binary).expect("read staged Forge.so");
    let bundle = binary
        .ancestors()
        .find(|path| path.extension().is_some_and(|x| x == "vst3"))
        .unwrap()
        .to_path_buf();
    let output_dir = nested_cargo_target_dir().join("steinberg-validator");
    std::fs::create_dir_all(&output_dir).unwrap();
    let output_file = output_dir.join("forge-validator.log");
    let output = std::process::Command::new(&exe)
        .arg(&bundle)
        .output()
        .expect("run Steinberg VST3 validator");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    std::fs::write(&output_file, format!("{stdout}\n{stderr}")).unwrap();
    let zero_failures = stdout.contains("0 tests failed");
    let passed = output.status.success() && zero_failures;
    let evidence = serde_json::json!({
        "status": if passed { "passed" } else { "failed" },
        "classification": if passed {
            "independently_observed_pass"
        } else {
            "independently_observed_failure"
        },
        "executable": exe.to_string_lossy(),
        "exit_code": output.status.code(),
        "zero_failures_marker": zero_failures,
        "validated_bundle": bundle.to_string_lossy(),
        "validated_binary": binary.to_string_lossy(),
        "validated_binary_len": binary_bytes.len(),
        "validated_binary_fnv1a64": byte_fingerprint(&binary_bytes),
        "log_file": output_file.to_string_lossy()
    });
    (
        evidence,
        passed,
        format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
    )
}

#[cfg(target_os = "linux")]
fn steinberg_validator_validation() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_steinberg_validator_validation)
}

#[cfg(target_os = "linux")]
fn carla_bundle() -> (std::path::PathBuf, std::path::PathBuf, Vec<u8>) {
    let binary = stage_linux_bundle();
    let binary_bytes = std::fs::read(&binary).expect("read staged Forge.so");
    let bundle = binary
        .ancestors()
        .find(|path| path.extension().is_some_and(|x| x == "vst3"))
        .unwrap()
        .to_path_buf();
    (bundle, binary, binary_bytes)
}

#[cfg(target_os = "linux")]
fn run_carla_discovery_validation() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_CARLA_DISCOVERY") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_CARLA_DISCOVERY is not set"
            }),
            false,
            "FORGE_CARLA_DISCOVERY is not set".into(),
        );
    };
    let (bundle, binary, binary_bytes) = carla_bundle();
    let output_dir = nested_cargo_target_dir().join("carla");
    std::fs::create_dir_all(&output_dir).unwrap();
    let output_file = output_dir.join("forge-carla-discovery.log");
    let xvfb = PrivateXvfb::start();
    let xvfb_display = xvfb.as_ref().map(|server| server.display.clone());
    let mut command = std::process::Command::new(&exe);
    command.args(["vst3"]).arg(&bundle);
    if let Some(server) = &xvfb {
        command
            .env("DISPLAY", &server.display)
            .env("XAUTHORITY", &server.auth_file);
    }
    let output = command.output().expect("run Carla discovery");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    std::fs::write(&output_file, format!("{stdout}\n{stderr}")).unwrap();
    let expected = [
        "carla-discovery::category::synth",
        "carla-discovery::name::Forge",
        "carla-discovery::maker::RizzDAW",
        "carla-discovery::audio.ins::0",
        "carla-discovery::audio.outs::2",
        "carla-discovery::midi.ins::1",
        "carla-discovery::parameters.ins::14",
    ];
    let missing = expected
        .iter()
        .filter(|marker| !stdout.contains(**marker))
        .copied()
        .collect::<Vec<_>>();
    let passed = output.status.success() && missing.is_empty();
    let evidence = serde_json::json!({
        "status": if passed { "passed" } else { "failed" },
        "classification": if passed {
            "independently_observed_pass"
        } else {
            "independently_observed_failure"
        },
        "executable": exe.to_string_lossy(),
        "exit_code": output.status.code(),
        "missing_markers": missing,
        "validated_bundle": bundle.to_string_lossy(),
        "validated_binary": binary.to_string_lossy(),
        "validated_binary_len": binary_bytes.len(),
        "validated_binary_fnv1a64": byte_fingerprint(&binary_bytes),
        "private_xvfb_display": xvfb_display,
        "log_file": output_file.to_string_lossy()
    });
    (
        evidence,
        passed,
        format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
    )
}

#[cfg(target_os = "linux")]
fn carla_discovery_validation() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_carla_discovery_validation)
}

#[cfg(target_os = "linux")]
fn run_carla_single_smoke() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_CARLA_SINGLE") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_CARLA_SINGLE is not set"
            }),
            false,
            "FORGE_CARLA_SINGLE is not set".into(),
        );
    };
    let (bundle, binary, binary_bytes) = carla_bundle();
    let output_dir = nested_cargo_target_dir().join("carla");
    std::fs::create_dir_all(&output_dir).unwrap();
    let output_file = output_dir.join("forge-carla-single-smoke.log");
    let client_name = format!("forge-smoke-{}", std::process::id());
    let xvfb = PrivateXvfb::start();
    let xvfb_display = xvfb.as_ref().map(|server| server.display.clone());
    let mut command = std::process::Command::new(&exe);
    command
        .args(["vst3"])
        .arg(&bundle)
        .env("CARLA_BRIDGE_DUMMY", "1")
        .env("CARLA_CLIENT_NAME", &client_name)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    if let Some(server) = &xvfb {
        command
            .env("DISPLAY", &server.display)
            .env("XAUTHORITY", &server.auth_file);
    }
    let mut child = command.spawn().expect("spawn Carla single-plugin host");
    std::thread::sleep(Duration::from_secs(5));
    let terminated_after_smoke = match child.try_wait() {
        Ok(None) => {
            let status = std::process::Command::new("kill")
                .arg("-TERM")
                .arg(child.id().to_string())
                .status()
                .expect("terminate Carla single-plugin host");
            assert!(status.success());
            true
        }
        Ok(Some(_)) => false,
        Err(error) => panic!("poll Carla single-plugin host: {error}"),
    };
    let output = child
        .wait_with_output()
        .expect("collect Carla single-plugin host output");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    std::fs::write(&output_file, format!("{stdout}\n{stderr}")).unwrap();
    let combined = format!("{stdout}\n{stderr}");
    let engine_started = combined.contains("CarlaEngineDummy audio thread started");
    let plugin_action_done = combined.contains("ScopedPluginAction(0) - blocking DONE");
    let fatal_engine_failure = combined.contains("Failed to init engine")
        || combined.contains("Plugin bridge error")
        || combined.contains("Failed to load plugin");
    let passed =
        terminated_after_smoke && engine_started && plugin_action_done && !fatal_engine_failure;
    let evidence = serde_json::json!({
        "status": if passed { "passed" } else { "failed" },
        "classification": if passed {
            "independently_observed_pass"
        } else {
            "independently_observed_failure"
        },
        "executable": exe.to_string_lossy(),
        "exit_code": output.status.code(),
        "terminated_after_smoke": terminated_after_smoke,
        "engine_started_marker": engine_started,
        "plugin_action_done_marker": plugin_action_done,
        "fatal_engine_failure_marker": fatal_engine_failure,
        "validated_bundle": bundle.to_string_lossy(),
        "validated_binary": binary.to_string_lossy(),
        "validated_binary_len": binary_bytes.len(),
        "validated_binary_fnv1a64": byte_fingerprint(&binary_bytes),
        "private_xvfb_display": xvfb_display,
        "log_file": output_file.to_string_lossy()
    });
    (
        evidence,
        passed,
        format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
    )
}

#[cfg(target_os = "linux")]
fn carla_single_smoke() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_carla_single_smoke)
}

#[cfg(target_os = "linux")]
fn validate_carla_host_saved_component_state(
    evidence: &serde_json::Value,
) -> (serde_json::Value, bool) {
    let Some(path) = evidence
        .pointer("/artifacts/after_two_wheel_up_icomponent_state_bytes")
        .and_then(serde_json::Value::as_str)
    else {
        return (
            serde_json::json!({
                "status": "failed",
                "failure": "Carla report has no after_two_wheel_up IComponent state artifact"
            }),
            false,
        );
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return (
                serde_json::json!({
                    "status": "failed",
                    "artifact": path,
                    "failure": format!("could not read host-saved IComponent state: {error}")
                }),
                false,
            );
        }
    };
    let parsed: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(parsed) => parsed,
        Err(error) => {
            return (
                serde_json::json!({
                    "status": "failed",
                    "artifact": path,
                    "artifact_len": bytes.len(),
                    "artifact_sha256": sha256_hex(&bytes),
                    "failure": format!("host-saved IComponent state is not valid JSON: {error}")
                }),
                false,
            );
        }
    };
    let expected_osc1_pos = parsed
        .pointer("/params/2")
        .and_then(serde_json::Value::as_f64);
    let (restore_result, observed_osc1_pos, save_result, resaved, terminate_result) = unsafe {
        let input = ComWrapper::new(Stream::new());
        input.bytes.borrow_mut().extend_from_slice(&bytes);
        let input_ptr = input.as_com_ref::<IBStream>().unwrap().as_ptr();
        let component = instance();
        let restore_result = component.setState(input_ptr);
        let controller = component.cast::<IEditController>().unwrap();
        let observed_osc1_pos = controller.getParamNormalized(ID_OSC1_POS);
        let output = ComWrapper::new(Stream::new());
        let output_ptr = output.as_com_ref::<IBStream>().unwrap().as_ptr();
        let save_result = component.getState(output_ptr);
        let resaved = output.bytes.borrow().clone();
        let terminate_result = component.terminate();
        (
            restore_result,
            observed_osc1_pos,
            save_result,
            resaved,
            terminate_result,
        )
    };
    let artifact_sha256 = sha256_hex(&bytes);
    let reported_sha256 = evidence
        .pointer("/states/after_two_wheel_up_icomponent_state_sha256")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let osc1_pos_exact =
        expected_osc1_pos.is_some_and(|expected| expected.to_bits() == observed_osc1_pos.to_bits());
    let resaved_byte_exact = resaved == bytes;
    let passed = restore_result == kResultOk
        && save_result == kResultOk
        && terminate_result == kResultOk
        && osc1_pos_exact
        && resaved_byte_exact
        && reported_sha256 == artifact_sha256;
    (
        serde_json::json!({
            "status": if passed { "passed" } else { "failed" },
            "classification": "actual_host_saved_state_restored_through_compiled_vst3_abi",
            "artifact": path,
            "artifact_len": bytes.len(),
            "artifact_sha256": artifact_sha256,
            "reported_sha256": reported_sha256,
            "restore_result": restore_result,
            "save_result": save_result,
            "terminate_result": terminate_result,
            "osc1_pos_expected": expected_osc1_pos,
            "osc1_pos_observed": observed_osc1_pos,
            "osc1_pos_exact": osc1_pos_exact,
            "resaved_len": resaved.len(),
            "resaved_sha256": sha256_hex(&resaved),
            "resaved_byte_exact": resaved_byte_exact,
            "interpretation": "the exact IComponent bytes Carla/JUCE saved after host-mediated wheel input restore through a fresh compiled VST3 instance and resave byte-exactly; this validates host-container state portability, not cross-platform or legacy-version migration"
        }),
        passed,
    )
}

#[cfg(target_os = "linux")]
fn run_carla_editor_input_validation() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_CARLA_SINGLE") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_CARLA_SINGLE is not set"
            }),
            false,
            "FORGE_CARLA_SINGLE is not set".into(),
        );
    };
    if std::env::var_os("FORGE_CARLA_EDITOR_INPUT").is_none() {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_CARLA_EDITOR_INPUT is not set"
            }),
            false,
            "FORGE_CARLA_EDITOR_INPUT is not set".into(),
        );
    }
    let (bundle, _binary, binary_bytes) = carla_bundle();
    let output_dir = nested_cargo_target_dir().join("carla");
    std::fs::create_dir_all(&output_dir).unwrap();
    let output_file = output_dir.join("forge-carla-editor-input.json");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts")
        .join("carla-editor-input.py");
    let xvfb = PrivateXvfb::start();
    let xvfb_display = xvfb.as_ref().map(|server| server.display.clone());
    let mut command = std::process::Command::new("python3");
    command
        .arg(script)
        .arg("--carla")
        .arg(&exe)
        .arg("--bundle")
        .arg(&bundle)
        .arg("--output")
        .arg(&output_file);
    if let Some(server) = &xvfb {
        command
            .env("DISPLAY", &server.display)
            .env("XAUTHORITY", &server.auth_file);
    }
    let output = command
        .output()
        .expect("run Carla interactive editor-input harness");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report_bytes = std::fs::read(&output_file).unwrap_or_default();
    let report_text = String::from_utf8_lossy(&report_bytes).into_owned();
    let mut evidence: serde_json::Value =
        serde_json::from_slice(&report_bytes).unwrap_or_else(|_| {
            serde_json::json!({
                "status": "failed",
                "classification": "independently_observed_failure",
                "failure": "Carla editor-input harness did not produce valid JSON"
            })
        });
    let expected_sha256 = sha256_hex(&binary_bytes);
    let reported_sha256 = evidence
        .get("validated_binary_sha256")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let reported_len = evidence
        .get("validated_binary_len")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let exact_binary_bound =
        reported_sha256 == expected_sha256 && reported_len == binary_bytes.len() as u64;
    let host_passed = output.status.success()
        && evidence.get("status").and_then(serde_json::Value::as_str) == Some("passed")
        && exact_binary_bound;
    let (host_state_restore, host_state_passed) = if host_passed {
        validate_carla_host_saved_component_state(&evidence)
    } else {
        (
            serde_json::json!({
                "status": "not_run",
                "reason": "Carla host-mediated input or exact binary binding did not pass"
            }),
            false,
        )
    };
    if let Some(object) = evidence.as_object_mut() {
        object.insert(
            "cargo_selected_binary_sha256".into(),
            serde_json::Value::String(expected_sha256),
        );
        object.insert(
            "cargo_selected_binary_fnv1a64".into(),
            serde_json::Value::String(byte_fingerprint(&binary_bytes)),
        );
        object.insert(
            "exact_binary_bound".into(),
            serde_json::Value::Bool(exact_binary_bound),
        );
        object.insert(
            "report_file".into(),
            serde_json::Value::String(output_file.to_string_lossy().into_owned()),
        );
        object.insert("host_saved_state_restore".into(), host_state_restore);
        object.insert(
            "private_xvfb_display".into(),
            xvfb_display
                .map(serde_json::Value::String)
                .unwrap_or(serde_json::Value::Null),
        );
    }
    if let Ok(serialized) = serde_json::to_vec_pretty(&evidence) {
        let _ = std::fs::write(&output_file, serialized);
    }
    let passed = output.status.success()
        && evidence.get("status").and_then(serde_json::Value::as_str) == Some("passed")
        && exact_binary_bound
        && host_state_passed;
    (
        evidence,
        passed,
        format!(
            "stdout:
{stdout}
stderr:
{stderr}
report:
{report_text}"
        ),
    )
}

#[cfg(target_os = "linux")]
fn carla_editor_input_validation() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_carla_editor_input_validation)
}

#[cfg(target_os = "linux")]
fn run_reaper_daw_smoke() -> (serde_json::Value, bool, String) {
    let Some(exe) = std::env::var_os("FORGE_REAPER") else {
        return (
            serde_json::json!({
                "status": "not_run",
                "classification": "filtered/not_run",
                "reason": "FORGE_REAPER is not set"
            }),
            false,
            "FORGE_REAPER is not set".into(),
        );
    };
    let (bundle, binary, binary_bytes) = carla_bundle();
    let output_dir = nested_cargo_target_dir().join("reaper");
    std::fs::create_dir_all(&output_dir).unwrap();
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scripts")
        .join("reaper-smoke.sh");
    let output = std::process::Command::new(&script)
        .arg(&exe)
        .arg(&bundle)
        .arg(&output_dir)
        .output()
        .expect("run REAPER DAW smoke");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report_file = output_dir.join("reaper-smoke.json");
    let report = std::fs::read_to_string(&report_file)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let report_passed = report
        .as_ref()
        .and_then(|value| value.get("status"))
        .is_some_and(|status| status == "passed");
    let passed = output.status.success() && report_passed;
    let evidence = serde_json::json!({
        "status": if passed { "passed" } else { "failed" },
        "classification": if passed {
            "independently_observed_pass"
        } else {
            "independently_observed_failure"
        },
        "executable": exe.to_string_lossy(),
        "script": script.to_string_lossy(),
        "exit_code": output.status.code(),
        "report_file": report_file.to_string_lossy(),
        "report_passed": report_passed,
        "validated_bundle": bundle.to_string_lossy(),
        "validated_binary": binary.to_string_lossy(),
        "validated_binary_len": binary_bytes.len(),
        "validated_binary_fnv1a64": byte_fingerprint(&binary_bytes),
        "report": report.unwrap_or(serde_json::Value::Null)
    });
    (
        evidence,
        passed,
        format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
    )
}

#[cfg(target_os = "linux")]
fn reaper_daw_smoke() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_reaper_daw_smoke)
}

#[cfg(target_os = "linux")]
fn pluginval_validation() -> &'static (serde_json::Value, bool, String) {
    static EVIDENCE: std::sync::OnceLock<(serde_json::Value, bool, String)> =
        std::sync::OnceLock::new();
    EVIDENCE.get_or_init(run_pluginval_validation)
}

#[cfg(target_os = "linux")]
#[test]
fn external_steinberg_validator_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = steinberg_validator_validation();
    if evidence["status"] == "not_run" {
        eprintln!("skipping Steinberg validator: FORGE_VST3_VALIDATOR is not set");
        return;
    }
    assert!(
        passed,
        "Steinberg VST3 validator failed
evidence:
{evidence:#}
{output}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn external_carla_discovery_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = carla_discovery_validation();
    if evidence["status"] == "not_run" {
        eprintln!("skipping Carla discovery: FORGE_CARLA_DISCOVERY is not set");
        return;
    }
    assert!(
        passed,
        "Carla discovery failed
evidence:
{evidence:#}
{output}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn external_carla_single_smoke_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = carla_single_smoke();
    if evidence["status"] == "not_run" {
        eprintln!("skipping Carla single smoke: FORGE_CARLA_SINGLE is not set");
        return;
    }
    assert!(
        passed,
        "Carla single-plugin smoke failed
evidence:
{evidence:#}
{output}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn external_carla_editor_input_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = carla_editor_input_validation();
    if evidence["status"] == "not_run" {
        eprintln!(
            "skipping Carla editor input: FORGE_CARLA_SINGLE or FORGE_CARLA_EDITOR_INPUT is not set"
        );
        return;
    }
    assert!(
        passed,
        "Carla interactive editor-input validation failed
evidence:
{evidence:#}
{output}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn external_reaper_daw_smoke_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = reaper_daw_smoke();
    if evidence["status"] == "not_run" {
        eprintln!("skipping REAPER DAW smoke: FORGE_REAPER is not set");
        return;
    }
    assert!(
        passed,
        "REAPER DAW smoke failed\nevidence:\n{evidence:#}\n{output}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn external_pluginval_validation_when_configured() {
    let _native_window_serial = native_window_test_guard();
    let (evidence, passed, output) = pluginval_validation();
    if evidence["status"] == "not_run" {
        eprintln!("skipping pluginval: FORGE_PLUGINVAL is not set");
        return;
    }
    assert!(
        passed,
        "pluginval failed\nevidence:\n{evidence:#}\n{output}"
    );
}

fn continuous_transport_context_at_rate(
    sample: i64,
    music: f64,
    tempo: f64,
    sample_rate: u32,
) -> ProcessContext {
    let mut context: ProcessContext = unsafe { zeroed() };
    context.state = states_and_flags_to_ffi(
        ProcessContext_::StatesAndFlags_::kPlaying
            | ProcessContext_::StatesAndFlags_::kTempoValid
            | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
    );
    context.sampleRate = f64::from(sample_rate);
    context.projectTimeSamples = sample;
    context.projectTimeMusic = music;
    context.tempo = tempo;
    context
}

fn continuous_transport_context(sample: i64, music: f64, tempo: f64) -> ProcessContext {
    continuous_transport_context_at_rate(sample, music, tempo, 48000)
}

fn stopped_transport_context(sample: i64, music: f64, tempo: f64) -> ProcessContext {
    let mut context = continuous_transport_context(sample, music, tempo);
    context.state = states_and_flags_to_ffi(
        ProcessContext_::StatesAndFlags_::kTempoValid
            | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
    );
    context
}

fn transport_music_at_rate(sample: i64, tempo: f64, sample_rate: u32) -> f64 {
    sample as f64 * tempo / (60. * f64::from(sample_rate))
}

fn transport_music_at(sample: i64, tempo: f64) -> f64 {
    transport_music_at_rate(sample, tempo, 48000)
}

fn cycled_transport_context(
    sample: i64,
    music: f64,
    tempo: f64,
    cycle_start: i64,
    cycle_end: i64,
) -> ProcessContext {
    let mut context = continuous_transport_context(sample, music, tempo);
    context.state |= states_and_flags_to_ffi(
        ProcessContext_::StatesAndFlags_::kCycleActive
            | ProcessContext_::StatesAndFlags_::kCycleValid,
    );
    context.cycleStartMusic = transport_music_at(cycle_start, tempo);
    context.cycleEndMusic = transport_music_at(cycle_end, tempo);
    context
}

fn transport_loop_cases() -> [(&'static str, u8, f32); 3] {
    [
        ("Wobble 1/8T", 60, 1.),
        ("Copper Kite", 72, 0.5),
        ("Rain Chain", 64, 0.9),
    ]
}

fn render_transport_loop_comparison(preset: &str, key: u8, velocity: f32) -> bool {
    unsafe {
        let raw = presets::find(preset).unwrap().patch_json();
        let c = instance();
        restore_patch_on_instance(&c, &raw);
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 64);
        let on = ComWrapper::new(Events(vec![note_on(1, key as i16, velocity)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let music64 = 64. * 120. / (60. * 48000.);
        let mut first_context = continuous_transport_context(0, 0., 120.);
        let mut second_context = continuous_transport_context(64, music64, 120.);
        let mut loop_context = continuous_transport_context(0, 0., 120.);
        let (first_l, first_r) = process_with_context(&p, on.as_ptr(), 64, &mut first_context);
        let (second_l, second_r) = process_with_context(&p, null_mut(), 64, &mut second_context);
        let (loop_l, loop_r) = process_with_context(&p, null_mut(), 64, &mut loop_context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let plugin = (
            [first_l, second_l, loop_l].concat(),
            [first_r, second_r, loop_r].concat(),
        );

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&raw).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        let events = [LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key,
                velocity,
            },
        }];
        let mut direct_l = Vec::new();
        let mut direct_r = Vec::new();
        for (base, music, with_note) in [(0, 0., true), (64, music64, false), (0, 0., false)] {
            node.set_live_transport(120., base, music);
            let positions: Vec<_> = (base..base + 64).collect();
            let mut left = vec![0.; 64];
            let mut right = vec![0.; 64];
            node.render_live(
                &positions,
                if with_note { &events } else { &[] },
                &mut left,
                &mut right,
                &mut (),
            );
            direct_l.extend(left);
            direct_r.extend(right);
        }
        stereo_bits(&plugin) == stereo_bits(&(direct_l, direct_r))
    }
}

#[test]
fn host_transport_loop_matches_shared_runtime_bit_exactly() {
    for (preset, key, velocity) in transport_loop_cases() {
        assert!(
            render_transport_loop_comparison(preset, key, velocity),
            "{preset} key {key} velocity {velocity}"
        );
    }
}

fn synced_lfo_wrap_patch() -> String {
    let mut patch: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
    let set = patch["set"].as_object_mut().unwrap();
    set.insert("osc1.level".into(), serde_json::json!(0.));
    set.insert("osc2.level".into(), serde_json::json!(0.));
    set.insert("filter1.mode".into(), serde_json::json!("off"));
    set.insert("env1.sustain".into(), serde_json::json!(1.));
    set.insert("lfo1.global".into(), serde_json::json!(true));
    set.insert("lfo1.sync".into(), serde_json::json!("1/32"));
    patch["route"] = serde_json::json!([{
        "slot": 1,
        "source": "lfo1",
        "dest": "osc1.level",
        "depth": 0.45,
    }]);
    let patch = patch.to_string();
    let bound = RecipeBanks::default().bind(&patch).unwrap();
    let route = bound.routes[0].expect("synced LFO wrap route");
    assert!(matches!(route.source, Source::Lfo(1)));
    assert_eq!(route.dest, control_id("osc1.level").unwrap());
    assert_eq!(route.depth, 0.45);
    patch
}

fn wrap_transport_blocks() -> [(i64, i32); 3] {
    [(28_800, 1200), (25_680, 3120), (28_800, 960)]
}

fn continuous_transport_blocks() -> [(i64, i32); 3] {
    [(28_800, 1200), (30_000, 3120), (33_120, 960)]
}

fn direct_synced_lfo_render_at_rate(
    raw: &str,
    blocks: &[(i64, i32)],
    retrigger_at_wrap: bool,
    sample_rate: u32,
) -> Stereo {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(raw).unwrap();
    let tempo = TempoBpm::new(100.).unwrap();
    let map = ConstantTempoMap::new(tempo, sample_rate).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let mut direct_l = Vec::new();
    let mut direct_r = Vec::new();
    for (block_index, &(base, frames)) in blocks.iter().enumerate() {
        let positions: Vec<_> = (base..base + i64::from(frames)).collect();
        let mut events = Vec::new();
        if block_index == 0 {
            events.push(LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 69,
                    velocity: 1.,
                },
            });
        }
        if retrigger_at_wrap && block_index == 1 {
            events.push(LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOff { lane: 0 },
            });
            events.push(LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 69,
                    velocity: 1.,
                },
            });
        }
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        node.render_live(&positions, &events, &mut left, &mut right, &mut ());
        direct_l.extend(left);
        direct_r.extend(right);
    }
    (direct_l, direct_r)
}

fn direct_synced_lfo_render(raw: &str, blocks: &[(i64, i32)], retrigger_at_wrap: bool) -> Stereo {
    direct_synced_lfo_render_at_rate(raw, blocks, retrigger_at_wrap, 48000)
}

fn plugin_synced_lfo_render(raw: &str, blocks: &[(i64, i32)]) -> Stereo {
    unsafe {
        let c = instance();
        restore_patch_on_instance(&c, raw);
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 5280);
        let mut plugin_l = Vec::new();
        let mut plugin_r = Vec::new();
        for (block_index, &(base, frames)) in blocks.iter().enumerate() {
            let events = if block_index == 0 {
                vec![note_on_id(1, 69, 1, 1.)]
            } else {
                Vec::new()
            };
            let input = ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let mut context =
                continuous_transport_context(base, transport_music_at(base, 100.), 100.);
            let (left, right) = process_with_context(&p, input.as_ptr(), frames, &mut context);
            plugin_l.extend(left);
            plugin_r.extend(right);
        }
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        (plugin_l, plugin_r)
    }
}

fn stereo_bits_from(stereo: &Stereo, start: usize) -> (Vec<u32>, Vec<u32>) {
    (
        stereo.0[start..].iter().map(|x| x.to_bits()).collect(),
        stereo.1[start..].iter().map(|x| x.to_bits()).collect(),
    )
}

#[test]
fn synced_global_lfo_mid_note_host_cycle_matches_studio_positions_without_gate_reset() {
    let patch = synced_lfo_wrap_patch();
    let wrap = wrap_transport_blocks();
    let plugin = plugin_synced_lfo_render(&patch, &wrap);
    let studio = direct_synced_lfo_render(&patch, &wrap, false);
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "synced LFO wrap comparison must be audible"
    );
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&studio),
        "mid-note host cycle diverged from Studio live positions"
    );

    let continuous = direct_synced_lfo_render(&patch, &continuous_transport_blocks(), false);
    assert_ne!(
        stereo_bits_from(&studio, 1200),
        stereo_bits_from(&continuous, 1200),
        "the looped clock discontinuity had no audible phase effect"
    );
    let retriggered = direct_synced_lfo_render(&patch, &wrap, true);
    assert_ne!(
        stereo_bits_from(&studio, 1200),
        stereo_bits_from(&retriggered, 1200),
        "the correct clock-jump render is indistinguishable from a gate reset"
    );
}

#[test]
fn synced_global_lfo_inside_one_host_block_cycle_matches_studio_positions() {
    let patch = synced_lfo_wrap_patch();
    unsafe {
        let c = instance();
        restore_patch_on_instance(&c, &patch);
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 5280);
        let input = ComWrapper::new(Events(vec![note_on_id(1, 69, 1, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut context = cycled_transport_context(28_800, 1., 100., 25_680, 30_000);
        let plugin = process_with_context(&p, input.as_ptr(), 5280, &mut context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let studio = direct_synced_lfo_render(&patch, &wrap_transport_blocks(), false);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&studio),
            "an unsplit host block containing the cycle diverged from Studio live positions"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_synced_global_lfo_mid_note_cycle_matches_studio_positions() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    let patch = synced_lfo_wrap_patch();
    let state = native_vst3_state_envelope(&interchange_state_bytes(&patch));
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(&state)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
    let (mut processor, _) = host.checkout_processor(instance, 48_000, 5280).unwrap();
    let tempo = TempoBpm::new(100.).unwrap();
    let map = ConstantTempoMap::new(tempo, 48000).unwrap();
    let mut plugin_l = Vec::new();
    let mut plugin_r = Vec::new();
    let wrap = wrap_transport_blocks();
    for (block_index, &(base, frames)) in wrap.iter().enumerate() {
        let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(1);
        if block_index == 0 {
            events.note_channel(1, 1, 0, 69, 127);
        }
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        let time = rizz_plugin_clap::PluginTransport::new(&map, base, true, Some((25_680, 30_000)));
        processor.play_at(&mut left, &mut right, &events, time);
        plugin_l.extend(left);
        plugin_r.extend(right);
    }
    drop(processor);
    host.poll();
    assert!(!host.is_active(instance));
    host.remove_instance(instance);

    let plugin = (plugin_l, plugin_r);
    let studio = direct_synced_lfo_render(&patch, &wrap, false);
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "native host synced LFO cycle comparison must be audible"
    );
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&studio),
        "native host mid-note cycle diverged from Studio live positions"
    );
}

#[test]
fn plugin_half_tick_seed_survives_continuous_reanchor_blocks() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);

        let wide_on = ComWrapper::new(Events(vec![note_on(75, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut wide_context = continuous_transport_context(0, 0., 140.);
        let wide = process_with_context(&p, wide_on.as_ptr(), 128, &mut wide_context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        let mut first_context = continuous_transport_context(0, 0., 140.);
        let (first_left, first_right) =
            process_with_context(&p, null_mut(), 64, &mut first_context);
        let second_on = ComWrapper::new(Events(vec![note_on(11, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let music64 = 64. * 140. / (60. * 48000.);
        let mut second_context = continuous_transport_context(64, music64, 140.);
        let (second_left, second_right) =
            process_with_context(&p, second_on.as_ptr(), 64, &mut second_context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let split = (
            [first_left, second_left].concat(),
            [first_right, second_right].concat(),
        );
        assert_eq!(stereo_bits(&split), stereo_bits(&wide));
    }
}

#[test]
fn editor_gesture_drives_rendered_osc1_pos_bit_exactly() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&component, &processor, 512);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.62), kResultOk);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let rendered = process(&processor, on.as_ptr(), 512);
        let direct = direct_forge_automated_control(512, index, 0.62, &[]);
        assert_eq!(stereo_bits(&rendered), stereo_bits(&direct));
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
    }
}

#[test]
fn editor_host_queue_overrides_gesture_from_queued_point() {
    unsafe {
        static POINTS: &[(i32, f64)] = &[(0, 0.9)];
        let plugin = ComWrapper::new(Plugin::new());
        let component = plugin.to_com_ptr::<IComponent>().unwrap();
        assert_eq!(component.initialize(null_mut()), kResultOk);
        let processor = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        prepare(&component, &processor, 512);
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.2), kResultFalse);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes(ID_OSC1_POS, POINTS);
        let rendered = process_with(&processor, on.as_ptr(), automation.as_ptr(), 512);
        let direct = direct_forge_automated_control(512, index, 0.2, POINTS);
        assert_eq!(stereo_bits(&rendered), stereo_bits(&direct));
        assert_eq!(plugin.value(index), 0.9);
        assert_eq!(processor.setProcessing(0), kResultOk);
        assert_eq!(component.setActive(0), kResultOk);
        assert_eq!(component.terminate(), kResultOk);
    }
}

#[test]
fn editor_preset_selection_uses_canonical_patch_and_prepared_handoff() {
    unsafe {
        let plugin = ComWrapper::new(Plugin::new());
        let c = plugin.to_com_ptr::<IComponent>().unwrap();
        let p = plugin.to_com_ptr::<IAudioProcessor>().unwrap();
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        prepare(&c, &p, 256);
        assert_eq!(
            plugin.host_select_factory_preset("not a factory preset"),
            kInvalidArgument
        );
        assert_eq!(plugin.host_select_factory_preset("Rain Chain"), kResultOk);
        assert_eq!(
            recorder.0.borrow().as_slice(),
            &[(3, 0, RestartFlags_::kParamValuesChanged as f64)]
        );
        let patch = plugin.control.lock().unwrap().patch_json.clone();
        let json: serde_json::Value = serde_json::from_str(&patch).unwrap();
        assert_eq!(json["preset"], "Rain Chain");
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        assert_eq!(plugin.value(PROGRAM), normalized_program(rain));
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let rendered = process(&p, on.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&rendered),
            stereo_bits(&direct_forge_patch_at(&patch, 256, 0))
        );
        assert_eq!(edit.setComponentHandler(null_mut()), kResultOk);
        recorder.0.borrow_mut().clear();
        assert_eq!(
            plugin.host_select_factory_preset("Wobble 1/8T"),
            kResultFalse
        );
        assert!(recorder.0.borrow().is_empty());
        let wobble = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();
        assert_eq!(plugin.value(PROGRAM), normalized_program(wobble));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn host_project_position_matches_shared_transport_bit_exactly() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut context: ProcessContext = zeroed();
        context.state = states_and_flags_to_ffi(ProcessContext_::StatesAndFlags_::kPlaying);
        context.sampleRate = 48000.;
        context.projectTimeSamples = 1000;
        let plugin = process_with_context(&p, on.as_ptr(), 512, &mut context);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&direct_forge_at(512, 1000))
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn dual_rate_jump_blocks(sample_rate: u32) -> [(i64, i32); 4] {
    let rate = i64::from(sample_rate);
    let anchor = rate * 3 / 5;
    let jump = rate * 8 / 15;
    [
        (anchor, 256),
        (jump, 384),
        (anchor, 256),
        (anchor + 256, 256),
    ]
}

fn dual_rate_continuous_blocks(sample_rate: u32) -> [(i64, i32); 4] {
    let rate = i64::from(sample_rate);
    let anchor = rate * 3 / 5;
    [
        (anchor, 256),
        (anchor + 256, 384),
        (anchor + 640, 256),
        (anchor + 896, 256),
    ]
}

fn concat_stereo_blocks(blocks: &[Stereo]) -> Stereo {
    let mut left = Vec::new();
    let mut right = Vec::new();
    for (block_left, block_right) in blocks {
        left.extend_from_slice(block_left);
        right.extend_from_slice(block_right);
    }
    (left, right)
}

fn render_dual_rate_block(
    processor: &ComPtr<IAudioProcessor>,
    sample_rate: u32,
    base: i64,
    frames: i32,
    with_note: bool,
) -> Stereo {
    let events = if with_note {
        vec![note_on_id(1, 69, 1, 1.)]
    } else {
        Vec::new()
    };
    let input = ComWrapper::new(Events(events))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let mut context = continuous_transport_context_at_rate(
        base,
        transport_music_at_rate(base, 100., sample_rate),
        100.,
        sample_rate,
    );
    process_with_context(processor, input.as_ptr(), frames, &mut context)
}

fn saved_patch_preset_name(component: &ComPtr<IComponent>) -> String {
    let state: serde_json::Value = serde_json::from_slice(&save_state_bytes(component)).unwrap();
    let patch: serde_json::Value = serde_json::from_str(state["patch"].as_str().unwrap()).unwrap();
    patch["preset"].as_str().unwrap().to_owned()
}

struct DualRateValidation {
    subject_jump_exact: bool,
    peer_jump_exact: bool,
    peer_postchange_exact: bool,
    subject_jump_sensitive: bool,
    peer_jump_sensitive: bool,
    subject_wet: bool,
    peer_wet: bool,
    peer_postchange_wet: bool,
    subject_program_applied: bool,
    peer_program_untouched: bool,
    subject_postchange_finite: bool,
    subject_jump_fingerprint: String,
    peer_jump_fingerprint: String,
    peer_postchange_fingerprint: String,
}

fn validate_dual_rate_instances() -> DualRateValidation {
    unsafe {
        let patch = synced_lfo_wrap_patch();
        let subject_rate = 44100;
        let peer_rate = 96000;
        let subject_blocks = dual_rate_jump_blocks(subject_rate);
        let peer_blocks = dual_rate_jump_blocks(peer_rate);

        let subject = instance();
        let peer = instance();
        restore_patch_on_instance(&subject, &patch);
        restore_patch_on_instance(&peer, &patch);
        let subject_processor = subject.cast::<IAudioProcessor>().unwrap();
        let peer_processor = peer.cast::<IAudioProcessor>().unwrap();
        prepare_custom(
            &subject,
            &subject_processor,
            384,
            f64::from(subject_rate),
            ProcessModes_::kRealtime,
        );
        prepare_custom(
            &peer,
            &peer_processor,
            384,
            f64::from(peer_rate),
            ProcessModes_::kRealtime,
        );
        let subject_edit = subject.cast::<IEditController>().unwrap();
        let peer_edit = peer.cast::<IEditController>().unwrap();
        let peer_program_before = peer_edit.getParamNormalized(ID_PROGRAM_CHANGE).to_bits();
        let peer_preset_before = saved_patch_preset_name(&peer);
        let rain = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let rain_normalized = normalized_program(rain);

        let mut subject_render = Vec::with_capacity(subject_blocks.len());
        let mut peer_render = Vec::with_capacity(peer_blocks.len());
        for block_index in 0..3 {
            let (subject_base, subject_frames) = subject_blocks[block_index];
            subject_render.push(render_dual_rate_block(
                &subject_processor,
                subject_rate,
                subject_base,
                subject_frames,
                block_index == 0,
            ));
            let (peer_base, peer_frames) = peer_blocks[block_index];
            peer_render.push(render_dual_rate_block(
                &peer_processor,
                peer_rate,
                peer_base,
                peer_frames,
                block_index == 0,
            ));
        }
        assert_eq!(
            subject_edit.setParamNormalized(ID_PROGRAM_CHANGE, rain_normalized),
            kResultOk
        );
        let (subject_base, subject_frames) = subject_blocks[3];
        subject_render.push(render_dual_rate_block(
            &subject_processor,
            subject_rate,
            subject_base,
            subject_frames,
            false,
        ));
        let (peer_base, peer_frames) = peer_blocks[3];
        peer_render.push(render_dual_rate_block(
            &peer_processor,
            peer_rate,
            peer_base,
            peer_frames,
            false,
        ));

        let subject_jump = concat_stereo_blocks(&subject_render[..3]);
        let peer_jump = concat_stereo_blocks(&peer_render[..3]);
        let direct_subject_jump =
            direct_synced_lfo_render_at_rate(&patch, &subject_blocks[..3], false, subject_rate);
        let direct_peer_jump =
            direct_synced_lfo_render_at_rate(&patch, &peer_blocks[..3], false, peer_rate);
        let direct_peer_all =
            direct_synced_lfo_render_at_rate(&patch, &peer_blocks, false, peer_rate);
        let continuous_subject = direct_synced_lfo_render_at_rate(
            &patch,
            &dual_rate_continuous_blocks(subject_rate)[..3],
            false,
            subject_rate,
        );
        let continuous_peer = direct_synced_lfo_render_at_rate(
            &patch,
            &dual_rate_continuous_blocks(peer_rate)[..3],
            false,
            peer_rate,
        );

        let first_block_frames = 256;
        let peer_prechange_frames: usize = peer_blocks[..3]
            .iter()
            .map(|(_, frames)| *frames as usize)
            .sum();
        let subject_program = subject_edit.getParamNormalized(ID_PROGRAM_CHANGE);
        let peer_program = peer_edit.getParamNormalized(ID_PROGRAM_CHANGE);
        let subject_preset = saved_patch_preset_name(&subject);
        let peer_preset = saved_patch_preset_name(&peer);
        let validation = DualRateValidation {
            subject_jump_exact: stereo_bits(&subject_jump) == stereo_bits(&direct_subject_jump),
            peer_jump_exact: stereo_bits(&peer_jump) == stereo_bits(&direct_peer_jump),
            peer_postchange_exact: stereo_bits(&peer_render[3])
                == stereo_bits_from(&direct_peer_all, peer_prechange_frames),
            subject_jump_sensitive: stereo_bits_from(&direct_subject_jump, first_block_frames)
                != stereo_bits_from(&continuous_subject, first_block_frames),
            peer_jump_sensitive: stereo_bits_from(&direct_peer_jump, first_block_frames)
                != stereo_bits_from(&continuous_peer, first_block_frames),
            subject_wet: subject_jump
                .0
                .iter()
                .chain(&subject_jump.1)
                .any(|sample| sample.abs() > 0.001),
            peer_wet: peer_jump
                .0
                .iter()
                .chain(&peer_jump.1)
                .any(|sample| sample.abs() > 0.001),
            peer_postchange_wet: peer_render[3]
                .0
                .iter()
                .chain(&peer_render[3].1)
                .any(|sample| sample.abs() > 0.001),
            subject_program_applied: subject_program.to_bits() == rain_normalized.to_bits()
                && subject_preset == "Rain Chain",
            peer_program_untouched: peer_program.to_bits() == peer_program_before
                && peer_preset == peer_preset_before,
            subject_postchange_finite: subject_render[3]
                .0
                .iter()
                .chain(&subject_render[3].1)
                .all(|sample| sample.is_finite()),
            subject_jump_fingerprint: stereo_fingerprint(&subject_jump.0, &subject_jump.1),
            peer_jump_fingerprint: stereo_fingerprint(&peer_jump.0, &peer_jump.1),
            peer_postchange_fingerprint: stereo_fingerprint(&peer_render[3].0, &peer_render[3].1),
        };

        assert_eq!(subject_processor.setProcessing(0), kResultOk);
        assert_eq!(peer_processor.setProcessing(0), kResultOk);
        terminate_instance(&subject);
        terminate_instance(&peer);
        validation
    }
}

#[test]
fn dual_rate_wet_instances_isolate_program_change_and_track_transport_jumps() {
    let validation = validate_dual_rate_instances();
    assert!(
        validation.subject_jump_exact,
        "44.1 kHz instance diverged from the shared runtime across transport jumps"
    );
    assert!(
        validation.peer_jump_exact,
        "96 kHz instance diverged from the shared runtime across transport jumps"
    );
    assert!(
        validation.subject_jump_sensitive && validation.peer_jump_sensitive,
        "the transport-jump fixture is not sensitive to the clock discontinuity"
    );
    assert!(
        validation.subject_wet && validation.peer_wet && validation.peer_postchange_wet,
        "dual-rate fixture must keep both instances audibly wet"
    );
    assert!(
        validation.subject_program_applied,
        "subject program change was not applied"
    );
    assert!(
        validation.peer_program_untouched,
        "subject program change altered the peer program or patch identity"
    );
    assert!(
        validation.peer_postchange_exact,
        "peer post-change render diverged from its uninterrupted shared-runtime reference"
    );
    assert!(
        validation.subject_postchange_finite,
        "subject rendered non-finite output after the isolated program change"
    );
}

#[test]
fn host_musical_position_anchors_tempo_synced_modulation() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut context: ProcessContext = zeroed();
        context.state = states_and_flags_to_ffi(
            ProcessContext_::StatesAndFlags_::kPlaying
                | ProcessContext_::StatesAndFlags_::kTempoValid
                | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
        );
        context.sampleRate = 48000.;
        context.projectTimeSamples = 48000;
        context.projectTimeMusic = 1.;
        context.tempo = 240.;
        let plugin = process_with_context(&p, on.as_ptr(), 512, &mut context);

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&factory_patch()).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        node.set_live_transport(240., 48000, 1.);
        let positions: Vec<_> = (48000..48512).collect();
        let events = [LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        }];
        let mut left = vec![0.; 512];
        let mut right = vec![0.; 512];
        node.render_live(&positions, &events, &mut left, &mut right, &mut ());
        assert_eq!(stereo_bits(&plugin), stereo_bits(&(left, right)));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

fn fingerprint(parts: impl IntoIterator<Item = String>) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in parts {
        for byte in part.as_bytes().iter().copied().chain([0xff]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn git_text(args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(args)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

fn timed_plugin_render(frames: i32) -> Duration {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, frames);
        let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        let start = Instant::now();
        process_into(&p, events.as_ptr(), frames, &mut left, &mut right);
        let elapsed = start.elapsed();
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        elapsed
    }
}

fn performance_benchmark_presets() -> Vec<(usize, &'static str)> {
    let last = presets::ALL.len() - 1;
    let mut indices = [0, 21, 42, 64, 85, 96, 112, last]
        .into_iter()
        .map(|index| index.min(last))
        .collect::<Vec<_>>();
    indices.sort_unstable();
    indices.dedup();
    indices
        .into_iter()
        .map(|index| (index, presets::ALL[index].name))
        .collect()
}

fn measure_plugin_polyphony_block(preset_index: usize, voices: usize, frames: i32) -> Duration {
    assert!((1..=32).contains(&voices));
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(preset_index)),
            kResultOk
        );
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, frames);
        let preset = &presets::ALL[preset_index];
        let [low, high] = preset.key_range;
        let center = low + (high - low) / 2;
        let chord = (0..voices)
            .map(|voice| {
                let pitch = center as i16 + (voice % 25) as i16 - 12;
                let mut event = note_on_id(1, pitch, 100 + voice as i32, 0.8);
                event.__field0.noteOn.channel = (voice / 25) as i16;
                event
            })
            .collect();
        let on = ComWrapper::new(Events(chord))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let warmup_frames = 64;
        let mut warm_left = vec![0.; warmup_frames as usize];
        let mut warm_right = vec![0.; warmup_frames as usize];
        process_into(
            &p,
            on.as_ptr(),
            warmup_frames,
            &mut warm_left,
            &mut warm_right,
        );
        let mut left = vec![0.; frames as usize];
        let mut right = vec![0.; frames as usize];
        let start = Instant::now();
        process_into(&p, null_mut(), frames, &mut left, &mut right);
        let elapsed = start.elapsed();
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        elapsed
    }
}

fn factory_preset_polyphony_measurements() -> Vec<serde_json::Value> {
    if build_profile() != "release" {
        return Vec::new();
    }
    let frames = 1024;
    let mut rows = Vec::new();
    for (preset_index, preset_name) in performance_benchmark_presets() {
        for voices in [1, 8, 16, 32] {
            let best = (0..3)
                .map(|_| measure_plugin_polyphony_block(preset_index, voices, frames))
                .min()
                .unwrap();
            let ns_per_sample = best.as_nanos() as f64 / f64::from(frames);
            let realtime_cpu_percent = ns_per_sample * 48000. / 1_000_000_000. * 100.;
            rows.push(serde_json::json!({
                "name": format!("factory_preset_polyphony_{preset_index:03}_{voices}v"),
                "preset_index": preset_index,
                "preset": preset_name,
                "voice_count": voices,
                "sample_rate": 48000,
                "warmup_frames": 64,
                "frames": frames,
                "build_profile": "release test harness",
                "repetitions": 3,
                "min_process_ns": best.as_nanos(),
                "ns_per_sample": ns_per_sample,
                "realtime_cpu_percent": realtime_cpu_percent,
                "realtime_cpu_percent_per_voice": realtime_cpu_percent / voices as f64,
                "interpretation": "local lower-bound release measurement through the actual VST3 ABI; useful baseline evidence but not an authoritative target-machine real-time guarantee"
            }));
        }
    }
    rows
}

fn measure_repeated_offline_export(preset_index: usize, preset_name: &str) -> serde_json::Value {
    const VOICES: usize = 8;
    const BLOCK_FRAMES: i32 = 1024;
    const EXPORT_FRAMES: i32 = 48000;
    const REPETITIONS: usize = 4;
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(preset_index)),
            kResultOk
        );
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare_custom(&c, &p, BLOCK_FRAMES, 48000., ProcessModes_::kOffline);
        let preset = &presets::ALL[preset_index];
        let [low, high] = preset.key_range;
        let center = low + (high - low) / 2;
        let chord: Vec<_> = (0..VOICES)
            .map(|voice| {
                let pitch = center as i16 + (voice % 25) as i16 - 12;
                note_on_id(1, pitch, 100 + voice as i32, 0.8)
            })
            .collect();
        let on = ComWrapper::new(Events(chord))
            .to_com_ptr::<IEventList>()
            .unwrap();
        // Let preset-selection parameter smoothing settle before measuring an
        // export of the already-loaded patch. This warmup is intentionally
        // outside the export timing.
        let mut warm_left = vec![0.; BLOCK_FRAMES as usize];
        let mut warm_right = vec![0.; BLOCK_FRAMES as usize];
        process_into(
            &p,
            null_mut(),
            BLOCK_FRAMES,
            &mut warm_left,
            &mut warm_right,
        );
        let mut export_ns = Vec::new();
        let mut fingerprints = Vec::new();
        let mut left = vec![0.; EXPORT_FRAMES as usize];
        let mut right = vec![0.; EXPORT_FRAMES as usize];
        let mut cold_left = None;
        let mut cold_right = None;
        let mut cold_warm_first_difference_sample = None;
        let mut cold_warm_different_sample_count = 0usize;
        let mut cold_warm_different_samples_after_64 = 0usize;
        for repetition in 0..REPETITIONS {
            left.fill(0.);
            right.fill(0.);
            let start = Instant::now();
            let mut frame = 0usize;
            while frame < EXPORT_FRAMES as usize {
                let len = (EXPORT_FRAMES as usize - frame).min(BLOCK_FRAMES as usize);
                let mut context =
                    continuous_transport_context(frame as i64, frame as f64 / 24000., 120.);
                process_into_context(
                    &p,
                    if frame == 0 { on.as_ptr() } else { null_mut() },
                    len as i32,
                    &mut left[frame..frame + len],
                    &mut right[frame..frame + len],
                    &mut context,
                );
                frame += len;
            }
            export_ns.push(start.elapsed().as_nanos() as u64);
            fingerprints.push(stereo_fingerprint(&left, &right));
            if repetition == 0 {
                cold_left = Some(left.clone());
                cold_right = Some(right.clone());
            } else if repetition == 1
                && let (Some(cold_left), Some(cold_right)) = (&cold_left, &cold_right)
            {
                for sample in 0..EXPORT_FRAMES as usize {
                    if left[sample].to_bits() != cold_left[sample].to_bits()
                        || right[sample].to_bits() != cold_right[sample].to_bits()
                    {
                        if cold_warm_first_difference_sample.is_none() {
                            cold_warm_first_difference_sample = Some(sample);
                        }
                        cold_warm_different_sample_count += 1;
                        if sample >= 64 {
                            cold_warm_different_samples_after_64 += 1;
                        }
                    }
                }
            }
            assert_eq!(
                p.setProcessing(0),
                kResultOk,
                "repeat {repetition} reset stop"
            );
            assert_eq!(
                p.setProcessing(1),
                kResultOk,
                "repeat {repetition} reset start"
            );
        }
        let all_outputs_identical = fingerprints
            .iter()
            .all(|fingerprint| fingerprint == &fingerprints[0]);
        let warm_outputs_identical = fingerprints[1..]
            .iter()
            .all(|fingerprint| fingerprint == &fingerprints[1]);
        let warm: Vec<_> = export_ns.iter().skip(1).copied().collect();
        let warm_min_ns = warm.iter().copied().min().unwrap();
        let audio_seconds = f64::from(EXPORT_FRAMES) / 48000.;
        let x_realtime = |ns: u64| audio_seconds / (ns as f64 / 1_000_000_000.);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        serde_json::json!({
            "name": format!("factory_preset_repeated_offline_export_{preset_index:03}"),
            "preset_index": preset_index,
            "preset": preset_name,
            "voice_count": VOICES,
            "sample_rate": 48000,
            "process_mode": "offline",
            "block_frames": BLOCK_FRAMES,
            "export_frames": EXPORT_FRAMES,
            "export_seconds": audio_seconds,
            "warmup_frames_before_first_export": BLOCK_FRAMES,
            "build_profile": "release test harness",
            "repetitions": REPETITIONS,
            "export_ns": export_ns,
            "cold_first_export_ns": export_ns[0],
            "warm_repeat_export_ns": warm,
            "warm_min_export_ns": warm_min_ns,
            "cold_first_x_realtime": x_realtime(export_ns[0]),
            "warm_min_x_realtime": x_realtime(warm_min_ns),
            "output_fingerprints_fnv1a64": fingerprints,
            "all_outputs_identical": all_outputs_identical,
            "warm_repeat_outputs_identical": warm_outputs_identical,
            "cold_warm_first_difference_sample": cold_warm_first_difference_sample,
            "cold_warm_different_sample_count": cold_warm_different_sample_count,
            "cold_warm_different_samples_after_64": cold_warm_different_samples_after_64,
            "interpretation": "local lower-bound wall-time measurement of repeated one-second offline renders through the actual VST3 ABI using one instance with processing-state reset between repeats; file writing, host project management and target-machine real-time guarantees are outside this measurement. Fingerprints and cold/warm difference counters expose the canonical bounded reset transition rather than hiding it, but are evidence rows rather than a replacement for bitwise parity tests"
        })
    }
}

fn factory_preset_repeated_offline_export_measurements() -> Vec<serde_json::Value> {
    if build_profile() != "release" {
        return Vec::new();
    }
    performance_benchmark_presets()
        .into_iter()
        .map(|(preset_index, preset_name)| {
            measure_repeated_offline_export(preset_index, preset_name)
        })
        .collect()
}

fn measure_release_tail(
    preset_index: usize,
    preset_name: &str,
    force_max_release: bool,
) -> serde_json::Value {
    const BLOCK_FRAMES: i32 = 1024;
    const SCAN_SECONDS: usize = 32;
    const SAMPLE_RATE: usize = 48000;
    unsafe {
        let c = instance();
        let ctrl = c.cast::<IEditController>().unwrap();
        assert_eq!(
            ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(preset_index)),
            kResultOk
        );
        if force_max_release {
            let mut patch: serde_json::Value =
                serde_json::from_str(&presets::ALL[preset_index].patch_json()).unwrap();
            patch["set"]["env1.release"] = serde_json::json!(1.0);
            let patch = patch.to_string();
            let params = patch_parameters(&patch);
            let state = encode_session_state(&patch, params, RecipeStateClass::Exact).unwrap();
            let stream = ComWrapper::new(Stream::new());
            stream
                .bytes
                .borrow_mut()
                .extend_from_slice(state.as_bytes());
            let ptr = stream.as_com_ref::<IBStream>().unwrap().as_ptr();
            assert_eq!(c.setState(ptr), kResultOk);
        }
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, BLOCK_FRAMES);
        let reported_tail_samples = p.getTailSamples();
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let off = ComWrapper::new(Events(vec![note_off(0, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = vec![0.; BLOCK_FRAMES as usize];
        let mut right = vec![0.; BLOCK_FRAMES as usize];
        // Hold the note for 47 complete blocks (slightly over one second at
        // 48 kHz) so envelope, filter and effect state are meaningfully excited
        // before the release-tail scan starts at a block boundary.
        let note_off_frame = BLOCK_FRAMES as usize * 47;
        let total_frames = note_off_frame + SCAN_SECONDS * SAMPLE_RATE;
        let mut last_nonzero_frame = None;
        let mut nonzero_channel_samples = 0usize;
        let mut nonzero_channel_samples_after_reported_tail = 0usize;
        let mut nonzero_channel_samples_after_30_seconds = 0usize;
        let mut max_abs = 0f32;
        let mut max_abs_after_reported_tail = 0f32;
        let mut max_abs_after_30_seconds = 0f32;
        let mut nonfinite = false;
        let reported_tail_end = note_off_frame + reported_tail_samples as usize;
        let thirty_second_end = note_off_frame + 30 * SAMPLE_RATE;
        let mut frame = 0usize;
        while frame < total_frames {
            let events = if frame == 0 {
                on.as_ptr()
            } else if frame == note_off_frame {
                off.as_ptr()
            } else {
                null_mut()
            };
            process_into(&p, events, BLOCK_FRAMES, &mut left, &mut right);
            for channel in [&left, &right] {
                for (offset, sample) in channel.iter().enumerate() {
                    let sample_frame = frame + offset;
                    nonfinite |= !sample.is_finite();
                    if *sample != 0. {
                        last_nonzero_frame = Some(sample_frame);
                        nonzero_channel_samples += 1;
                        max_abs = max_abs.max(sample.abs());
                        if sample_frame >= reported_tail_end {
                            nonzero_channel_samples_after_reported_tail += 1;
                            max_abs_after_reported_tail =
                                max_abs_after_reported_tail.max(sample.abs());
                        }
                        if sample_frame >= thirty_second_end {
                            nonzero_channel_samples_after_30_seconds += 1;
                            max_abs_after_30_seconds = max_abs_after_30_seconds.max(sample.abs());
                        }
                    }
                }
            }
            frame += BLOCK_FRAMES as usize;
        }
        let scan_capped = last_nonzero_frame == Some(total_frames - 1);
        assert!(!nonfinite, "{preset_name} produced non-finite tail samples");
        assert_eq!(
            nonzero_channel_samples_after_reported_tail, 0,
            "{preset_name} produced output beyond the declared host tail"
        );
        assert!(!scan_capped, "{preset_name} tail reached the scan boundary");
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let tail_seconds = last_nonzero_frame.map_or(0., |last| {
            if last < note_off_frame {
                0.
            } else {
                (last - note_off_frame + 1) as f64 / SAMPLE_RATE as f64
            }
        });
        serde_json::json!({
            "name": if force_max_release {
                format!("canonical_max_release_tail_{preset_index:03}")
            } else {
                format!("factory_preset_release_tail_{preset_index:03}")
            },
            "preset_index": preset_index,
            "preset": preset_name,
            "patch_variant": if force_max_release { "env1.release_maximum" } else { "factory" },
            "sample_rate": SAMPLE_RATE,
            "block_frames": BLOCK_FRAMES,
            "scan_seconds": SCAN_SECONDS,
            "note_off_frame": note_off_frame,
            "reported_tail_samples": reported_tail_samples,
            "reported_tail_seconds": reported_tail_samples as f64 / SAMPLE_RATE as f64,
            "last_nonzero_frame": last_nonzero_frame,
            "measured_nonzero_tail_seconds": tail_seconds,
            "scan_capped": scan_capped,
            "nonzero_channel_samples": nonzero_channel_samples,
            "nonzero_channel_samples_after_reported_tail": nonzero_channel_samples_after_reported_tail,
            "nonzero_channel_samples_after_30_seconds": nonzero_channel_samples_after_30_seconds,
            "max_abs_whole_scan": max_abs,
            "max_abs_after_reported_tail": max_abs_after_reported_tail,
            "max_abs_after_30_seconds": max_abs_after_30_seconds,
            "interpretation": "exact-zero scan of actual VST3 output after a one-second note is released through the release-mode ABI; it characterizes the current fixed host tail report for these presets but is not a psychoacoustic audibility threshold or a canonical maximum-tail proof"
        })
    }
}

fn release_tail_measurements() -> Vec<serde_json::Value> {
    if build_profile() != "release" {
        return Vec::new();
    }
    let mut rows: Vec<_> = performance_benchmark_presets()
        .into_iter()
        .map(|(preset_index, preset_name)| measure_release_tail(preset_index, preset_name, false))
        .collect();
    rows.push(measure_release_tail(0, presets::ALL[0].name, true));
    rows
}

fn measure_factory_program_selection_pass(
    ctrl: &ComPtr<IEditController>,
    order: &[usize],
) -> (Vec<u64>, u64) {
    let total_start = Instant::now();
    let per_program_ns = order
        .iter()
        .map(|&program| {
            let start = Instant::now();
            unsafe {
                assert_eq!(
                    ctrl.setParamNormalized(ID_PROGRAM_CHANGE, normalized_program(program)),
                    kResultOk
                );
            }
            start.elapsed().as_nanos() as u64
        })
        .collect::<Vec<_>>();
    (per_program_ns, total_start.elapsed().as_nanos() as u64)
}

fn factory_program_preparation_pass_json(
    name: &str,
    order_name: &str,
    per_program_ns: Vec<u64>,
    total_ns: u64,
    rss_before: Option<u64>,
    rss_after: Option<u64>,
) -> serde_json::Value {
    let min_ns = per_program_ns.iter().copied().min().unwrap();
    let max_ns = per_program_ns.iter().copied().max().unwrap();
    serde_json::json!({
        "name": name,
        "program_count": per_program_ns.len(),
        "order": order_name,
        "sample_rate": 48000,
        "max_frames": 256,
        "build_profile": "release test harness",
        "per_program_ns": per_program_ns,
        "total_ns": total_ns,
        "min_program_ns": min_ns,
        "max_program_ns": max_ns,
        "mean_program_ns": total_ns as f64 / program_count() as f64,
        "vm_rss_before_bytes": rss_before,
        "vm_rss_after_bytes": rss_after,
        "vm_rss_delta_bytes": rss_before
            .zip(rss_after)
            .map(|(before, after)| after as i64 - before as i64),
        "interpretation": "control-thread wall-time and gross process RSS evidence for synchronous factory-program selection through the actual VST3 controller path; audio rendering, host project management and target-machine latency guarantees are outside the measurement. Recipe banks are independent per instance in the current adapter"
    })
}

fn factory_program_preparation_measurements() -> Vec<serde_json::Value> {
    if build_profile() != "release" {
        return Vec::new();
    }
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 256);
        let forward = (0..program_count()).collect::<Vec<_>>();
        let reverse = (0..program_count()).rev().collect::<Vec<_>>();

        let cold_rss_before = vm_rss_bytes();
        let (cold_per_program, cold_total) =
            measure_factory_program_selection_pass(&ctrl, &forward);
        let cold_rss_after = vm_rss_bytes();
        let warm_rss_before = vm_rss_bytes();
        let (warm_per_program, warm_total) =
            measure_factory_program_selection_pass(&ctrl, &reverse);
        let warm_rss_after = vm_rss_bytes();

        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        vec![
            factory_program_preparation_pass_json(
                "factory_program_cold_catalog_preparation",
                "forward",
                cold_per_program,
                cold_total,
                cold_rss_before,
                cold_rss_after,
            ),
            factory_program_preparation_pass_json(
                "factory_program_warm_catalog_preparation",
                "reverse",
                warm_per_program,
                warm_total,
                warm_rss_before,
                warm_rss_after,
            ),
        ]
    }
}

#[cfg(target_os = "linux")]
fn vm_rss_bytes() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
    let kb = line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(kb * 1024)
}

#[cfg(not(target_os = "linux"))]
fn vm_rss_bytes() -> Option<u64> {
    None
}

fn instance_startup_measurements() -> Vec<serde_json::Value> {
    let mut held = Vec::new();
    let mut rows = Vec::new();
    for ordinal in 0..4usize {
        let instance_ordinal = ordinal + 1;
        let rss_before = vm_rss_bytes();
        let create_start = Instant::now();
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let create_ns = create_start.elapsed().as_nanos();
        let setup_start = Instant::now();
        prepare(&c, &p, 256);
        let setup_ns = setup_start.elapsed().as_nanos();
        let rss_after = vm_rss_bytes();
        rows.push(serde_json::json!({
            "name": format!("plugin_instance_startup_{instance_ordinal}"),
            "instance_ordinal": instance_ordinal,
            "sample_rate": 48000,
            "max_frames": 256,
            "build_profile": format!("{} test harness", build_profile()),
            "create_ns": create_ns,
            "setup_processing_activate_ns": setup_ns,
            "total_create_setup_ns": create_ns + setup_ns,
            "vm_rss_before_bytes": rss_before,
            "vm_rss_after_bytes": rss_after,
            "vm_rss_delta_bytes": rss_before
                .zip(rss_after)
                .map(|(before, after)| after as i64 - before as i64),
            "interpretation": "gross process RSS/wall-time measurement around actual VST3 instance creation and realtime setup; it includes allocator, worker-thread and test-process noise. The current adapter uses independent per-instance recipe banks and has no process-shared factory artifact catalog, so additional-instance rows are not warm shared-catalog evidence"
        }));
        held.push((c, p));
    }
    unsafe {
        for (c, p) in &held {
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
        }
    }
    rows
}

fn measure_callback_allocations(
    name: &str,
    frames: i32,
    events: Option<Vec<Event>>,
    automation: Option<ComPtr<IParameterChanges>>,
) -> serde_json::Value {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, frames.max(1));
        let events = events.map(|events| {
            ComWrapper::new(Events(events))
                .to_com_ptr::<IEventList>()
                .unwrap()
        });
        let mut left = vec![0.; frames.max(0) as usize];
        let mut right = vec![0.; frames.max(0) as usize];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: frames,
            numOutputs: if frames == 0 { 0 } else { 1 },
            outputs: if frames == 0 { null_mut() } else { &mut output },
            inputEvents: events.as_ref().map_or(null_mut(), |events| events.as_ptr()),
            inputParameterChanges: automation
                .as_ref()
                .map_or(null_mut(), |automation| automation.as_ptr()),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        let (result, allocation_count) =
            rizz_engine::alloc_guard::count_allocations(|| p.process(&mut data));
        assert_eq!(result, kResultOk);
        assert_eq!(
            allocation_count, 0,
            "{name} allocated in the audio callback"
        );
        assert!(left.iter().chain(&right).all(|x| x.is_finite()));
        drop(automation);
        drop(events);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        serde_json::json!({
            "name": name,
            "frames": frames,
            "sample_rate": 48000,
            "build_profile": format!("{} test harness", build_profile()),
            "allocator_calls": allocation_count,
            "passed": allocation_count == 0,
            "interpretation": "same-thread allocator-call count around one actual VST3 process callback after setup and input construction; setup, host object creation, event construction and teardown are outside the measured callback"
        })
    }
}

fn callback_allocation_measurements() -> Vec<serde_json::Value> {
    vec![
        measure_callback_allocations(
            "note_traffic_scalar_automation",
            256,
            Some(vec![note_on(1, 60, 1.), note_off(128, 60)]),
            Some(changes(
                ID_FILTER1_CUTOFF,
                &[(0, 0.2), (64, 0.9), (128, 0.4), (192, 0.8)],
            )),
        ),
        measure_callback_allocations(
            "factory_program_compatibility_queue",
            256,
            Some(vec![note_on(1, 60, 1.)]),
            Some(changes(ID_PROGRAM_CHANGE, &[(0, 80. / 127.)])),
        ),
        measure_callback_allocations(
            "sustain_and_panic_action_parameters",
            256,
            Some(vec![note_on(1, 60, 1.), note_off(192, 60)]),
            Some(changes_many(&[
                (ID_SUSTAIN, &[(1, 1.), (128, 0.)]),
                (ID_PANIC, &[(192, 1.)]),
            ])),
        ),
        measure_callback_allocations(
            "zero_frame_parameter_flush",
            0,
            None,
            Some(changes(ID_FILTER1_CUTOFF, &[(0, 0.65)])),
        ),
        measure_callback_allocations("large_block_render", 4096, None, None),
    ]
}

fn timed_direct_render(frames: i32) -> Duration {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&factory_patch()).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..i64::from(frames)).collect();
    let events = [LiveEvent {
        sample: 1,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 1.,
        },
    }];
    let mut left = vec![0.; frames as usize];
    let mut right = vec![0.; frames as usize];
    let start = Instant::now();
    node.render_live(&positions, &events, &mut left, &mut right, &mut ());
    start.elapsed()
}

#[test]
fn machine_readable_parity_report_covers_registry_presets_and_audio() {
    let startup_measurements = instance_startup_measurements();
    let callback_allocation_measurements = callback_allocation_measurements();
    let factory_program_preparation_measurements = factory_program_preparation_measurements();
    let release_tail_measurements = release_tail_measurements();
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let plugin = process(&p, on.as_ptr(), 512);
        let direct = direct_forge(512);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&direct),
            "report input parity render diverged"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }

    let source_commit = git_text(&["rev-parse", "HEAD"]);
    let dirty = git_text(&["status", "--porcelain"]) != "unknown"
        && !git_text(&["status", "--porcelain"]).is_empty();
    let registry_fingerprint = fingerprint(DESCRIPTORS.iter().map(|d| format!("{d:?}")));
    let preset_fingerprint = fingerprint(
        presets::ALL
            .iter()
            .map(|preset| format!("{}\n{}", preset.name, preset.patch_json())),
    );
    let runtime_fingerprint = fingerprint([
        source_commit.clone(),
        registry_fingerprint.clone(),
        preset_fingerprint.clone(),
        "forge-live-runtime-v1".into(),
    ]);

    let frames = 2048;
    let mut plugin_ns = Vec::new();
    let mut direct_ns = Vec::new();
    let mut deltas = Vec::new();
    for _ in 0..5 {
        let plugin = timed_plugin_render(frames).as_nanos() as f64;
        let direct = timed_direct_render(frames).as_nanos() as f64;
        plugin_ns.push(plugin);
        direct_ns.push(direct);
        deltas.push((plugin - direct) / f64::from(frames));
    }
    deltas.sort_by(f64::total_cmp);
    let adapter_delta = deltas[deltas.len() / 2];
    let plugin_min = plugin_ns.iter().copied().fold(f64::INFINITY, f64::min);
    let direct_min = direct_ns.iter().copied().fold(f64::INFINITY, f64::min);

    let mut audio_comparisons = vec![serde_json::json!({
        "name": "factory_wobble_live_note_48k",
        "preset": "Wobble 1/8T",
        "key": 60,
        "velocity": 1.0,
        "sample_rate": 48000,
        "frames": 512,
        "comparison": "bitwise stereo f32",
        "passed": true,
        "max_abs_difference": 0.0
    })];
    let historical_cases = historical_matrix_cases();
    let historical_results = render_historical_matrix_batch(&historical_cases);
    for (&(preset, key, velocity, rate), passed) in historical_cases.iter().zip(historical_results)
    {
        assert!(passed, "report historical matrix case failed: {preset}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("historical_matrix_{preset}_{key}_{rate}"),
            "preset": preset,
            "key": key,
            "velocity": velocity,
            "sample_rate": rate,
            "frames": 256,
            "reference_state": "fresh_activation",
            "comparison": "bitwise stereo f32",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    let matrix_cases = parity_matrix_cases();
    let matrix_results = render_matrix_batch(&matrix_cases);
    for (case_index, (&(preset, key, velocity, rate), passed)) in
        matrix_cases.iter().zip(matrix_results).enumerate()
    {
        assert!(passed, "report matrix case failed: {preset}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("matrix_{preset}_{key}_{rate}"),
            "preset": preset,
            "key": key,
            "velocity": velocity,
            "sample_rate": rate,
            "frames": 256,
            "reference_state": if case_index == 0 { "fresh_activation" } else { "host_requested_live_reset_after_reactivation" },
            "comparison": "bitwise stereo f32",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    let key_velocity_cases = key_velocity_matrix_cases();
    let key_velocity_results = render_historical_matrix_batch(&key_velocity_cases);
    for (&(preset, key, velocity, rate), passed) in
        key_velocity_cases.iter().zip(key_velocity_results)
    {
        assert!(passed, "report key/velocity case failed: {preset}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("key_velocity_matrix_{preset}_{key}_{velocity:.1}"),
            "preset": preset,
            "key": key,
            "velocity": velocity,
            "sample_rate": rate,
            "frames": 256,
            "reference_state": "fresh_activation",
            "comparison": "bitwise stereo f32",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    for (preset_index, preset) in automation_matrix_presets().into_iter().enumerate() {
        let automation_results = render_live_destination_automation_batch(preset);
        for (control, passed) in automation_results.into_iter().enumerate() {
            assert!(
                passed,
                "report automation case failed: {preset} {}",
                DESCRIPTORS[control].key
            );
            let name = if preset_index == 0 {
                format!("automation_{}", DESCRIPTORS[control].key)
            } else {
                format!(
                    "automation_{}_preset{preset_index}",
                    DESCRIPTORS[control].key
                )
            };
            audio_comparisons.push(serde_json::json!({
                "name": name,
                "preset": preset,
                "key": 60,
                "velocity": 1.0,
                "sample_rate": 48000,
                "frames": 512,
                "parameter": DESCRIPTORS[control].key,
                "parameter_host_id": format!("0x{:08x}", PARAM_IDS[control]),
                "points": [[32, 0.2], [160, 0.8], [300, 0.35]],
                "comparison": "bitwise stereo f32",
                "passed": passed,
                "max_abs_difference": 0.0
            }));
        }
    }

    let dense_cutoff_passed = render_dense_cutoff_automation_comparison();
    assert!(
        dense_cutoff_passed,
        "report dense cutoff automation case failed"
    );
    audio_comparisons.push(serde_json::json!({
        "name": "dense_cutoff_automation_17_points",
        "control": "filter1.cutoff",
        "frames": 512,
        "sample_rate": 48000,
        "automation_points": 17,
        "comparison": "bitwise stereo f32",
        "passed": dense_cutoff_passed,
        "max_abs_difference": 0.0
    }));

    let irregular_automation_passed = render_irregular_block_automation_comparison();
    assert!(
        irregular_automation_passed,
        "report irregular-block automation case failed"
    );
    audio_comparisons.push(serde_json::json!({
        "name": "irregular_block_cutoff_automation_64_32_128_32",
        "control": "filter1.cutoff",
        "frames": 256,
        "sample_rate": 48000,
        "block_frames": [64, 32, 128, 32],
        "unqueued_block": 1,
        "comparison": "bitwise stereo f32 against ForgeNode ControlHook across block boundaries",
        "passed": irregular_automation_passed,
        "max_abs_difference": 0.0
    }));

    let dense_irregular = validate_dense_irregular_queues();
    assert!(
        dense_irregular.bit_exact,
        "report dense irregular-block automation case failed"
    );
    assert_eq!(
        dense_irregular.allocation_count, 0,
        "report dense irregular-block automation allocated in the audio callback"
    );
    audio_comparisons.push(serde_json::json!({
        "name": "dense_irregular_cutoff_automation_17_127_512",
        "control": "filter1.cutoff",
        "frames": dense_irregular.total_frames,
        "sample_rate": 48000,
        "block_frames": [17, 127, 512],
        "automation_points": dense_irregular.point_counts,
        "allocator_calls": dense_irregular.allocation_count,
        "final_parameter_point": dense_irregular.expected_final,
        "observed_final_parameter": dense_irregular.final_parameter,
        "comparison": "bitwise stereo f32 against ForgeNode ControlHook across dense irregular block boundaries",
        "passed": dense_irregular.bit_exact
            && dense_irregular.allocation_count == 0
            && dense_irregular.final_parameter.to_bits() == dense_irregular.expected_final.to_bits(),
        "max_abs_difference": 0.0
    }));

    #[cfg(target_os = "linux")]
    {
        let hidden_restore = validate_hidden_restore_two_views();
        audio_comparisons.push(serde_json::json!({
            "name": "hidden_restore_two_view_automation_ids_first_notes",
            "source": "Flood Lock plus cutoff/osc2 level/wheel/pressure/bend host state saved with no editor created",
            "restore_order": "component setState then controller setComponentState while hidden; two production editor views open afterward",
            "frames_per_block": hidden_restore.frames,
            "preopen_automation_ids_match_source": hidden_restore.preopen_ids_match_source,
            "preopen_values_match_source": hidden_restore.preopen_values_match_source,
            "postopen_automation_ids_match_source": hidden_restore.postopen_ids_match_source,
            "postopen_values_match_source": hidden_restore.postopen_values_match_source,
            "postplay_values_match_source": hidden_restore.postplay_values_match_source,
            "view_open_host_event_count": hidden_restore.view_open_host_event_count,
            "distinct_view_handles": hidden_restore.distinct_view_handles,
            "first_notes": "keys 60/64, velocities 0.8/0.9, onset sample 1",
            "first_notes_audible": hidden_restore.first_notes_audible,
            "first_notes_bit_exact": hidden_restore.first_notes_bit_exact,
            "source_fingerprint": hidden_restore.source_fingerprint,
            "restored_fingerprint": hidden_restore.restored_fingerprint,
            "comparison": "bit-exact stereo first-note chord and exact automation ID/value snapshot before opening, after opening two views and after playback",
            "passed": hidden_restore.preopen_ids_match_source
                && hidden_restore.preopen_values_match_source
                && hidden_restore.postopen_ids_match_source
                && hidden_restore.postopen_values_match_source
                && hidden_restore.postplay_values_match_source
                && hidden_restore.view_open_host_event_count == 0
                && hidden_restore.distinct_view_handles
                && hidden_restore.first_notes_audible
                && hidden_restore.first_notes_bit_exact,
            "max_abs_difference": 0.0
        }));
    }

    let dual_rate = validate_dual_rate_instances();
    audio_comparisons.push(serde_json::json!({
        "name": "dual_rate_wet_instances_program_isolation_transport_jumps",
        "patch": "global 1/32 synced LFO to osc1.level probe derived from Wobble 1/8T",
        "subject_sample_rate": 44100,
        "peer_sample_rate": 96000,
        "transport_blocks": "0.6s, jump to 0.533333s, jump to 0.6s, then continue; rates scale sample positions",
        "execution": "first three blocks interleave subject and peer so both are wet before the subject-only program change; the fourth block follows the change",
        "subject_jump_exact": dual_rate.subject_jump_exact,
        "peer_jump_exact": dual_rate.peer_jump_exact,
        "subject_jump_sensitive": dual_rate.subject_jump_sensitive,
        "peer_jump_sensitive": dual_rate.peer_jump_sensitive,
        "subject_wet": dual_rate.subject_wet,
        "peer_wet": dual_rate.peer_wet,
        "peer_postchange_wet": dual_rate.peer_postchange_wet,
        "subject_program": "Rain Chain before the post-change block only",
        "subject_program_applied": dual_rate.subject_program_applied,
        "peer_program_untouched": dual_rate.peer_program_untouched,
        "peer_postchange_exact": dual_rate.peer_postchange_exact,
        "subject_postchange_finite": dual_rate.subject_postchange_finite,
        "subject_jump_fingerprint": dual_rate.subject_jump_fingerprint,
        "peer_jump_fingerprint": dual_rate.peer_jump_fingerprint,
        "peer_postchange_fingerprint": dual_rate.peer_postchange_fingerprint,
        "comparison": "each rate is bit-compared with its own shared ForgeNode live-position reference; the peer post-change block is bit-compared with the uninterrupted 96 kHz reference",
        "passed": dual_rate.subject_jump_exact
            && dual_rate.peer_jump_exact
            && dual_rate.peer_postchange_exact
            && dual_rate.subject_jump_sensitive
            && dual_rate.peer_jump_sensitive
            && dual_rate.subject_wet
            && dual_rate.peer_wet
            && dual_rate.peer_postchange_wet
            && dual_rate.subject_program_applied
            && dual_rate.peer_program_untouched
            && dual_rate.subject_postchange_finite,
        "max_abs_difference": 0.0
    }));

    let host_undo = validate_host_undo_cancellation_traces();
    assert!(
        host_undo.complete_traces.iter().all(|complete| *complete),
        "report host undo cancellation trace contains an orphan"
    );
    audio_comparisons.push(serde_json::json!({
        "name": "host_undo_editor_cancellation_trace",
        "control": "osc1.pos",
        "parameter_host_id": format!("0x{ID_OSC1_POS:08x}"),
        "scenarios": host_undo.scenario_names,
        "kind_traces": host_undo.kind_traces,
        "perform_counts": host_undo.perform_counts,
        "fresh_cancel_restores_opening_baseline": host_undo.restoration_exact,
        "invalid_exact_cancel_nonmutating": host_undo.invalid_nonmutating,
        "close_without_writeback_preserves_current": host_undo.close_preserved_current,
        "host_superseded_cancel_preserves_host": host_undo.superseded_preserved_host,
        "comparison": "VST3 begin/perform/end trace grammar: no nested begin, no perform outside a transaction, no missing end, and cancellation restoration inside the same complete host edit",
        "passed": host_undo.complete_traces.iter().all(|complete| *complete)
            && host_undo.restoration_exact
            && host_undo.invalid_nonmutating
            && host_undo.close_preserved_current
            && host_undo.superseded_preserved_host
            && host_undo.perform_counts == [3, 0, 0, 2, 1, 1],
        "max_abs_difference": 0.0
    }));

    #[cfg(target_os = "linux")]
    {
        let native_idle = validate_native_idle_tail_and_wake();
        assert!(
            native_idle.bit_exact,
            "report native silent-input wake case failed"
        );
        audio_comparisons.push(serde_json::json!({
            "name": "native_host_silent_idle_tail_and_wake",
            "preset": "Wobble 1/8T",
            "sample_rate": 48000,
            "block_frames": native_idle.frames,
            "silent_blocks": native_idle.silent_blocks,
            "prefix_exactly_silent": native_idle.prefix_exactly_silent,
            "wake_time_dependent": native_idle.wake_time_dependent,
            "reported_tail_samples": native_idle.reported_tail_samples,
            "reported_tail_seconds": f64::from(native_idle.reported_tail_samples) / 48000.,
            "silent_output_flags": native_idle.silent_output_flags,
            "active_output_flags": native_idle.active_output_flags,
            "stopped_output_flags": native_idle.stopped_output_flags,
            "silent_min_ns_per_sample": native_idle.silent_ns_per_sample,
            "held_min_ns_per_sample": native_idle.held_ns_per_sample,
            "release_min_ns_per_sample": native_idle.release_ns_per_sample,
            "silent_vs_held_percent": 100. * native_idle.silent_ns_per_sample as f64
                / native_idle.held_ns_per_sample.max(1) as f64,
            "release_vs_held_percent": 100. * native_idle.release_ns_per_sample as f64
                / native_idle.held_ns_per_sample.max(1) as f64,
            "fingerprint": native_idle.fingerprint,
            "comparison": "bitwise stereo f32 after eight silent native-host blocks plus a wake attack against a continuously processing shared Forge reference",
            "cpu_basis": "best wall-clock cost of five four-block batches through the actual Linux native host in this test build; comparative diagnostic evidence, not a real-time guarantee",
            "flag_interpretation": "VST3 output silence flags are conservative host hints: zero means not declared silent, three means both stereo channels declared silent",
            "passed": native_idle.bit_exact
                && native_idle.prefix_exactly_silent
                && native_idle.attack_audible
                && native_idle.wake_time_dependent
                && native_idle.reported_tail_samples == 960_000
                && native_idle.active_output_flags == 0
                && native_idle.stopped_output_flags == 3,
            "max_abs_difference": 0.0
        }));
    }

    let performance_results = render_performance_automation_batch();
    for (control, passed) in [WHEEL, PRESSURE, BEND].into_iter().zip(performance_results) {
        let key = [
            "performance.wheel",
            "performance.pressure",
            "performance.bend",
        ][match control {
            WHEEL => 0,
            PRESSURE => 1,
            _ => 2,
        }];
        assert!(passed, "report performance automation case failed: {key}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("automation_{key}"),
            "preset": "Wobble 1/8T",
            "key": 60,
            "velocity": 1.0,
            "sample_rate": 48000,
            "frames": 512,
            "parameter": key,
            "parameter_host_id": format!("0x{:08x}", PARAM_IDS[control]),
            "points": [[32, 0.25], [160, 0.9], [300, 0.5]],
            "comparison": "bitwise stereo f32",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    for (case_index, (preset, key, velocity)) in transport_loop_cases().into_iter().enumerate() {
        let transport_loop_passed = render_transport_loop_comparison(preset, key, velocity);
        assert!(
            transport_loop_passed,
            "report transport loop case failed: {preset}"
        );
        audio_comparisons.push(serde_json::json!({
            "name": format!("transport_loopback_{case_index}_3x64_48k"),
            "preset": preset,
            "key": key,
            "velocity": velocity,
            "sample_rate": 48000,
            "frames": 192,
            "transport": "continuous block then jump back to sample 0 / musical 0 at 120 BPM",
            "comparison": "bitwise stereo f32",
            "passed": transport_loop_passed,
            "max_abs_difference": 0.0
        }));
    }

    for (name, label, action_id, action_gate) in [
        (
            "all_notes_off_release",
            "performance.all_notes_off",
            ID_ALL_NOTES_OFF,
            LiveGate::NoteOff { lane: 0 },
        ),
        (
            "all_sound_off_panic",
            "performance.all_sound_off",
            ID_PANIC,
            LiveGate::Panic,
        ),
    ] {
        let passed = render_action_comparison(action_id, action_gate);
        assert!(passed, "report live action case failed: {name}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("live_action_{name}"),
            "preset": "Wobble 1/8T",
            "key": 60,
            "velocity": 1.0,
            "sample_rate": 48000,
            "frames": 256,
            "parameter": label,
            "parameter_host_id": format!("0x{:08x}", action_id),
            "action_sample": 32,
            "comparison": "bitwise stereo f32 against canonical lane gates",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    let sustain_passed = render_sustain_retrigger_comparison();
    assert!(sustain_passed, "report sustain retrigger case failed");
    audio_comparisons.push(serde_json::json!({
        "name": "live_sustain_retrigger_release_2x256_48k",
        "preset": "Wobble 1/8T",
        "key": 60,
        "sample_rate": 48000,
        "frames": 512,
        "note_ids": [1, 2],
        "sustain_release_sample": 32,
        "comparison": "bitwise stereo f32 against canonical lane gates",
        "passed": sustain_passed,
        "max_abs_difference": 0.0
    }));

    let process_mode_results = render_process_mode_batch();
    for (mode, passed) in ["realtime", "offline", "prefetch"]
        .into_iter()
        .zip(process_mode_results)
    {
        assert!(passed, "report process mode case failed: {mode}");
        audio_comparisons.push(serde_json::json!({
            "name": format!("process_mode_{mode}"),
            "preset": "Wobble 1/8T",
            "key": 60,
            "velocity": 1.0,
            "sample_rate": 48000,
            "frames": 256,
            "process_mode": mode,
            "comparison": "bitwise stereo f32",
            "passed": passed,
            "max_abs_difference": 0.0
        }));
    }

    let supported_canonical: Vec<_> = DESCRIPTORS[..7]
        .iter()
        .enumerate()
        .map(|(index, d)| {
            serde_json::json!({
                "host_id": format!("0x{:08x}", PARAM_IDS[index]),
                "key": d.key,
                "unit": d.unit,
                "status": "active",
                "binding": "canonical live matrix destination"
            })
        })
        .collect();
    let adapter_controls = [
        (ID_WHEEL, "performance.wheel", "mod wheel performance input"),
        (
            ID_PRESSURE,
            "performance.pressure",
            "channel pressure performance input",
        ),
        (ID_BEND, "performance.bend", "pitch bend performance input"),
        (ID_SUSTAIN, "performance.sustain", "sustain pedal"),
        (
            ID_ALL_NOTES_OFF,
            "performance.all_notes_off",
            "momentary all-notes-off release action",
        ),
        (
            ID_PANIC,
            "performance.all_sound_off",
            "momentary all-sound-off/panic action",
        ),
        (
            ID_PROGRAM_CHANGE,
            "programs.factory",
            "factory preset selector using control-thread prepared patch replacement",
        ),
    ];
    let supported_adapter: Vec<_> = adapter_controls
        .iter()
        .map(|(id, key, binding)| {
            serde_json::json!({
                "host_id": format!("0x{id:08x}"),
                "key": key,
                "status": "active",
                "binding": binding
            })
        })
        .collect();
    assert!(supported_adapter.iter().any(|entry| {
        entry["host_id"] == format!("0x{ID_ALL_NOTES_OFF:08x}")
            && entry["key"] == "performance.all_notes_off"
    }));
    assert!(supported_adapter.iter().any(|entry| {
        entry["host_id"] == format!("0x{ID_PANIC:08x}")
            && entry["key"] == "performance.all_sound_off"
    }));
    let unsupported: Vec<_> = DESCRIPTORS[7..]
        .iter()
        .map(|d| {
            serde_json::json!({
                "key": d.key,
                "status": "unsupported",
                "classification": "structural or patch control requiring reviewed off-thread preparation",
                "reason": "not a live matrix destination in Forge v1; exposing it as continuous host automation today would be silent"
            })
        })
        .collect();

    #[cfg(target_os = "linux")]
    let pluginval = pluginval_validation().0.clone();
    #[cfg(not(target_os = "linux"))]
    let pluginval = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "external pluginval harness is currently implemented for Linux only"
    });
    #[cfg(target_os = "linux")]
    let steinberg_validator = steinberg_validator_validation().0.clone();
    #[cfg(target_os = "linux")]
    let carla_discovery = carla_discovery_validation().0.clone();
    #[cfg(target_os = "linux")]
    let carla_single = carla_single_smoke().0.clone();
    #[cfg(target_os = "linux")]
    let carla_editor_input = carla_editor_input_validation().0.clone();
    #[cfg(target_os = "linux")]
    let reaper_daw = reaper_daw_smoke().0.clone();
    #[cfg(not(target_os = "linux"))]
    let steinberg_validator = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "external Steinberg validator harness is currently implemented for Linux only"
    });
    #[cfg(not(target_os = "linux"))]
    let carla_discovery = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "external Carla harness is currently implemented for Linux only"
    });
    #[cfg(not(target_os = "linux"))]
    let carla_single = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "external Carla harness is currently implemented for Linux only"
    });
    #[cfg(not(target_os = "linux"))]
    let carla_editor_input = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "interactive Carla X11 harness is currently implemented for Linux only"
    });
    #[cfg(not(target_os = "linux"))]
    let reaper_daw = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "external REAPER DAW harness is currently implemented for Linux only"
    });
    #[cfg(target_os = "linux")]
    let linux_compiled_coverage = serde_json::json!({
        "status": "compiled_coverage_present",
        "classification": "compiled_coverage",
        "note": "pass/fail is the enclosing cargo test result; this report does not infer execution from compilation"
    });
    #[cfg(not(target_os = "linux"))]
    let linux_compiled_coverage = serde_json::json!({
        "status": "not_run",
        "classification": "filtered/not_run",
        "reason": "Linux-only dynamic bundle/native-host harness is not compiled on this target"
    });
    let mut performance_measurements = vec![serde_json::json!({
        "name": "adapter_minus_shared_estimate",
        "sample_rate": 48000,
        "frames": frames,
        "build_profile": format!("{} test harness", build_profile()),
        "shared_forge_min_ns": direct_min,
        "plugin_min_ns": plugin_min,
        "median_adapter_minus_shared_ns_per_sample": adapter_delta,
        "interpretation": if build_profile() == "release" {
            "local release-mode measurement; useful evidence but not an authoritative target-machine release benchmark"
        } else {
            "informational only; not release performance evidence"
        }
    })];
    performance_measurements.extend(factory_preset_polyphony_measurements());
    performance_measurements.extend(factory_preset_repeated_offline_export_measurements());
    let linux_module_override = std::env::var_os("FORGE_VST3_LINUX_MODULE").is_some();
    let report = serde_json::json!({
        "schema_version": 1,
        "status": "initial_m1_evidence_incomplete_m3",
        "source_commit": source_commit,
        "working_tree_dirty": dirty,
        "plugin_version": env!("CARGO_PKG_VERSION"),
        "linux_host_module_input": {
            "override_environment_variable": "FORGE_VST3_LINUX_MODULE",
            "override_configured": linux_module_override,
            "source": if linux_module_override { "caller_supplied" } else { "cargo_build_artifact" }
        },
        "forge_runtime": {
            "implementation": "canonical rizz-dsp/rizz-engine path dependencies; no copied DSP",
            "revision": git_text(&["rev-parse", "HEAD"]),
            "fingerprint": runtime_fingerprint
        },
        "registry": {
            "count": DESCRIPTORS.len(),
            "fingerprint": registry_fingerprint,
            "supported_count": 7,
            "unsupported_count": unsupported.len()
        },
        "presets": {
            "count": presets::ALL.len(),
            "fingerprint": preset_fingerprint,
            "factory_default": "Wobble 1/8T",
            "program_list": {
                "interface": "IUnitInfo",
                "immutable": true,
                "parameter_host_id": format!("0x{ID_PROGRAM_CHANGE:08x}"),
                "selection_model": "control-thread prepared patch replacement; kCanAutomate withdrawn; queue-only processor requests are compatibility-tolerant input prepared by the bounded control worker"
            }
        },
        "parity_matrix": {
            "factory_preset_coverage": format!("{}/{}", matrix_cases.len(), presets::ALL.len()),
            "case_count": matrix_cases.len(),
            "historical_control_count": historical_cases.len(),
            "sample_rates": [44100, 48000, 88200, 96000, 192000],
            "key_selection": "deterministic midpoint of each canonical preset key_range",
            "velocity_cycle": [0.25, 0.5, 0.75, 1.0],
            "reference_model": "first activation fresh; subsequent reused-instance reactivations model the host-requested live reset",
            "focused_key_velocity": {
                "preset_count": 3,
                "keys_per_preset": "inclusive low/mid/high without duplicates",
                "velocities": [0.1, 0.5, 1.0],
                "sample_rate": 48000,
                "comparison": "bitwise stereo f32"
            },
            "live_destination_automation": {
                "count": 7,
                "preset_count": automation_matrix_presets().len(),
                "case_count": 7 * automation_matrix_presets().len(),
                "presets": automation_matrix_presets(),
                "points": [[32, 0.2], [160, 0.8], [300, 0.35]],
                "comparison": "bitwise stereo f32 against ForgeNode ControlHook"
            },
            "live_voice_actions": {
                "cases": ["all_notes_off_release", "all_sound_off_panic", "sustain_retrigger_release"],
                "comparison": "bitwise stereo f32 against canonical shared lane gates"
            },
            "performance_automation": {
                "controls": ["performance.wheel", "performance.pressure", "performance.bend"],
                "points": [[32, 0.25], [160, 0.9], [300, 0.5]],
                "comparison": "bitwise stereo f32 against ForgeNode ControlHook"
            },
            "dense_automation": {
                "control": "filter1.cutoff",
                "points": 17,
                "comparison": "bitwise stereo f32 with irregular sample offsets including block endpoints"
            },
            "irregular_block_automation": {
                "control": "filter1.cutoff",
                "block_frames": [64, 32, 128, 32],
                "comparison": "bitwise stereo f32 against ForgeNode ControlHook across block boundaries, including one unqueued block"
            },
            "dense_irregular_block_automation": {
                "control": "filter1.cutoff",
                "block_frames": [17, 127, 512],
                "points_per_block": [17, 127, 128],
                "comparison": "bitwise stereo f32 against ForgeNode ControlHook across dense irregular block boundaries, with final host value and zero allocator calls"
            },
            "transport_loop": {
                "case_count": 3,
                "presets": ["Wobble 1/8T", "Copper Kite", "Rain Chain"],
                "blocks": 3,
                "block_frames": 64,
                "comparison": "bitwise stereo f32 across continuous transport followed by loopback"
            },
            "process_modes": {
                "modes": ["realtime", "offline", "prefetch"],
                "comparison": "bitwise stereo f32 against the same fresh ForgeNode reference"
            }
        },
        "supported_parameters": {
            "canonical": supported_canonical,
            "adapter": supported_adapter
        },
        "unsupported_parameters": unsupported,
        "audio_comparisons": audio_comparisons,
        "compatibility_results": {
            "embedded_vst3_host_harness": {
                "status": "compiled_coverage_present",
                "classification": "compiled_coverage",
                "note": "pass/fail is the enclosing cargo test result; this report does not infer execution from compilation"
            },
            "actual_dynamic_shared_object": linux_compiled_coverage.clone(),
            "rizzdaw_native_vst3_host": linux_compiled_coverage,
            "independent_external_host": pluginval.clone(),
            "pluginval": pluginval,
            "steinberg_vst3_validator": steinberg_validator,
            "carla_discovery": carla_discovery,
            "carla_single_smoke": carla_single,
            "carla_editor_input": carla_editor_input,
            "reaper_daw_smoke": reaper_daw
        },
        "performance_measurements": performance_measurements,
        "startup_memory_measurements": startup_measurements,
        "callback_allocation_measurements": callback_allocation_measurements,
        "factory_program_preparation_measurements": factory_program_preparation_measurements,
        "release_tail_measurements": release_tail_measurements,
        "performance_polyphony_matrix": {
            "status": if build_profile() == "release" { "measured" } else { "not_run_in_debug" },
            "preset_selection": "deterministic catalog spread including first/middle/last entries",
            "voice_counts": [1, 8, 16, 32],
            "sample_rate": 48000,
            "warmup_frames": 64,
            "measurement_frames": 1024,
            "repetitions": 3,
            "basis": "minimum process-call wall time through the actual compiled VST3 ABI after note-on warmup"
        }
    });
    let path = current_target_dir()
        .join(parity_report_file_name_for_profile(build_profile()))
        .to_string_lossy()
        .into_owned();
    std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
    eprintln!("wrote {path}");
}

#[cfg(target_os = "linux")]
fn dynstr_add(strings: &mut Vec<u8>, value: &str) -> u32 {
    let offset = u32::try_from(strings.len()).unwrap();
    strings.extend_from_slice(value.as_bytes());
    strings.push(0);
    offset
}

#[cfg(target_os = "linux")]
fn patch_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

#[cfg(target_os = "linux")]
fn patch_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[cfg(target_os = "linux")]
fn patch_u64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

#[cfg(target_os = "linux")]
fn align_vec(data: &mut Vec<u8>, alignment: usize) {
    while !data.len().is_multiple_of(alignment) {
        data.push(0);
    }
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn elf_section(
    name: u32,
    kind: u32,
    offset: usize,
    size: usize,
    link: u32,
    align: u64,
    entry_size: u64,
) -> [u8; 64] {
    let mut section = [0u8; 64];
    patch_u32(&mut section, 0, name);
    patch_u32(&mut section, 4, kind);
    patch_u64(&mut section, 24, offset as u64);
    patch_u64(&mut section, 32, size as u64);
    patch_u32(&mut section, 40, link);
    patch_u64(&mut section, 48, align);
    patch_u64(&mut section, 56, entry_size);
    section
}

#[cfg(target_os = "linux")]
fn fake_linux_module(extra_export: Option<&str>, extra_needed: Option<&str>) -> Vec<u8> {
    let mut exports = vec!["GetPluginFactory", "ModuleEntry", "ModuleExit"];
    if let Some(extra) = extra_export {
        exports.push(extra);
    }
    let mut needed = vec![
        "libc.so.6",
        "libm.so.6",
        "libgcc_s.so.1",
        "ld-linux-x86-64.so.2",
    ];
    if let Some(extra) = extra_needed {
        needed.push(extra);
    }

    let mut dynstr = vec![0];
    let export_offsets = exports
        .iter()
        .map(|name| dynstr_add(&mut dynstr, name))
        .collect::<Vec<_>>();
    let needed_offsets = needed
        .iter()
        .map(|name| dynstr_add(&mut dynstr, name))
        .collect::<Vec<_>>();

    let mut shstrtab = vec![0];
    let dynsym_name = dynstr_add(&mut shstrtab, ".dynsym");
    let dynstr_name = dynstr_add(&mut shstrtab, ".dynstr");
    let dynamic_name = dynstr_add(&mut shstrtab, ".dynamic");
    let shstrtab_name = dynstr_add(&mut shstrtab, ".shstrtab");

    let mut module = vec![0u8; 64];
    let dynsym_offset = module.len();
    module.extend_from_slice(&[0; 24]);
    for name_offset in export_offsets {
        let start = module.len();
        module.extend_from_slice(&[0; 24]);
        patch_u32(&mut module[start..], 0, name_offset);
        module[start + 4] = 0x12;
        patch_u16(&mut module[start..], 6, 1);
        patch_u64(&mut module[start..], 8, 0x1000);
    }
    let dynsym_size = module.len() - dynsym_offset;

    let dynstr_offset = module.len();
    module.extend_from_slice(&dynstr);
    let dynstr_size = dynstr.len();
    align_vec(&mut module, 8);

    let dynamic_offset = module.len();
    for name_offset in needed_offsets {
        let start = module.len();
        module.extend_from_slice(&[0; 16]);
        patch_u64(&mut module[start..], 0, 1);
        patch_u64(&mut module[start..], 8, u64::from(name_offset));
    }
    module.extend_from_slice(&[0; 16]);
    let dynamic_size = module.len() - dynamic_offset;

    let shstrtab_offset = module.len();
    module.extend_from_slice(&shstrtab);
    let shstrtab_size = shstrtab.len();
    align_vec(&mut module, 8);

    let section_offset = module.len();
    module.extend_from_slice(&[0; 64]);
    module.extend_from_slice(&elf_section(
        dynsym_name,
        11,
        dynsym_offset,
        dynsym_size,
        2,
        8,
        24,
    ));
    module.extend_from_slice(&elf_section(
        dynstr_name,
        3,
        dynstr_offset,
        dynstr_size,
        0,
        1,
        0,
    ));
    module.extend_from_slice(&elf_section(
        dynamic_name,
        6,
        dynamic_offset,
        dynamic_size,
        2,
        8,
        16,
    ));
    module.extend_from_slice(&elf_section(
        shstrtab_name,
        3,
        shstrtab_offset,
        shstrtab_size,
        0,
        1,
        0,
    ));

    module[..4].copy_from_slice(b"\x7fELF");
    module[4] = 2;
    module[5] = 1;
    module[6] = 1;
    patch_u16(&mut module, 16, 3);
    patch_u16(&mut module, 18, 0x3e);
    patch_u32(&mut module, 20, 1);
    patch_u64(&mut module, 0x28, section_offset as u64);
    patch_u16(&mut module, 0x34, 64);
    patch_u16(&mut module, 0x3a, 64);
    patch_u16(&mut module, 0x3c, 5);
    patch_u16(&mut module, 0x3e, 4);
    module
}

#[cfg(target_os = "linux")]
#[test]
fn package_output_uses_filesystem_symlink_parent_semantics() {
    let unique = format!(
        "forge-package-paths-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let root = std::env::temp_dir().join(unique);
    let inside = root.join("inside");
    let outside = root.join("outside");
    let target = outside.join("target");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    std::os::unix::fs::symlink(&target, inside.join("link")).unwrap();

    let module = fake_linux_module(None, None);
    let module_path = inside.join("fake.so");
    std::fs::write(&module_path, module).unwrap();
    let report_path = inside.join("report.json");
    std::fs::write(&report_path, "{}").unwrap();
    let notices_path = inside.join("notices.md");
    std::fs::write(&notices_path, "blake3 1\nrustfft 6\nserde_json 1\nvst3 0\n").unwrap();

    let package = concat!(env!("CARGO_MANIFEST_DIR"), "/package.py");
    let output = std::process::Command::new("python3")
        .arg(package)
        .arg("--linux")
        .arg(&module_path)
        .arg("--parity-report")
        .arg(&report_path)
        .arg("--third-party-notices")
        .arg(&notices_path)
        .arg("--output")
        .arg(inside.join("link").join("..").join("out"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "package failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(outside.join("out/staging/manifest.json").is_file());
    assert!(!inside.join("out").exists());
    assert!(!target.join("out").exists());

    let victim = root.join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("important"), "keep").unwrap();
    let leaf = root.join("leaf-output");
    std::os::unix::fs::symlink(&victim, &leaf).unwrap();
    let refused = std::process::Command::new("python3")
        .arg(package)
        .arg("--linux")
        .arg(&module_path)
        .arg("--parity-report")
        .arg(&report_path)
        .arg("--third-party-notices")
        .arg(&notices_path)
        .arg("--output")
        .arg(&leaf)
        .arg("--force")
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert_eq!(
        std::fs::read_to_string(victim.join("important")).unwrap(),
        "keep"
    );
    assert!(
        std::fs::symlink_metadata(&leaf)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn package_output_is_repeatable_and_uses_logical_provenance() {
    let unique = format!(
        "forge-package-repeat-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let root = std::env::temp_dir().join(unique);
    let input = root.join("input");
    std::fs::create_dir_all(&input).unwrap();
    let module = fake_linux_module(None, None);
    let module_path = input.join("fake.so");
    std::fs::write(&module_path, module).unwrap();
    let report_path = input.join("report.json");
    std::fs::write(&report_path, "{}").unwrap();
    let notices_path = input.join("notices.md");
    std::fs::write(&notices_path, "blake3 1\nrustfft 6\nserde_json 1\nvst3 0\n").unwrap();

    let package = concat!(env!("CARGO_MANIFEST_DIR"), "/package.py");
    let mut first = None;
    for (index, name) in ["one", "two"].into_iter().enumerate() {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(&module_path).unwrap().permissions();
        permissions.set_mode(if index == 0 { 0o755 } else { 0o644 });
        std::fs::set_permissions(&module_path, permissions).unwrap();

        let output_root = root.join(name);
        let output = std::process::Command::new("python3")
            .arg(package)
            .arg("--linux")
            .arg(&module_path)
            .arg("--parity-report")
            .arg(&report_path)
            .arg("--third-party-notices")
            .arg(&notices_path)
            .arg("--output")
            .arg(&output_root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "package failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let artifacts = [
            std::fs::read(output_root.join("Forge-vst3.zip")).unwrap(),
            std::fs::read(output_root.join("Forge-vst3.tar.gz")).unwrap(),
            std::fs::read(output_root.join("staging/manifest.json")).unwrap(),
            std::fs::read(
                output_root.join("staging/Forge.vst3/Contents/Resources/moduleinfo.json"),
            )
            .unwrap(),
        ];
        assert!(output_root.join("validation-evidence.json").is_file());
        if let Some(previous) = &first {
            assert_eq!(*previous, artifacts, "repeated package output differs");
        } else {
            first = Some(artifacts);
        }
    }

    let first = first.unwrap();
    let moduleinfo: serde_json::Value = serde_json::from_slice(&first[3]).unwrap();
    assert_eq!(moduleinfo["Name"], "Forge");
    assert_eq!(moduleinfo["Version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(moduleinfo["Factory Info"]["Vendor"], "RizzDAW");
    assert_eq!(moduleinfo["Factory Info"]["Flags"]["Unicode"], true);
    assert_eq!(
        moduleinfo["Classes"][0]["CID"],
        "52495A5A464F52474553594E00000001"
    );
    assert_eq!(
        moduleinfo["Classes"][0]["Version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(moduleinfo["Classes"][0]["SDKVersion"], "VST 3.8.0");
    assert_eq!(
        moduleinfo["Classes"][0]["Sub Categories"],
        serde_json::json!(["Instrument", "Synth"])
    );
    assert_eq!(moduleinfo["Classes"][0]["Cardinality"], i32::MAX);
    let manifest = String::from_utf8(first[2].clone()).unwrap();
    assert!(manifest.contains("\"format_version\": 2"));
    assert!(manifest.contains("\"module_info\""));
    assert!(!manifest.contains("report_sha256"));
    assert!(!manifest.contains(root.to_string_lossy().as_ref()));
    assert!(!manifest.contains("/home/"));
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(target_os = "linux")]
#[test]
fn package_rejects_inexact_linux_dynamic_abi() {
    let unique = format!(
        "forge-package-abi-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let root = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&root).unwrap();
    let report_path = root.join("report.json");
    std::fs::write(&report_path, "{}").unwrap();
    let notices_path = root.join("notices.md");
    std::fs::write(&notices_path, "blake3 1\nrustfft 6\nserde_json 1\nvst3 0\n").unwrap();
    let package = concat!(env!("CARGO_MANIFEST_DIR"), "/package.py");

    for (name, module, expected) in [
        (
            "extra-export",
            fake_linux_module(Some("UnexpectedExport"), None),
            "dynamic exports",
        ),
        (
            "x11-dependency",
            fake_linux_module(None, Some("libX11.so.6")),
            "dynamic dependencies",
        ),
    ] {
        let input = root.join(format!("{name}.so"));
        std::fs::write(&input, module).unwrap();
        let output = std::process::Command::new("python3")
            .arg(package)
            .arg("--linux")
            .arg(&input)
            .arg("--parity-report")
            .arg(&report_path)
            .arg("--third-party-notices")
            .arg(&notices_path)
            .arg("--output")
            .arg(root.join(format!("{name}-out")))
            .output()
            .unwrap();
        assert!(!output.status.success(), "{name} unexpectedly packaged");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{name} error was {stderr}");
    }

    let _ = std::fs::remove_dir_all(root);
}

fn restore_state_bytes(c: &ComPtr<IComponent>, bytes: &[u8]) -> tresult {
    unsafe {
        let ctrl = c.cast::<IEditController>().unwrap();
        let stream = ComWrapper::new(Stream::new());
        stream.bytes.borrow_mut().extend_from_slice(bytes);
        ctrl.setComponentState(stream.as_com_ref::<IBStream>().unwrap().as_ptr())
    }
}

fn save_state_bytes(c: &ComPtr<IComponent>) -> Vec<u8> {
    unsafe {
        let ctrl = c.cast::<IEditController>().unwrap();
        let stream = ComWrapper::new(Stream::new());
        assert_eq!(
            ctrl.getState(stream.as_com_ref::<IBStream>().unwrap().as_ptr()),
            kResultOk
        );
        stream.bytes.borrow().clone()
    }
}

fn terminate_instance(c: &ComPtr<IComponent>) {
    unsafe {
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

const PORTABLE_FIXTURE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/portable-state");

#[derive(Clone)]
struct PositiveStateFixture {
    id: String,
    file: String,
    kind: &'static str,
    class: RecipeStateClass,
    subject_index: usize,
    subject_name: String,
    bytes: Vec<u8>,
    patch_sha256: String,
    params_sha256: String,
    references: [String; 2],
}

struct NegativeStateFixture {
    id: String,
    file: String,
    base: String,
    mutation: &'static str,
    bytes: Vec<u8>,
}

struct PortableStateCorpus {
    positive: Vec<PositiveStateFixture>,
    negative: Vec<NegativeStateFixture>,
    matrix: String,
}

fn sha256_hex(bytes: impl AsRef<[u8]>) -> String {
    let digest = Sha256::digest(bytes.as_ref());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn fixture_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for ch in name.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            dash = false;
        } else if !dash {
            slug.push('-');
            dash = true;
        }
    }
    slug.trim_matches('-').to_owned()
}

fn state_class_name(class: RecipeStateClass) -> &'static str {
    match class {
        RecipeStateClass::Exact => "exact",
        RecipeStateClass::Legacy => "legacy",
    }
}

fn positive_pair(
    kind: &'static str,
    index: usize,
    name: &str,
    patch: String,
) -> [PositiveStateFixture; 2] {
    let params = patch_parameters(&patch);
    let patch_sha256 = sha256_hex(patch.as_bytes());
    let params_sha256 = sha256_hex(serde_json::to_string(&params).unwrap());
    let references = table_references(&patch).unwrap();
    let slug = fixture_slug(name);
    [RecipeStateClass::Exact, RecipeStateClass::Legacy].map(|class| {
        let class_name = state_class_name(class);
        let id = format!("{kind}-{index:03}-{class_name}-{slug}");
        PositiveStateFixture {
            file: format!("states/{kind}s/{class_name}/{index:03}-{slug}.json"),
            bytes: encode_session_state(&patch, params, class)
                .unwrap()
                .into_bytes(),
            id,
            kind,
            class,
            subject_index: index,
            subject_name: name.to_owned(),
            patch_sha256: patch_sha256.clone(),
            params_sha256: params_sha256.clone(),
            references: references.clone(),
        }
    })
}

fn mutated_state(bytes: &[u8], mutate: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut state: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    mutate(&mut state);
    serde_json::to_string(&state).unwrap().into_bytes()
}

fn push_negative(
    negative: &mut Vec<NegativeStateFixture>,
    base_id: &str,
    mutation: &'static str,
    bytes: Vec<u8>,
) {
    let sequence = negative.len();
    negative.push(NegativeStateFixture {
        id: format!("negative-{sequence:02}-{mutation}"),
        file: format!("states/negative/{sequence:02}-{mutation}.json"),
        base: base_id.to_owned(),
        mutation,
        bytes,
    });
}

fn portable_state_corpus() -> PortableStateCorpus {
    let mut positive = Vec::new();
    for (index, preset) in presets::ALL.iter().enumerate() {
        positive.extend(positive_pair(
            "preset",
            index,
            preset.name,
            preset.patch_json(),
        ));
    }
    for (index, recipe) in recipes::ALL.iter().enumerate() {
        let patch = serde_json::json!({
            "version": 1,
            "set": {
                "osc1.table": recipe.name,
                "osc1.pos": 0.5,
                "osc1.level": 0.45,
                "filter1.cutoff": 0.625,
                "filter1.resonance": 0.2,
            }
        })
        .to_string();
        positive.extend(positive_pair("recipe", index, recipe.name, patch));
    }

    let base = positive[0].clone();
    let base_id = base.id.clone();
    let mut negative = Vec::new();
    push_negative(
        &mut negative,
        &base_id,
        "wrong-recipes-type",
        mutated_state(&base.bytes, |state| {
            state["recipes"] = serde_json::json!(0);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "missing-osc2-identity",
        mutated_state(&base.bytes, |state| {
            state
                .get_mut("recipes")
                .unwrap()
                .as_object_mut()
                .unwrap()
                .remove("osc2");
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "partial-identity-entry",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]
                .as_object_mut()
                .unwrap()
                .remove("revision");
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "zero-revision",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]["revision"] = serde_json::json!(0);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "changed-revision",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]["revision"] = serde_json::json!(2);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "catalog-version-mismatch",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]["catalog_version"] = serde_json::json!(2);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "unknown-recipe",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]["name"] = serde_json::json!("No Such Table");
        }),
    );
    let mismatched = recipes::ALL
        .iter()
        .map(|recipe| recipe.name)
        .find(|name| *name != base.references[0])
        .unwrap();
    push_negative(
        &mut negative,
        &base_id,
        "patch-reference-mismatch",
        mutated_state(&base.bytes, |state| {
            state["recipes"]["osc1"]["name"] = serde_json::json!(mismatched);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "invalid-patch-table",
        mutated_state(&base.bytes, |state| {
            state["patch"] =
                serde_json::json!(r#"{"version":1,"set":{"osc1.table":"No Such Table"}}"#);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "duplicate-patch-control",
        mutated_state(&base.bytes, |state| {
            state["patch"] = serde_json::json!(
                r#"{"version":1,"set":{"osc1.table":"Basic","osc1.table":"Basic"}}"#
            );
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "out-of-range-param",
        mutated_state(&base.bytes, |state| {
            state["params"][0] = serde_json::json!(1.5);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "oversized-params",
        mutated_state(&base.bytes, |state| {
            state["params"] = serde_json::json!(vec![0.5; PARAM_COUNT + 1]);
        }),
    );
    push_negative(
        &mut negative,
        &base_id,
        "missing-params",
        mutated_state(&base.bytes, |state| {
            state.as_object_mut().unwrap().remove("params");
        }),
    );
    let duplicate_revision = String::from_utf8(base.bytes.clone())
        .unwrap()
        .replacen("\"revision\":1", "\"revision\":0,\"revision\":1", 1)
        .into_bytes();
    push_negative(
        &mut negative,
        &base_id,
        "duplicate-revision-key",
        duplicate_revision,
    );
    push_negative(
        &mut negative,
        &base_id,
        "malformed-json",
        b"{not valid json".to_vec(),
    );

    let recipe_catalog: Vec<_> = recipes::ALL
        .iter()
        .enumerate()
        .map(|(index, recipe)| {
            serde_json::json!({
                "index": index,
                "name": recipe.name,
                "family": format!("{:?}", recipe.family),
                "revision": recipe.revision,
                "catalog_version": recipe.identity().catalog_version,
            })
        })
        .collect();
    let preset_catalog: Vec<_> = presets::ALL
        .iter()
        .enumerate()
        .map(|(index, preset)| {
            let patch = preset.patch_json();
            serde_json::json!({
                "index": index,
                "name": preset.name,
                "bank": preset.bank,
                "genre": preset.genre,
                "character": preset.character,
                "key_range": preset.key_range,
                "patch_sha256": sha256_hex(patch.as_bytes()),
            })
        })
        .collect();
    let positive_cases: Vec<_> = positive
        .iter()
        .map(|case| {
            serde_json::json!({
                "id": case.id,
                "file": case.file,
                "kind": case.kind,
                "state_class": state_class_name(case.class),
                "subject_index": case.subject_index,
                "subject_name": case.subject_name,
                "expected": "accept",
                "bytes": case.bytes.len(),
                "sha256": sha256_hex(&case.bytes),
                "patch_sha256": case.patch_sha256,
                "params_sha256": case.params_sha256,
                "recipe_references": case.references,
            })
        })
        .collect();
    let negative_cases: Vec<_> = negative
        .iter()
        .map(|case| {
            serde_json::json!({
                "id": case.id,
                "file": case.file,
                "kind": "negative",
                "base": case.base,
                "mutation": case.mutation,
                "expected": "reject_without_state_or_generation_mutation",
                "bytes": case.bytes.len(),
                "sha256": sha256_hex(&case.bytes),
            })
        })
        .collect();
    let cross_version_pairs: Vec<_> = positive
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let exact = &pair[0];
            let legacy = &pair[1];
            assert_eq!(exact.class, RecipeStateClass::Exact);
            assert_eq!(legacy.class, RecipeStateClass::Legacy);
            assert_eq!(exact.patch_sha256, legacy.patch_sha256);
            assert_eq!(exact.params_sha256, legacy.params_sha256);
            serde_json::json!({
                "kind": exact.kind,
                "subject_index": exact.subject_index,
                "subject_name": exact.subject_name,
                "exact": exact.id,
                "legacy": legacy.id,
                "shared_patch_sha256": exact.patch_sha256,
                "shared_params_sha256": exact.params_sha256,
            })
        })
        .collect();
    let matrix_value = serde_json::json!({
        "schema": "forge-portable-state-matrix/v1",
        "session_version": 1,
        "recipe_catalog_version": recipes::CATALOG_VERSION,
        "parameter_count": PARAM_COUNT,
        "state_contract": {
            "exact": "recipes.osc1 and recipes.osc2 must be complete immutable name/revision/catalog_version identities matching both the patch references and this catalog",
            "legacy": "the complete recipes field is absent for pre-identity compatibility; it may load but must not be rewritten as exact implicitly",
            "rejected": "malformed JSON, duplicate object keys, partial identities, unknown recipes, revision/catalog mismatches, patch-reference mismatches, invalid patches and malformed parameter representations reject before patch or generation mutation",
        },
        "counts": {
            "recipe_identities": recipes::ALL.len(),
            "presets": presets::ALL.len(),
            "positive_cases": positive.len(),
            "negative_cases": negative.len(),
            "cross_version_pairs": cross_version_pairs.len(),
        },
        "recipe_identities": recipe_catalog,
        "preset_references": preset_catalog,
        "positive_cases": positive_cases,
        "negative_cases": negative_cases,
        "cross_version_pairs": cross_version_pairs,
    });
    let mut matrix = serde_json::to_string_pretty(&matrix_value).unwrap();
    matrix.push('\n');
    PortableStateCorpus {
        positive,
        negative,
        matrix,
    }
}

fn write_or_verify_portable_state_corpus(corpus: &PortableStateCorpus) {
    let root = std::path::Path::new(PORTABLE_FIXTURE_ROOT);
    if std::env::var_os("FORGE_WRITE_PORTABLE_STATE_FIXTURES").is_some() {
        let states = root.join("states");
        if states.exists() {
            std::fs::remove_dir_all(&states).unwrap();
        }
        for case in &corpus.positive {
            let path = root.join(&case.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &case.bytes).unwrap();
        }
        for case in &corpus.negative {
            let path = root.join(&case.file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &case.bytes).unwrap();
        }
        std::fs::write(root.join("matrix.json"), &corpus.matrix).unwrap();
    }

    for case in &corpus.positive {
        assert_eq!(
            std::fs::read(root.join(&case.file)).unwrap(),
            case.bytes,
            "portable state fixture bytes drifted: {}",
            case.id
        );
    }
    for case in &corpus.negative {
        assert_eq!(
            std::fs::read(root.join(&case.file)).unwrap(),
            case.bytes,
            "negative state fixture bytes drifted: {}",
            case.id
        );
    }
    assert_eq!(
        std::fs::read_to_string(root.join("matrix.json")).unwrap(),
        corpus.matrix,
        "portable-state matrix drifted; regenerate with FORGE_WRITE_PORTABLE_STATE_FIXTURES=1"
    );
}

fn existing_studio_patch_with_routes_and_pattern() -> serde_json::Value {
    let style: serde_json::Value =
        serde_json::from_str(include_str!("../../../examples/styles/dubstep/style.json")).unwrap();
    let patch = style["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["role"] == "bass")
        .unwrap()["source"]["forge"]
        .clone();
    assert_eq!(patch["version"], 1);
    assert!(patch["set"]["lfo1.pattern"].is_object());
    assert_eq!(patch["route"].as_array().unwrap().len(), 3);
    patch
}

const INTERCHANGE_EDITED_TWO_OSC: &str =
    include_str!("../fixtures/interchange-corpus/positive/edited-two-osc.patch.json");
const INTERCHANGE_ENV1: &str =
    include_str!("../fixtures/interchange-corpus/positive/env1.patch.json");
const INTERCHANGE_NON_FACTORY: &str =
    include_str!("../fixtures/interchange-corpus/positive/non-factory-identity.patch.json");
const INTERCHANGE_SYNC_LFO: &str =
    include_str!("../fixtures/interchange-corpus/positive/sync-lfo.patch.json");
const INTERCHANGE_VIA_DEPTH: &str =
    include_str!("../fixtures/interchange-corpus/positive/via-depth.patch.json");
const INTERCHANGE_INACTIVE_OVERRIDE: &str =
    include_str!("../fixtures/interchange-corpus/negative/route-loss-inactive-override.patch.json");
const INTERCHANGE_SILENT_SHRINK: &str =
    include_str!("../fixtures/interchange-corpus/negative/route-loss-silent-shrink.patch.json");
const INTERCHANGE_DOUBLE_EXPANSION: &str =
    include_str!("../fixtures/interchange-corpus/negative/double-expansion-chains.json");

fn interchange_state_bytes(patch: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "patch": patch,
        "params": patch_parameters(patch),
    }))
    .unwrap()
}

struct PortableUserSound {
    original_patch: String,
    folded_patch: String,
    session: Vec<u8>,
    macros: [f32; 8],
    glide_end: f64,
}

fn portable_macro_value(params: &[f64; PARAM_COUNT], index: usize, start: f64, end: f64) -> f32 {
    let descriptor = &DESCRIPTORS[index];
    let low = descriptor.normalize(start).unwrap();
    let high = descriptor.normalize(end).unwrap();
    let value = (params[index] - low) / (high - low);
    assert!(
        (0.0..=1.0).contains(&value),
        "portable user-bank host value must fit the stock Studio rack mapping"
    );
    value as f32
}

fn portable_user_sound(name: &str, osc1_pos: f64) -> PortableUserSound {
    // v1 patch controls are normalized, while Studio rack endpoints are plain.
    // Endpoint-normalized cutoffs make the macro round trip exact.
    let cutoff80 = DESCRIPTORS[0].normalize(80.0).unwrap();
    let cutoff200 = DESCRIPTORS[1].normalize(200.0).unwrap();
    let patch = serde_json::json!({
        "version": 1,
        "preset": name,
        "set": {
            "osc1.table": "Basic",
            "osc1.pos": 0.2,
            "filter1.mode": "low",
            "filter1.cutoff": cutoff80,
            "filter1.resonance": 0.42,
            "filter2.cutoff": cutoff200,
            "env1.sustain": 1.0,
        },
        "route": [{
            "slot": 3,
            "source": "velocity",
            "dest": "osc1.pos",
            "depth": 0.2,
        }],
    })
    .to_string();
    let base = patch_parameters(&patch);
    let mut params = base;
    params[2] = osc1_pos;
    params[6] = 0.5;
    assert_eq!(
        params[WHEEL..PROGRAM],
        base[WHEEL..PROGRAM],
        "Studio portable user banks reject performance state"
    );
    let session = encode_session_state(&patch, params, RecipeStateClass::Exact)
        .unwrap()
        .into_bytes();

    // Mirror Studio's portable-user-bank fold: edited values for the seven
    // host-backed destinations become explicit patch controls, while the
    // macros below remain the consumer-visible Studio rack values.
    let mut folded: serde_json::Value = serde_json::from_str(&patch).unwrap();
    for (index, descriptor) in DESCRIPTORS.iter().take(7).enumerate() {
        if params[index] != base[index] {
            folded["set"][descriptor.key] = serde_json::json!(params[index]);
        }
    }
    let folded_patch = folded.to_string();

    let glide_end = if params[6] * 2.0 > 0.25 { 2.0 } else { 0.25 };
    let macros = [
        portable_macro_value(&params, 0, 80.0, 8000.0),
        portable_macro_value(&params, 1, 200.0, 12000.0),
        portable_macro_value(&params, 2, 0.0, 1.0),
        portable_macro_value(&params, 3, 0.0, 1.0),
        portable_macro_value(&params, 4, 0.0, 1.0),
        portable_macro_value(&params, 5, 0.0, 1.0),
        portable_macro_value(&params, 6, 0.0, glide_end),
        0.5,
    ];
    PortableUserSound {
        original_patch: patch,
        folded_patch,
        session,
        macros,
        glide_end,
    }
}

fn portable_user_sound_track(sound: &PortableUserSound) -> Track {
    let fields = serde_json::json!({
        (MusicRack::KEY): {
            "version": 1,
            "name": "Forge",
            "bypass": false,
            "instrument": true,
            "labels": [
                "Cutoff", "Filter 2", "Table 1", "Table 2",
                "Osc 1", "Osc 2", "Glide", "Macro 8",
            ],
            "macros": sound.macros,
            "chains": [{
                "name": "Forge",
                "mute": false,
                "gain_db": 0.0,
                "pan": 0.0,
                "tone": "Silk",
                "keys": [0, 127],
                "velocities": [1, 127],
                "transpose": 0,
                "swing": 0.0,
                "beats": 1,
                "stages": [],
            }],
        },
        (RACK_KEY): {
            "version": 1,
            "mappings": [
                {"macro": 1, "target": "forge.filter1.cutoff", "start": 80.0, "end": 8000.0},
                {"macro": 2, "target": "forge.filter2.cutoff", "start": 200.0, "end": 12000.0},
                {"macro": 3, "target": "forge.osc1.pos", "start": 0.0, "end": 1.0},
                {"macro": 4, "target": "forge.osc2.pos", "start": 0.0, "end": 1.0},
                {"macro": 5, "target": "forge.osc1.level", "start": 0.0, "end": 1.0},
                {"macro": 6, "target": "forge.osc2.level", "start": 0.0, "end": 1.0},
                {"macro": 7, "target": "forge.glide.time", "start": 0.0, "end": sound.glide_end},
            ],
        },
    });
    Track::new(TrackId::new(), "portable user bank", Rgb::new(0, 0, 0))
        .with_native_instrument(Some(NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: sound.folded_patch.clone(),
        }))
        .with_passthrough(Passthrough::from_json(fields.to_string()))
}

fn direct_portable_user_sound(sound: &PortableUserSound, frames: i32) -> Stereo {
    let track = portable_user_sound_track(sound);
    let rack = RackInputs::read(&track).unwrap().unwrap();
    assert!(rack.drives("forge.osc1.pos"));
    assert!(rack.drives("forge.glide.time"));
    let mut banks = RecipeBanks::default();
    let mut patch = banks.bind(&sound.folded_patch).unwrap();
    patch.rack = Some(rack);
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48_000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..i64::from(frames)).collect();
    let events = [LiveEvent {
        sample: 1,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 1.,
        },
    }];
    let mut left = vec![0.; frames as usize];
    let mut right = vec![0.; frames as usize];
    node.render_live(&positions, &events, &mut left, &mut right, &mut ());
    (left, right)
}

fn render_state_bytes_audio(bytes: &[u8], frames: i32) -> (Stereo, Vec<u8>) {
    let component = instance();
    assert_eq!(restore_state_bytes(&component, bytes), kResultOk);
    let processor = component.cast::<IAudioProcessor>().unwrap();
    prepare(&component, &processor, frames);
    let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let audio = process(&processor, on.as_ptr(), frames);
    let captured = save_state_bytes(&component);
    terminate_instance(&component);
    (audio, captured)
}

#[test]
fn portable_user_bank_missing_identity_recalls_embedded_edit_across_plugin_instances() {
    let name = "My missing reed";
    assert!(presets::find(name).is_none());
    let sound = portable_user_sound(name, 0.75);
    let original: serde_json::Value = serde_json::from_str(&sound.original_patch).unwrap();
    let folded: serde_json::Value = serde_json::from_str(&sound.folded_patch).unwrap();
    assert_eq!(original["set"]["osc1.pos"], serde_json::json!(0.2));
    assert_eq!(folded["set"]["osc1.pos"], serde_json::json!(0.75));
    assert_eq!(folded["set"]["glide.time"], serde_json::json!(0.5));
    assert_eq!(folded["preset"], serde_json::json!(name));

    let session = decode_session_state(&sound.session).unwrap();
    assert_eq!(session.recipe_state, RecipeStateClass::Exact);
    assert_eq!(session.params[2], 0.75);
    assert_eq!(session.params[6], 0.5);
    let session_patch: serde_json::Value = serde_json::from_str(&session.patch_json).unwrap();
    assert_eq!(session_patch["preset"], serde_json::json!(name));

    let studio = direct_portable_user_sound(&sound, 512);
    let (first, captured) = render_state_bytes_audio(&sound.session, 512);
    assert_eq!(
        captured, sound.session,
        "rendering a note must not rewrite the portable user-bank state"
    );
    assert_eq!(
        stereo_bits(&first),
        stereo_bits(&studio),
        "the embedded portable sound must match the corresponding Studio rack lane"
    );
    let (recalled, _) = render_state_bytes_audio(&captured, 512);
    assert_eq!(
        stereo_bits(&recalled),
        stereo_bits(&first),
        "an edited custom user sound must recall on a fresh plug-in instance"
    );
}

#[test]
fn portable_silk_name_collision_labels_do_not_resolve_to_silk_or_factory() {
    let upper = portable_user_sound("Silk", 0.25);
    let lower = portable_user_sound("silk", 0.75);
    assert!(upper.original_patch.contains("\"preset\":\"Silk\""));
    assert!(lower.original_patch.contains("\"preset\":\"silk\""));
    assert!(presets::find("Silk").is_none());
    assert!(presets::find("silk").is_none());

    let upper_audio = render_state_bytes_audio(&upper.session, 512).0;
    let lower_audio = render_state_bytes_audio(&lower.session, 512).0;
    assert_eq!(
        stereo_bits(&upper_audio),
        stereo_bits(&direct_portable_user_sound(&upper, 512))
    );
    assert_eq!(
        stereo_bits(&lower_audio),
        stereo_bits(&direct_portable_user_sound(&lower, 512))
    );
    assert_ne!(
        stereo_bits(&upper_audio),
        stereo_bits(&lower_audio),
        "colliding user labels must remain display identity only; the embedded edits still differ"
    );

    let tested = instance();
    let reference = instance();
    assert_eq!(restore_state_bytes(&tested, &upper.session), kResultOk);
    assert_eq!(restore_state_bytes(&reference, &upper.session), kResultOk);
    let tested_processor = tested.cast::<IAudioProcessor>().unwrap();
    let reference_processor = reference.cast::<IAudioProcessor>().unwrap();
    prepare(&tested, &tested_processor, 512);
    prepare(&reference, &reference_processor, 512);

    // A label alone is not a patch. Like Studio's explicit live-instrument
    // loader, the plug-in must reject it rather than synthesize Silk.
    let label_only = serde_json::json!({"version": 1, "preset": "Silk"}).to_string();
    let malformed = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "patch": label_only,
        "params": patch_parameters(&label_only),
    }))
    .unwrap();
    assert_eq!(restore_state_bytes(&tested, &malformed), kResultFalse);
    assert_eq!(
        save_state_bytes(&tested),
        upper.session,
        "rejecting a label-only collision input must not mutate the current custom sound"
    );

    let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    assert_eq!(
        stereo_bits(&process(&tested_processor, on.as_ptr(), 512)),
        stereo_bits(&process(&reference_processor, on.as_ptr(), 512)),
        "the rejected collision input must leave the live generation untouched"
    );
    terminate_instance(&tested);
    terminate_instance(&reference);
}

#[cfg(target_os = "linux")]
#[test]
fn rizzdaw_native_host_user_bank_portable_sound_matches_studio_and_recaptures_state() {
    const FORGE_ID: &str = "vst3:52495a5a464f52474553594e00000001";
    let sound = portable_user_sound("My missing reed", 0.75);
    let envelope = native_loader_state_envelope(&sound.session);
    let binary = stage_linux_bundle();
    let plugins = rizz_plugin_clap::scan_one(&binary).expect("scan staged Forge VST3");
    assert!(plugins.iter().any(|plugin| plugin.id == FORGE_ID));
    let mut cache = rizz_plugin::ScanCache::new();
    cache.upsert(rizz_plugin::CacheEntry {
        key: rizz_plugin::FileKey::from_file(&binary).unwrap(),
        status: rizz_plugin::EntryStatus::Ok { plugins },
    });
    let mut host = rizz_plugin_clap::host_service::PluginHostService::new_with_clap(cache);
    let instance = rizz_core::PluginInstanceId::new();
    host.authorize_instrument(instance, FORGE_ID).unwrap();
    assert_eq!(
        host.restore_instance(FORGE_ID, "Forge", instance, Some(&envelope)),
        rizz_plugin_clap::host_service::RestoreOutcome::Restored
    );
    let (mut processor, _) = host.checkout_processor(instance, 48_000, 256).unwrap();
    let mut events = rizz_plugin_clap::InstrumentEvents::with_capacity(1);
    events.note(1, 1, 60, 127);
    let mut left = vec![0.; 256];
    let mut right = vec![0.; 256];
    processor.play(&mut left, &mut right, &events);
    drop(processor);
    host.poll();
    assert!(!host.is_active(instance));
    assert_eq!(
        host.capture_state(instance).unwrap().as_deref(),
        Some(envelope.as_slice()),
        "the native host must recapture the portable session byte-exactly"
    );
    host.remove_instance(instance);

    let audio = (left, right);
    assert_eq!(
        stereo_bits(&audio),
        stereo_bits(&direct_portable_user_sound(&sound, 256)),
        "the actual native Linux host must render the embedded user sound exactly like Studio"
    );
    assert!(
        audio
            .0
            .iter()
            .chain(&audio.1)
            .any(|sample| sample.abs() > 0.001),
        "portable user-bank comparison must render audible output"
    );
}

#[test]
fn interchange_corpus_positive_patches_replace_render_and_recall() {
    unsafe {
        for (name, patch, fixture_sha256) in [
            (
                "edited-two-osc",
                INTERCHANGE_EDITED_TWO_OSC,
                "9bd5e98ec92d3f4ea0833895dbb007b690087002debf1f2a7bd7922a4d3416c0",
            ),
            (
                "env1",
                INTERCHANGE_ENV1,
                "2ef60106863f7c893c37ee28b280cea037fb00c58b29666c17a37f01a8579816",
            ),
            (
                "sync-lfo",
                INTERCHANGE_SYNC_LFO,
                "054d503547155a5461fc0700abc14d606224174cdff1b892927cde8135315979",
            ),
            (
                "via-depth",
                INTERCHANGE_VIA_DEPTH,
                "225577b4629c5ad6a1afbca9e5cc841558704032966c918700331a51d32e5795",
            ),
            (
                "non-factory-identity",
                INTERCHANGE_NON_FACTORY,
                "5145b7dca513854dc08bd9a3d70c39f27bd9cde39377f08c1bce3dc0ffc14a34",
            ),
        ] {
            assert_eq!(
                sha256_hex(patch.as_bytes()),
                fixture_sha256,
                "{name} fixture bytes drifted from RE-INTEROP-13"
            );
            let input_state = interchange_state_bytes(patch);
            let loaded = instance();
            assert_eq!(
                restore_state_bytes(&loaded, &input_state),
                kResultOk,
                "{name} positive patch was rejected through replacement"
            );
            let saved = save_state_bytes(&loaded);
            let decoded = decode_session_state(&saved).unwrap();
            assert_eq!(
                decoded.patch_json, patch,
                "{name} patch bytes did not survive replacement"
            );

            let recalled = instance();
            assert_eq!(
                restore_state_bytes(&recalled, &saved),
                kResultOk,
                "{name} saved state was rejected on recall"
            );
            assert_eq!(
                save_state_bytes(&recalled),
                saved,
                "{name} state recall was not byte-exact"
            );

            let processor = recalled.cast::<IAudioProcessor>().unwrap();
            prepare(&recalled, &processor, 256);
            let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let plugin_audio = process(&processor, events.as_ptr(), 256);
            assert_eq!(
                stereo_bits(&plugin_audio),
                stereo_bits(&direct_forge_patch_at(patch, 256, 0)),
                "{name} replacement render diverged from the canonical shared runtime"
            );
            assert_eq!(processor.setProcessing(0), kResultOk);
            terminate_instance(&loaded);
            terminate_instance(&recalled);
        }
    }
}

#[test]
fn interchange_via_depth_is_exact_and_damaged_routes_do_not_replace_edited_instance() {
    unsafe {
        assert_eq!(
            sha256_hex(INTERCHANGE_INACTIVE_OVERRIDE.as_bytes()),
            "784cd02c6ed227679099ff7f22bd79b0e16994dec99e8b79ab6cce4efb5cb41a"
        );
        assert_eq!(
            sha256_hex(INTERCHANGE_SILENT_SHRINK.as_bytes()),
            "f080cf895ae399b0614ff9e16aa9e6f72fb5f67a331355481874651af1706ddf"
        );
        assert_eq!(
            sha256_hex(INTERCHANGE_DOUBLE_EXPANSION.as_bytes()),
            "4a27b19d67b6949307a17a1a1413696d8f42bbcc11999bfd76258fdfe7c35c54"
        );

        let mut banks = RecipeBanks::default();
        let bound = banks.bind(INTERCHANGE_VIA_DEPTH).unwrap();
        let route = bound.routes[1].expect("via-depth slot 2 route");
        assert!(matches!(route.source, Source::Env(3)));
        assert!(matches!(route.via, Some(Source::Macro(8))));
        assert_eq!(route.dest, control_id("osc2.pos").unwrap());
        assert_eq!(
            route.depth, 0.5,
            "matrix.2.depth wire 0.75 must expand exactly once"
        );
        let chains: serde_json::Value = serde_json::from_str(INTERCHANGE_DOUBLE_EXPANSION).unwrap();
        assert_eq!(chains["correct_canonical"].as_f64().unwrap(), 0.5);
        for chain in chains["chains"].as_array().unwrap() {
            assert_ne!(
                f64::from(route.depth),
                chain["result"].as_f64().unwrap(),
                "bound depth matched defective chain {}",
                chain["name"].as_str().unwrap()
            );
        }
        assert!((bound.macros[7] - 0.65).abs() < 1e-7);

        let shrunk = RecipeBanks::default()
            .bind(INTERCHANGE_SILENT_SHRINK)
            .unwrap();
        assert!(
            shrunk.routes.iter().all(Option::is_none),
            "silent-shrink negative fixture unexpectedly retained routes"
        );
        assert!(
            !INTERCHANGE_SILENT_SHRINK.contains("matrix.2.depth"),
            "silent-shrink negative fixture unexpectedly retained the depth override"
        );

        let tested = instance();
        let reference = instance();
        let positive_state = interchange_state_bytes(INTERCHANGE_VIA_DEPTH);
        for component in [&tested, &reference] {
            assert_eq!(restore_state_bytes(component, &positive_state), kResultOk);
            assert_eq!(
                component
                    .cast::<IEditController>()
                    .unwrap()
                    .setParamNormalized(ID_OSC1_POS, 0.62),
                kResultOk
            );
        }
        let before = save_state_bytes(&tested);
        let inactive_state = interchange_state_bytes(INTERCHANGE_INACTIVE_OVERRIDE);
        assert_eq!(
            restore_state_bytes(&tested, &inactive_state),
            kResultFalse,
            "slotless matrix.2.depth override must reject instead of replacing the edited instance"
        );
        assert_eq!(
            save_state_bytes(&tested),
            before,
            "rejected damaged route mutated serialized state"
        );

        let tested_processor = tested.cast::<IAudioProcessor>().unwrap();
        let reference_processor = reference.cast::<IAudioProcessor>().unwrap();
        prepare(&tested, &tested_processor, 256);
        prepare(&reference, &reference_processor, 256);
        let tested_events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let reference_events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let tested_audio = process(&tested_processor, tested_events.as_ptr(), 256);
        let reference_audio = process(&reference_processor, reference_events.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&tested_audio),
            stereo_bits(&reference_audio),
            "rejected damaged route changed the active render generation"
        );
        assert_eq!(tested_processor.setProcessing(0), kResultOk);
        assert_eq!(reference_processor.setProcessing(0), kResultOk);
        terminate_instance(&tested);
        terminate_instance(&reference);
    }
}

fn sparse_adjacent_mapping_patch(preset: &str) -> String {
    let mut patch: serde_json::Value = serde_json::from_str(INTERCHANGE_EDITED_TWO_OSC).unwrap();
    patch["preset"] = serde_json::json!(preset);
    patch["set"]["macro8"] = serde_json::json!(0.65);
    patch["set"]["matrix.5.depth"] = serde_json::json!(0.75);
    patch["route"] = serde_json::json!([{
        "slot": 5,
        "source": "env3",
        "via": "macro8",
        "dest": "osc2.pos",
        "depth": -0.5,
    }]);
    patch.to_string()
}

#[cfg(target_os = "linux")]
fn native_loader_state_envelope(session: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(16 + session.len() * 2);
    bytes.extend_from_slice(b"RZV3ST\0\x01");
    bytes.extend_from_slice(&(session.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(session.len() as u32).to_le_bytes());
    bytes.extend_from_slice(session);
    bytes.extend_from_slice(session);
    bytes
}

#[cfg(target_os = "linux")]
fn native_loader_state_payloads(bytes: &[u8]) -> (&[u8], &[u8]) {
    let data = bytes.strip_prefix(b"RZV3ST\0\x01").unwrap();
    let component_len = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let editor_len = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let chunks = &data[8..];
    let (component, editor) = chunks.split_at(component_len);
    assert_eq!(editor.len(), editor_len);
    (component, editor)
}

fn assert_sparse_mapping_semantics(patch: &str) {
    let bound = RecipeBanks::default().bind(patch).unwrap();
    assert!(
        bound
            .routes
            .iter()
            .enumerate()
            .all(|(index, route)| (index == 4) == route.is_some()),
        "sparse route did not remain isolated at one-based slot 5"
    );
    let route = bound.routes[4].expect("one-based slot 5 route");
    assert!(matches!(route.source, Source::Env(3)));
    assert!(matches!(route.via, Some(Source::Macro(8))));
    assert_eq!(route.dest, control_id("osc2.pos").unwrap());
    assert_eq!(route.depth, 0.5);
    assert!((bound.macros[7] - 0.65).abs() < 1e-7);
}

#[test]
fn sparse_one_based_routes_depth_override_survive_adjacent_preset_replacement_and_recall() {
    unsafe {
        let first_program = presets::ALL
            .iter()
            .position(|preset| preset.name == "Wobble 1/8T")
            .unwrap();
        let second_program = presets::ALL
            .iter()
            .position(|preset| preset.name == "Flood Lock")
            .unwrap();
        assert_eq!(
            second_program,
            first_program + 1,
            "test requires adjacent factory program slots"
        );
        let patches = [
            sparse_adjacent_mapping_patch("Wobble 1/8T"),
            sparse_adjacent_mapping_patch("Flood Lock"),
        ];
        let replaced = instance();
        let edit = replaced.cast::<IEditController>().unwrap();
        let replaced_processor = replaced.cast::<IAudioProcessor>().unwrap();
        let mut saved = Vec::new();
        for (index, (program, patch)) in [first_program, second_program]
            .into_iter()
            .zip(&patches)
            .enumerate()
        {
            assert_sparse_mapping_semantics(patch);
            assert_eq!(
                restore_state_bytes(&replaced, &interchange_state_bytes(patch)),
                kResultOk,
                "sparse adjacent-preset replacement rejected program {}",
                program + 1
            );
            assert_eq!(
                edit.getParamNormalized(ID_PROGRAM_CHANGE),
                normalized_program(program),
                "adjacent program identity was not preserved"
            );
            saved = save_state_bytes(&replaced);
            let decoded = decode_session_state(&saved).unwrap();
            assert_eq!(decoded.patch_json, *patch);
            let saved_patch: serde_json::Value = serde_json::from_str(&decoded.patch_json).unwrap();
            assert_eq!(saved_patch["route"][0]["slot"], 5);
            assert_eq!(saved_patch["set"]["matrix.5.depth"], 0.75);
            assert!(saved_patch["route"][0]["depth"].as_f64().unwrap() < 0.);
            if index == 0 {
                prepare(&replaced, &replaced_processor, 256);
            }
        }

        let replacement_events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let replacement_audio = process(&replaced_processor, replacement_events.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&replacement_audio),
            stereo_bits(&direct_forge_patch_at(&patches[1], 256, 0)),
            "active adjacent-preset replacement render diverged from the canonical shared runtime"
        );
        assert_eq!(replaced_processor.setProcessing(0), kResultOk);

        let recalled = instance();
        assert_eq!(restore_state_bytes(&recalled, &saved), kResultOk);
        assert_eq!(save_state_bytes(&recalled), saved);
        let processor = recalled.cast::<IAudioProcessor>().unwrap();
        prepare(&recalled, &processor, 256);
        let events = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let plugin_audio = process(&processor, events.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&plugin_audio),
            stereo_bits(&direct_forge_patch_at(&patches[1], 256, 0)),
            "fresh-instance recall render diverged from the canonical shared runtime"
        );

        #[cfg(target_os = "linux")]
        {
            let native_state = native_loader_state_envelope(&saved);
            let print = rizz_plugin_clap::render_instrument_with_state(
                std::path::Path::new(&stage_linux_bundle()),
                "vst3:52495a5a464f52474553594e00000001",
                &[(0, 240, 60, 100)],
                480,
                120.,
                48000,
                Some(&native_state),
            )
            .expect("RizzDAW native VST3 loader rejected sparse-route state recall");
            assert!(
                print
                    .frames
                    .iter()
                    .flatten()
                    .any(|sample| sample.abs() > 0.001),
                "native-loader sparse-route recall rendered silence"
            );
            assert_eq!(
                print.state, native_state,
                "native-loader sparse-route recall did not capture byte-exact state"
            );
            let (component, controller) = native_loader_state_payloads(&print.state);
            assert_eq!(component, saved.as_slice());
            assert_eq!(controller, saved.as_slice());
        }
        assert_eq!(processor.setProcessing(0), kResultOk);
        terminate_instance(&replaced);
        terminate_instance(&recalled);
    }
}

#[test]
fn studio_patch_json_round_trips_with_routes_patterns_and_stable_program() {
    let patch_value = existing_studio_patch_with_routes_and_pattern();
    let patch = patch_value.to_string();
    let program = presets::ALL
        .iter()
        .position(|preset| preset.name == "Rain Chain")
        .unwrap();
    let mut params = patch_parameters(&patch);
    params[PROGRAM] = normalized_program(program);
    let exact_state = encode_session_state(&patch, params, RecipeStateClass::Exact)
        .unwrap()
        .into_bytes();

    let c = instance();
    let edit = c.cast::<IEditController>().unwrap();
    assert_eq!(restore_state_bytes(&c, &exact_state), kResultOk);
    assert_eq!(
        unsafe { edit.getParamNormalized(ID_PROGRAM_CHANGE) },
        normalized_program(program),
        "custom Studio patch restore changed the stable program parameter"
    );
    assert_eq!(save_state_bytes(&c), exact_state);

    let decoded = decode_session_state(&save_state_bytes(&c)).unwrap();
    let decoded_patch: serde_json::Value = serde_json::from_str(&decoded.patch_json).unwrap();
    assert_eq!(decoded_patch, patch_value);
    assert_eq!(decoded.params[PROGRAM], normalized_program(program));
    let bound = RecipeBanks::default().bind(&decoded.patch_json).unwrap();
    assert!(
        bound.patterns[0].is_some(),
        "Studio rate pattern did not survive semantic binding"
    );
    assert!(
        bound.routes[..3].iter().all(Option::is_some),
        "Studio modulation routes did not survive semantic binding"
    );

    let before = save_state_bytes(&c);
    for (label, mutate) in [
        (
            "invalid rate pattern",
            Box::new(|patch: &mut serde_json::Value| {
                patch["set"]["lfo1.pattern"] = serde_json::json!(false);
            }) as Box<dyn Fn(&mut serde_json::Value)>,
        ),
        (
            "invalid modulation route",
            Box::new(|patch: &mut serde_json::Value| {
                patch["route"][1]["depth"] = serde_json::json!(-1.1);
            }),
        ),
    ] {
        let mut invalid_patch = patch_value.clone();
        mutate(&mut invalid_patch);
        let invalid_patch = invalid_patch.to_string();
        let invalid_state = serde_json::json!({
            "version":1,
            "patch":invalid_patch,
            "params":params
        })
        .to_string()
        .into_bytes();
        assert_eq!(
            restore_state_bytes(&c, &invalid_state),
            kResultFalse,
            "{label} was accepted"
        );
        assert_eq!(save_state_bytes(&c), before, "{label} mutated state");
        assert_eq!(
            unsafe { edit.getParamNormalized(ID_PROGRAM_CHANGE) },
            normalized_program(program),
            "{label} changed the stable program parameter"
        );
    }
    terminate_instance(&c);
}

#[test]
fn portable_state_fixture_matrix_matches_live_behavior() {
    let corpus = portable_state_corpus();
    write_or_verify_portable_state_corpus(&corpus);
    assert_eq!(
        corpus.positive.len(),
        2 * (presets::ALL.len() + recipes::ALL.len())
    );
    assert_eq!(presets::ALL.len(), 128);
    assert_eq!(recipes::ALL.len(), 48);
    assert_eq!(corpus.negative.len(), 15);

    for case in &corpus.positive {
        let decoded = decode_session_state(&case.bytes).unwrap_or_else(|_| panic!("{}", case.id));
        assert_eq!(decoded.recipe_state, case.class, "{}", case.id);
        assert_eq!(
            sha256_hex(decoded.patch_json.as_bytes()),
            case.patch_sha256,
            "{}",
            case.id
        );
        assert_eq!(
            sha256_hex(serde_json::to_string(&decoded.params).unwrap()),
            case.params_sha256,
            "{}",
            case.id
        );
        assert_eq!(
            table_references(&decoded.patch_json).unwrap(),
            case.references,
            "{}",
            case.id
        );
    }

    let c = instance();
    for case in &corpus.positive {
        assert_eq!(
            restore_state_bytes(&c, &case.bytes),
            kResultOk,
            "positive fixture rejected: {}",
            case.id
        );
        assert_eq!(
            save_state_bytes(&c),
            case.bytes,
            "positive fixture did not round-trip byte-exactly: {}",
            case.id
        );
    }
    terminate_instance(&c);

    let tested = instance();
    let reference = instance();
    let tested_processor = tested.cast::<IAudioProcessor>().unwrap();
    let reference_processor = reference.cast::<IAudioProcessor>().unwrap();
    for component in [&tested, &reference] {
        assert_eq!(
            restore_state_bytes(component, &corpus.positive[0].bytes),
            kResultOk
        );
    }
    prepare(&tested, &tested_processor, 256);
    prepare(&reference, &reference_processor, 256);
    let before = save_state_bytes(&tested);
    for case in &corpus.negative {
        assert_eq!(
            restore_state_bytes(&tested, &case.bytes),
            kResultFalse,
            "negative fixture accepted: {}",
            case.id
        );
        assert_eq!(
            save_state_bytes(&tested),
            before,
            "negative fixture mutated serialized state: {}",
            case.id
        );
    }

    let tested_events = ComWrapper::new(Events(vec![note_on(1, 60, 0.8)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let reference_events = ComWrapper::new(Events(vec![note_on(1, 60, 0.8)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let tested_audio = process(&tested_processor, tested_events.as_ptr(), 256);
    let reference_audio = process(&reference_processor, reference_events.as_ptr(), 256);
    assert_eq!(
        stereo_bits(&tested_audio),
        stereo_bits(&reference_audio),
        "negative fixtures changed the active render generation"
    );
    drop(tested_events);
    drop(reference_events);
    terminate_instance(&tested);
    terminate_instance(&reference);
}

#[test]
fn state_envelope_classification_is_explicit() {
    let patch = factory_patch();
    let cases: Vec<(&str, serde_json::Value, tresult)> = vec![
        (
            "whole params field absent is invalid",
            serde_json::json!({"version": 1, "patch": patch}),
            kResultFalse,
        ),
        (
            "params wrong type is malformed",
            serde_json::json!({"version": 1, "patch": patch, "params": 0.5}),
            kResultFalse,
        ),
        (
            "short params array is legacy partial state",
            serde_json::json!({"version": 1, "patch": patch, "params": [0.25]}),
            kResultOk,
        ),
        (
            "nonnumeric params member is malformed",
            serde_json::json!({"version": 1, "patch": patch, "params": ["0.25"]}),
            kResultFalse,
        ),
        (
            "out-of-range params member is malformed",
            serde_json::json!({"version": 1, "patch": patch, "params": [1.5]}),
            kResultFalse,
        ),
        (
            "oversized params array is malformed",
            serde_json::json!({
                "version": 1,
                "patch": patch,
                "params": vec![0.5; PARAM_COUNT + 1],
            }),
            kResultFalse,
        ),
        (
            "whole patch field absent is invalid",
            serde_json::json!({"version": 1, "params": [0.5]}),
            kResultFalse,
        ),
    ];
    for (label, state, expected) in cases {
        let c = instance();
        let bytes = serde_json::to_vec(&state).unwrap();
        assert_eq!(restore_state_bytes(&c, &bytes), expected, "{label}");
        terminate_instance(&c);
    }
}

#[test]
fn recipe_identity_state_round_trip_and_legacy_preservation_are_explicit() {
    let c = instance();
    let saved = save_state_bytes(&c);
    let state: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    let recipes = state.get("recipes").and_then(|v| v.as_object()).unwrap();
    let references = table_references(&factory_patch()).unwrap();
    assert_eq!(recipes.len(), 2);
    for (slot, expected_name) in [("osc1", &references[0]), ("osc2", &references[1])] {
        let entry = recipes.get(slot).and_then(|v| v.as_object()).unwrap();
        let identity = recipes::identity(expected_name).unwrap();
        assert_eq!(
            entry.get("name").and_then(|v| v.as_str()),
            Some(identity.name)
        );
        assert_eq!(
            entry.get("revision").and_then(|v| v.as_u64()),
            Some(u64::from(identity.revision))
        );
        assert_eq!(
            entry.get("catalog_version").and_then(|v| v.as_u64()),
            Some(u64::from(identity.catalog_version))
        );
    }
    assert_eq!(restore_state_bytes(&c, &saved), kResultOk);

    // Whole recipe-field absence is legacy state. It loads, but saving must
    // not silently rewrite it into exact revision identity.
    let legacy = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "patch": factory_patch(),
        "params": [0.5],
    }))
    .unwrap();
    assert_eq!(restore_state_bytes(&c, &legacy), kResultOk);
    let rewritten: serde_json::Value = serde_json::from_slice(&save_state_bytes(&c)).unwrap();
    assert!(rewritten.get("recipes").is_none());
    terminate_instance(&c);
}

#[test]
fn recipe_identity_malformed_unknown_and_mismatch_restore_rejects_without_mutation() {
    let c = instance();
    let before = save_state_bytes(&c);
    let exact: serde_json::Value = serde_json::from_slice(&before).unwrap();
    let patch = exact.get("patch").and_then(|v| v.as_str()).unwrap();
    let recipes = exact.get("recipes").unwrap().clone();
    let valid_entry = recipes.get("osc1").unwrap().clone();
    let wrong_revision = {
        let mut entry = valid_entry.clone();
        entry["revision"] = serde_json::json!(2);
        entry
    };
    let zero_revision = {
        let mut entry = valid_entry.clone();
        entry["revision"] = serde_json::json!(0);
        entry
    };
    let wrong_catalog = {
        let mut entry = valid_entry.clone();
        entry["catalog_version"] = serde_json::json!(2);
        entry
    };
    let unknown_recipe = {
        let mut entry = valid_entry.clone();
        entry["name"] = serde_json::json!("No Such Table");
        entry
    };
    let mismatched_name = {
        let mut entry = valid_entry.clone();
        let other = recipes::ALL
            .iter()
            .find(|recipe| Some(recipe.name) != entry.get("name").and_then(|v| v.as_str()))
            .unwrap();
        entry["name"] = serde_json::json!(other.name);
        entry
    };
    let partial_entry = {
        let mut entry = valid_entry.clone();
        entry.as_object_mut().unwrap().remove("revision");
        entry
    };
    let cases: Vec<(&str, serde_json::Value)> = vec![
        (
            "wrong recipes type",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":0}),
        ),
        (
            "missing osc2 identity",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":valid_entry}}),
        ),
        (
            "partial identity entry",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":partial_entry,"osc2":recipes["osc2"]}}),
        ),
        (
            "zero revision",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":zero_revision,"osc2":recipes["osc2"]}}),
        ),
        (
            "changed revision",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":wrong_revision,"osc2":recipes["osc2"]}}),
        ),
        (
            "catalog version mismatch",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":wrong_catalog,"osc2":recipes["osc2"]}}),
        ),
        (
            "unknown recipe",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":unknown_recipe,"osc2":recipes["osc2"]}}),
        ),
        (
            "name mismatches patch reference",
            serde_json::json!({"version":1,"patch":patch,"params":[0.5],"recipes":{"osc1":mismatched_name,"osc2":recipes["osc2"]}}),
        ),
    ];
    for (label, state) in cases {
        assert_eq!(
            restore_state_bytes(&c, &serde_json::to_vec(&state).unwrap()),
            kResultFalse,
            "{label}"
        );
        assert_eq!(save_state_bytes(&c), before, "{label} mutated state");
    }

    // Duplicate object keys are ambiguous even when serde_json's lossy map
    // representation would keep the last, apparently valid revision.
    let duplicate_revision = String::from_utf8(before.clone()).unwrap().replacen(
        "\"revision\":1",
        "\"revision\":0,\"revision\":1",
        1,
    );
    assert_ne!(duplicate_revision.as_bytes(), before);
    assert_eq!(
        restore_state_bytes(&c, duplicate_revision.as_bytes()),
        kResultFalse,
        "conflicting duplicate revision keys"
    );
    assert_eq!(
        save_state_bytes(&c),
        before,
        "duplicate-key rejection mutated state"
    );
    terminate_instance(&c);
}

#[test]
fn invalid_patch_restore_preserves_state_and_rendered_audio_bit_exactly() {
    unsafe {
        let tested = instance();
        let reference = instance();
        let tested_processor = tested.cast::<IAudioProcessor>().unwrap();
        let reference_processor = reference.cast::<IAudioProcessor>().unwrap();
        for c in [&tested, &reference] {
            let ctrl = c.cast::<IEditController>().unwrap();
            assert_eq!(ctrl.setParamNormalized(ID_FILTER1_CUTOFF, 0.25), kResultOk);
        }
        prepare(&tested, &tested_processor, 256);
        prepare(&reference, &reference_processor, 256);
        let before = save_state_bytes(&tested);

        let invalid_patch = r#"{"version":1,"set":{"osc1.table":"No Such Table"}}"#;
        let invalid = serde_json::to_vec(&serde_json::json!({
            "version": 1,
            "patch": invalid_patch,
            "params": [0.25],
        }))
        .unwrap();
        assert_eq!(restore_state_bytes(&tested, &invalid), kResultFalse);
        assert_eq!(
            save_state_bytes(&tested),
            before,
            "rejected patch mutated controller/session state"
        );

        let tested_events = ComWrapper::new(Events(vec![note_on(1, 60, 0.8)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let reference_events = ComWrapper::new(Events(vec![note_on(1, 60, 0.8)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let tested_audio = process(&tested_processor, tested_events.as_ptr(), 256);
        let reference_audio = process(&reference_processor, reference_events.as_ptr(), 256);
        assert_eq!(
            stereo_bits(&tested_audio),
            stereo_bits(&reference_audio),
            "rejected patch changed the active render generation"
        );
        drop(tested_events);
        drop(reference_events);
        terminate_instance(&tested);
        terminate_instance(&reference);
    }
}

#[test]
fn omitted_default_tables_and_both_oscillators_restore_bit_exactly() {
    let mut omitted: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
    let set = omitted.get_mut("set").unwrap().as_object_mut().unwrap();
    set.remove("osc1.table");
    set.remove("osc2.table");
    set.insert("osc1.level".into(), serde_json::json!(0.8));
    set.insert("osc2.level".into(), serde_json::json!(0.5));
    set.insert("osc1.pos".into(), serde_json::json!(0.25));
    set.insert("osc2.pos".into(), serde_json::json!(0.75));

    let mut explicit = omitted.clone();
    let set = explicit.get_mut("set").unwrap().as_object_mut().unwrap();
    set.insert("osc1.table".into(), serde_json::json!("Basic"));
    set.insert("osc2.table".into(), serde_json::json!("Basic"));

    let omitted_instance = instance();
    let explicit_instance = instance();
    let omitted_processor = omitted_instance.cast::<IAudioProcessor>().unwrap();
    let explicit_processor = explicit_instance.cast::<IAudioProcessor>().unwrap();
    restore_patch_on_instance(&omitted_instance, &omitted.to_string());
    restore_patch_on_instance(&explicit_instance, &explicit.to_string());
    prepare(&omitted_instance, &omitted_processor, 256);
    prepare(&explicit_instance, &explicit_processor, 256);
    let omitted_events = ComWrapper::new(Events(vec![note_on(1, 64, 0.7)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let explicit_events = ComWrapper::new(Events(vec![note_on(1, 64, 0.7)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let omitted_audio = process(&omitted_processor, omitted_events.as_ptr(), 256);
    let explicit_audio = process(&explicit_processor, explicit_events.as_ptr(), 256);
    assert_eq!(
        stereo_bits(&omitted_audio),
        stereo_bits(&explicit_audio),
        "implicit Basic oscillator defaults differed from explicit Basic"
    );
    assert!(
        omitted_audio
            .0
            .iter()
            .chain(&omitted_audio.1)
            .any(|x| x.abs() > 0.001),
        "both-oscillator patch rendered silence"
    );
    drop(omitted_events);
    drop(explicit_events);
    terminate_instance(&omitted_instance);
    terminate_instance(&explicit_instance);
}

#[test]
fn factory_expanded_references_cover_both_oscillators_and_resolve() {
    use std::collections::BTreeSet;
    let mut osc1 = BTreeSet::new();
    let mut osc2 = BTreeSet::new();
    let mut implicit_basic = 0;
    for preset in presets::ALL {
        let patch: serde_json::Value = serde_json::from_str(&preset.patch_json()).unwrap();
        let set = patch.get("set").and_then(|v| v.as_object()).unwrap();
        for (key, names) in [("osc1.table", &mut osc1), ("osc2.table", &mut osc2)] {
            if let Some(name) = set.get(key).and_then(|v| v.as_str()) {
                assert!(
                    rizz_dsp::forge::recipes::find(name).is_some(),
                    "{} references unknown table {name}",
                    preset.name
                );
                names.insert(name.to_owned());
            } else {
                implicit_basic += 1;
            }
        }
    }
    assert_eq!(presets::ALL.len(), 128);
    assert!(!osc1.is_empty());
    assert!(
        !osc2.is_empty(),
        "factory expansion never exercises osc2.table"
    );
    assert!(
        implicit_basic > 0,
        "factory expansion never exercises omitted implicit Basic"
    );
}

fn adapter_on(sample: u32, pitch: u8, note_id: i32, velocity: f32) -> AdapterEvent {
    AdapterEvent::NoteOn {
        sample,
        channel: 0,
        pitch,
        note_id,
        velocity,
    }
}

fn adapter_on_channel(
    sample: u32,
    channel: u8,
    pitch: u8,
    note_id: i32,
    velocity: f32,
) -> AdapterEvent {
    AdapterEvent::NoteOn {
        sample,
        channel,
        pitch,
        note_id,
        velocity,
    }
}

fn adapter_off(sample: u32, pitch: u8, note_id: i32) -> AdapterEvent {
    AdapterEvent::NoteOff {
        sample,
        channel: 0,
        pitch,
        note_id,
    }
}

fn adapter_off_channel(sample: u32, channel: u8, pitch: u8, note_id: i32) -> AdapterEvent {
    AdapterEvent::NoteOff {
        sample,
        channel,
        pitch,
        note_id,
    }
}

fn lane_trace(events: Vec<AdapterEvent>) -> (Vec<LiveEvent>, RenderState) {
    let mut render = RenderState::new();
    render.adapter_events = events;
    render.merge_and_convert(512);
    (render.live_events.clone(), render)
}

#[test]
fn golden_lane_trace_vst_user_range_ids_overlap_exactly() {
    let (trace, _) = lane_trace(vec![
        adapter_on(1, 60, -1000, 0.5),
        adapter_on(2, 60, -1001, 0.7),
        adapter_off(3, 60, -1000),
        adapter_off(4, 60, -1001),
    ]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.5,
                },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.7,
                },
            },
            LiveEvent {
                sample: 3,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOff { lane: 1 },
            },
        ],
        "VST3 plug-in user-range note IDs must pair exact overlapping same-key lanes"
    );
}

#[test]
fn golden_lane_trace_overlaps_positive_ids_without_unknown_fallback() {
    let (trace, _) = lane_trace(vec![
        adapter_on(1, 60, 10, 0.5),
        adapter_on(2, 60, 11, 0.7),
        adapter_off(3, 60, 99),
        adapter_off(4, 60, 10),
        adapter_on(5, 60, -1, 0.9),
        adapter_off(6, 60, -1),
        adapter_off(7, 60, 11),
    ]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.5,
                },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.7,
                },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 5,
                gate: LiveGate::NoteOff { lane: 1 },
            },
            LiveEvent {
                sample: 5,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.9,
                },
            },
            LiveEvent {
                sample: 6,
                gate: LiveGate::NoteOff { lane: 1 },
            },
        ],
        "positive unknown note IDs must be ignored; the -1 sentinel uses the current same-key lane"
    );
}

#[test]
fn golden_lane_trace_non_user_negative_ids_keep_same_key_fallback() {
    let (trace, _) = lane_trace(vec![
        adapter_on(1, 62, 10, 0.5),
        adapter_on(2, 62, 11, 0.7),
        adapter_off(3, 62, -999),
    ]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 62,
                    velocity: 0.5,
                },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 62,
                    velocity: 0.7,
                },
            },
            LiveEvent {
                sample: 3,
                gate: LiveGate::NoteOff { lane: 1 },
            },
        ],
        "negative IDs outside the VST3 user range retain historical same-key fallback"
    );
}

#[test]
fn golden_lane_trace_wildcard_note_id_uses_current_same_key_lane() {
    let (trace, _) = lane_trace(vec![adapter_on(1, 61, -1, 0.6), adapter_off(2, 61, -1)]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 61,
                    velocity: 0.6,
                },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ]
    );
}

#[test]
fn golden_lane_trace_choke_retires_oldest_lane_once() {
    let mut events = Vec::new();
    for lane in 0..32u8 {
        events.push(adapter_on(0, 32 + lane, i32::from(lane) + 1, 0.5));
    }
    events.push(adapter_on(1, 64, 100, 0.9));
    let (trace, render) = lane_trace(events);
    assert_eq!(trace.len(), 34);
    let retirements = trace
        .iter()
        .filter(|event| matches!(event.gate, LiveGate::NoteOff { .. }))
        .count();
    assert_eq!(retirements, 1, "choke must emit exactly one retirement");
    assert_eq!(
        trace[32..],
        [
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 64,
                    velocity: 0.9,
                },
            },
        ]
    );
    assert_eq!(render.lanes.lane_key[0], 64);
}

#[test]
fn golden_lane_trace_released_note_id_reuse_preserves_pedal_tail() {
    for (old, new) in [(3, 4), (-1, -1), (3, 3)] {
        let (trace, _) = lane_trace(vec![
            AdapterEvent::Sustain {
                sample: 1,
                on: true,
            },
            adapter_on(2, 60, old, 0.6),
            adapter_off(3, 60, old),
            adapter_on(4, 60, new, 0.8),
            AdapterEvent::Sustain {
                sample: 20,
                on: false,
            },
            adapter_off(24, 60, new),
        ]);
        assert_eq!(
            trace,
            vec![
                LiveEvent {
                    sample: 2,
                    gate: LiveGate::NoteOn {
                        lane: 0,
                        key: 60,
                        velocity: 0.6,
                    },
                },
                LiveEvent {
                    sample: 4,
                    gate: LiveGate::NoteOn {
                        lane: 1,
                        key: 60,
                        velocity: 0.8,
                    },
                },
                LiveEvent {
                    sample: 20,
                    gate: LiveGate::NoteOff { lane: 0 },
                },
                LiveEvent {
                    sample: 24,
                    gate: LiveGate::NoteOff { lane: 1 },
                },
            ],
            "released explicit ID reuse must not steal the pedal tail for IDs {old}/{new}"
        );
    }
}

#[test]
fn golden_lane_trace_released_id_reuse_keeps_channel_overlap_and_held_id_distinct() {
    let (trace, _) = lane_trace(vec![
        AdapterEvent::Sustain {
            sample: 1,
            on: true,
        },
        adapter_on_channel(2, 0, 60, 3, 0.6),
        adapter_off_channel(3, 0, 60, 3),
        adapter_on_channel(4, 0, 60, 3, 0.8),
        adapter_on_channel(6, 1, 60, 4, 0.7),
        AdapterEvent::Sustain {
            sample: 20,
            on: false,
        },
        adapter_off_channel(24, 0, 60, 3),
        adapter_off_channel(26, 1, 60, 4),
        adapter_off_channel(29, 0, 60, 4),
    ]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.6,
                },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.8,
                },
            },
            LiveEvent {
                sample: 6,
                gate: LiveGate::NoteOn {
                    lane: 2,
                    key: 60,
                    velocity: 0.7,
                },
            },
            LiveEvent {
                sample: 20,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 24,
                gate: LiveGate::NoteOff { lane: 1 },
            },
            LiveEvent {
                sample: 26,
                gate: LiveGate::NoteOff { lane: 2 },
            },
        ],
        "channel overlap must remain independent and a mismatched-channel note-off must be ignored"
    );

    let (held, _) = lane_trace(vec![
        adapter_on(1, 60, 7, 0.6),
        adapter_on(2, 60, 7, 0.8),
        adapter_off(3, 60, 7),
    ]);
    assert_eq!(
        held,
        vec![
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.6,
                },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.8,
                },
            },
            LiveEvent {
                sample: 3,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ],
        "retriggering a still-held explicit ID must keep the pre-existing same-lane behavior"
    );
}

#[test]
fn golden_lane_trace_sustain_release_is_deferred_and_retrigger_uses_new_lane() {
    let (trace, _) = lane_trace(vec![
        AdapterEvent::Sustain {
            sample: 1,
            on: true,
        },
        adapter_on(2, 60, 1, 0.6),
        adapter_off(3, 60, 1),
        adapter_on(4, 60, 2, 0.8),
        AdapterEvent::Sustain {
            sample: 5,
            on: false,
        },
        adapter_off(6, 60, 2),
    ]);
    assert_eq!(
        trace,
        vec![
            LiveEvent {
                sample: 2,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.6,
                },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.8,
                },
            },
            LiveEvent {
                sample: 5,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 6,
                gate: LiveGate::NoteOff { lane: 1 },
            },
        ]
    );
}

#[test]
fn golden_same_offset_control_events_precede_host_events() {
    let mut render = RenderState::new();
    render.automation.initial[SUSTAIN] = 1.0;
    render.adapter_events = vec![adapter_on(2, 60, 1, 0.6), adapter_off(3, 60, 1)];
    render.merge_and_convert(512);
    assert_eq!(
        render.live_events,
        vec![LiveEvent {
            sample: 2,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 0.6,
            },
        }]
    );

    render.adapter_events.clear();
    render.adapter_events.push(adapter_on(4, 60, 2, 0.8));
    render.automation = AutomationBlock::new();
    render.automation.initial[SUSTAIN] = 1.0;
    render.automation.push(SUSTAIN, 4, 0.0, 512);
    render.merge_and_convert(512);
    assert_eq!(
        render.live_events,
        vec![
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.8,
                },
            },
        ],
        "same-offset sustain release retires the lane before the host note-on allocates"
    );
}

#[test]
fn golden_same_offset_parameter_points_use_queue_order_and_piecewise_linear_segments() {
    let mut automation = AutomationBlock::new();
    automation.initial[0] = 0.2;
    automation.push(0, 10, 0.8, 512);
    automation.push(0, 10, 0.4, 512);
    automation.push(0, 20, 1.0, 512);

    assert!((automation.value_at(0, 9) - (0.2 + 0.6 * 10. / 11.)).abs() < 1e-12);
    assert_eq!(automation.value_at(0, 10), 0.4);
    assert!((automation.value_at(0, 15) - 0.7).abs() < 1e-12);
    assert_eq!(automation.value_at(0, 20), 1.0);
    assert_eq!(automation.value_at(0, 21), 1.0);
}

#[test]
fn transport_flags_are_block_scoped_and_apply_only_when_valid() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 64);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();

        let mut first_context = continuous_transport_context(0, 0., 120.);
        first_context.state = states_and_flags_to_ffi(ProcessContext_::StatesAndFlags_::kPlaying);
        let first = process_with_context(&p, on.as_ptr(), 64, &mut first_context);

        let music64 = 64. * 120. / (60. * 48000.);
        let mut second_context = continuous_transport_context(64, music64, 140.);
        second_context.state = states_and_flags_to_ffi(
            ProcessContext_::StatesAndFlags_::kPlaying
                | ProcessContext_::StatesAndFlags_::kTempoValid,
        );
        let second = process_with_context(&p, null_mut(), 64, &mut second_context);

        let music128 = music64 + 64. * 140. / (60. * 48000.);
        let mut third_context = continuous_transport_context(128, music128, 140.);
        let third = process_with_context(&p, null_mut(), 64, &mut third_context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let plugin = (
            [first.0, second.0, third.0].concat(),
            [first.1, second.1, third.1].concat(),
        );

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&factory_patch()).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        let events = [LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        }];
        let mut direct_left = Vec::new();
        let mut direct_right = Vec::new();
        for (start, transport) in [
            (0, None),
            (64, Some((140., None))),
            (128, Some((140., Some(music128)))),
        ] {
            if let Some((tempo, music)) = transport {
                if let Some(music) = music {
                    node.set_live_transport(tempo, start, music);
                } else {
                    node.set_live_tempo(tempo);
                }
            }
            let positions: Vec<_> = (start..start + 64).collect();
            let mut left = vec![0.; 64];
            let mut right = vec![0.; 64];
            let events: &[LiveEvent] = if start == 0 { &events } else { &[] };
            node.render_live(&positions, events, &mut left, &mut right, &mut ());
            direct_left.extend(left);
            direct_right.extend(right);
        }
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&(direct_left, direct_right)),
            "VST3 transport flags are block-scoped; absent music/tempo validity must not be inferred"
        );
    }
}

fn clock_probe_patch() -> String {
    let mut json: serde_json::Value = serde_json::from_str(&factory_patch()).unwrap();
    let set = json["set"].as_object_mut().unwrap();
    set.insert("lfo1.global".into(), serde_json::json!(false));
    set.insert("lfo1.origin".into(), serde_json::json!("note"));
    set.insert("lfo1.shape".into(), serde_json::json!("square"));
    set.insert("lfo1.sync".into(), serde_json::json!("1/4"));
    serde_json::to_string(&json).unwrap()
}

#[derive(Clone, Copy)]
struct ClockStep {
    sample: i64,
    music: Option<f64>,
    playing: bool,
}

fn clock_music(sample: i64, tempo: f64) -> f64 {
    sample as f64 * tempo / (60. * 48000.)
}

fn clock_step(sample: i64, music: Option<f64>, playing: bool) -> ClockStep {
    ClockStep {
        sample,
        music,
        playing,
    }
}

fn assert_historical_clock_fingerprint(actual: &str, expected_linux: &str, label: &str) {
    // The historical hash is a Linux floating-point pin. Other platform math
    // runtimes may differ in final mantissa bits even when adapter/direct
    // transport ordering and onset are exactly correct.
    #[cfg(all(unix, not(target_os = "macos")))]
    assert_eq!(actual, expected_linux, "{label}");
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = (actual, expected_linux, label);
}

#[cfg(all(unix, not(target_os = "macos")))]
const CLOCK_GRID_REFERENCE: &str = include_str!("../fixtures/clock-grid/passing-linux.json");

fn stereo_words_hex(words: &[u32]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(words.len() * 8);
    for word in words {
        write!(&mut out, "{word:08x}").unwrap();
    }
    out
}

#[cfg(all(unix, not(target_os = "macos")))]
fn hex_stereo_words(hex: &str) -> Vec<u32> {
    assert_eq!(hex.len() % 8, 0, "packed stereo words must be whole u32s");
    (0..hex.len() / 8)
        .map(|index| {
            u32::from_str_radix(&hex[index * 8..index * 8 + 8], 16)
                .expect("reference stereo word must be lowercase hex")
        })
        .collect()
}

fn clock_table_identities() -> serde_json::Value {
    let raw = clock_probe_patch();
    let references = table_references(&raw).unwrap();
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&raw).unwrap();
    let tables: Vec<_> = references
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let recipe = recipes::find(name).expect("clock probe table must be canonical");
            serde_json::json!({
                "lane": format!("osc{}", index + 1),
                "name": recipe.name,
                "family": format!("{:?}", recipe.family),
                "revision": recipe.revision,
                "catalog_version": recipe.identity().catalog_version,
                "source_frames_blake3": patch.tables[index].fingerprint().to_hex().to_string(),
            })
        })
        .collect();
    serde_json::json!({
        "patch_sha256": format!("{:x}", Sha256::digest(raw.as_bytes())),
        "tables": tables,
    })
}

fn clock_grid_sequence_entry(
    sample_rate: u32,
    historical_hash: &str,
    stereo: &(Vec<f32>, Vec<f32>),
) -> serde_json::Value {
    let bits = stereo_bits(stereo);
    let actual_hash = stereo_fingerprint(&stereo.0, &stereo.1);
    assert_historical_clock_fingerprint(
        &actual_hash,
        historical_hash,
        "passing reference export no longer matches the historical Linux pin",
    );
    serde_json::json!({
        "sample_rate": sample_rate,
        "frames": stereo.0.len(),
        "historical_hash_fnv1a64": historical_hash,
        "actual_hash_fnv1a64": actual_hash,
        "first_nonzero_stereo_sample": first_nonzero_stereo_sample(stereo),
        "left_u32_hex": stereo_words_hex(&bits.0),
        "right_u32_hex": stereo_words_hex(&bits.1),
    })
}

fn continuous_clock_steps() -> [ClockStep; 5] {
    [
        clock_step(0, Some(0.), true),
        clock_step(64, None, true),
        clock_step(128, None, true),
        clock_step(192, None, true),
        clock_step(256, Some(clock_music(256, 120.)), true),
    ]
}

fn restart_clock_steps() -> [ClockStep; 6] {
    [
        clock_step(0, Some(0.), true),
        clock_step(64, Some(clock_music(64, 120.)), true),
        clock_step(128, None, false),
        clock_step(192, None, false),
        clock_step(256, Some(clock_music(128, 120.)), true),
        clock_step(320, Some(clock_music(192, 120.)), true),
    ]
}

fn seek_clock_steps() -> [ClockStep; 4] {
    let seek_music = 2.0;
    [
        clock_step(0, Some(0.), true),
        clock_step(64, Some(clock_music(64, 120.)), true),
        clock_step(1024, Some(seek_music), true),
        clock_step(1088, Some(seek_music + clock_music(64, 120.)), true),
    ]
}

fn clock_grid_reference_document() -> serde_json::Value {
    let frames = 64;
    let continuous = render_clock_steps(&continuous_clock_steps(), frames);
    let restart = render_clock_steps(&restart_clock_steps(), frames);
    let seek = render_clock_steps(&seek_clock_steps(), frames);
    let rate = 44100.;
    let anchor95_music = 95. * 120. / (60. * rate);
    let origin = render_square_clock_probe(0, 0., 512, 367, rate);
    let anchor95 = render_square_clock_probe(95, anchor95_music, 417, 272, rate);
    serde_json::json!({
        "format": 1,
        "purpose": "passing-machine reference for isolating the Linux historical PPQ output discrepancy; compare exact f32 bit words before using hashes",
        "word_format": "packed lowercase hexadecimal f32 bit words in render order; each eight hex digits are one u32 sample word",
        "patch": clock_table_identities(),
        "sequences": {
            "continuous_missing_recovered_ppq_48000": clock_grid_sequence_entry(48000, "c0bb2db72299d9c5", &continuous),
            "stopped_restart_48000": clock_grid_sequence_entry(48000, "ee10f4a5719eaba5", &restart),
            "seek_48000": clock_grid_sequence_entry(48000, "d2d2dff9d4ea5b81", &seek),
            "origin_zero_44100": clock_grid_sequence_entry(44100, "0e24ef702b05d225", &origin),
            "sample95_44100": clock_grid_sequence_entry(44100, "4ca60d2daa9c6465", &anchor95),
        },
    })
}

#[test]
#[ignore = "diagnostic reference export runs only when FORGE_CLOCK_GRID_REFERENCE_OUT is set"]
fn write_passing_clock_grid_reference_when_requested() {
    let Some(path) = std::env::var_os("FORGE_CLOCK_GRID_REFERENCE_OUT") else {
        return;
    };
    let document = clock_grid_reference_document();
    std::fs::write(
        path,
        format!("{}\n", serde_json::to_string_pretty(&document).unwrap()),
    )
    .unwrap();
}

#[cfg(all(unix, not(target_os = "macos")))]
fn first_word_differences(
    expected: &[u32],
    actual: &[u32],
    channel: &str,
    limit: usize,
) -> (usize, Vec<String>) {
    let shared = expected.len().min(actual.len());
    let mut count = expected.len().abs_diff(actual.len());
    let mut lines = Vec::new();
    for index in 0..shared {
        if expected[index] == actual[index] {
            continue;
        }
        count += 1;
        if lines.len() < limit {
            lines.push(format!(
                "{channel}[{index}] expected_bits={:08x} expected={:.9e} actual_bits={:08x} actual={:.9e}",
                expected[index],
                f32::from_bits(expected[index]),
                actual[index],
                f32::from_bits(actual[index])
            ));
        }
    }
    if expected.len() != actual.len() {
        lines.push(format!(
            "{channel} length expected={} actual={actual_len}",
            expected.len(),
            actual_len = actual.len()
        ));
    }
    (count, lines)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn clock_table_identity_report(reference: &serde_json::Value) -> String {
    let actual = clock_table_identities();
    let mut lines = vec![
        "table identities:".to_string(),
        format!(
            "patch_sha256 expected={} actual={}",
            reference["patch"]["patch_sha256"].as_str().unwrap_or("?"),
            actual["patch_sha256"].as_str().unwrap_or("?")
        ),
    ];
    for index in 0..2 {
        let expected = &reference["patch"]["tables"][index];
        let actual_entry = &actual["tables"][index];
        let same = expected == actual_entry;
        lines.push(format!(
            "{} lane={} expected name={} revision={} catalog={} source_frames_blake3={} actual name={} revision={} catalog={} source_frames_blake3={}",
            if same { "MATCH" } else { "DIFF" },
            expected["lane"].as_str().unwrap_or("?"),
            expected["name"].as_str().unwrap_or("?"),
            expected["revision"],
            expected["catalog_version"],
            expected["source_frames_blake3"].as_str().unwrap_or("?"),
            actual_entry["name"].as_str().unwrap_or("?"),
            actual_entry["revision"],
            actual_entry["catalog_version"],
            actual_entry["source_frames_blake3"].as_str().unwrap_or("?"),
        ));
    }
    lines.join("\n")
}

fn assert_clock_grid_passing_reference(
    sequence_name: &str,
    stereo: &(Vec<f32>, Vec<f32>),
    label: &str,
) {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let reference: serde_json::Value = serde_json::from_str(CLOCK_GRID_REFERENCE)
            .expect("passing clock-grid reference must be valid JSON");
        let sequence = &reference["sequences"][sequence_name];
        assert!(
            sequence.is_object(),
            "missing passing clock-grid sequence {sequence_name}"
        );
        let expected_left = hex_stereo_words(sequence["left_u32_hex"].as_str().unwrap());
        let expected_right = hex_stereo_words(sequence["right_u32_hex"].as_str().unwrap());
        let actual = stereo_bits(stereo);
        if actual.0 != expected_left || actual.1 != expected_right {
            let (left_count, left_lines) =
                first_word_differences(&expected_left, &actual.0, "L", 4);
            let (right_count, right_lines) =
                first_word_differences(&expected_right, &actual.1, "R", 4);
            let mut lines = vec![
                format!("{label}: output differs from the passing Linux reference"),
                format!(
                    "first differing stereo words: left_differences={left_count} right_differences={right_count}"
                ),
            ];
            lines.extend(left_lines);
            lines.extend(right_lines);
            lines.push(clock_table_identity_report(&reference));
            panic!("{}", lines.join("\n"));
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = (sequence_name, stereo, label);
}

fn render_clock_steps(steps: &[ClockStep], frames: i32) -> (Vec<f32>, Vec<f32>) {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        restore_patch_on_instance(&c, &clock_probe_patch());
        prepare(&c, &p, frames);
        let on = ComWrapper::new(Events(vec![note_on(17, 60, 0.8)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut plugin_left = Vec::new();
        let mut plugin_right = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let mut context: ProcessContext = zeroed();
            context.state = states_and_flags_to_ffi(ProcessContext_::StatesAndFlags_::kTempoValid);
            if step.playing {
                context.state |=
                    states_and_flags_to_ffi(ProcessContext_::StatesAndFlags_::kPlaying);
            }
            if step.music.is_some() {
                context.state |= states_and_flags_to_ffi(
                    ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
                );
            }
            context.sampleRate = 48000.;
            context.projectTimeSamples = step.sample;
            context.projectTimeMusic = step.music.unwrap_or(0.);
            context.tempo = 120.;
            let events = if index == 0 { on.as_ptr() } else { null_mut() };
            let (left, right) = process_with_context(&p, events, frames, &mut context);
            plugin_left.extend(left);
            plugin_right.extend(right);
        }
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let plugin = (plugin_left, plugin_right);

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&clock_probe_patch()).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        let note = [LiveEvent {
            sample: 17,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 0.8,
            },
        }];
        let mut direct_left = Vec::new();
        let mut direct_right = Vec::new();
        let mut render_frame = 0;
        for (index, step) in steps.iter().enumerate() {
            let base = if step.playing {
                step.sample
            } else {
                render_frame
            };
            if step.playing {
                if let Some(music) = step.music {
                    node.set_live_transport(120., base, music);
                } else {
                    node.set_live_tempo(120.);
                }
            } else {
                node.set_live_tempo(120.);
            }
            let positions: Vec<_> = (base..base + i64::from(frames)).collect();
            let mut left = vec![0.; frames as usize];
            let mut right = vec![0.; frames as usize];
            let events: &[LiveEvent] = if index == 0 { &note } else { &[] };
            node.render_live(&positions, events, &mut left, &mut right, &mut ());
            direct_left.extend(left);
            direct_right.extend(right);
            render_frame = base + i64::from(frames);
        }
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&(direct_left, direct_right)),
            "VST3 clock validity sequence must map exactly onto shared live transport semantics"
        );
        plugin
    }
}

fn first_nonzero_stereo_sample(stereo: &(Vec<f32>, Vec<f32>)) -> Option<usize> {
    stereo
        .0
        .iter()
        .zip(&stereo.1)
        .position(|(left, right)| *left != 0. || *right != 0.)
}

fn render_square_clock_probe(
    start: i64,
    music: f64,
    frames: i32,
    note_offset: i32,
    sample_rate: f64,
) -> (Vec<f32>, Vec<f32>) {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        restore_patch_on_instance(&c, &clock_probe_patch());
        prepare_custom(&c, &p, frames, sample_rate, ProcessModes_::kRealtime);
        let on = ComWrapper::new(Events(vec![note_on(note_offset, 60, 0.8)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut context: ProcessContext = zeroed();
        context.state = states_and_flags_to_ffi(
            ProcessContext_::StatesAndFlags_::kPlaying
                | ProcessContext_::StatesAndFlags_::kTempoValid
                | ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid,
        );
        context.sampleRate = sample_rate;
        context.projectTimeSamples = start;
        context.projectTimeMusic = music;
        context.tempo = 120.;
        let output = process_with_context(&p, on.as_ptr(), frames, &mut context);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        output
    }
}

fn direct_square_clock_probe(
    start: i64,
    music: f64,
    frames: usize,
    note_offset: i32,
    sample_rate: u32,
) -> (Vec<f32>, Vec<f32>) {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&clock_probe_patch()).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), sample_rate).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    node.set_live_transport(120., start, music);
    let positions: Vec<i64> = (0..frames).map(|index| start + index as i64).collect();
    let note = [LiveEvent {
        sample: note_offset as u32,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 0.8,
        },
    }];
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    node.render_live(&positions, &note, &mut left, &mut right, &mut ());
    (left, right)
}

fn direct_square_cutoff_onset(anchor_sample: i64, anchor_music: f64, sample_rate: u32) -> i64 {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&clock_probe_patch()).unwrap();
    let base_cutoff = patch.filters[0].cutoff_hz;
    let map = ConstantTempoMap::new(TempoBpm::new(120.).unwrap(), sample_rate).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    node.set_live_transport(120., anchor_sample, anchor_music);
    let note = [LiveEvent {
        sample: 0,
        gate: LiveGate::NoteOn {
            lane: 0,
            key: 60,
            velocity: 0.8,
        },
    }];
    for offset in 0..200 {
        let at = 367 + offset;
        let mut left = [0.];
        let mut right = [0.];
        let events: &[LiveEvent] = if offset == 0 { &note } else { &[] };
        node.render_live(&[at], events, &mut left, &mut right, &mut ());
        if (node.cutoff_hz(0) - base_cutoff).abs() > 0.01 {
            return at;
        }
    }
    panic!("square note-synced cutoff never opened")
}

#[test]
fn equivalent_44100_transport_grids_preserve_historical_cutoff_onset() {
    let rate = 44100.;
    let origin = render_square_clock_probe(0, 0., 512, 367, rate);
    let anchor95_music = 95. * 120. / (60. * rate);
    let anchor95 = render_square_clock_probe(95, anchor95_music, 417, 272, rate);
    assert_eq!(
        stereo_bits(&origin),
        stereo_bits(&direct_square_clock_probe(0, 0., 512, 367, 44100)),
        "VST3 origin-zero output diverged from the shared Forge runtime"
    );
    assert_eq!(
        stereo_bits(&anchor95),
        stereo_bits(&direct_square_clock_probe(
            95,
            anchor95_music,
            417,
            272,
            44100
        )),
        "VST3 sample-95 PPQ output diverged from the shared Forge runtime"
    );
    let origin_overlap = (origin.0[95..].to_vec(), origin.1[95..].to_vec());
    assert_eq!(
        stereo_bits(&origin_overlap),
        stereo_bits(&anchor95),
        "origin-zero and equivalent sample-95 PPQ grids must be bit-identical"
    );
    assert_eq!(direct_square_cutoff_onset(0, 0., 44100), 368);
    assert_eq!(direct_square_cutoff_onset(95, anchor95_music, 44100), 368);
    assert_eq!(first_nonzero_stereo_sample(&origin), Some(367));
    assert_eq!(first_nonzero_stereo_sample(&anchor95), Some(272));
    assert_clock_grid_passing_reference("origin_zero_44100", &origin, "origin-zero PPQ grid");
    assert_historical_clock_fingerprint(
        &stereo_fingerprint(&origin.0, &origin.1),
        "0e24ef702b05d225",
        "historical origin-zero output hash changed",
    );
    assert_clock_grid_passing_reference("sample95_44100", &anchor95, "sample-95 PPQ grid");
    assert_historical_clock_fingerprint(
        &stereo_fingerprint(&anchor95.0, &anchor95.1),
        "4ca60d2daa9c6465",
        "historical sample-95 PPQ output hash changed",
    );
}

#[test]
fn missing_and_recovered_ppq_preserve_clock_and_pin_output_history() {
    let frames = 64;
    let continuous_steps = continuous_clock_steps();
    let continuous = render_clock_steps(&continuous_steps, frames);
    let all_valid_steps = continuous_steps
        .map(|step| clock_step(step.sample, Some(clock_music(step.sample, 120.)), true));
    let all_valid = render_clock_steps(&all_valid_steps, frames);
    assert_eq!(
        stereo_bits(&continuous),
        stereo_bits(&all_valid),
        "several missing-PPQ playing blocks must not perturb the recovered clock"
    );
    assert_eq!(first_nonzero_stereo_sample(&continuous), Some(17));
    assert_clock_grid_passing_reference(
        "continuous_missing_recovered_ppq_48000",
        &continuous,
        "continuous missing/recovered PPQ",
    );
    assert_historical_clock_fingerprint(
        &stereo_fingerprint(&continuous.0, &continuous.1),
        "c0bb2db72299d9c5",
        "historical continuous missing/recovered-PPQ output hash changed",
    );
}

#[test]
fn stopped_restart_and_seek_clock_sequences_pin_output_history() {
    let frames = 64;
    let restart_steps = restart_clock_steps();
    let restart = render_clock_steps(&restart_steps, frames);
    assert_eq!(first_nonzero_stereo_sample(&restart), Some(17));
    assert_clock_grid_passing_reference("stopped_restart_48000", &restart, "stopped/restart");
    assert_historical_clock_fingerprint(
        &stereo_fingerprint(&restart.0, &restart.1),
        "ee10f4a5719eaba5",
        "historical stopped/restart output hash changed",
    );

    let seek_steps = seek_clock_steps();
    let seek = render_clock_steps(&seek_steps, frames);
    assert_eq!(first_nonzero_stereo_sample(&seek), Some(17));
    assert_clock_grid_passing_reference("seek_48000", &seek, "seek");
    assert_historical_clock_fingerprint(
        &stereo_fingerprint(&seek.0, &seek.1),
        "d2d2dff9d4ea5b81",
        "historical seek output hash changed",
    );
}

fn direct_live_blocks(blocks: &[(i64, &[LiveEvent])], frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&factory_patch()).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let mut direct_left = Vec::new();
    let mut direct_right = Vec::new();
    for &(base, events) in blocks {
        let positions: Vec<_> = (base..base + frames as i64).collect();
        let mut left = vec![0.; frames];
        let mut right = vec![0.; frames];
        node.render_live(&positions, events, &mut left, &mut right, &mut ());
        direct_left.extend(left);
        direct_right.extend(right);
    }
    (direct_left, direct_right)
}

fn render_action_comparison(action_id: u32, action_gate: LiveGate) -> bool {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let notes = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let action = changes(action_id, &[(32, 0.)]);
        let plugin = process_with(&p, notes.as_ptr(), action.as_ptr(), 256);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let events = [
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 1.,
                },
            },
            LiveEvent {
                sample: 32,
                gate: action_gate,
            },
        ];
        let direct = direct_live_blocks(&[(0, &events)], 256);
        stereo_bits(&plugin) == stereo_bits(&direct)
    }
}

#[test]
fn panic_and_all_notes_off_match_shared_runtime_bit_exactly() {
    for (name, action_id, action_gate) in [
        (
            "all-notes-off normal release",
            ID_ALL_NOTES_OFF,
            LiveGate::NoteOff { lane: 0 },
        ),
        ("all-sound-off panic", ID_PANIC, LiveGate::Panic),
    ] {
        assert!(
            render_action_comparison(action_id, action_gate),
            "{name} diverged from shared lane-gate rendering"
        );
    }
}

fn render_sustain_retrigger_comparison() -> bool {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 256);
        let notes = ComWrapper::new(Events(vec![
            note_on_id(1, 60, 1, 1.),
            note_off_id(64, 60, 1),
            note_on_id(96, 60, 2, 0.8),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let sustain_on = changes(ID_SUSTAIN, &[(0, 1.)]);
        let first = process_with(&p, notes.as_ptr(), sustain_on.as_ptr(), 256);
        let sustain_off = changes(ID_SUSTAIN, &[(32, 0.)]);
        let second = process_with(&p, null_mut(), sustain_off.as_ptr(), 256);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let plugin = ([first.0, second.0].concat(), [first.1, second.1].concat());

        let first_events = [
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 1.,
                },
            },
            LiveEvent {
                sample: 96,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.8,
                },
            },
        ];
        let second_events = [LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 0 },
        }];
        let direct = direct_live_blocks(&[(0, &first_events), (256, &second_events)], 256);
        stereo_bits(&plugin) == stereo_bits(&direct)
    }
}

fn sustain_reused_note_id_channel_overlap_comparison() -> bool {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 64);
        let notes = ComWrapper::new(Events(vec![
            note_on_id_channel(1, 60, 3, 1., 0),
            note_off_id_channel(3, 60, 3, 0),
            note_on_id_channel(4, 60, 3, 0.8, 0),
            note_on_id_channel(6, 60, 4, 0.7, 1),
            note_off_id_channel(24, 60, 3, 0),
            note_off_id_channel(26, 60, 4, 1),
            note_off_id_channel(29, 60, 4, 0),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        static SUSTAIN_POINTS: [(i32, f64); 2] = [(0, 1.), (20, 0.)];
        let sustain = changes(ID_SUSTAIN, &SUSTAIN_POINTS);
        let plugin = process_with(&p, notes.as_ptr(), sustain.as_ptr(), 64);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let events = [
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 1.,
                },
            },
            LiveEvent {
                sample: 4,
                gate: LiveGate::NoteOn {
                    lane: 1,
                    key: 60,
                    velocity: 0.8,
                },
            },
            LiveEvent {
                sample: 6,
                gate: LiveGate::NoteOn {
                    lane: 2,
                    key: 60,
                    velocity: 0.7,
                },
            },
            LiveEvent {
                sample: 20,
                gate: LiveGate::NoteOff { lane: 0 },
            },
            LiveEvent {
                sample: 24,
                gate: LiveGate::NoteOff { lane: 1 },
            },
            LiveEvent {
                sample: 26,
                gate: LiveGate::NoteOff { lane: 2 },
            },
        ];
        let direct = direct_live_blocks(&[(0, &events)], 64);
        stereo_bits(&plugin) == stereo_bits(&direct)
    }
}

fn cross_channel_identical_pitch_host_events() -> Vec<Event> {
    let mut events = Vec::new();
    for lane in 0..31u8 {
        events.push(note_on_id_channel(
            i32::from(lane) + 1,
            i16::from(90 + lane),
            i32::from(lane) + 1,
            0.5,
            0,
        ));
    }
    events.extend([
        note_on_id_channel(32, 60, 70, 0.5, 0),
        note_on_id_channel(33, 60, 70, 0.7, 1),
        note_off_id_channel(35, 60, 70, 0),
        note_off_id_channel(36, 60, 70, 1),
        note_on_id_channel(38, 60, 71, 0.8, 0),
        note_off_id_channel(40, 60, -1, 0),
        note_off_id_channel(42, 60, -1, 1),
    ]);
    events
}

fn cross_channel_identical_pitch_live_events() -> Vec<LiveEvent> {
    let mut events = Vec::new();
    for lane in 0..31u8 {
        events.push(LiveEvent {
            sample: u32::from(lane) + 1,
            gate: LiveGate::NoteOn {
                lane,
                key: 90 + lane,
                velocity: 0.5,
            },
        });
    }
    events.extend([
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOn {
                lane: 31,
                key: 60,
                velocity: 0.5,
            },
        },
        LiveEvent {
            sample: 33,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 33,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 0.7,
            },
        },
        LiveEvent {
            sample: 38,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 38,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 60,
                velocity: 0.8,
            },
        },
        LiveEvent {
            sample: 50,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 50,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 50,
            gate: LiveGate::NoteOff { lane: 31 },
        },
    ]);
    events
}

fn cross_channel_identical_pitch_sustain_steal_comparison() -> bool {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        let notes = ComWrapper::new(Events(cross_channel_identical_pitch_host_events()))
            .to_com_ptr::<IEventList>()
            .unwrap();
        static SUSTAIN_POINTS: [(i32, f64); 2] = [(0, 1.), (50, 0.)];
        let sustain = changes(ID_SUSTAIN, &SUSTAIN_POINTS);
        let plugin = process_with(&p, notes.as_ptr(), sustain.as_ptr(), 128);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let events = cross_channel_identical_pitch_live_events();
        let direct = direct_live_blocks(&[(0, &events)], 128);
        stereo_bits(&plugin) == stereo_bits(&direct)
    }
}

#[test]
fn vst3_cross_channel_identical_pitch_sustain_steal_and_untagged_match_shared_runtime() {
    assert!(
        cross_channel_identical_pitch_sustain_steal_comparison(),
        "identical pitches/explicit IDs across channels must stay independent through sustain, steals and untagged releases"
    );
}

#[test]
fn vst3_reused_note_id_sustain_channel_overlap_matches_shared_runtime_bit_exactly() {
    assert!(
        sustain_reused_note_id_channel_overlap_comparison(),
        "reusing a released explicit VST3 note ID must preserve the sustained tail, channel overlap and held-note lifecycle"
    );
}

#[test]
fn sustain_retrigger_release_matches_shared_runtime_bit_exactly() {
    assert!(
        render_sustain_retrigger_comparison(),
        "sustain retrigger/release diverged from shared lane-gate rendering"
    );
}

type Stereo = (Vec<f32>, Vec<f32>);

struct GlideCase {
    output: Stereo,
    live: Vec<LiveEvent>,
    patch_json: String,
}

fn glide_overlap_live_events() -> Vec<LiveEvent> {
    vec![
        LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 128,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 64,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 384,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 384,
            gate: LiveGate::NoteOff { lane: 1 },
        },
    ]
}

fn glide_detached_live_events() -> Vec<LiveEvent> {
    vec![
        LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 64,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 128,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 64,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 384,
            gate: LiveGate::NoteOff { lane: 0 },
        },
    ]
}

static GLIDE_PEDAL_POINTS: &[(i32, f64)] = &[(0, 1.), (384, 0.)];

fn glide_host_events(detached: bool, pedal: bool) -> Vec<Event> {
    if detached {
        vec![
            note_on_id(1, 60, 1, 1.),
            note_off_id(64, 60, 1),
            note_on_id(128, 64, 2, 1.),
            note_off_id(384, 64, 2),
        ]
    } else if pedal {
        vec![
            note_on_id(1, 60, 1, 1.),
            note_off_id(64, 60, 1),
            note_on_id(128, 64, 2, 1.),
            note_off_id(256, 64, 2),
        ]
    } else {
        vec![
            note_on_id(1, 60, 1, 1.),
            note_on_id(128, 64, 2, 1.),
            note_off_id(384, 60, 1),
            note_off_id(384, 64, 2),
        ]
    }
}

fn render_mono_glide_case(
    glide: f64,
    trigger: &str,
    routing: &str,
    detached: bool,
    pedal: bool,
    macro7_depth: Option<f64>,
) -> GlideCase {
    const FRAMES: i32 = 2048;
    let rig = plugin_rig(FRAMES);
    assert_eq!(
        rig.plugin.host_select_factory_preset("Floor Pillow"),
        kResultOk
    );
    {
        let adapter = rig.plugin.editor_scalar_adapter();
        let mut scalar = adapter.lock().unwrap();
        for (key, value) in [
            ("mode", "mono"),
            ("routing", routing),
            ("glide.trigger", trigger),
        ] {
            assert_eq!(
                scalar.set_local_choice_wire(key, &serde_json::json!(value)),
                kResultOk
            );
        }
        assert_eq!(scalar.begin("filter2.mode"), kResultOk);
        assert_eq!(scalar.type_text("low"), kResultOk);
        assert_eq!(scalar.commit(), kResultOk);
        if let Some(depth) = macro7_depth {
            assert_eq!(scalar.set_matrix_route_present(4, true), kResultOk);
            assert_eq!(
                scalar.set_matrix_route_field(
                    4,
                    rizz_vm::forge::modulation::RouteField::Source,
                    &serde_json::json!("macro7"),
                ),
                kResultOk
            );
            assert_eq!(
                scalar.set_matrix_route_field(
                    4,
                    rizz_vm::forge::modulation::RouteField::Destination,
                    &serde_json::json!("glide.time"),
                ),
                kResultOk
            );
            assert_eq!(scalar.begin("macro7"), kResultOk);
            assert_eq!(scalar.type_text("1"), kResultOk);
            assert_eq!(scalar.commit(), kResultOk);
            assert_eq!(scalar.begin("matrix.4.depth"), kResultOk);
            assert_eq!(scalar.type_text(&depth.to_string()), kResultOk);
            assert_eq!(scalar.commit(), kResultOk);
        }
    }
    let edit = rig.plugin.to_com_ptr::<IEditController>().unwrap();
    assert_eq!(
        unsafe { edit.setParamNormalized(ID_GLIDE_TIME, glide) },
        kResultOk
    );
    let input = ComWrapper::new(Events(glide_host_events(detached, pedal)))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let sustain = pedal.then(|| changes(ID_SUSTAIN, GLIDE_PEDAL_POINTS));
    let automation = sustain
        .as_ref()
        .map_or(null_mut(), |events| events.as_ptr());
    let output = process_with(&rig.processor, input.as_ptr(), automation, FRAMES);
    let live = unsafe { &(*rig.plugin.exchange.generation_ptr()).render.live_events }.clone();
    let control = rig.plugin.control.lock().unwrap();
    let mut patch: serde_json::Value = serde_json::from_str(&control.patch_json).unwrap();
    patch["set"]["glide.time"] = serde_json::json!(glide);
    let patch_json = patch.to_string();
    drop(control);
    rig.shutdown();
    GlideCase {
        output,
        live,
        patch_json,
    }
}

fn direct_glide_render(case: &GlideCase, live: &[LiveEvent], frames: usize) -> Stereo {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&case.patch_json).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let positions: Vec<_> = (0..frames as i64).collect();
    let mut left = vec![0.; frames];
    let mut right = vec![0.; frames];
    node.render_live(&positions, live, &mut left, &mut right, &mut ());
    (left, right)
}

fn assert_glide_case_matches_shared_runtime(
    case: &GlideCase,
    expected_live: &[LiveEvent],
    label: &str,
) {
    assert_eq!(
        case.live, expected_live,
        "{label}: host note/pedal routing must convert to the expected lane gates"
    );
    let direct = direct_glide_render(case, expected_live, case.output.0.len());
    assert_eq!(
        stereo_bits(&case.output),
        stereo_bits(&direct),
        "{label}: adapter output diverged from the shared Forge runtime"
    );
    assert!(
        case.output
            .0
            .iter()
            .chain(&case.output.1)
            .any(|sample| sample.abs() > 0.001),
        "{label}: test input must render audible output"
    );
}

fn assert_mono_glide_matrix(routing: &str) -> GlideMatrix {
    let overlap_zero = render_mono_glide_case(0., "legato", routing, false, false, None);
    let overlap_slow = render_mono_glide_case(0.71, "legato", routing, false, false, None);
    let overlap_always_slow = render_mono_glide_case(0.71, "always", routing, false, false, None);
    let detached_zero = render_mono_glide_case(0., "legato", routing, true, false, None);
    let detached_slow = render_mono_glide_case(0.71, "legato", routing, true, false, None);
    let detached_always_slow = render_mono_glide_case(0.71, "always", routing, true, false, None);
    let pedal_slow = render_mono_glide_case(0.71, "legato", routing, false, true, None);

    let overlap_live = glide_overlap_live_events();
    let detached_live = glide_detached_live_events();
    assert_glide_case_matches_shared_runtime(&overlap_zero, &overlap_live, "overlap zero glide");
    assert_glide_case_matches_shared_runtime(&overlap_slow, &overlap_live, "overlap 1.42s glide");
    assert_glide_case_matches_shared_runtime(
        &overlap_always_slow,
        &overlap_live,
        "overlap always-trigger 1.42s glide",
    );
    assert_glide_case_matches_shared_runtime(&detached_zero, &detached_live, "detached zero glide");
    assert_glide_case_matches_shared_runtime(
        &detached_slow,
        &detached_live,
        "detached 1.42s glide",
    );
    assert_glide_case_matches_shared_runtime(
        &detached_always_slow,
        &detached_live,
        "detached always-trigger 1.42s glide",
    );
    assert_glide_case_matches_shared_runtime(
        &pedal_slow,
        &overlap_live,
        "pedal-bridged 1.42s glide",
    );

    assert_eq!(
        stereo_bits(&overlap_slow.output),
        stereo_bits(&overlap_always_slow.output),
        "overlapping gates make legato and always triggers equivalent"
    );
    assert_ne!(
        stereo_bits(&overlap_zero.output),
        stereo_bits(&overlap_slow.output),
        "literal 1.42s must change overlapping mono travel relative to zero"
    );
    assert_eq!(
        stereo_bits(&detached_zero.output),
        stereo_bits(&detached_slow.output),
        "legato trigger must suppress glide across detached gates"
    );
    assert_ne!(
        stereo_bits(&detached_slow.output),
        stereo_bits(&detached_always_slow.output),
        "always trigger must carry previous pitch across detached gates"
    );
    assert_eq!(
        stereo_bits(&overlap_slow.output),
        stereo_bits(&pedal_slow.output),
        "pedal-deferred releases must bridge the same overlap as held gates"
    );
    GlideMatrix {
        overlap_zero,
        overlap_slow,
    }
}

struct GlideMatrix {
    overlap_zero: GlideCase,
    overlap_slow: GlideCase,
}

#[test]
fn literal_zero_and_1_42_second_mono_glide_match_shared_runtime_across_gates_trigger_routing_and_m7()
 {
    const GLIDE_1_42_NORMALIZED: f64 = 0.71;
    assert_eq!(
        GLIDE_1_42_NORMALIZED * 2.,
        1.42,
        "the host-backed normalized glide value must denote exactly 1.42 seconds"
    );
    let serial = assert_mono_glide_matrix("serial");
    let parallel = assert_mono_glide_matrix("parallel");
    assert_ne!(
        stereo_bits(&serial.overlap_slow.output),
        stereo_bits(&parallel.overlap_slow.output),
        "serial and parallel filter routing must remain audible distinct patch structure"
    );

    let unmapped_zero = render_mono_glide_case(0., "legato", "serial", false, false, None);
    let macro_positive_zero =
        render_mono_glide_case(0., "legato", "serial", false, false, Some(1.));
    let macro_negative_slow = render_mono_glide_case(
        GLIDE_1_42_NORMALIZED,
        "legato",
        "serial",
        false,
        false,
        Some(-1.),
    );
    let overlap_live = glide_overlap_live_events();
    assert_glide_case_matches_shared_runtime(&unmapped_zero, &overlap_live, "unmapped zero glide");
    assert_glide_case_matches_shared_runtime(
        &macro_positive_zero,
        &overlap_live,
        "positive macro7 glide travel",
    );
    assert_glide_case_matches_shared_runtime(
        &macro_negative_slow,
        &overlap_live,
        "negative macro7 glide shadowing",
    );
    assert_ne!(
        stereo_bits(&unmapped_zero.output),
        stereo_bits(&macro_positive_zero.output),
        "positive macro7 modulation must open glide travel even when the host-backed literal is zero"
    );
    assert_eq!(
        stereo_bits(&unmapped_zero.output),
        stereo_bits(&macro_negative_slow.output),
        "macro7 at unity with depth -1 must shadow the 1.42s host-backed base back to zero"
    );
    assert_eq!(
        stereo_bits(&serial.overlap_zero.output),
        stereo_bits(&unmapped_zero.output),
        "the repeated unmapped serial baseline must remain deterministic"
    );
    assert_eq!(
        stereo_bits(&serial.overlap_slow.output),
        stereo_bits(
            &render_mono_glide_case(
                GLIDE_1_42_NORMALIZED,
                "legato",
                "serial",
                false,
                false,
                None,
            )
            .output
        ),
        "the repeated unmapped serial 1.42s baseline must remain deterministic"
    );
}

static MATCHED_PRESSURE_POINTS: &[(i32, f64)] = &[(4, 0.25), (80, 0.9), (180, 0.5)];
static MATCHED_SUSTAIN_POINTS: &[(i32, f64)] = &[(0, 1.), (32, 0.)];

fn matched_live_host_events() -> Vec<Event> {
    vec![
        note_on_id_channel(1, 60, 11, 1., 0),
        note_on_id_channel(3, 60, 12, 0.7, 0),
        note_off_id_channel(5, 60, 11, 0),
        note_on_id_channel(7, 60, 21, 0.8, 1),
        note_off_id_channel(9, 60, 21, 1),
        note_on_id_channel(12, 60, 11, 0.55, 0),
        note_off_id_channel(14, 60, 99, 0),
        note_off_id_channel(16, 60, 12, 0),
        note_on_id_channel(20, 60, 11, 0.65, 0),
        note_off_id_channel(24, 60, 11, 0),
        note_on_id_channel(34, 60, 13, 0.9, 0),
        note_off_id_channel(240, 60, 13, 0),
    ]
}

fn matched_forge_live_events() -> Vec<LiveEvent> {
    vec![
        LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        },
        LiveEvent {
            sample: 3,
            gate: LiveGate::NoteOn {
                lane: 1,
                key: 60,
                velocity: 0.7,
            },
        },
        LiveEvent {
            sample: 7,
            gate: LiveGate::NoteOn {
                lane: 2,
                key: 60,
                velocity: 0.8,
            },
        },
        LiveEvent {
            sample: 12,
            gate: LiveGate::NoteOn {
                lane: 3,
                key: 60,
                velocity: 0.55,
            },
        },
        LiveEvent {
            sample: 20,
            gate: LiveGate::NoteOff { lane: 3 },
        },
        LiveEvent {
            sample: 20,
            gate: LiveGate::NoteOn {
                lane: 3,
                key: 60,
                velocity: 0.65,
            },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 0 },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 1 },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 2 },
        },
        LiveEvent {
            sample: 32,
            gate: LiveGate::NoteOff { lane: 3 },
        },
        LiveEvent {
            sample: 34,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 0.9,
            },
        },
        LiveEvent {
            sample: 240,
            gate: LiveGate::NoteOff { lane: 0 },
        },
    ]
}

fn render_matched_live_schedule() -> (Stereo, Stereo) {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let events = ComWrapper::new(Events(matched_live_host_events()))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation = changes_many(&[
            (ID_PRESSURE, MATCHED_PRESSURE_POINTS),
            (ID_SUSTAIN, MATCHED_SUSTAIN_POINTS),
        ]);
        let plugin = process_with(&p, events.as_ptr(), automation.as_ptr(), 512);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let mut banks = RecipeBanks::default();
        let patch = banks.bind(&factory_patch()).unwrap();
        let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
        let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
        let positions: Vec<_> = (0..512).collect();
        let live_events = matched_forge_live_events();
        let mut automation_block = AutomationBlock::new();
        automation_block.initial = patch_parameters(&factory_patch());
        for &(offset, value) in MATCHED_PRESSURE_POINTS {
            automation_block.push(PRESSURE, offset, value, 512);
        }
        for &(offset, value) in MATCHED_SUSTAIN_POINTS {
            automation_block.push(SUSTAIN, offset, value, 512);
        }
        let mut hook = ControlHook::new(&automation_block);
        let mut left = vec![0.; 512];
        let mut right = vec![0.; 512];
        node.render_live(&positions, &live_events, &mut left, &mut right, &mut hook);
        (plugin, (left, right))
    }
}

fn stereo_window_fingerprint(stereo: &(Vec<f32>, Vec<f32>), start: usize, end: usize) -> String {
    stereo_fingerprint(&stereo.0[start..end], &stereo.1[start..end])
}

fn overflow_peer_evidence() -> (String, String, bool) {
    unsafe {
        let stressed = instance();
        let peer = instance();
        let stressed_processor = stressed.cast::<IAudioProcessor>().unwrap();
        let peer_processor = peer.cast::<IAudioProcessor>().unwrap();
        prepare(&stressed, &stressed_processor, 256);
        prepare(&peer, &peer_processor, 256);
        let note = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let stressed_start = process(&stressed_processor, note.as_ptr(), 256);
        let peer_start = process(&peer_processor, note.as_ptr(), 256);
        let oversize = ComWrapper::new(Events(
            (0..300)
                .map(|index| note_off_id(1 + index % 128, 64, 1_000 + index))
                .collect(),
        ))
        .to_com_ptr::<IEventList>()
        .unwrap();
        let stressed_overflow = process(&stressed_processor, oversize.as_ptr(), 256);
        let peer_during_overflow = process(&peer_processor, null_mut(), 256);
        for (component, processor) in [(&stressed, &stressed_processor), (&peer, &peer_processor)] {
            assert_eq!(processor.setProcessing(0), kResultOk);
            assert_eq!(component.setActive(0), kResultOk);
            assert_eq!(component.terminate(), kResultOk);
        }

        let mut stressed_left = stressed_start.0.clone();
        stressed_left.extend_from_slice(&stressed_overflow.0);
        let mut stressed_right = stressed_start.1.clone();
        stressed_right.extend_from_slice(&stressed_overflow.1);
        let mut peer_left = peer_start.0.clone();
        peer_left.extend_from_slice(&peer_during_overflow.0);
        let mut peer_right = peer_start.1.clone();
        peer_right.extend_from_slice(&peer_during_overflow.1);
        let peer_matches_shared = stereo_bits(&(peer_left.clone(), peer_right.clone()))
            == stereo_bits(&direct_forge(512));
        (
            stereo_fingerprint(&stressed_left, &stressed_right),
            stereo_fingerprint(&peer_left, &peer_right),
            peer_matches_shared,
        )
    }
}

#[test]
fn matched_live_schedule_ids_pressure_sustain_and_peer_fingerprints() {
    let (plugin, direct) = render_matched_live_schedule();
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&direct),
        "explicit host note IDs, channel overlap, pressure and sustain must map to the documented forge_live lanes bit-exactly"
    );
    assert!(
        plugin
            .0
            .iter()
            .chain(&plugin.1)
            .any(|sample| sample.abs() > 0.001),
        "matched live schedule must render audible output"
    );
    let plugin_fingerprint = stereo_fingerprint(&plugin.0, &plugin.1);
    let direct_fingerprint = stereo_fingerprint(&direct.0, &direct.1);
    assert_eq!(plugin_fingerprint, direct_fingerprint);
    let final_release_early = stereo_window_fingerprint(&plugin, 240, 320);
    let final_release_tail = stereo_window_fingerprint(&plugin, 320, 512);
    let (overflow_fingerprint, peer_fingerprint, peer_matches_shared) = overflow_peer_evidence();
    assert!(
        peer_matches_shared,
        "overflow on one instance must leave the peer bit-identical to the shared runtime"
    );

    let report = serde_json::json!({
        "schema_version": 1,
        "name": "forge_host_to_forge_live_matched_schedule",
        "sample_rate": 48000,
        "frames": 512,
        "preset": "Wobble 1/8T",
        "source_commit": git_text(&["rev-parse", "HEAD"]),
        "working_tree_dirty": git_text(&["status", "--porcelain"]) != "unknown"
            && !git_text(&["status", "--porcelain"]).is_empty(),
        "build_profile": build_profile(),
        "comparison": "bitwise stereo f32/FNV-1a64 of little-endian f32 bits",
        "host_parameter_ids": {
            "performance.pressure": format!("0x{ID_PRESSURE:08x}"),
            "performance.sustain": format!("0x{ID_SUSTAIN:08x}"),
        },
        "host_event_schedule": [
            {"sample": 1, "type": "note_on", "channel": 0, "pitch": 60, "note_id": 11, "velocity": 1.0},
            {"sample": 3, "type": "note_on", "channel": 0, "pitch": 60, "note_id": 12, "velocity": 0.7},
            {"sample": 5, "type": "note_off", "channel": 0, "pitch": 60, "note_id": 11},
            {"sample": 7, "type": "note_on", "channel": 1, "pitch": 60, "note_id": 21, "velocity": 0.8},
            {"sample": 9, "type": "note_off", "channel": 1, "pitch": 60, "note_id": 21},
            {"sample": 12, "type": "note_on", "channel": 0, "pitch": 60, "note_id": 11, "velocity": 0.55},
            {"sample": 14, "type": "note_off", "channel": 0, "pitch": 60, "note_id": 99, "matched_lane": null},
            {"sample": 16, "type": "note_off", "channel": 0, "pitch": 60, "note_id": 12},
            {"sample": 20, "type": "note_on", "channel": 0, "pitch": 60, "note_id": 11, "velocity": 0.65},
            {"sample": 24, "type": "note_off", "channel": 0, "pitch": 60, "note_id": 11},
            {"sample": 34, "type": "note_on", "channel": 0, "pitch": 60, "note_id": 13, "velocity": 0.9},
            {"sample": 240, "type": "note_off", "channel": 0, "pitch": 60, "note_id": 13}
        ],
        "host_automation_schedule": {
            "performance.pressure": MATCHED_PRESSURE_POINTS,
            "performance.sustain": MATCHED_SUSTAIN_POINTS,
        },
        "matched_forge_live_schedule": matched_forge_live_events().iter().map(|event| {
            match event.gate {
                LiveGate::NoteOn { lane, key, velocity } => serde_json::json!({
                    "sample": event.sample,
                    "gate": "note_on",
                    "lane": lane,
                    "key": key,
                    "velocity": velocity,
                }),
                LiveGate::NoteOff { lane } => serde_json::json!({
                    "sample": event.sample,
                    "gate": "note_off",
                    "lane": lane,
                }),
                LiveGate::Panic => serde_json::json!({
                    "sample": event.sample,
                    "gate": "panic",
                }),
            }
        }).collect::<Vec<_>>(),
        "identity_rules": {
            "positive_note_ids": "exact within the same channel+pitch key",
            "vst3_plugin_user_range": "-10000..=-1000 exact within the same channel+pitch key",
            "other_negative_or_minus_one": "historical same-key wildcard fallback",
            "unknown_or_mismatched_release": "no-op",
            "sustained_release": "release deferred; exact retrigger allocates a distinct lane rather than cutting the sustained tail"
        },
        "fingerprints": {
            "matched_plugin_stereo_fnv1a64": plugin_fingerprint,
            "matched_forge_live_stereo_fnv1a64": direct_fingerprint,
            "overflow_conservative_panic_stereo_fnv1a64": overflow_fingerprint,
            "overflow_peer_stereo_fnv1a64": peer_fingerprint,
        },
        "release_fingerprints": {
            "final_noteoff_240_320_fnv1a64": final_release_early,
            "final_noteoff_320_512_fnv1a64": final_release_tail,
            "window_basis": "actual plugin stereo output; direct forge_live output is bit-identical over the complete schedule",
        },
        "overflow": {
            "capacity": MAX_HOST_EVENTS,
            "fixture_input_events": 300,
            "policy": "first 255 host events plus end-of-block panic; conservative, allocation-free and never pitch-inferred",
            "peer_isolation_bit_exact": peer_matches_shared,
        },
        "passed": true,
        "max_abs_difference": 0.0,
    });
    let path = current_target_dir()
        .join(match build_profile() {
            "release" => "forge-live-schedule-report.json",
            _ => "forge-live-schedule-report-debug.json",
        })
        .to_string_lossy()
        .into_owned();
    std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap()).unwrap();
    eprintln!("wrote {path}");
}

fn direct_mixed_same_pitch_owner_reference() -> Stereo {
    let mut banks = RecipeBanks::default();
    let patch = banks.bind(&factory_patch()).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let audition_velocity = f32::from(rizz_vm::forge::touch::AUDITION_DEFAULT_VELOCITY) / 127.;
    let schedules = vec![
        (
            0_i64,
            vec![
                LiveEvent {
                    sample: 0,
                    gate: LiveGate::NoteOn {
                        lane: 0,
                        key: 60,
                        velocity: audition_velocity,
                    },
                },
                LiveEvent {
                    sample: 1,
                    gate: LiveGate::NoteOn {
                        lane: 1,
                        key: 60,
                        velocity: 0.9,
                    },
                },
                LiveEvent {
                    sample: 3,
                    gate: LiveGate::NoteOn {
                        lane: 2,
                        key: 60,
                        velocity: 0.6,
                    },
                },
            ],
        ),
        (
            256,
            vec![
                LiveEvent {
                    sample: 0,
                    gate: LiveGate::NoteOff { lane: 0 },
                },
                LiveEvent {
                    sample: 0,
                    gate: LiveGate::NoteOff { lane: 1 },
                },
            ],
        ),
        (512, vec![]),
        (
            768,
            vec![LiveEvent {
                sample: 5,
                gate: LiveGate::NoteOff { lane: 2 },
            }],
        ),
    ];
    let mut all_left = Vec::new();
    let mut all_right = Vec::new();
    for (base, events) in schedules {
        let positions: Vec<_> = (base..base + 256).collect();
        let mut left = vec![0.; 256];
        let mut right = vec![0.; 256];
        node.render_live(&positions, &events, &mut left, &mut right, &mut ());
        all_left.extend(left);
        all_right.extend(right);
    }
    (all_left, all_right)
}

#[test]
fn mixed_host_audition_same_pitch_owner_releases_match_combined_studio_projection() {
    let rig = plugin_rig(256);
    let patch_before = rig.plugin.control.lock().unwrap().patch_json.clone();
    let view = recording_editor(&rig.plugin);
    let audition = view
        .test_audition_begin_latch()
        .expect("mixed-owner audition hold must allocate");

    let first_host_events = ComWrapper::new(Events(vec![
        note_on_id_channel(1, 60, 7, 0.9, 15),
        note_on_id_channel(3, 60, 8, 0.6, 15),
    ]))
    .to_com_ptr::<IEventList>()
    .unwrap();
    let first = process(&rig.processor, first_host_events.as_ptr(), 256);
    assert_eq!(
        lane_note_ids_for_channel(&rig.plugin, 60, 15),
        [-1000, 7, 8],
        "the audition and both host owners must hold distinct same-channel/same-pitch lanes"
    );

    assert!(view.test_audition_release_token(audition));
    let second_host_events = ComWrapper::new(Events(vec![note_off_id_channel(0, 60, 7, 15)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let second = process(&rig.processor, second_host_events.as_ptr(), 256);
    assert_eq!(
        lane_note_ids_for_channel(&rig.plugin, 60, 15),
        [8],
        "simultaneous audition and first-host releases must leave the second host owner held"
    );

    let third = process(&rig.processor, null_mut(), 256);
    assert_eq!(lane_note_ids_for_channel(&rig.plugin, 60, 15), [8]);
    assert!(
        third
            .0
            .iter()
            .chain(third.1.iter())
            .any(|sample| sample.abs() > 1e-6),
        "the unreleased same-pitch host owner must still render after both other owners release"
    );

    let fourth_host_events = ComWrapper::new(Events(vec![note_off_id_channel(5, 60, 8, 15)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let fourth = process(&rig.processor, fourth_host_events.as_ptr(), 256);
    assert!(lane_note_ids_for_channel(&rig.plugin, 60, 15).is_empty());

    let plugin = (
        [first.0, second.0, third.0, fourth.0].concat(),
        [first.1, second.1, third.1, fourth.1].concat(),
    );
    assert_eq!(
        stereo_bits(&plugin),
        stereo_bits(&direct_mixed_same_pitch_owner_reference()),
        "mixed host/audition owner releases diverged from the combined Studio lane projection"
    );
    assert!(rig.recorder.0.borrow().is_empty());
    assert_eq!(
        rig.plugin.control.lock().unwrap().patch_json,
        patch_before,
        "mixed-owner audition playback must not mutate the host patch"
    );
    rig.shutdown();
}

#[test]
fn audition_exact_tokens_overlap_and_release_without_host_events() {
    let rig = plugin_rig(512);
    rig.recorder.0.borrow_mut().clear();
    let patch_before = rig.plugin.control.lock().unwrap().patch_json.clone();
    let view = recording_editor(&rig.plugin);
    let first = view
        .test_audition_begin_latch()
        .expect("first audition hold must allocate");
    let second = view
        .test_audition_begin_latch()
        .expect("overlapping audition hold must allocate a distinct identity");
    assert_ne!(first, second);
    assert_eq!(rig.plugin.audition_router.test_pending_len(), 2);

    let (left, right) = process(&rig.processor, null_mut(), 128);
    assert!(
        left.iter()
            .chain(right.iter())
            .any(|sample| sample.abs() > 1e-6),
        "safe playback routing must render the editor-local audition hold"
    );
    let mut ids = audition_lane_note_ids(&rig.plugin, 60);
    ids.sort_unstable();
    assert_eq!(ids, [-1001, -1000]);

    assert!(view.test_audition_release_token(first));
    assert_eq!(rig.plugin.audition_router.test_pending_len(), 1);
    let _ = process(&rig.processor, null_mut(), 128);
    assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1001]);
    assert!(
        view.test_audition_release_token(first),
        "duplicate exact-token release is an idempotent no-op"
    );
    assert_eq!(rig.plugin.audition_router.test_pending_len(), 0);
    assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1001]);

    assert!(view.test_audition_release_token(second));
    let _ = process(&rig.processor, null_mut(), 128);
    assert!(audition_lane_note_ids(&rig.plugin, 60).is_empty());
    assert_eq!(
        rig.plugin.control.lock().unwrap().patch_json,
        patch_before,
        "audition playback must never write patch state"
    );
    assert!(
        rig.recorder.0.borrow().is_empty(),
        "audition playback must never emit host automation or undo gestures"
    );
    rig.shutdown();
}

#[test]
fn audition_multiple_editor_views_get_distinct_exact_identities() {
    let rig = plugin_rig(512);
    let first_view = recording_editor(&rig.plugin);
    let second_view = recording_editor(&rig.plugin);
    let first = first_view
        .test_audition_begin_latch()
        .expect("first view audition hold must allocate");
    let second = second_view
        .test_audition_begin_latch()
        .expect("second view audition hold must allocate");
    assert_eq!(
        first, second,
        "canonical per-editor touch tokens may collide; host identity must not"
    );

    let _ = process(&rig.processor, null_mut(), 128);
    let mut ids = audition_lane_note_ids(&rig.plugin, 60);
    ids.sort_unstable();
    assert_eq!(ids, [-1001, -1000]);
    assert!(first_view.test_audition_release_token(first));
    let _ = process(&rig.processor, null_mut(), 128);
    assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1001]);
    assert!(second_view.test_audition_release_token(second));
    let _ = process(&rig.processor, null_mut(), 128);
    assert!(audition_lane_note_ids(&rig.plugin, 60).is_empty());
    rig.shutdown();
}

#[test]
fn audition_focus_loss_publishes_deterministic_exact_release() {
    unsafe {
        let rig = plugin_rig(512);
        let view = recording_editor(&rig.plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let token = view
            .test_audition_begin_latch()
            .expect("audition latch must allocate");
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1000]);

        assert_eq!(view_ptr.onFocus(0), kResultOk);
        assert_eq!(rig.plugin.audition_router.test_pending_len(), 1);
        let _ = process(&rig.processor, null_mut(), 64);
        assert!(
            audition_lane_note_ids(&rig.plugin, 60).is_empty(),
            "focus loss token {token} must produce a deterministic exact note-off"
        );
        rig.shutdown();
    }
}

#[test]
fn audition_focus_loss_repeated_note_ids_preserve_simultaneous_second_view() {
    unsafe {
        let rig = plugin_rig(512);
        let patch_before = rig.plugin.control.lock().unwrap().patch_json.clone();
        let first_view = recording_editor(&rig.plugin);
        let second_view = recording_editor(&rig.plugin);
        let first_ptr = first_view.to_com_ptr::<IPlugView>().unwrap();
        let first_token = first_view
            .test_audition_begin_latch()
            .expect("first view hold must allocate");
        let second_token = second_view
            .test_audition_begin_latch()
            .expect("simultaneous second view hold must allocate");
        assert_eq!(
            first_token, second_token,
            "independent views start with the same canonical touch token"
        );
        let _ = process(&rig.processor, null_mut(), 64);
        let mut ids = audition_lane_note_ids(&rig.plugin, 60);
        ids.sort_unstable();
        assert_eq!(ids, [-1001, -1000]);

        let mut repeats: Vec<(ComWrapper<editor::EditorView>, ComPtr<IPlugView>, u64)> = Vec::new();
        for round in 0..3 {
            if round == 0 {
                assert_eq!(first_ptr.onFocus(0), kResultOk);
            } else {
                assert_eq!(repeats[round - 1].1.onFocus(0), kResultOk);
            }
            let repeated_view = recording_editor(&rig.plugin);
            let repeated_ptr = repeated_view.to_com_ptr::<IPlugView>().unwrap();
            assert_eq!(repeated_ptr.onFocus(1), kResultOk);
            let repeated_token = repeated_view
                .test_audition_begin_latch()
                .expect("focus recovery must allow a repeated hold");
            assert_eq!(
                repeated_token, second_token,
                "each fresh replacement view collides with the second view's canonical token"
            );
            assert_eq!(
                rig.plugin.audition_router.test_pending_len(),
                2,
                "round {round} must queue the focus-loss off before the repeated on"
            );
            let _ = process(&rig.processor, null_mut(), 64);
            let mut ids = audition_lane_note_ids(&rig.plugin, 60);
            ids.sort_unstable();
            assert_eq!(
                ids,
                [-1001, -1000],
                "round {round} must reuse the freed plug-in note ID without dropping the retrigger or stealing the second view"
            );
            repeats.push((repeated_view, repeated_ptr, repeated_token));
        }

        assert!(second_view.test_audition_release_token(second_token));
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(
            audition_lane_note_ids(&rig.plugin, 60),
            [-1000],
            "releasing the second view's colliding canonical token must retire only its host note identity"
        );
        assert!(second_view.test_audition_release_token(second_token));
        assert_eq!(
            rig.plugin.audition_router.test_pending_len(),
            0,
            "a repeated release of the same token in the second view is an idempotent no-op"
        );
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1000]);

        let (current_view, _, current_token) = repeats.last().unwrap();
        assert!(current_view.test_audition_release_token(*current_token));
        let _ = process(&rig.processor, null_mut(), 64);
        assert!(audition_lane_note_ids(&rig.plugin, 60).is_empty());
        assert_eq!(rig.plugin.control.lock().unwrap().patch_json, patch_before);
        assert!(rig.recorder.0.borrow().is_empty());
        rig.shutdown();
    }
}

#[test]
fn rapid_program_recall_while_audition_held_publishes_final_without_leaking_off() {
    unsafe {
        let rig = plugin_rig(256);
        let ctrl = rig.component.cast::<IEditController>().unwrap();
        let view = recording_editor(&rig.plugin);
        let token = view
            .test_audition_begin_latch()
            .expect("held audition must allocate before rapid program recall");
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(audition_lane_note_ids(&rig.plugin, 60), [-1000]);

        let first = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let second = presets::ALL
            .iter()
            .position(|preset| preset.name == "Cloud Map")
            .unwrap();
        let final_program = presets::ALL
            .iter()
            .position(|preset| preset.name == "Copper Kite")
            .unwrap();
        assert!(first != second && second != final_program && first != final_program);
        rig.plugin.program_worker_gate.store(false, SeqCst);
        for program in [first, second, final_program] {
            let points = Box::leak(Box::new([(0, normalized_program(program))]));
            let automation = changes(ID_PROGRAM_CHANGE, points);
            let _ = process_with(&rig.processor, null_mut(), automation.as_ptr(), 64);
        }
        assert_eq!(
            audition_lane_note_ids(&rig.plugin, 60),
            [-1000],
            "blocked program preparation must not replace the generation early"
        );
        rig.plugin.program_worker_gate.store(true, SeqCst);
        let final_normalized = normalized_program(final_program);
        assert!(
            wait_for_program(&ctrl, final_normalized),
            "rapid queue-only recalls must converge on the final program"
        );
        assert!(rig.plugin.exchange.has_published());
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(ctrl.getParamNormalized(ID_PROGRAM_CHANGE), final_normalized);
        let patch: serde_json::Value =
            serde_json::from_str(&rig.plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch["preset"], presets::ALL[final_program].name);
        assert!(
            audition_lane_note_ids(&rig.plugin, 60).is_empty(),
            "the pre-recall audition lane belongs to the outgoing generation and must not transfer"
        );

        let host_on = ComWrapper::new(Events(vec![note_on_id_channel(0, 60, 7, 0.9, 0)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let _ = process(&rig.processor, host_on.as_ptr(), 64);
        assert_eq!(lane_note_ids_for_channel(&rig.plugin, 60, 0), [7]);
        assert!(view.test_audition_release_token(token));
        assert_eq!(rig.plugin.audition_router.test_pending_len(), 1);
        let _ = process(&rig.processor, null_mut(), 64);
        assert_eq!(
            rig.plugin.audition_router.test_pending_len(),
            0,
            "the held audition's exact release must be consumed rather than leaked"
        );
        assert!(audition_lane_note_ids(&rig.plugin, 60).is_empty());
        assert_eq!(
            lane_note_ids_for_channel(&rig.plugin, 60, 0),
            [7],
            "the stale audition release must not retire an independent final-generation host note"
        );
        assert_eq!(render_drop_count(&rig.plugin), 0);
        assert!(view.test_audition_release_token(token));
        assert_eq!(rig.plugin.audition_router.test_pending_len(), 0);
        let patch_after: serde_json::Value =
            serde_json::from_str(&rig.plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(patch_after["preset"], presets::ALL[final_program].name);
        assert!(rig.plugin.exchange.retired_count() <= 2);
        rig.shutdown();
    }
}

#[test]
fn audition_compare_plays_soft_then_hard_as_one_bounded_sequence() {
    let rig = plugin_rig(512);
    let view = recording_editor(&rig.plugin);
    assert!(view.test_audition_compare());
    assert_eq!(rig.plugin.audition_router.test_pending_len(), 1);

    let mut samples = Vec::new();
    for _ in 0..84 {
        let (left, right) = process(&rig.processor, null_mut(), 512);
        samples.extend(
            left.iter()
                .zip(right.iter())
                .map(|(left, right)| left.abs().max(right.abs())),
        );
    }
    let rms = |start: usize, end: usize| {
        (samples[start..end]
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>()
            / (end - start) as f32)
            .sqrt()
    };
    let soft = rms(1_000, 17_000);
    let hard_start = 24_000;
    let hard = rms(hard_start + 1_000, hard_start + 17_000);
    assert!(
        soft > 0.0001 && hard > soft * 1.25,
        "compare must render soft then hard at the same key: soft={soft}, hard={hard}"
    );
    assert!(!rig.plugin.audition_router.test_compare_active());
    assert!(
        !audition_lane_note_ids(&rig.plugin, 60).contains(&-1031),
        "compare must end with its exact note-off"
    );
    rig.shutdown();
}

#[test]
fn audition_overlapping_compare_is_rejected_whole() {
    let router = audition::AuditionRouter::new();
    let note_id = router.note_id(audition::AUDITION_COMPARE_SLOT);
    assert!(router.push_commands(&[
        audition::AuditionCommand::Compare {
            key: 60,
            soft_velocity: 48,
            hard_velocity: 104,
            note_id,
        },
        audition::AuditionCommand::Compare {
            key: 62,
            soft_velocity: 48,
            hard_velocity: 104,
            note_id,
        },
    ]));
    let mut render = RenderState::new();
    router.process_audio(&mut render, 512, 0);
    assert_eq!(
        render.adapter_events.len(),
        1,
        "the overlapping compare must be rejected whole rather than interleaved"
    );
    match render.adapter_events[0] {
        AdapterEvent::NoteOn {
            sample,
            channel,
            pitch,
            note_id: actual_id,
            velocity,
        } => {
            assert_eq!((sample, channel, pitch, actual_id), (0, 15, 60, note_id));
            assert_eq!(velocity, 48. / 127.);
        }
        _ => panic!("compare must begin with the accepted soft note-on"),
    }
}

#[test]
fn audition_compare_is_canceled_whole_across_processing_reset() {
    unsafe {
        let rig = plugin_rig(512);
        let view = recording_editor(&rig.plugin);
        assert!(view.test_audition_compare());
        let _ = process(&rig.processor, null_mut(), 512);
        assert!(rig.plugin.audition_router.test_compare_active());

        assert_eq!(rig.processor.setProcessing(0), kResultOk);
        assert_eq!(rig.processor.setProcessing(1), kResultOk);
        let _ = process(&rig.processor, null_mut(), 0);
        let (left, right) = process(&rig.processor, null_mut(), 512);
        assert!(
            !rig.plugin.audition_router.test_compare_active(),
            "a host processing reset must cancel the incomplete compare instead of resuming a partial pair"
        );
        assert!(
            left.iter()
                .chain(right.iter())
                .all(|sample| sample.is_finite()),
            "the canceled compare must leave finite canonical reset output"
        );
        rig.shutdown();
    }
}

#[test]
fn audition_compare_completes_whole_across_patch_replacement() {
    let rig = plugin_rig(512);
    let view = recording_editor(&rig.plugin);
    assert!(view.test_audition_compare());
    let _ = process(&rig.processor, null_mut(), 512);
    assert!(rig.plugin.audition_router.test_compare_active());

    assert!(rig.plugin.select_factory_preset("Rain Chain"));
    for _ in 0..84 {
        let _ = process(&rig.processor, null_mut(), 512);
    }
    assert!(
        !rig.plugin.audition_router.test_compare_active(),
        "an accepted compare must remain one bounded atomic pair across patch replacement"
    );
    assert!(
        !audition_lane_note_ids(&rig.plugin, 60).contains(&-1031),
        "patch replacement must not strand the exact compare identity"
    );
    rig.shutdown();
}

#[test]
fn audition_same_frame_tap_survives_saturated_host_event_input() {
    let rig = plugin_rig(512);
    let view = recording_editor(&rig.plugin);
    let token = view
        .test_audition_begin_latch()
        .expect("same-frame tap must allocate");
    assert!(view.test_audition_release_token(token));
    assert_eq!(rig.plugin.audition_router.test_pending_len(), 2);

    let host = ComWrapper::new(Events(host_event_limit_input(256)))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let (left, right) = process(&rig.processor, host.as_ptr(), 512);
    assert!(
        left.iter()
            .chain(right.iter())
            .all(|sample| sample.is_finite())
    );
    assert!(
        audition_lane_note_ids(&rig.plugin, 60).is_empty(),
        "same-frame audition tap must not orphan a held note"
    );
    assert_eq!(
        render_drop_count(&rig.plugin),
        3,
        "internal exact-token events must be prioritized before host input; only host overflow is dropped"
    );
    rig.shutdown();
}

#[test]
fn audition_playback_is_instance_local_and_peer_bits_are_unchanged() {
    let stressed = plugin_rig(256);
    let peer = plugin_rig(256);
    let view = recording_editor(&stressed.plugin);
    let note = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let stressed_start = process(&stressed.processor, note.as_ptr(), 256);
    let peer_start = process(&peer.processor, note.as_ptr(), 256);
    assert!(stressed_start.0.iter().any(|sample| sample.abs() > 0.001));

    let token = view
        .test_audition_begin_latch()
        .expect("peer-isolation audition hold must allocate");
    let _stressed_audition = process(&stressed.processor, null_mut(), 256);
    let peer_during_audition = process(&peer.processor, null_mut(), 256);
    let mut peer_left = peer_start.0.clone();
    peer_left.extend_from_slice(&peer_during_audition.0);
    let mut peer_right = peer_start.1.clone();
    peer_right.extend_from_slice(&peer_during_audition.1);
    assert_eq!(
        stereo_bits(&(peer_left, peer_right)),
        stereo_bits(&direct_forge(512)),
        "editor-local audition playback must not alter or reset its peer instance"
    );
    assert!(view.test_audition_release_token(token));
    let _ = process(&stressed.processor, null_mut(), 256);
    stressed.shutdown();
    peer.shutdown();
}

fn host_event_limit_input(count: usize) -> Vec<Event> {
    assert!(count >= 2);
    let mut input = vec![note_on_id_channel(0, 60, 7, 0.9, 0)];
    // Otherwise inert unmatched releases isolate the host-list limit from
    // polyphony, stealing and retrigger behavior.
    for i in 1..count - 1 {
        input.push(note_off_id_channel(i as i32, 62, 11, 1));
    }
    input.push(note_off_id_channel(300, 60, 7, 0));
    input
}

#[test]
fn host_event_capacity_boundary_preserves_in_range_event_semantics() {
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 512);
        let notes = ComWrapper::new(Events(host_event_limit_input(256)))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let plugin = process_with(&p, notes.as_ptr(), null_mut(), 512);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
        let events = [
            LiveEvent {
                sample: 0,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 0.9,
                },
            },
            LiveEvent {
                sample: 300,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ];
        let direct = direct_live_blocks(&[(0, &events)], 512);
        assert_eq!(
            stereo_bits(&plugin),
            stereo_bits(&direct),
            "a 256-event in-range list must retain exact host-event semantics"
        );
    }
}

#[test]
fn host_event_overflow_bounded_panic_prevents_stuck_note() {
    fn run(count: usize) -> f32 {
        unsafe {
            let c = instance();
            let p = c.cast::<IAudioProcessor>().unwrap();
            prepare(&c, &p, 512);
            let notes = ComWrapper::new(Events(host_event_limit_input(count)))
                .to_com_ptr::<IEventList>()
                .unwrap();
            let none = std::ptr::null_mut();
            let initial = process_with(&p, notes.as_ptr(), none, 512);
            assert!(initial.0[..300].iter().any(|&v| v != 0.));
            let mut peak = 0_f32;
            for index in 0..384 {
                let (left, right) = process_with(&p, std::ptr::null_mut(), none, 512);
                for sample in left.iter().chain(&right) {
                    assert!(sample.is_finite());
                    if index >= 336 {
                        peak = peak.max(sample.abs());
                    }
                }
            }
            assert_eq!(p.setProcessing(0), kResultOk);
            assert_eq!(c.setActive(0), kResultOk);
            assert_eq!(c.terminate(), kResultOk);
            peak
        }
    }
    let control = run(256);
    let overflow = run(257);
    assert_eq!(control, 0., "256-event control did not drain normally");
    assert_eq!(
        overflow, 0.,
        "257-event overflow must use bounded panic recovery instead of losing the final release"
    );
}

#[test]
fn host_event_overflow_panic_is_pedal_safe_and_next_attack_recovers_without_allocation() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 64);
        let chord = ComWrapper::new(Events(vec![
            note_on(0, 60, 0.9),
            note_on(0, 64, 0.9),
            note_on(0, 67, 0.9),
        ]))
        .to_com_ptr::<IEventList>()
        .unwrap();
        static DOWN: &[(i32, f64)] = &[(0, 1.)];
        static UP: &[(i32, f64)] = &[(0, 0.)];
        let down = changes(ID_SUSTAIN, DOWN);
        let up = changes(ID_SUSTAIN, UP);
        let mut input = vec![note_off(0, 60), note_off(0, 64), note_off(0, 67)];
        for i in 3..254 {
            input.push(note_off_id_channel(i % 63, 71, 55, 2));
        }
        input.extend([note_on(63, 69, 1.), note_on(63, 72, 1.), note_off(63, 69)]);
        let dense = ComWrapper::new(Events(input))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let next = ComWrapper::new(Events(vec![note_on(0, 69, 1.), note_off(60, 69)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut left = [0.; 64];
        let mut right = [0.; 64];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = bus(&mut channels);
        let mut data = ProcessData {
            numSamples: 64,
            numOutputs: 1,
            outputs: &mut output,
            inputEvents: chord.as_ptr(),
            inputParameterChanges: down.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(p.process(&mut data), kResultOk);
            data.inputEvents = dense.as_ptr();
            data.inputParameterChanges = null_mut();
            assert_eq!(p.process(&mut data), kResultOk);
            data.inputEvents = null_mut();
            // Allow the canonical bounded panic transition to complete.
            assert_eq!(p.process(&mut data), kResultOk);
            assert_eq!(p.process(&mut data), kResultOk);
        });
        assert!(
            left.iter().chain(&right).all(|&v| v == 0.),
            "overflow panic must retire even pedal-held voices"
        );
        data.inputParameterChanges = up.as_ptr();
        data.inputEvents = next.as_ptr();
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(p.process(&mut data), kResultOk);
        });
        assert!(
            left.iter().chain(&right).any(|v| v.abs() > 0.0001),
            "a following block must recover lane allocation after overflow panic"
        );
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);
    }
}

#[test]
fn overflow_panic_and_generation_boundary_recover_without_peer_interference() {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        let stressed = plugin_rig(512);
        let peer = plugin_rig(512);
        let seed = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let (seed_left, seed_right) = process(&stressed.processor, seed.as_ptr(), 512);
        assert!(
            seed_left
                .iter()
                .chain(&seed_right)
                .all(|sample| sample.is_finite())
        );

        assert!(stressed.plugin.select_factory_preset("Rain Chain"));
        assert!(
            stressed.plugin.exchange.has_published(),
            "the replacement must be prepared before the shared overflow/panic boundary"
        );
        let overflow = ComWrapper::new(Events(host_event_limit_input(257)))
            .to_com_ptr::<IEventList>()
            .unwrap();
        static PANIC_AT_BOUNDARY_END: &[(i32, f64)] = &[(511, 1.)];
        let explicit_panic = changes(ID_PANIC, PANIC_AT_BOUNDARY_END);
        let peer_input = ComWrapper::new(Events(vec![note_on(1, 60, 1.), note_off(300, 60)]))
            .to_com_ptr::<IEventList>()
            .unwrap();

        let mut stressed_left = [0.; 512];
        let mut stressed_right = [0.; 512];
        let mut stressed_channels = [stressed_left.as_mut_ptr(), stressed_right.as_mut_ptr()];
        let mut stressed_output = bus(&mut stressed_channels);
        let mut stressed_data = ProcessData {
            numSamples: 512,
            numOutputs: 1,
            outputs: &mut stressed_output,
            inputEvents: overflow.as_ptr(),
            inputParameterChanges: explicit_panic.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        let mut peer_left = [0.; 512];
        let mut peer_right = [0.; 512];
        let mut peer_channels = [peer_left.as_mut_ptr(), peer_right.as_mut_ptr()];
        let mut peer_output = bus(&mut peer_channels);
        let mut peer_data = ProcessData {
            numSamples: 512,
            numOutputs: 1,
            outputs: &mut peer_output,
            inputEvents: peer_input.as_ptr(),
            symbolicSampleSize: FLOAT,
            ..zeroed()
        };
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(stressed.processor.process(&mut stressed_data), kResultOk);
            assert_eq!(peer.processor.process(&mut peer_data), kResultOk);
        });
        assert!(
            stressed_left
                .iter()
                .chain(&stressed_right)
                .all(|sample| sample.is_finite())
        );
        assert!(
            !stressed.plugin.exchange.has_published(),
            "the prepared replacement must be adopted at the overflow/panic block boundary"
        );
        assert_eq!(stressed.plugin.exchange.retired_count(), 1);
        let rain_program = presets::ALL
            .iter()
            .position(|preset| preset.name == "Rain Chain")
            .unwrap();
        let active_generation = &*stressed.plugin.exchange.generation_ptr();
        let active_program = f64::from_bits(active_generation.params.values[PROGRAM].load(Relaxed));
        assert_eq!(
            active_program.to_bits(),
            normalized_program(rain_program).to_bits(),
            "the replacement adopted at the boundary must be the prepared generation"
        );
        let panic_samples: Vec<u32> = active_generation
            .render
            .live_events
            .iter()
            .filter_map(|event| matches!(event.gate, LiveGate::Panic).then_some(event.sample))
            .collect();
        assert_eq!(
            panic_samples,
            [511, 511],
            "explicit panic automation and bounded overflow panic must coexist at the same boundary frame"
        );
        let peer_first_left = peer_left.to_vec();
        let peer_first_right = peer_right.to_vec();

        let recovery_input = ComWrapper::new(Events(vec![note_on(0, 64, 1.), note_off(80, 64)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        stressed_data.inputEvents = recovery_input.as_ptr();
        stressed_data.inputParameterChanges = null_mut();
        peer_data.inputEvents = null_mut();
        rizz_engine::alloc_guard::assert_no_alloc(|| {
            assert_eq!(stressed.processor.process(&mut stressed_data), kResultOk);
            assert_eq!(peer.processor.process(&mut peer_data), kResultOk);
        });
        assert!(
            stressed_left[..80]
                .iter()
                .chain(&stressed_right[..80])
                .any(|sample| sample.abs() > 0.0001),
            "a new attack after simultaneous overflow, panic and replacement must recover lane allocation"
        );
        assert!(
            stressed_left
                .iter()
                .chain(&stressed_right)
                .all(|sample| sample.is_finite())
        );

        let mut peer_combined_left = peer_first_left;
        peer_combined_left.extend_from_slice(&peer_left);
        let mut peer_combined_right = peer_first_right;
        peer_combined_right.extend_from_slice(&peer_right);
        let peer_events = [
            LiveEvent {
                sample: 1,
                gate: LiveGate::NoteOn {
                    lane: 0,
                    key: 60,
                    velocity: 1.,
                },
            },
            LiveEvent {
                sample: 300,
                gate: LiveGate::NoteOff { lane: 0 },
            },
        ];
        let direct = direct_live_blocks(&[(0, &peer_events), (512, &[])], 512);
        assert_eq!(
            stereo_bits(&(peer_combined_left, peer_combined_right)),
            stereo_bits(&direct),
            "the simultaneous stressed-instance boundary failure must leave the peer bit-identical to the shared runtime"
        );
        stressed.shutdown();
        peer.shutdown();
    }
}

type AutomationBlockSpec<'a> = (i64, usize, &'a [(i32, f64)]);

fn direct_automation_blocks(
    control: usize,
    blocks: &[AutomationBlockSpec<'_>],
) -> (Vec<f32>, Vec<f32>) {
    let mut banks = RecipeBanks::default();
    let raw = factory_patch();
    let patch = banks.bind(&raw).unwrap();
    let map = ConstantTempoMap::new(TempoBpm::DEFAULT, 48000).unwrap();
    let mut node = ForgeNode::prepare(map, patch, &[]).unwrap();
    let mut current = patch_parameters(&raw)[control];
    let mut direct_left = Vec::new();
    let mut direct_right = Vec::new();
    for &(base, frames, points) in blocks {
        let mut automation = AutomationBlock::new();
        automation.initial = patch_parameters(&raw);
        automation.initial[control] = current;
        for &(offset, value) in points {
            automation.push(control, offset, value, frames as i32);
        }
        automation.points[control][..automation.count[control]]
            .sort_unstable_by_key(|point| point.0);
        let positions: Vec<_> = (base..base + frames as i64).collect();
        let events = [LiveEvent {
            sample: 1,
            gate: LiveGate::NoteOn {
                lane: 0,
                key: 60,
                velocity: 1.,
            },
        }];
        let events: &[LiveEvent] = if base == 0 { &events } else { &[] };
        let mut left = vec![0.; frames];
        let mut right = vec![0.; frames];
        let mut hook = ControlHook::new(&automation);
        node.render_live(&positions, events, &mut left, &mut right, &mut hook);
        current = automation.final_value(control, frames as i32);
        direct_left.extend(left);
        direct_right.extend(right);
    }
    (direct_left, direct_right)
}

fn render_irregular_block_automation_comparison() -> bool {
    unsafe {
        static BLOCK0: &[(i32, f64)] = &[(0, 0.2), (32, 0.8), (63, 0.4)];
        static BLOCK2: &[(i32, f64)] = &[(0, 0.4), (64, 0.1), (127, 0.6)];
        static BLOCK3: &[(i32, f64)] = &[(0, 0.6), (31, 0.5)];
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        prepare(&c, &p, 128);
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let automation0 = changes(ID_FILTER1_CUTOFF, BLOCK0);
        let automation2 = changes(ID_FILTER1_CUTOFF, BLOCK2);
        let automation3 = changes(ID_FILTER1_CUTOFF, BLOCK3);
        let no_changes: *mut IParameterChanges = null_mut();
        let schedule = [
            (64usize, automation0.as_ptr(), true),
            (32usize, no_changes, false),
            (128usize, automation2.as_ptr(), false),
            (32usize, automation3.as_ptr(), false),
        ];
        let mut plugin_left = Vec::new();
        let mut plugin_right = Vec::new();
        for (frames, automation, first) in schedule {
            let (left, right) = process_with(
                &p,
                if first { on.as_ptr() } else { null_mut() },
                automation,
                frames as i32,
            );
            plugin_left.extend(left);
            plugin_right.extend(right);
        }
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let direct = direct_automation_blocks(
            0,
            &[
                (0, 64, BLOCK0),
                (64, 32, &[]),
                (96, 128, BLOCK2),
                (224, 32, BLOCK3),
            ],
        );
        stereo_bits(&(plugin_left, plugin_right)) == stereo_bits(&direct)
    }
}

struct DenseIrregularQueueValidation {
    bit_exact: bool,
    allocation_count: u64,
    final_parameter: f64,
    expected_final: f64,
    point_counts: [usize; 3],
    total_frames: usize,
}

fn dense_irregular_points(frames: usize) -> Vec<(i32, f64)> {
    let count = frames.min(MAX_POINTS);
    let mut points: Vec<_> = (0..count)
        .map(|index| {
            let offset = if count == 1 {
                0
            } else {
                (index * (frames - 1) / (count - 1)) as i32
            };
            let wave = ((index * 37 + frames * 11) % 97) as f64 / 96.;
            (offset, 0.08 + 0.84 * wave)
        })
        .collect();
    assert!(
        points.windows(2).all(|pair| pair[0].0 < pair[1].0),
        "dense irregular offsets must be strictly increasing"
    );
    assert_eq!(points.len(), count);
    assert_eq!(points.last().unwrap().0, frames as i32 - 1);
    points.shrink_to_fit();
    points
}

fn validate_dense_irregular_queues() -> DenseIrregularQueueValidation {
    assert!(rizz_engine::alloc_guard::is_installed());
    unsafe {
        const BLOCKS: [usize; 3] = [17, 127, 512];
        let c = instance();
        let p = c.cast::<IAudioProcessor>().unwrap();
        let ctrl = c.cast::<IEditController>().unwrap();
        prepare(&c, &p, 512);
        let point_vectors: Vec<_> = BLOCKS.into_iter().map(dense_irregular_points).collect();
        let point_slices: Vec<&[(i32, f64)]> = point_vectors.iter().map(Vec::as_slice).collect();
        let automations: Vec<_> = point_vectors
            .iter()
            .map(|points| owned_changes(ID_FILTER1_CUTOFF, points.clone()))
            .collect();
        let on = ComWrapper::new(Events(vec![note_on(1, 60, 1.)]))
            .to_com_ptr::<IEventList>()
            .unwrap();
        let mut blocks: Vec<_> = BLOCKS
            .iter()
            .map(|&frames| (vec![0.; frames], vec![0.; frames]))
            .collect();
        let ((), allocation_count) = rizz_engine::alloc_guard::count_allocations(|| {
            for (index, &frames) in BLOCKS.iter().enumerate() {
                let (left, right) = &mut blocks[index];
                let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
                let mut output = bus(&mut channels);
                let mut data = ProcessData {
                    numSamples: frames as i32,
                    numOutputs: 1,
                    outputs: &mut output,
                    inputEvents: if index == 0 { on.as_ptr() } else { null_mut() },
                    inputParameterChanges: automations[index].as_ptr(),
                    symbolicSampleSize: FLOAT,
                    ..zeroed()
                };
                assert_eq!(p.process(&mut data), kResultOk);
            }
        });
        let final_parameter = ctrl.getParamNormalized(ID_FILTER1_CUTOFF);
        assert_eq!(p.setProcessing(0), kResultOk);
        assert_eq!(c.setActive(0), kResultOk);
        assert_eq!(c.terminate(), kResultOk);

        let mut plugin_left = Vec::new();
        let mut plugin_right = Vec::new();
        for (left, right) in blocks {
            plugin_left.extend(left);
            plugin_right.extend(right);
        }
        let mut specs = Vec::with_capacity(BLOCKS.len());
        let mut base = 0i64;
        for (&frames, points) in BLOCKS.iter().zip(&point_slices) {
            specs.push((base, frames, *points));
            base += frames as i64;
        }
        let direct = direct_automation_blocks(0, &specs);
        let expected_final = point_slices
            .last()
            .and_then(|points| points.last())
            .unwrap()
            .1;
        DenseIrregularQueueValidation {
            bit_exact: stereo_bits(&(plugin_left, plugin_right)) == stereo_bits(&direct),
            allocation_count,
            final_parameter,
            expected_final,
            point_counts: BLOCKS.map(|frames| frames.min(MAX_POINTS)),
            total_frames: BLOCKS.iter().sum(),
        }
    }
}

#[test]
fn dense_irregular_host_queues_reach_final_point_without_callback_allocation() {
    let validation = validate_dense_irregular_queues();
    assert!(
        validation.bit_exact,
        "dense 17/127/512-block automation diverged from the shared control hook"
    );
    assert_eq!(
        validation.allocation_count, 0,
        "dense irregular host queues allocated in the audio callback"
    );
    assert_eq!(
        validation.final_parameter.to_bits(),
        validation.expected_final.to_bits(),
        "final dense parameter point did not become the persistent host value"
    );
    assert_eq!(validation.point_counts, [17, 127, 128]);
    assert_eq!(validation.total_frames, 656);
}

#[test]
fn irregular_block_automation_matches_shared_runtime_bit_exactly() {
    assert!(
        render_irregular_block_automation_comparison(),
        "irregular-block automation diverged from the shared control hook"
    );
}

#[test]
fn draft_compare_inspection_restores_without_publication_or_cancelling_edits() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert_eq!(
            view.test_factory_status(),
            Some(("Wobble 1/8T".into(), "Factory".into(), "Saved patch".into()))
        );
        let (entry, restore, panel, _, _) = view.test_compare_geometry();
        assert!(entry.is_none());
        assert!(restore.is_none());
        assert!(!panel);

        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.73), kResultOk);
        view.test_process_visual_timer();
        let (entry, _, panel, _, _) = view.test_compare_geometry();
        let entry = entry.expect("compare entry appears for local changes");
        assert!(!panel);
        recorder.0.borrow_mut().clear();
        let click = |point: rizz_vm::forge::control::LogicalPoint| {
            view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                button: 1,
                state: 0,
            });
        };
        click(entry);
        let (_, restore, panel, focus, scroll) = view.test_compare_geometry();
        assert!(panel);
        assert!(restore.is_some());
        assert_eq!(focus, editor::COMPARE_RESTORE_CONTROL);
        assert_eq!(scroll, 0.);
        assert!(
            recorder.0.borrow().is_empty(),
            "compare inspection must not emit host gestures or publication: {:?}",
            recorder.0.borrow()
        );
        let (rotary, compare_panel) = view
            .test_compare_paint_order()
            .expect("compare panel paint");
        assert!(compare_panel > rotary);

        let current_before: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        click(restore.expect("restore control"));
        let (_, _, panel, focus, _) = view.test_compare_geometry();
        assert!(!panel);
        assert_eq!(focus, editor::COMPARE_ENTRY_CONTROL);
        let current_after: serde_json::Value =
            serde_json::from_str(&plugin.control.lock().unwrap().patch_json).unwrap();
        assert_eq!(
            current_after, current_before,
            "restore preserves edits exactly"
        );
        assert_eq!(plugin.value(index), 0.73);
        assert!(recorder.0.borrow().is_empty());

        click(entry);
        assert!(view.test_compare_geometry().2);
        assert_eq!(plugin.host_perform_edit(index, 0.41), kResultOk);
        view.test_process_visual_timer();
        assert!(
            !view.test_compare_geometry().2,
            "a newer edit automatically exits loaded-patch inspection"
        );
        assert_eq!(plugin.value(index), 0.41);
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn draft_compare_reports_scalar_and_route_changes_and_supports_keyboard_handoff() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent = native_test_parent();
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        assert!(view.test_factory_status().is_some());
        let index = param_index(ID_OSC1_POS).unwrap();
        assert_eq!(plugin.host_perform_edit(index, 0.73), kResultOk);
        assert_eq!(
            plugin
                .editor_scalar_adapter()
                .lock()
                .unwrap()
                .set_matrix_route_present(5, true),
            kResultOk
        );
        view.test_process_visual_timer();
        let snapshot = view.test_compare_view_snapshot().expect("compare view");
        assert!(snapshot.0, "compare entry enabled");
        assert!(!snapshot.1);
        assert!(snapshot.2 >= 1, "scalar change counted: {snapshot:?}");
        assert_eq!(snapshot.3, 1, "route change counted");
        assert!(snapshot.6.contains("scalar"));
        assert!(snapshot.6.contains("route"));

        let (entry, _, _, _, _) = view.test_compare_geometry();
        let entry = entry.expect("compare entry");
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: entry.x.round() as i32,
            y: entry.y.round() as i32,
            button: 1,
            state: 0,
        });
        assert_eq!(
            view.test_compare_geometry().3,
            editor::COMPARE_RESTORE_CONTROL
        );
        recorder.0.borrow_mut().clear();
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_compare_geometry().3,
            editor::COMPARE_ENTRY_CONTROL
        );
        assert!(!view.test_compare_geometry().2);
        assert!(recorder.0.borrow().is_empty());
        assert_eq!(
            view_ptr.onKeyDown(0, VirtualKeyCodes_::KEY_RETURN as int16, 0),
            kResultOk
        );
        assert_eq!(
            view.test_compare_geometry().3,
            editor::COMPARE_RESTORE_CONTROL
        );
        assert!(view.test_compare_geometry().2);
        assert!(recorder.0.borrow().is_empty());
        assert_eq!(plugin.terminate(), kResultOk);
    }
}

#[test]
fn draft_compare_long_details_scroll_at_short_height_and_compact_entry_survives() {
    unsafe {
        let _native_window_serial = native_window_test_guard();
        let plugin = ComWrapper::new(Plugin::new());
        let edit = plugin.to_com_ptr::<IEditController>().unwrap();
        let recorder = ComWrapper::new(RecordingComponentHandler::default());
        let handler = recorder.to_com_ptr::<IComponentHandler>().unwrap();
        assert_eq!(edit.setComponentHandler(handler.as_ptr()), kResultOk);
        let view = recording_editor(&plugin);
        let view_ptr = view.to_com_ptr::<IPlugView>().unwrap();
        let parent =
            native_view::NativeWindow::create_test_parent(480, 200).expect("short native parent");
        assert_eq!(
            view_ptr.attached(parent.handle() as *mut c_void, editor_platform()),
            kResultOk
        );
        let mut short_size = ViewRect {
            left: 0,
            top: 0,
            right: 480,
            bottom: 200,
        };
        assert_eq!(view_ptr.onSize(&mut short_size), kResultOk);
        assert!(view.test_factory_status().is_some());
        for (index, id) in [
            ID_FILTER1_CUTOFF,
            ID_FILTER2_CUTOFF,
            ID_OSC1_POS,
            ID_OSC2_POS,
            ID_OSC1_LEVEL,
            ID_OSC2_LEVEL,
            ID_GLIDE_TIME,
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                plugin.host_perform_edit(param_index(*id).unwrap(), 0.2 + index as f64 * 0.07),
                kResultOk
            );
        }
        assert_eq!(
            plugin
                .editor_scalar_adapter()
                .lock()
                .unwrap()
                .set_matrix_route_present(5, true),
            kResultOk
        );
        view.test_process_visual_timer();
        let (entry, _, _, _, _) = view.test_compare_geometry();
        let entry = entry.expect("compare entry remains available at compact width");
        assert!(view.test_paint_has_text("Compare loaded patch"));
        recorder.0.borrow_mut().clear();
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: entry.x.round() as i32,
            y: entry.y.round() as i32,
            button: 1,
            state: 0,
        });
        let (_, restore, panel, _, opening_scroll) = view.test_compare_geometry();
        assert!(panel);
        let restore = restore.expect("restore");
        view.handle_native_event(native_view::NativeInputEvent::ButtonPress {
            x: restore.x.round() as i32,
            y: (restore.y + 70.).round() as i32,
            button: 5,
            state: 0,
        });
        let (_, _, _, _, scrolled) = view.test_compare_geometry();
        assert!(
            scrolled > opening_scroll,
            "compare details must scroll at short height: opening={opening_scroll} scrolled={scrolled}"
        );
        assert!(
            recorder
                .0
                .borrow()
                .iter()
                .all(|(kind, _, _)| *kind != 0 && *kind != 1 && *kind != 2)
        );
        assert_eq!(plugin.terminate(), kResultOk);
    }
}
