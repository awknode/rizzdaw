//! Headless instrument prints. A dedicated worker owns the CLAP instance
//! throughout. It also takes the symbolic audio-thread role exclusively during
//! start/process/stop (CLAP ext/thread-check.h). No live engine or editor.

use std::ffi::CString;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, atomic::Ordering, mpsc};
use std::time::{Duration, Instant};

use crate::instance::ports::Ports;
use crate::processor::PortBuffers;
use clack_extensions::audio_ports::HostAudioPorts;
use clack_extensions::latency::{HostLatency, PluginLatency};
use clack_extensions::params::HostParams;
use clack_extensions::state::{HostState, PluginState};
use clack_extensions::tail::{PluginTail, TailLength};
use clack_host::events::event_types::{NoteOffEvent, NoteOnEvent, ParamValueEvent};
use clack_host::events::io::InputEventBuffer;
use clack_host::prelude::*;
use rizz_core::time::{ConstantTempoMap, TempoBpm, Ticks, TimeMap};
use rizz_plugin::layout::Direction;

use crate::host::{HostFlags, HostMainThread, HostNotePorts, HostShared, host_info};
use crate::instance::load_entry;

mod parameters;
pub use parameters::{
    InstrumentChange, InstrumentParameter, MAX_INSTRUMENT_CHANGES, MAX_INSTRUMENT_PARAMETERS,
    instrument_parameters,
};

const BLOCK: usize = 512;
const TIMEOUT: Duration = Duration::from_secs(30);
const TIMEOUT_ERROR: &str = "Instrument render timed out";
mod vst_print;
const MAX_FRAMES: usize = 32_000_000;

/// Maximum opaque CLAP state size in either direction for a single print.
pub const MAX_INSTRUMENT_STATE_BYTES: usize = 8 * 1024 * 1024;
const STATE_LIMIT: &str = "CLAP instrument state exceeds 8 MiB";

/// Audio and the post-render patch from one successful stateful print.
#[derive(Debug)]
pub struct InstrumentPrint {
    /// Latency-compensated stereo samples, as in [`render_instrument`].
    pub frames: Vec<[f32; 2]>,
    /// Opaque bytes for the same trusted instrument only.
    pub state: Vec<u8>,
}

enum Patch {
    Default,
    Capture,
    Restore(Vec<u8>),
}

impl Patch {
    fn restore(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_INSTRUMENT_STATE_BYTES {
            return Err(STATE_LIMIT.into());
        }
        Ok(Self::Restore(bytes.to_vec()))
    }
}

// Fail closed even if a plugin ignores an error returned by clap_ostream.
#[derive(Default)]
struct StateWriter {
    bytes: Vec<u8>,
    overflow: bool,
}

impl Write for StateWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.overflow || buf.len() > MAX_INSTRUMENT_STATE_BYTES - self.bytes.len() {
            self.overflow = true;
            return Err(io::Error::other(STATE_LIMIT));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// Headless print hosts share the live host's native CLAP note dialect.
struct PrintHost;

impl HostHandlers for PrintHost {
    type Shared<'a> = HostShared;
    type MainThread<'a> = HostMainThread;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _: &HostShared) {
        builder
            .register::<HostNotePorts>()
            .register::<HostParams>()
            .register::<HostLatency>()
            .register::<HostState>()
            .register::<HostAudioPorts>();
    }
}

/// Render a trusted, headless CLAP instrument at its default settings.
/// Call from a non-RT worker: this blocks for up to 30 seconds. A timeout
/// cannot kill hung native code, and a crash can still terminate the process.
/// `path` must be an absolute path selected by the user, never project data.
///
/// Notes are (start, duration, key, velocity) at 960 PPQ. Native CLAP note
/// input zero receives channel 0. Print the stereo main or duplicate a lone mono main; optional ports
/// require main-only mode. Returns latency-compensated frames
/// covering at least the pattern and the release after the last note (up to
/// ten seconds; two seconds if the plugin provides no tail extension).
///
/// # Errors
/// Invalid input, unsupported plugin/layout, timeout, restart request, or
/// failure to load, activate or process the instrument.
pub fn render_instrument(
    path: &Path,
    plugin_id: &str,
    notes: &[(u32, u32, u8, u8)],
    length_ticks: u32,
    bpm: f64,
    rate: u32,
) -> Result<Vec<[f32; 2]>, String> {
    InstrumentSequence {
        notes,
        length_ticks,
        bpm,
        rate,
        changes: &[],
    }
    .render(path, plugin_id)
}

