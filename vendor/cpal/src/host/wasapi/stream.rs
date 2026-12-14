use std::{
    cell::Cell,
    ops::ControlFlow,
    ptr, slice,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::Win32::{
    Foundation::{self, PROPERTYKEY, WAIT_OBJECT_0},
    Media::Audio,
    System::{Performance, SystemServices, Threading},
};

use crate::{
    host::{
        emit_error, equilibrium::fill_equilibrium, latch::Latch, try_emit_error, ErrorCallbackArc,
    },
    traits::StreamTrait,
    Data, Error, ErrorKind, FrameCount, InputCallbackInfo, InputStreamTimestamp,
    OutputCallbackInfo, OutputStreamTimestamp, ResultExt, SampleFormat, SampleRate, StreamConfig,
    StreamInstant,
};

/// Emits a COM-ownership trace line when `CPAL_WASAPI_COM_TRACE` is set.
///
/// The trace records the OS-independent thread id, the stream correlation token and the
/// action so that acquisition, use and release threads can be compared externally. Calls
/// happen only during stream setup and teardown, never in the audio callback path.
pub(crate) fn com_trace(token: usize, action: &str) {
    if std::env::var_os("CPAL_WASAPI_COM_TRACE").is_some() {
        eprintln!(
            "[cpal-wasapi-com] thread={:?} stream={:#x} {}",
            std::thread::current().id(),
            token,
            action
        );
    }
}

const DEFAULT_CHANGED: u8 = 1;
const CHECK_AVAILABILITY: u8 = 2;

struct NotificationSignal {
    event: SendEventHandle,
    pending: AtomicU8,
}

impl NotificationSignal {
    fn notify(&self, reason: u8) {
        self.pending.fetch_or(reason, Ordering::Release);
        // SAFETY: the callback retains this event. On failure the worker can
        // still observe the reason on its next audio or command wakeup.
        let _ = unsafe { Threading::SetEvent(self.event.0) };
    }
}

/// Created, queried and unregistered on the stream owner thread only.
struct DefaultDeviceMonitor {
    flow: Audio::EDataFlow,
    enumerator: Audio::IMMDeviceEnumerator,
    client: Audio::IMMNotificationClient,
    signal: Arc<NotificationSignal>,
}

impl DefaultDeviceMonitor {
    /// Creates a monitor whose COM objects live on the calling thread.
    ///
    /// The enumerator is created fresh here rather than shared from the process-wide
    /// cache: the cached enumerator is STA-bound to whichever thread first enumerated
    /// devices, and registering/unregistering it from the stream thread would be a
    /// cross-thread COM access.
    pub fn new(flow: Audio::EDataFlow) -> Result<Self, Error> {
        crate::host::com::com_initialized();
        let enumerator: Audio::IMMDeviceEnumerator = unsafe {
            windows::Win32::System::Com::CoCreateInstance(
                &Audio::MMDeviceEnumerator,
                None,
                windows::Win32::System::Com::CLSCTX_ALL,
            )
            .map_err(Error::from)?
        };
        let event =
            unsafe { Threading::CreateEventW(None, false, false, None).map_err(Error::from)? };

        let signal = Arc::new(NotificationSignal {
            event: SendEventHandle(event),
            pending: AtomicU8::new(0),
        });
        let client: Audio::IMMNotificationClient = DefaultDeviceNotificationImpl {
            flow,
            signal: signal.clone(),
        }
        .into();

        unsafe {
            enumerator
                .RegisterEndpointNotificationCallback(&client)
                .map_err(Error::from)?;
        }

        Ok(Self {
            flow,
            enumerator,
            client,
            signal,
        })
    }

    fn take_change(&self) -> Option<Error> {
        let reasons = self.signal.pending.swap(0, Ordering::Acquire);
        if reasons == 0 {
            return None;
        }
        // SAFETY: use our own enumerator, never the process-wide cache or a
        // notification thread. A removal alone may be for an unrelated device.
        let current = unsafe {
            self.enumerator
                .GetDefaultAudioEndpoint(self.flow, Audio::eConsole)
        };
        match current {
            Err(_) => Some(ErrorKind::DeviceNotAvailable.into()),
            Ok(_) if reasons & DEFAULT_CHANGED != 0 => Some(ErrorKind::StreamInvalidated.into()),
            Ok(_) => None,
        }
    }
}

impl Drop for DefaultDeviceMonitor {
    fn drop(&mut self) {
        // Registration does not own a COM reference. If unregister fails we
        // cannot safely free the callback OR its event. Retain a reference
        // for process lifetime rather than risk a late call into freed memory.
        unsafe {
            if self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
                .is_err()
            {
                std::mem::forget(self.client.clone());
            }
        }
    }
}

#[windows::core::implement(Audio::IMMNotificationClient)]
struct DefaultDeviceNotificationImpl {
    flow: Audio::EDataFlow,
    signal: Arc<NotificationSignal>,
}

impl Audio::IMMNotificationClient_Impl for DefaultDeviceNotificationImpl_Impl {
    fn OnDefaultDeviceChanged(
        &self,
        flow: Audio::EDataFlow,
        role: Audio::ERole,
        _pwstrdefaultdeviceid: &windows::core::PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == self.flow && role == Audio::eConsole {
            self.signal.notify(DEFAULT_CHANGED);
        }
        Ok(())
    }

    fn OnDeviceStateChanged(
        &self,
        _pwstrdeviceid: &windows::core::PCWSTR,
        dwnewstate: Audio::DEVICE_STATE,
    ) -> windows::core::Result<()> {
        // `DEVICE_STATE_UNPLUGGED`: physical jack disconnected; endpoint still exists in the
        // collection but produces no audio. `OnDeviceRemoved` does *not* fire for this state.
        // `DEVICE_STATE_NOTPRESENT`: hardware absent; endpoint may persist as a ghost record.
        // `DEVICE_STATE_DISABLED`: device was manually disabled by the user.
        let is_unavailable = dwnewstate == Audio::DEVICE_STATE_DISABLED
            || dwnewstate == Audio::DEVICE_STATE_NOTPRESENT
            || dwnewstate == Audio::DEVICE_STATE_UNPLUGGED;
        if is_unavailable {
            self.signal.notify(CHECK_AVAILABILITY);
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &windows::core::PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &windows::core::PCWSTR) -> windows::core::Result<()> {
        self.signal.notify(CHECK_AVAILABILITY);
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &windows::core::PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

pub struct Stream {
    /// The high-priority audio processing thread calling callbacks.
    /// Option used for moving out in destructor.
    ///
    /// TODO: Actually set the thread priority.
    thread: Option<JoinHandle<()>>,

    // Commands processed by the `run()` method that is currently running.
    // `pending_scheduled_event` must be signalled whenever a command is added here, so that it
    // will get picked up.
    commands: Sender<Command>,

    // This event is signalled after a new entry is added to `commands`, so that the `run()`
    // method can be notified.
    pending_scheduled_event: Arc<SendEventHandle>,

    // Callback size in frames.
    period_frames: FrameCount,

    // QueryPerformanceFrequency result, cached at construction (constant for the system lifetime).
    qpc_frequency: u64,

    // Latch that ensures no callbacks fire before the caller receives the `Stream` handle.
    latch: Latch,
}

// SAFETY: Windows Event HANDLEs are safe to send between threads - they are designed for
// synchronization. All fields of Stream are Send:
// - JoinHandle<()> is Send
// - Sender<Command> is Send
// - Foundation::HANDLE is Send (Windows synchronization primitive)
// - Latch is Send
// See: https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createeventa
unsafe impl Send for Stream {}

// SAFETY: Windows Event HANDLEs are safe to access from multiple threads simultaneously.
// All synchronization operations (SetEvent, WaitForSingleObject) are thread-safe.
// All fields of Stream are Sync:
// - JoinHandle<()> is Sync
// - Sender<Command> is Sync (uses internal synchronization)
// - Foundation::HANDLE for event objects supports concurrent access
// - Latch is Sync
// The audio thread owns all COM objects, so no cross-thread COM access occurs.
unsafe impl Sync for Stream {}

// Compile-time assertion that Stream is Send and Sync
crate::assert_stream_send!(Stream);
crate::assert_stream_sync!(Stream);

struct RunContext {
    // Streams that have been created in this event loop.
    stream: StreamInner,

    // Handles corresponding to the `event` field of each element of `voices`. Must always be in
    // sync with `voices`, except that the first element is always `pending_scheduled_event`.
    handles: Vec<Foundation::HANDLE>,

    commands: Receiver<Command>,

    // Keep the event alive through the last wait, including self-drop.
    _command_event: Arc<SendEventHandle>,

    // Present for default-device streams. Owned by the worker thread so that the
    // notification client is unregistered and the enumerator released on the same
    // thread that created them.
    monitor: Option<DefaultDeviceMonitor>,
}

pub enum Command {
    PlayStream,
    PauseStream,
    Terminate,
}

/// Send wrapper for a Win32 event handle moved into the worker thread.
///
/// Event handles are kernel synchronization objects explicitly designed for cross-thread
/// use (the same justification as the pre-existing `unsafe impl Send for Stream`); unlike
/// COM interfaces they carry no thread affinity.
struct SendEventHandle(Foundation::HANDLE);
unsafe impl Send for SendEventHandle {}
// SAFETY: concurrent signaling and waiting are supported. Both owners keep
// a strong reference across the syscall, so the handle cannot be recycled.
unsafe impl Sync for SendEventHandle {}

impl Drop for SendEventHandle {
    fn drop(&mut self) {
        // SAFETY: this wrapper is the single owner of a CreateEvent handle.
        unsafe {
            let _ = Foundation::CloseHandle(self.0);
        }
    }
}

pub enum AudioClientFlow {
    Render {
        render_client: Audio::IAudioRenderClient,
    },
    Capture {
        capture_client: Audio::IAudioCaptureClient,
    },
}

pub struct StreamInner {
    pub audio_client: Audio::IAudioClient,
    pub audio_clock: Audio::IAudioClock,
    pub client_flow: AudioClientFlow,
    // Event that is signalled by WASAPI whenever audio data must be written.
    pub event: Foundation::HANDLE,
    // True if the stream is currently playing. False if paused.
    pub playing: bool,
    // Capture frames delivered since the most recent `IAudioClient::Start`.
    // WASAPI sets AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY not only on real
    // client overruns but also during the audio-engine startup transient,
    // which empirically spans the first few dozen milliseconds of a freshly
    // started shared-mode capture stream (observed ~27 ms on Realtek
    // hardware, deterministically, at any system load). The existing
    // `device_position != 0` guard only covers the very first GetBuffer
    // call, so the transient still surfaces as a spurious xrun on every
    // stream start. During the first 100 ms of delivered audio, count
    // ambiguous flags but report confirmed forward gaps immediately;
    // genuine mid-stream overruns after
    // that point are still reported. Worker-thread confined, hence Cell.
    pub capture_frames_since_start: Cell<u64>,
    pub capture_expected_position: Cell<Option<u64>>,
    // Number of frames of audio data in the underlying buffer allocated by WASAPI.
    pub max_frames_in_buffer: FrameCount,
    // Callback size in frames.
    pub period_frames: FrameCount,
    // Number of bytes that each frame occupies.
    pub bytes_per_frame: u16,
    // The configuration with which the stream was created.
    pub config: StreamConfig,
    // The sample format with which the stream was created.
    pub sample_format: SampleFormat,
    // Hardware pipeline latency.
    pub stream_latency: Duration,
}

impl Stream {
    /// Creates an input stream whose WASAPI COM objects are owned entirely by the
    /// audio worker thread.
    ///
    /// `init` performs client activation, `IAudioClient::Initialize`, `SetEventHandle`
    /// and every `GetService` call. It runs on the worker thread, so the capture client,
    /// audio clock and audio client are acquired, used and released on one thread, as
    /// Microsoft's `IAudioClient::GetService` contract requires. Initialization success
    /// or failure is reported back before this constructor returns.
    pub(crate) fn new_input<D, I>(
        init: I,
        mut data_callback: D,
        error_callback: ErrorCallbackArc,
        default_device_flow: Option<Audio::EDataFlow>,
    ) -> Result<Stream, Error>
    where
        D: FnMut(&Data, &InputCallbackInfo) + Send + 'static,
        I: FnOnce() -> Result<StreamInner, Error> + Send + 'static,
    {
        let pending_scheduled_event = unsafe {
            Threading::CreateEventA(None, false, false, windows::core::PCSTR(ptr::null()))
        }
        .map_err(Error::from)?;
        let pending_scheduled_event = Arc::new(SendEventHandle(pending_scheduled_event));
        let (tx, rx) = channel();
        let (init_tx, init_rx) = channel();

        let mut qpc_frequency: i64 = 0;
        unsafe {
            Performance::QueryPerformanceFrequency(&mut qpc_frequency)
                .expect("QueryPerformanceFrequency failed");
            debug_assert_ne!(qpc_frequency, 0, "QueryPerformanceFrequency returned zero");
        }

        // The latch is released just before the `Stream` is returned so the worker cannot fire any
        // callbacks before the caller has the handle.
        let mut latch = Latch::new();
        let waiter = latch.waiter();

        let worker_event = Arc::clone(&pending_scheduled_event);
        let thread = thread::Builder::new()
            .name("cpal_wasapi_in".to_owned())
            .spawn(move || {
                // Rebind first so the closure captures the whole Send wrapper rather
                // than the raw handle field (edition-2021 disjoint capture).
                let worker_event = worker_event;
                let pending_scheduled_event = worker_event.0;
                // COM is initialized on this thread before any interface use and balanced
                // by the thread-local guard when the thread exits.
                crate::host::com::com_initialized();

                // Activation, Initialize, SetEventHandle and GetService all happen here, on
                // the thread that will use and eventually release every interface.
                let stream_inner = match init() {
                    Ok(inner) => inner,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };
                let token = stream_inner.event.0 as usize;
                com_trace(token, "input client, services and clock acquired");

                // The default-device monitor registers its notification client from this
                // thread with a freshly created enumerator; both are unregistered and
                // released here when the run context drops. A monitor failure aborts the
                // stream construction, matching the previous builder-thread behaviour.
                let monitor = match default_device_flow {
                    Some(flow) => match DefaultDeviceMonitor::new(flow) {
                        Ok(monitor) => Some(monitor),
                        Err(err) => {
                            drop(stream_inner);
                            com_trace(
                                token,
                                "input client and services released (monitor init failed)",
                            );
                            let _ = init_tx.send(Err(err));
                            return;
                        }
                    },
                    None => None,
                };

                let period_frames = stream_inner.period_frames;
                if init_tx.send(Ok(period_frames)).is_err() {
                    // The caller abandoned construction; drop everything here, on the
                    // owner thread, before exiting.
                    drop(stream_inner);
                    drop(monitor);
                    com_trace(token, "input client and services released (abandoned)");
                    return;
                }

                let mut handles = vec![pending_scheduled_event, stream_inner.event];
                if let Some(ref monitor) = monitor {
                    handles.push(monitor.signal.event.0);
                }
                let run_context = RunContext {
                    handles,
                    stream: stream_inner,
                    commands: rx,
                    _command_event: worker_event,
                    monitor,
                };

                waiter.wait();
                run_input(run_context, &mut data_callback, &error_callback);
                com_trace(token, "input client and services released on owner thread");
            })
            .map_err(|e| {
                Error::with_message(
                    ErrorKind::ResourceExhausted,
                    format!("Failed to create audio thread: {e}"),
                )
            })?;

        // Block until the worker reports initialization. A disconnected channel means the
        // worker panicked before reporting; treat it as a backend failure.
        let period_frames = match init_rx.recv() {
            Ok(Ok(period_frames)) => period_frames,
            Ok(Err(err)) => {
                let _ = thread.join();
                return Err(err);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(Error::with_message(
                    ErrorKind::BackendError,
                    "Audio worker failed during initialization",
                ));
            }
        };

        latch.add_thread(thread.thread().clone());
        let stream = Stream {
            thread: Some(thread),
            commands: tx,
            pending_scheduled_event,
            period_frames,
            qpc_frequency: qpc_frequency as u64,
            latch,
        };
        Ok(stream)
    }

    /// Creates an output stream whose WASAPI COM objects are owned entirely by the
    /// audio worker thread. See [`Stream::new_input`] for the ownership contract.
    pub(crate) fn new_output<D, I>(
        init: I,
        mut data_callback: D,
        error_callback: ErrorCallbackArc,
        default_device_flow: Option<Audio::EDataFlow>,
    ) -> Result<Stream, Error>
    where
        D: FnMut(&mut Data, &OutputCallbackInfo) + Send + 'static,
        I: FnOnce() -> Result<StreamInner, Error> + Send + 'static,
    {
        let pending_scheduled_event = unsafe {
            Threading::CreateEventA(None, false, false, windows::core::PCSTR(ptr::null()))
        }
        .map_err(Error::from)?;
        let pending_scheduled_event = Arc::new(SendEventHandle(pending_scheduled_event));
        let (tx, rx) = channel();
        let (init_tx, init_rx) = channel();

        let mut qpc_frequency: i64 = 0;
        unsafe {
            Performance::QueryPerformanceFrequency(&mut qpc_frequency)
                .expect("QueryPerformanceFrequency failed");
            debug_assert_ne!(qpc_frequency, 0, "QueryPerformanceFrequency returned zero");
        }

        // The latch is released just before the `Stream` is returned so the worker cannot fire any
        // callbacks before the caller has the handle.
        let mut latch = Latch::new();
        let waiter = latch.waiter();

        let worker_event = Arc::clone(&pending_scheduled_event);
        let thread = thread::Builder::new()
            .name("cpal_wasapi_out".to_owned())
            .spawn(move || {
                // Rebind first so the closure captures the whole Send wrapper rather
                // than the raw handle field (edition-2021 disjoint capture).
                let worker_event = worker_event;
                let pending_scheduled_event = worker_event.0;
                // COM is initialized on this thread before any interface use and balanced
                // by the thread-local guard when the thread exits.
                crate::host::com::com_initialized();

                // Activation, Initialize, SetEventHandle and GetService all happen here, on
                // the thread that will use and eventually release every interface.
                let stream_inner = match init() {
                    Ok(inner) => inner,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };
                let token = stream_inner.event.0 as usize;
                com_trace(token, "output client, services and clock acquired");

                // See new_input: monitor creation on this thread, fatal on failure.
                let monitor = match default_device_flow {
                    Some(flow) => match DefaultDeviceMonitor::new(flow) {
                        Ok(monitor) => Some(monitor),
                        Err(err) => {
                            drop(stream_inner);
                            com_trace(
                                token,
                                "output client and services released (monitor init failed)",
                            );
                            let _ = init_tx.send(Err(err));
                            return;
                        }
                    },
                    None => None,
                };

                let period_frames = stream_inner.period_frames;
                if init_tx.send(Ok(period_frames)).is_err() {
                    drop(stream_inner);
                    drop(monitor);
                    com_trace(token, "output client and services released (abandoned)");
                    return;
                }

                let mut handles = vec![pending_scheduled_event, stream_inner.event];
                if let Some(ref monitor) = monitor {
                    handles.push(monitor.signal.event.0);
                }
                let run_context = RunContext {
                    handles,
                    stream: stream_inner,
                    commands: rx,
                    _command_event: worker_event,
                    monitor,
                };

                waiter.wait();
                run_output(run_context, &mut data_callback, &error_callback);
                com_trace(token, "output client and services released on owner thread");
            })
            .map_err(|e| {
                Error::with_message(
                    ErrorKind::ResourceExhausted,
                    format!("Failed to create audio thread: {e}"),
                )
            })?;

        // Block until the worker reports initialization. A disconnected channel means the
        // worker panicked before reporting; treat it as a backend failure.
        let period_frames = match init_rx.recv() {
            Ok(Ok(period_frames)) => period_frames,
            Ok(Err(err)) => {
                let _ = thread.join();
                return Err(err);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(Error::with_message(
                    ErrorKind::BackendError,
                    "Audio worker failed during initialization",
                ));
            }
        };

        latch.add_thread(thread.thread().clone());
        let stream = Stream {
            thread: Some(thread),
            commands: tx,
            pending_scheduled_event,
            period_frames,
            qpc_frequency: qpc_frequency as u64,
            latch,
        };
        Ok(stream)
    }

    /// Releases the latch so the worker thread can begin processing audio callbacks.
    pub(crate) fn signal_ready(&self) {
        self.latch.release();
    }

    fn push_command(&self, command: Command) -> Result<(), Error> {
        let invalidated = || {
            Error::with_message(
                ErrorKind::StreamInvalidated,
                "Stream command channel closed",
            )
        };
        self.commands.send(command).map_err(|_| invalidated())?;
        unsafe {
            Threading::SetEvent(self.pending_scheduled_event.0).map_err(|_| invalidated())?;
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        // Release the latch in case the stream is dropped before signal_ready() was called.
        self.signal_ready();

        let _ = self.push_command(Command::Terminate);
        if let Some(handle) = self.thread.take() {
            // Prevent self-join: Terminate was sent; the thread exits after the current callback
            // returns. The last owner closes the command event after both
            // signaling and waiting have finished, regardless of exit order.
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

impl StreamTrait for Stream {
    fn play(&self) -> Result<(), Error> {
        self.push_command(Command::PlayStream)
    }

    fn pause(&self) -> Result<(), Error> {
        self.push_command(Command::PauseStream)
    }

    fn now(&self) -> StreamInstant {
        let mut counter: i64 = 0;
        unsafe {
            Performance::QueryPerformanceCounter(&mut counter)
                .expect("QueryPerformanceCounter failed");
        }
        // Convert to 100-nanosecond units first, matching the precision of WASAPI QPCPosition
        // values delivered to callbacks. This keeps `now()` on the same 100 ns grid as
        // callback/capture/playback instants, avoiding false sub-100 ns deltas.
        let units_100ns = counter as u128 * 10_000_000 / self.qpc_frequency as u128;
        let nanos = units_100ns * 100;
        StreamInstant::new(
            (nanos / 1_000_000_000) as u64,
            (nanos % 1_000_000_000) as u32,
        )
    }

    fn buffer_size(&self) -> Result<FrameCount, Error> {
        Ok(self.period_frames)
    }
}

impl Drop for StreamInner {
    fn drop(&mut self) {
        unsafe {
            let _ = Foundation::CloseHandle(self.event);
        }
    }
}

// Process any pending commands that are queued within the `RunContext`.
// Returns `true` if the loop should continue running, `false` if it should terminate.
fn process_commands(run_context: &mut RunContext) -> Result<bool, Error> {
    // Process the pending commands.
    for command in run_context.commands.try_iter() {
        match command {
            Command::PlayStream => unsafe {
                if !run_context.stream.playing {
                    run_context
                        .stream
                        .audio_client
                        .Start()
                        .context("Failed to start audio client")?;
                    run_context.stream.capture_frames_since_start.set(0);
                    run_context.stream.capture_expected_position.set(None);
                    run_context.stream.playing = true;
                }
            },
            Command::PauseStream => unsafe {
                if run_context.stream.playing {
                    run_context
                        .stream
                        .audio_client
                        .Stop()
                        .context("Failed to stop audio client")?;
                    run_context.stream.playing = false;
                }
            },
            Command::Terminate => {
                return Ok(false);
            }
        }
    }

    Ok(true)
}
// Wait for any of the given handles to be signalled.
//
// Returns the index of the `handle` that was signalled, or an `Err` if
// `WaitForMultipleObjectsEx` fails.
//
// This is called when the `run` thread is ready to wait for the next event. The
// next event might be some command submitted by the user (the first handle) or
// might indicate that one of the streams is ready to deliver or receive audio.
fn wait_for_handle_signal(handles: &[Foundation::HANDLE]) -> Result<usize, Error> {
    debug_assert!(handles.len() <= SystemServices::MAXIMUM_WAIT_OBJECTS as usize);
    let result = unsafe {
        Threading::WaitForMultipleObjectsEx(
            handles,
            false,               // Don't wait for all, just wait for the first
            Threading::INFINITE, // TODO: allow setting a timeout
            false,               // irrelevant parameter here
        )
    };
    if result == Foundation::WAIT_FAILED {
        return Err(Error::with_message(
            ErrorKind::StreamInvalidated,
            "Failed to wait for audio event",
        ));
    }
    // Notifying the corresponding task handler.
    let handle_idx = (result.0 - WAIT_OBJECT_0.0) as usize;
    Ok(handle_idx)
}

// Get the number of available frames that are available for writing/reading.
#[inline]
fn get_available_frames(stream: &StreamInner) -> Result<FrameCount, Error> {
    unsafe {
        let padding = stream
            .audio_client
            .GetCurrentPadding()
            .context("Failed to get current padding")?;
        Ok(stream.max_frames_in_buffer - padding)
    }
}

fn run_input(
    mut run_ctxt: RunContext,
    data_callback: &mut dyn FnMut(&Data, &InputCallbackInfo),
    error_callback: &ErrorCallbackArc,
) {
    // Allocate before promotion and before starting capture. Align for all
    // WASAPI formats. SILENT packets need not supply usable sample bytes.
    let stream = &run_ctxt.stream;
    let Some(bytes) =
        (stream.max_frames_in_buffer as usize).checked_mul(stream.bytes_per_frame as usize)
    else {
        emit_error(error_callback, ErrorKind::InvalidInput.into());
        return;
    };
    let mut scratch = vec![0u64; bytes.div_ceil(size_of::<u64>())];
    // SAFETY: initialized storage at least `bytes` long; scratch isn't used
    // elsewhere while this slice is live.
    let scratch_buffer = unsafe { slice::from_raw_parts_mut(scratch.as_mut_ptr().cast(), bytes) };

    #[cfg(feature = "realtime")]
    let _mmcss = match boost_current_thread_priority(
        run_ctxt.stream.period_frames,
        run_ctxt.stream.config.sample_rate,
    ) {
        Ok(handle) => MmcssDemote(handle),
        Err(err) => {
            emit_error(error_callback, err);
            MmcssDemote(None)
        }
    };

    loop {
        match process_commands_and_await_signal(&mut run_ctxt, error_callback) {
            ControlFlow::Break(()) => break,
            ControlFlow::Continue(false) => continue,
            ControlFlow::Continue(true) => {}
        }
        let capture_client = match run_ctxt.stream.client_flow {
            AudioClientFlow::Capture { ref capture_client } => capture_client,
            _ => unreachable!(),
        };
        if let Err(err) = process_input(
            &run_ctxt.stream,
            capture_client,
            data_callback,
            error_callback,
            scratch_buffer,
        ) {
            emit_error(error_callback, err);
            break;
        }
    }
}

fn run_output(
    mut run_ctxt: RunContext,
    data_callback: &mut dyn FnMut(&mut Data, &OutputCallbackInfo),
    error_callback: &ErrorCallbackArc,
) {
    #[cfg(feature = "realtime")]
    let _mmcss = match boost_current_thread_priority(
        run_ctxt.stream.period_frames,
        run_ctxt.stream.config.sample_rate,
    ) {
        Ok(handle) => MmcssDemote(handle),
        Err(err) => {
            emit_error(error_callback, err);
            MmcssDemote(None)
        }
    };

    // The clock frequency is constant for the stream's lifetime.
    let clock_frequency = match unsafe { run_ctxt.stream.audio_clock.GetFrequency() }
        .context("Failed to get audio clock frequency")
    {
        Ok(0) => {
            emit_error(
                error_callback,
                Error::with_message(
                    ErrorKind::BackendError,
                    "IAudioClock::GetFrequency returned zero",
                ),
            );
            return;
        }
        Ok(frequency) => frequency,
        Err(err) => {
            emit_error(error_callback, err);
            return;
        }
    };
    let mut frames_written: u64 = 0;

    loop {
        match process_commands_and_await_signal(&mut run_ctxt, error_callback) {
            ControlFlow::Break(()) => break,
            ControlFlow::Continue(false) => continue,
            ControlFlow::Continue(true) => {}
        }
        let render_client = match run_ctxt.stream.client_flow {
            AudioClientFlow::Render { ref render_client } => render_client,
            _ => unreachable!(),
        };
        if let Err(err) = process_output(
            &run_ctxt.stream,
            render_client,
            data_callback,
            clock_frequency,
            &mut frames_written,
        ) {
            emit_error(error_callback, err);
            break;
        }
    }
}

/// Attempts to elevate the current thread to real-time or high-priority scheduling.
#[cfg(feature = "realtime")]
fn boost_current_thread_priority(
    period_frames: FrameCount,
    sample_rate: SampleRate,
) -> Result<Option<audio_thread_priority::RtPriorityHandle>, Error> {
    match audio_thread_priority::promote_current_thread_to_real_time(period_frames, sample_rate) {
        Ok(handle) => Ok(Some(handle)),
        Err(mmc) => unsafe {
            let thread_handle = Threading::GetCurrentThread();
            match Threading::SetThreadPriority(
                thread_handle,
                Threading::THREAD_PRIORITY_TIME_CRITICAL,
            ) {
                Ok(()) => Ok(None),
                Err(fallback) => Err(Error::with_message(
                    ErrorKind::RealtimeDenied,
                    format!(
                        "Failed to promote audio thread to real-time priority \
                         (MMCSS: {mmc}; SetThreadPriority: {fallback})"
                    ),
                )),
            }
        },
    }
}

/// Demotes the worker thread on scope exit, which also closes the MMCSS task
/// handle: `AvSetMmThreadCharacteristicsW` returns one kernel handle per call
/// and only `AvRevertMmThreadCharacteristics` releases it. `RtPriorityHandle`
/// has no `Drop` of its own, so without this guard every stream worker thread
/// leaks one process handle on exit (RizzDAW patch: upstream cpal 0.18.2 has
/// the same defect; reported as normal-path handle growth in repeated stream
/// cycles). Runs once per worker thread at teardown, never in the callback.
#[cfg(feature = "realtime")]
struct MmcssDemote(Option<audio_thread_priority::RtPriorityHandle>);

#[cfg(feature = "realtime")]
impl Drop for MmcssDemote {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = audio_thread_priority::demote_current_thread_from_real_time(handle);
        }
    }
}

fn process_commands_and_await_signal(
    run_context: &mut RunContext,
    error_callback: &ErrorCallbackArc,
) -> ControlFlow<(), bool> {
    // Process queued commands.
    match process_commands(run_context) {
        Ok(true) => (),
        Ok(false) => return ControlFlow::Break(()),
        Err(err) => {
            emit_error(error_callback, err);
            return ControlFlow::Break(());
        }
    };

    if let Some(change) = run_context
        .monitor
        .as_ref()
        .and_then(DefaultDeviceMonitor::take_change)
    {
        emit_error(error_callback, change);
    }

    // Wait for any of the handles to be signalled.
    let handle_idx = match wait_for_handle_signal(&run_context.handles) {
        Ok(idx) => idx,
        Err(err) => {
            emit_error(error_callback, err);
            return ControlFlow::Break(());
        }
    };

    // Handle layout: 0 = pending_scheduled_event (commands), 1 = WASAPI audio event,
    // 2+ = default-device change event (only present for default-device streams).
    // Continue(true)  = audio event fired, proceed to process audio this iteration.
    // Continue(false) = command or device-change event, loop around and wait again.
    if handle_idx >= 2 {
        // Read coalesced reasons exactly once at the top of the next turn.
        return ControlFlow::Continue(false);
    }
    ControlFlow::Continue(handle_idx != 0)
}

// The loop for processing pending input data.
fn process_input(
    stream: &StreamInner,
    capture_client: &Audio::IAudioCaptureClient,
    data_callback: &mut dyn FnMut(&Data, &InputCallbackInfo),
    error_callback: &ErrorCallbackArc,
    scratch_buffer: &mut [u8],
) -> Result<(), Error> {
    unsafe {
        // Get the available data in the shared buffer.
        loop {
            let mut buffer: *mut u8 = ptr::null_mut();
            let mut flags = 0;
            let mut frames_available = match capture_client.GetNextPacketSize() {
                Ok(0) => return Ok(()),
                Ok(f) => f,
                Err(err) => return Err(Error::from(err)),
            };
            let mut qpc_position: u64 = 0;
            let mut device_position: u64 = 0;
            capture_client.GetBuffer(
                &mut buffer,
                &mut frames_available,
                &mut flags,
                Some(&mut device_position),
                Some(&mut qpc_position),
            )?;
            // AUDCLNT_S_BUFFER_EMPTY is a success HRESULT. There is no
            // acquired packet and the other out-parameters may be untouched.
            if frames_available == 0 {
                return Ok(());
            }
            let packet =
                super::packet::Packet::new(|_| capture_client.ReleaseBuffer(frames_available));
            let since_start = stream.capture_frames_since_start.get();
            let position = (flags & Audio::AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 == 0)
                .then_some(device_position);
            let expected = stream
                .capture_expected_position
                .replace(position.and_then(|p| p.checked_add(u64::from(frames_available))));
            if flags & Audio::AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0
                && crate::capture_start::report_discontinuity(
                    since_start,
                    stream.config.sample_rate,
                    expected,
                    position,
                )
            {
                let _ = try_emit_error(error_callback, ErrorKind::Xrun.into());
            }
            stream
                .capture_frames_since_start
                .set(since_start.saturating_add(u64::from(frames_available)));

            let byte_count = (frames_available as usize)
                .checked_mul(stream.bytes_per_frame as usize)
                .ok_or(ErrorKind::BackendError)?;
            let scratch = scratch_buffer
                .get_mut(..byte_count)
                .ok_or(ErrorKind::BackendError)?;
            let data = if flags & Audio::AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                fill_equilibrium(scratch, stream.sample_format);
                scratch.as_mut_ptr().cast()
            } else if buffer.is_null() {
                return Err(ErrorKind::BackendError.into());
            } else if stream.sample_format == SampleFormat::I24 {
                // WASAPI stores i24 in the upper bits
                let source_data =
                    slice::from_raw_parts(buffer.cast(), byte_count / size_of::<i32>());
                // use a scratch buffer since the capture buffer isn't meant to be written
                let dst = slice::from_raw_parts_mut(
                    scratch.as_mut_ptr().cast::<i32>(),
                    source_data.len(),
                );
                dst.copy_from_slice(source_data);
                for sample in dst.iter_mut() {
                    // On signed integers, >> is an arithmetic shift,
                    // which ensures the correct upper bits get shifted in
                    *sample >>= 8;
                }

                dst.as_mut_ptr().cast()
            } else {
                buffer.cast()
            };

            let len = byte_count / stream.sample_format.sample_size();
            let data = Data::from_parts(data, len, stream.sample_format);

            // The `qpc_position` is in 100 nanosecond units. Convert it to nanoseconds.
            let timestamp = input_timestamp(stream, qpc_position)?;
            let info = InputCallbackInfo { timestamp };
            data_callback(&data, &info);

            // Release the buffer.
            packet
                .finish()
                .context("Failed to release capture buffer")?;
        }
    }
}

// The loop for writing output data.
fn process_output(
    stream: &StreamInner,
    render_client: &Audio::IAudioRenderClient,
    data_callback: &mut dyn FnMut(&mut Data, &OutputCallbackInfo),
    clock_frequency: u64,
    frames_written: &mut u64,
) -> Result<(), Error> {
    // The number of frames available for writing.
    let frames_available = match get_available_frames(stream)? {
        0 => return Ok(()), // TODO: Can this happen?
        n => n,
    };

    unsafe {
        let buffer = render_client.GetBuffer(frames_available)?;
        let packet = super::packet::Packet::new(|completed| {
            let flags = if completed {
                0
            } else {
                Audio::AUDCLNT_BUFFERFLAGS_SILENT.0 as u32
            };
            render_client.ReleaseBuffer(frames_available, flags)
        });
        if buffer.is_null() {
            return Err(ErrorKind::BackendError.into());
        }

        let byte_count = frames_available as usize * stream.bytes_per_frame as usize;
        let buffer_slice = std::slice::from_raw_parts_mut(buffer, byte_count);
        fill_equilibrium(buffer_slice, stream.sample_format);

        let data = buffer as *mut ();
        let len = byte_count / stream.sample_format.sample_size();
        let mut data = Data::from_parts(data, len, stream.sample_format);
        let sample_rate = stream.config.sample_rate;
        let timestamp = output_timestamp(stream, sample_rate, clock_frequency, *frames_written)?;
        let info = OutputCallbackInfo { timestamp };
        data_callback(&mut data, &info);

        if stream.sample_format == SampleFormat::I24 {
            // WASAPI stores i24 in the upper bits
            #[expect(
                clippy::cast_ptr_alignment,
                reason = "WASAPI guarantees the buffer to be aligned to a frame boundary"
            )]
            let buffer_slice_i32 = slice::from_raw_parts_mut(buffer.cast::<i32>(), len);
            for sample in buffer_slice_i32 {
                *sample <<= 8;
            }
        }

        packet.finish()?;

        *frames_written += frames_available as u64;
    }

    Ok(())
}

/// Reads the stream's `IAudioClock` in a single `GetPosition` call, returning the callback
/// [`StreamInstant`] together with the device position from that same snapshot.
#[inline]
fn clock_position(stream: &StreamInner) -> Result<(StreamInstant, u64), Error> {
    let mut position: u64 = 0;
    let mut qpc_position: u64 = 0;
    unsafe {
        stream
            .audio_clock
            .GetPosition(&mut position, Some(&mut qpc_position))
            .context("Failed to get clock position")?;
    };
    // The `qpc_position` is in 100-nanosecond units.
    let nanos = qpc_position as u128 * 100;
    let instant = StreamInstant::new(
        (nanos / 1_000_000_000) as u64,
        (nanos % 1_000_000_000) as u32,
    );
    Ok((instant, position))
}

/// Produce the input stream timestamp.
///
/// `buffer_qpc_position` is the `qpc_position` returned via the `GetBuffer` call on the capture
/// client. It represents the instant at which the first sample of the retrieved buffer was
/// captured.
#[inline]
fn input_timestamp(
    stream: &StreamInner,
    buffer_qpc_position: u64,
) -> Result<InputStreamTimestamp, Error> {
    // The `qpc_position` is in 100-nanosecond units.
    let nanos = buffer_qpc_position as u128 * 100;
    let capture = StreamInstant::new(
        (nanos / 1_000_000_000) as u64,
        (nanos % 1_000_000_000) as u32,
    );
    let (callback, _position) = clock_position(stream)?;
    Ok(InputStreamTimestamp { capture, callback })
}

/// Produce the output stream timestamp.
///
/// `sample_rate` is the rate at which audio frames are processed by the device.
///
/// `clock_frequency` is the device clock's constant tick rate, used to convert the reported clock
/// position into a played-out duration.
///
/// `frames_written` is the running total of frames submitted to the render buffer so far, used to
/// derive how much audio is buffered ahead of the device position.
#[inline]
fn output_timestamp(
    stream: &StreamInner,
    sample_rate: SampleRate,
    clock_frequency: u64,
    frames_written: u64,
) -> Result<OutputStreamTimestamp, Error> {
    let (callback, position) = clock_position(stream)?;
    // `buffered` is the amount of audio we've already submitted that has not yet been consumed by
    // the device at this instant; it determines when the next written frame will be heard.
    let consumed_nanos = position as u128 * 1_000_000_000 / clock_frequency as u128;
    let written_nanos = frames_written as u128 * 1_000_000_000 / sample_rate as u128;
    let buffered_nanos =
        u64::try_from(written_nanos.saturating_sub(consumed_nanos)).unwrap_or(u64::MAX);
    let buffered = Duration::from_nanos(buffered_nanos);

    let playback = callback + (buffered + stream.stream_latency);
    Ok(OutputStreamTimestamp { callback, playback })
}