/// Like [`render_instrument`], but require CLAP state support. `None` starts
/// from defaults; `Some` restores the supplied bytes before activation. Both
/// capture state after deactivation on the instance's CLAP main thread.
/// Only pass trusted bytes for the explicitly selected plugin, never arbitrary
/// project data. Native code runs in this process; prefer an isolated child.
///
/// # Errors
/// As for [`render_instrument`], plus missing state support, failed restore or
/// capture, or state exceeding [`MAX_INSTRUMENT_STATE_BYTES`] in either direction.
pub fn render_instrument_with_state(
    path: &Path,
    plugin_id: &str,
    notes: &[(u32, u32, u8, u8)],
    length_ticks: u32,
    bpm: f64,
    rate: u32,
    state: Option<&[u8]>,
) -> Result<InstrumentPrint, String> {
    InstrumentSequence {
        notes,
        length_ticks,
        bpm,
        rate,
        changes: &[],
    }
    .render_with_state(path, plugin_id, state)
}

/// A note print with optional global parameter steps. Like [`render_instrument`],
/// these methods load trusted native code in this process. Use an isolated child.
pub struct InstrumentSequence<'a> {
    /// (start tick, duration in ticks, MIDI key, velocity), at 960 PPQ.
    pub notes: &'a [(u32, u32, u8, u8)],
    /// Pattern length in ticks.
    pub length_ticks: u32,
    /// Constant tempo in beats per minute.
    pub bpm: f64,
    /// Output sample rate in Hz.
    pub rate: u32,
    /// At most [`MAX_INSTRUMENT_CHANGES`]; ties use caller order before notes.
    pub changes: &'a [InstrumentChange],
}

impl InstrumentSequence<'_> {
    /// Print from defaults without requiring state support.
    ///
    /// # Errors
    /// As for [`render_instrument`], also rejects invalid or unsupported steps.
    pub fn render(&self, path: &Path, plugin_id: &str) -> Result<Vec<[f32; 2]>, String> {
        self.print(path, plugin_id, Patch::Default)
            .map(|p| p.frames)
    }

    /// Print from defaults or trusted matching bytes; capture post-print state.
    ///
    /// # Errors
    /// As for [`render_instrument_with_state`], also rejects invalid or unsupported steps.
    pub fn render_with_state(
        &self,
        path: &Path,
        plugin_id: &str,
        state: Option<&[u8]>,
    ) -> Result<InstrumentPrint, String> {
        let patch = state.map_or(Ok(Patch::Capture), Patch::restore)?;
        self.print(path, plugin_id, patch)
    }

    fn print(&self, path: &Path, plugin_id: &str, patch: Patch) -> Result<InstrumentPrint, String> {
        if !(1..=4096).contains(&self.notes.len()) {
            return Err("Expected 1–4096 notes".into());
        }
        parameters::validate(self.changes, self.length_ticks)?;
        let notes = self.notes.to_vec();
        let changes = self.changes.to_vec();
        let (length, bpm, rate) = (self.length_ticks, self.bpm, self.rate);
        worker(path, plugin_id, move |path, id, deadline| {
            let score = Score::new(&notes, length, bpm, rate, &changes)?;
            if id.as_bytes().starts_with(b"vst3:") {
                return vst_print::render(path, id, patch, score, deadline);
            }
            score.render(Prepared::open(path, id, patch)?, deadline)
        })
    }
}

fn worker<T: Send + 'static>(
    path: &Path,
    plugin_id: &str,
    task: impl FnOnce(&Path, &CString, Instant) -> Result<T, String>
    + Send
    + 'static
    + std::panic::UnwindSafe,
) -> Result<T, String> {
    if !path.is_absolute() || plugin_id.trim().is_empty() || plugin_id.len() > 4096 {
        return Err("Expected a trusted absolute module path and plugin ID".into());
    }
    let id = CString::new(plugin_id).map_err(|_| "Invalid plugin ID")?;
    let path = path.to_owned();
    let deadline = Instant::now() + TIMEOUT;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("instrument-print".into())
        .spawn(move || {
            let result = std::panic::catch_unwind(|| task(&path, &id, deadline))
                .unwrap_or_else(|_| Err("Instrument render panicked".into()));
            let _ = tx.send(result);
        })
        .map_err(|e| format!("Could not start instrument worker: {e}"))?;
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => TIMEOUT_ERROR,
            mpsc::RecvTimeoutError::Disconnected => "Instrument worker stopped",
        })?
}

enum Message {
    Parameter(ParamValueEvent),
    On(NoteOnEvent),
    Off(NoteOffEvent),
}

struct Edge {
    frame: usize,
    message: Message,
}

struct BlockEvents<'a>(&'a [Edge]);

impl InputEventBuffer for BlockEvents<'_> {
    fn len(&self) -> u32 {
        self.0.len() as u32
    }

    fn get(&self, index: u32) -> Option<&UnknownEvent> {
        Some(match &self.0.get(index as usize)?.message {
            Message::Parameter(e) => e.as_unknown(),
            Message::On(e) => e.as_unknown(),
            Message::Off(e) => e.as_unknown(),
        })
    }
}

struct Score {
    rate: u32,
    map: ConstantTempoMap,
    frames: usize,
    edges: Vec<Edge>,
}

impl Score {
    fn new(
        notes: &[(u32, u32, u8, u8)],
        length: u32,
        bpm: f64,
        rate: u32,
        changes: &[InstrumentChange],
    ) -> Result<Self, &'static str> {
        if !(8000..=384000).contains(&rate) || length == 0 {
            return Err("Expected positive length and a rate of 8000–384000 Hz");
        }
        let tempo = TempoBpm::new(bpm).map_err(|_| "Invalid instrument tempo")?;
        let map = ConstantTempoMap::new(tempo, rate).map_err(|_| "Invalid instrument rate")?;
        let frame = |ticks: u32| {
            usize::try_from(map.ticks_to_samples(Ticks(i64::from(ticks))).get())
                .map_err(|_| "Instrument time out of range")
        };
        let frames = frame(length)?;
        if !(1..=MAX_FRAMES).contains(&frames) {
            return Err("Invalid instrument render length");
        }
        let mut edges = Vec::with_capacity(2 * notes.len() + changes.len());
        for &(tick, id, normalized) in changes {
            let at = frame(tick)?;
            if at >= frames {
                return Err("Parameter change outside instrument print");
            }
            let id = ClapId::from_raw(id).ok_or("Invalid parameter ID")?;
            edges.push(Edge {
                frame: at,
                message: Message::Parameter(ParamValueEvent::new(
                    (at % BLOCK) as u32,
                    id,
                    Pckn::match_all(),
                    normalized,
                )),
            });
        }
        for (id, &(start, duration, key, velocity)) in notes.iter().enumerate() {
            let end = start.checked_add(duration).ok_or("Note end overflow")?;
            if end > length || key > 127 || !(1..=127).contains(&velocity) {
                return Err("Invalid instrument note");
            }
            let (on, off) = (frame(start)?, frame(end)?);
            if off <= on {
                return Err("Note must last at least one sample");
            }
            let address = Pckn::new(0u16, 0u16, u16::from(key), id as u32);
            edges.push(Edge {
                frame: on,
                message: Message::On(NoteOnEvent::new(
                    (on % BLOCK) as u32,
                    address,
                    f64::from(velocity) / 127.0,
                )),
            });
            edges.push(Edge {
                frame: off,
                message: Message::Off(NoteOffEvent::new((off % BLOCK) as u32, address, 0.0)),
            });
        }
        // Stable for same-frame parameter steps and chords. Release before retrigger.
        edges.sort_by_key(|e| {
            (
                e.frame,
                match e.message {
                    Message::Parameter(_) => 0,
                    Message::Off(_) => 1,
                    Message::On(_) => 2,
                },
            )
        });
        Ok(Self {
            rate,
            map,
            frames,
            edges,
        })
    }
}

struct Prepared {
    instance: PluginInstance<PrintHost>,
    flags: Arc<HostFlags>,
    state_ext: Option<PluginState>,
    ports: Ports,
}

impl Prepared {
    fn open(path: &Path, id: &CString, patch: Patch) -> Result<Self, String> {
        let entry = load_entry(path).map_err(|e| e.to_string())?;
        let factory = entry.get_plugin_factory().ok_or("No CLAP plugin factory")?;
        if !factory
            .plugin_descriptors()
            .any(|d| d.id() == Some(id.as_c_str()) && d.features().any(|f| f == c"instrument"))
        {
            return Err("CLAP instrument ID not found".into());
        }
        let flags = Arc::new(HostFlags::default());
        let mut instance = PluginInstance::<PrintHost>::new(
            |_| HostShared {
                flags: flags.clone(),
            },
            |_| HostMainThread {
                flags: flags.clone(),
            },
            &entry,
            id,
            &host_info().map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("CLAP instrument creation failed: {e}"))?;
        let handle = instance.plugin_handle();
        // State can affect ports, latency and tail. Inspect the restored
        // instance, never an assumed default configuration.
        let state_ext = match patch {
            Patch::Default => None,
            _ => {
                let ext = handle
                    .get_extension::<PluginState>()
                    .ok_or("CLAP instrument has no state extension")?;
                if let Patch::Restore(bytes) = patch {
                    ext.load(&handle, &mut bytes.as_slice())
                        .map_err(|_| "CLAP instrument rejected state")?;
                }
                Some(ext)
            }
        };
        let ports = Ports::print(&handle, &flags, BLOCK).map_err(|e| e.to_string())?;
        Ok(Self {
            instance,
            flags,
            state_ext,
            ports,
        })
    }
}

impl Score {
    fn render(
        mut self,
        mut prepared: Prepared,
        deadline: Instant,
    ) -> Result<InstrumentPrint, String> {
        let automated = self
            .edges
            .iter()
            .any(|e| matches!(e.message, Message::Parameter(_)));
        if automated {
            let params = prepared.parameters()?;
            parameters::resolve(&mut self.edges, &params)?;
        }
        let Prepared {
            mut instance,
            flags,
            state_ext,
            mut ports,
        } = prepared;
        let handle = instance.plugin_handle();
        let latency = handle.get_extension::<PluginLatency>();
        let tail = handle.get_extension::<PluginTail>();
        let config = PluginAudioConfiguration {
            sample_rate: f64::from(self.rate),
            min_frames_count: 1,
            max_frames_count: BLOCK as u32,
        };
        let mut audio: PluginAudioProcessor<_> = ports
            .activate(&mut instance, &flags, config, false)
            .map_err(|e| format!("CLAP instrument activation failed: {e}"))?
            .0
            .into();
        let latency = latency.map_or(0, |ext| ext.get(&instance.plugin_handle()));
        flags.latency_changed.store(false, Ordering::Release);
        let config = PrintConfig {
            automated,
            latency: latency as usize,
            tail,
            ports,
            deadline,
        };
        let result = self.process(&mut instance, &mut audio, &flags, config);
        instance.deactivate(audio.into_stopped());
        let frames = result?;
        let mut state = StateWriter::default();
        if let Some(ext) = state_ext {
            let saved = ext.save(&instance.plugin_handle(), &mut state);
            if state.overflow {
                return Err(STATE_LIMIT.into());
            }
            saved.map_err(|_| "CLAP instrument state capture failed")?;
        }
        Ok(InstrumentPrint {
            frames,
            state: state.bytes,
        })
    }

    fn process(
        &self,
        instance: &mut PluginInstance<PrintHost>,
        audio: &mut PluginAudioProcessor<PrintHost>,
        flags: &HostFlags,
        config: PrintConfig,
    ) -> Result<Vec<[f32; 2]>, &'static str> {
        let PrintConfig {
            automated,
            latency,
            tail,
            ports,
            deadline,
        } = config;
        let limit = self.rate as usize * 10;
        if latency > limit {
            return Err("Excessive CLAP instrument latency");
        }
        // Later automation in the silent part of the pattern still reaches
        // the plugin, but must not extend the note release or print length.
        let last = self
            .edges
            .iter()
            .rev()
            .find(|e| matches!(e.message, Message::Off(_)))
            .ok_or("No notes")?
            .frame;
        let mut out = Vec::new();
        out.try_reserve_exact(self.frames + limit)
            .map_err(|_| "Instrument render too large")?;
        let mut inputs = PortBuffers::new(&ports, Direction::Input, BLOCK);
        let mut outputs = PortBuffers::new(&ports, Direction::Output, BLOCK);
        let run = || -> Result<_, &'static str> {
            let started = audio
                .ensure_processing_started()
                .map_err(|_| "CLAP start processing failed")?;
            let mut pending = self.edges.as_slice();
            let mut pos = 0;
            // Even a zero-tail, zero-latency plugin must see a release exactly
            // at the pattern end, so schedule at least that one extra frame.
            let mut end = (self.frames + latency).max(last + 1);
            while pos < end {
                if Instant::now() >= deadline {
                    return Err(TIMEOUT_ERROR);
                }
                if HostFlags::take(&flags.callback) {
                    instance.call_on_main_thread_callback();
                }
                if flags.restart.load(Ordering::Acquire)
                    || flags.ports_invalid.load(Ordering::Acquire)
                    || (automated && flags.params_rescan.load(Ordering::Acquire))
                    || flags.latency_changed.load(Ordering::Acquire)
                {
                    return Err("CLAP instrument requested reconfiguration");
                }
                // Keep full blocks until the last event so precomputed local
                // timestamps remain valid. Only the tail may require more calls.
                let n = BLOCK.min(end - pos);
                let (current, rest) =
                    pending.split_at(pending.partition_point(|e| e.frame < pos + n));
                pending = rest;
                let events = BlockEvents(current);
                let input = inputs.input(n, &[], 0);
                let mut output = outputs.output(n);
                started
                    .process(
                        &input,
                        &mut output,
                        &InputEvents::from_buffer(&events),
                        &mut OutputEvents::void(),
                        Some(pos as u64),
                        Some(
                            &crate::PluginTransport::new(&self.map, pos as i64, true, None).clap(),
                        ),
                    )
                    .map_err(|_| "CLAP instrument process failed")?;
                if pos <= last && last < pos + n {
                    let release = match tail.map(|ext| ext.get(&started.plugin_handle())) {
                        Some(TailLength::Finite(samples)) => (samples as usize).min(limit),
                        Some(TailLength::Infinite) => limit,
                        None => self.rate as usize * 2,
                    };
                    end = (self.frames.max(last + release)) + latency;
                }
                let finite = |x: f32| if x.is_finite() { x } else { 0.0 };
                let buffers = outputs.main().ok_or("Missing main output")?;
                for i in latency.saturating_sub(pos)..n.min(end - pos) {
                    out.push([finite(buffers[0][i]), finite(buffers[buffers.len() - 1][i])]);
                }
                pos += n;
            }
            if flags.restart.load(Ordering::Acquire)
                || flags.ports_invalid.load(Ordering::Acquire)
                || (automated && flags.params_rescan.load(Ordering::Acquire))
                || flags.latency_changed.load(Ordering::Acquire)
            {
                return Err("CLAP instrument requested reconfiguration");
            }
            Ok(())
        };
        #[cfg(test)]
        common::alloc_guard::assert_no_alloc(run)?;
        #[cfg(not(test))]
        {
            let mut run = run;
            run()?;
        }
        Ok(out)
    }
}

struct PrintConfig {
    automated: bool,
    latency: usize,
    tail: Option<PluginTail>,
    ports: Ports,
    deadline: Instant,
}

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
pub(crate) mod common;

#[cfg(test)]
#[global_allocator]
static GUARD: common::alloc_guard::CountingAlloc = common::alloc_guard::CountingAlloc;

// Both slots of clap_host_note_ports must fit in the registered allocation.
// Check in const evaluation only: a pointer-to-table fails compilation before
// the fixture can possibly call through it. No callback or slot is read here.
#[cfg(test)]
const _: () = {
    use clack_host::extensions::ExtensionImplementation;
    const fn check<H>()
    where
        HostNotePorts: ExtensionImplementation<H>,
    {
        let table = <HostNotePorts as ExtensionImplementation<H>>::IMPLEMENTATION.as_ptr();
        // SAFETY: the extension contract guarantees two C callback slots;
        // const evaluation rejects an out-of-bounds one-past-end pointer.
        let _ = unsafe { table.byte_add(2 * size_of::<extern "C" fn()>()) };
    }
    const _: () = check::<crate::host::RizzHost>();
    const _: () = check::<PrintHost>();
};

#[test]
fn live_and_print_note_ports_abi() {
    fn probe<H>(entry: &PluginEntry)
    where
        for<'a> H: HostHandlers<Shared<'a> = HostShared, MainThread<'a> = HostMainThread>,
    {
        for (name, invalid) in [("Note probe: names", false), ("Note probe: all", true)] {
            let flags = Arc::new(HostFlags::default());
            // Pulse checks the returned dialect mask and calls rescan during
            // init. Observe the flag before a fresh port probe clears it.
            let _instance = PluginInstance::<H>::new(
                |_| HostShared {
                    flags: flags.clone(),
                },
                |_| HostMainThread {
                    flags: flags.clone(),
                },
                entry,
                c"org.rizzdaw.test-pulse",
                &HostInfo::new(name, "RizzDAW", "", "1").unwrap(),
            )
            .unwrap();
            assert_eq!(
                flags.ports_invalid.load(Ordering::Acquire),
                invalid,
                "{name}"
            );
        }
    }

    let entry = load_entry(&common::plugin_path(common::Variant::Instrument)).unwrap();
    probe::<crate::host::RizzHost>(&entry);
    probe::<PrintHost>(&entry);
}

#[test]
fn dense_note_print_under_host_allocation_guard() {
    let path = common::plugin_path(common::Variant::Instrument);
    let notes: Vec<_> = (0..4096).map(|tick| (tick, 1, 60, 127)).collect();
    let audio =
        render_instrument(&path, "org.rizzdaw.test-pulse", &notes, 4096, 500., 8_000).unwrap();
    assert_eq!(audio.len(), 4101);
    assert!(audio[..4096].iter().all(|pair| *pair == [1., -1.]));
}

#[test]
fn pulse_recall_across_fresh_instances() {
    let path = common::plugin_path(common::Variant::Instrument);
    let id = "org.rizzdaw.test-pulse";
    let notes = [(1, 3, 60, 127)];
    let render = |state: Option<&[u8]>| {
        render_instrument_with_state(&path, id, &notes, 4, 120., 48_000, state)
    };
    let defaults = render(None).unwrap();
    assert_eq!(defaults.state, b"RZP1\x80");
    let half = render(Some(b"RZP1\x40")).unwrap();
    assert_eq!(half.state, b"RZP1\x40");
    assert_eq!(half.frames.len(), 105);
    assert_eq!(half.frames[..25], [[0., 0.]; 25]);
    assert_eq!(half.frames[25..100], [[0.5, -0.5]; 75]);
    assert_eq!(half.frames[100..], [[0.0625, -0.0625]; 5]);
    assert_eq!(render(Some(&half.state)).unwrap().frames, half.frames);
    assert_eq!(
        render(Some(b"wrong")).unwrap_err(),
        "CLAP instrument rejected state"
    );
    let plain = render_instrument(&path, id, &notes, 4, 120., 48_000).unwrap();
    assert_eq!(plain[25], [1., -1.]);
    assert_eq!(plain, defaults.frames);
}

#[test]
fn state_bounds_in_both_directions() {
    let bytes = vec![0; 8 * 1024 * 1024 + 1];
    let err = render_instrument_with_state(
        Path::new("no-plugin"),
        "unused",
        &[],
        0,
        0.,
        0,
        Some(&bytes),
    )
    .unwrap_err();
    assert_eq!(err, STATE_LIMIT);
    let mut out = StateWriter::default();
    out.write_all(&bytes[1..]).unwrap();
    assert!(out.write_all(&[0]).is_err());
    assert!(out.overflow);
    assert_eq!(out.bytes.len(), 8 * 1024 * 1024);
}
