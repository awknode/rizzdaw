use super::{Palette, Studio};
use rizz_audio_io::{AudioBackend, AudioSettings, CpalBackend, DeviceInfo};
use rizzdaw_rune::design::tooltip;
use rune::{El, el};

#[derive(Default)]
pub struct State {
    devices: Vec<DeviceInfo>,
    /// Index of the synthetic not-present entry in `devices`, when the
    /// selected device is missing from the enumeration. Kept separate from
    /// the list so the choice stays visible instead of collapsing onto the
    /// system default.
    absent: Option<usize>,
    /// The pending selection is a device identity, not a list position: a
    /// re-enumeration can reorder, rename or drop entries, and an index would
    /// silently retarget the musician's choice. `None` is the system default.
    sel_id: Option<String>,
    sel_name: Option<String>,
    rate: usize,
    buffer: usize,
    pub reduced: bool,
    pub hide_overview: bool,
}

impl State {
    /// Seed the pending selection from the remembered output. Construction
    /// and session rebuilds both call this; Refresh deliberately does not —
    /// reseeding there would stomp a pending edit the musician is still making.
    pub fn seed_request(&mut self, layout: &super::layout::Layout) {
        self.sel_id = layout.audio_device_id.clone();
        self.sel_name = layout.audio_device_name.clone();
        self.rate = layout
            .audio_sample_rate
            .and_then(|r| RATES.iter().position(|&x| x == r))
            .unwrap_or(0);
        self.buffer = layout
            .audio_buffer_size
            .and_then(|b| BUFFERS.iter().position(|&x| x == b))
            .unwrap_or(0);
    }

    /// Re-anchor the selection after a re-enumeration: the stable id first,
    /// then a still-valid name (adopting the device's fresh id). A device
    /// missing from the enumeration stays visible as a marked synthetic
    /// entry — the musician must see that their choice is absent, not watch
    /// it silently revert to the system default. A legacy memory carrying
    /// only a name (no id) is still a real choice: it re-anchors by name or
    /// stays visible as absent, keyed on the name itself — harmless because
    /// the backend's own resolution falls back to the name anyway.
    fn resolve(&mut self) {
        self.absent = None;
        if self.sel_id.is_none()
            && let Some(name) = self.sel_name.clone()
        {
            if let Some(d) = self.devices.iter().find(|d| d.name == name) {
                self.sel_id = Some(d.id.clone());
            } else {
                self.sel_id = Some(name);
            }
        }
        let Some(id) = self.sel_id.clone() else {
            return;
        };
        if self.devices.iter().any(|d| d.id == id) {
            return;
        }
        if let Some(name) = self.sel_name.clone()
            && let Some(d) = self.devices.iter().find(|d| d.name == name)
        {
            self.sel_id = Some(d.id.clone());
            return;
        }
        let name = self
            .sel_name
            .clone()
            .unwrap_or_else(|| "Remembered output".into());
        self.devices.insert(
            0,
            DeviceInfo {
                id,
                name,
                is_default: false,
                sample_rates: Vec::new(),
                default_rate: 0,
                buffer_range: None,
                channels: 0,
            },
        );
        self.absent = Some(0);
    }

    /// Advance the pending selection through System default plus every
    /// enumerated device. Without an enumeration the only meaningful move is
    /// back to the default — there is nothing else to offer yet.
    fn cycle(&mut self) {
        let n = self.devices.len();
        if n == 0 {
            self.sel_id = None;
            self.sel_name = None;
            return;
        }
        let pos = match &self.sel_id {
            None => 0,
            Some(id) => self
                .devices
                .iter()
                .position(|d| &d.id == id)
                .map(|p| p + 1)
                .unwrap_or(0),
        };
        let next = (pos + 1) % (n + 1);
        if next == 0 {
            self.sel_id = None;
            self.sel_name = None;
        } else {
            let d = &self.devices[next - 1];
            self.sel_id = Some(d.id.clone());
            self.sel_name = Some(d.name.clone());
        }
    }
}

const RATES: &[u32] = &[0, 44100, 48000, 88200, 96000, 176400, 192000];
const BUFFERS: &[u32] = &[0, 64, 128, 256, 512, 1024, 2048];

fn list(s: &mut Studio) {
    match CpalBackend::new().and_then(|backend| backend.output_devices()) {
        Ok(devices) => {
            s.notice = format!("Found {} audio outputs", devices.len());
            s.settings.devices = devices;
            s.settings.resolve();
        }
        Err(e) => s.notice = e.to_string(),
    }
}

fn apply(s: &mut Studio, silent: bool) {
    if s.playing || s.record.active() || s.output.busy() {
        s.notice = "Stop playback and finish any recording or export first".into();
        return;
    }
    let state = &s.settings;
    let request = (!silent).then(|| AudioSettings {
        device_id: state.sel_id.clone(),
        device_name: state.sel_name.clone(),
        sample_rate: (state.rate != 0).then_some(RATES[state.rate]),
        buffer_size: (state.buffer != 0).then_some(BUFFERS[state.buffer]),
    });
    let applied = request.clone();
    if let Err(e) = s.song.ctl.configure_output(request) {
        // A failed apply is non-destructive: the remembered output survives
        // so a later retry or the next launch can still restore it.
        s.notice = format!("Output unchanged: {e:#}");
        return;
    }
    // A successful hardware apply is deliberate musician intent — remember
    // the device (id first, name as the re-enumeration fallback) plus the
    // rate and buffer of the same gesture, so the next launch reopens the
    // same output. An explicit plain-system-default apply is just as
    // deliberate: it clears the memory. A default-device apply with a custom
    // rate or buffer is a real combination and persists with no device id.
    // The silent driver is a session-only diagnostic and is never persisted:
    // boot always tries real output first.
    if !silent && let Some(req) = &applied {
        let plain_default = req.device_id.is_none()
            && req.device_name.is_none()
            && req.sample_rate.is_none()
            && req.buffer_size.is_none();
        if plain_default {
            s.layout.audio_device_id = None;
            s.layout.audio_device_name = None;
            s.layout.audio_sample_rate = None;
            s.layout.audio_buffer_size = None;
        } else {
            s.layout.audio_device_id = req.device_id.clone();
            s.layout.audio_device_name = req.device_name.clone();
            s.layout.audio_sample_rate = req.sample_rate;
            s.layout.audio_buffer_size = req.buffer_size;
        }
        s.layout.mark();
    }
    s.null_explicit = silent;
    s.lost = false;
    s.frame = None;
    s.null = s.song.ctl.telemetry().null_audio;
    s.seek(s.position);
    if s.notice.is_empty() {
        s.notice = format!(
            "Output: {}  /  {} Hz",
            s.song.ctl.output_name(),
            s.song.ctl.render_rate()
        );
    }
}

/// Retry output reattempts the remembered intent — never the pending
/// settings edit, and never destructively: a failed retry leaves the memory
/// exactly as it was, so the next retry or launch can still succeed. With no
/// memory the retry reopens the system default — real hardware, never the
/// silent driver: `configure_output` treats `None` as the diagnostic
/// `FakeBackend`, which always "succeeds" without probing anything, so the
/// request is always `Some` here. A successful retry is also the way back
/// from the explicit silent driver, so it clears the session-only silence
/// flag.
fn retry(s: &mut Studio) {
    if s.playing || s.record.active() || s.output.busy() {
        s.notice = "Stop playback and finish any recording or export first".into();
        return;
    }
    let remembered = s.layout.audio_device_id.is_some()
        || s.layout.audio_device_name.is_some()
        || s.layout.audio_sample_rate.is_some()
        || s.layout.audio_buffer_size.is_some();
    let request = if remembered {
        AudioSettings {
            device_id: s.layout.audio_device_id.clone(),
            device_name: s.layout.audio_device_name.clone(),
            sample_rate: s.layout.audio_sample_rate,
            buffer_size: s.layout.audio_buffer_size,
        }
    } else {
        AudioSettings::default()
    };
    match s.song.ctl.configure_output(Some(request)) {
        Ok(()) => {
            s.null_explicit = false;
            s.lost = false;
            s.frame = None;
            s.null = s.song.ctl.telemetry().null_audio;
            s.seek(s.position);
            s.notice = format!(
                "Output: {}  /  {} Hz",
                s.song.ctl.output_name(),
                s.song.ctl.render_rate()
            );
        }
        Err(e) => {
            s.null = s.song.ctl.telemetry().null_audio;
            s.notice = if remembered {
                format!(
                    "Output still unavailable: {e:#} — the remembered device is kept; plug it in or choose another output"
                )
            } else {
                format!(
                    "Output still unavailable: {e:#} — plug in a device or choose another output"
                )
            };
        }
    }
}

pub fn motion(s: &mut Studio) {
    s.settings.reduced = !s.settings.reduced;
    s.notice = if s.settings.reduced {
        "Reduced motion"
    } else {
        "Follow system motion preference"
    }
    .into();
}

fn zoom_set(s: &mut Studio, k: f32) {
    let k = (k * 100.).round().clamp(50., 200.) / 100.;
    s.ui_zoom = k;
    s.layout.ui_zoom = Some(k);
    s.layout.mark();
    s.notice = format!("Interface density {}%", (k * 100.).round() as i32);
}

pub fn zoom_out(s: &mut Studio) {
    zoom_set(s, s.ui_zoom - 0.05);
}

pub fn zoom_in(s: &mut Studio) {
    zoom_set(s, s.ui_zoom + 0.05);
}

pub fn zoom_reset(s: &mut Studio) {
    zoom_set(s, 1.0);
}

pub fn overview(s: &mut Studio) {
    s.settings.hide_overview = !s.settings.hide_overview;
    s.notice = if s.settings.hide_overview {
        "Song overview hidden"
    } else {
        "Song overview enabled when zoomed in"
    }
    .into();
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let state = &s.settings;
    let name = match &state.sel_id {
        None => state
            .sel_name
            .clone()
            .unwrap_or_else(|| "System default".to_owned()),
        Some(id) => {
            let base = state
                .devices
                .iter()
                .find(|d| &d.id == id)
                .map(|d| d.name.clone())
                .or_else(|| state.sel_name.clone())
                .unwrap_or_else(|| "Remembered output".into());
            let missing = state
                .absent
                .and_then(|ix| state.devices.get(ix))
                .is_some_and(|d| &d.id == id);
            if missing {
                format!("{base} · not connected")
            } else {
                base
            }
        }
    };
    let name: String = name.chars().take(45).collect();
    let live_rate = s.song.ctl.render_rate().max(1) as f32;
    let buffer = if state.buffer == 0 {
        "Default buffer".into()
    } else {
        // Musicians think in milliseconds of latency, not samples — show both.
        let ms = BUFFERS[state.buffer] as f32 / live_rate * 1000.;
        format!("{} samples · {:.1} ms", BUFFERS[state.buffer], ms)
    };
    let rate = if state.rate == 0 {
        "Default rate".into()
    } else {
        format!("{} Hz", RATES[state.rate])
    };
    let live = if s.lost {
        "Audio output offline".into()
    } else if s.null {
        "Silent driver — no sound will play".into()
    } else {
        format!(
            "{}    /    {} Hz",
            s.song
                .ctl
                .output_name()
                .chars()
                .take(42)
                .collect::<String>(),
            s.song.ctl.render_rate()
        )
    };
    let mut panel = el()
        .key("studio-settings")
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("Output & display", 22., 700., p.accent)
                .absolute(30. * u, 24. * u),
        )
        .child(p.label(live, 15., 600., p.dim).absolute(30. * u, 66. * u))
        .child(
            p.label("REQUESTED OUTPUT", 12., 700., p.accent)
                .absolute(30. * u, 118. * u),
        )
        .child(
            p.control("output-list", "Refresh", 100., false, list)
                .absolute(30. * u, 146. * u),
        )
        .child(
            p.control("output-device", &name, 390., false, |s| {
                s.settings.cycle()
            })
            .absolute(140. * u, 146. * u),
        )
        .child(
            p.control("output-rate", &rate, 185., false, |s| {
                s.settings.rate = (s.settings.rate + 1) % RATES.len()
            })
            .absolute(30. * u, 188. * u),
        )
        .child(
            p.control("output-buffer", &buffer, 185., false, |s| {
                s.settings.buffer = (s.settings.buffer + 1) % BUFFERS.len()
            })
            .absolute(225. * u, 188. * u),
        )
        .child(
            p.control("output-apply", "Apply hardware output", 215., true, |s| {
                apply(s, false)
            })
            .absolute(30. * u, 246. * u),
        )
        .child(
            p.control("output-silent", "Use silent driver", 170., false, |s| {
                apply(s, true)
            })
            .absolute(255. * u, 246. * u),
        )
        .child(
            tooltip(
                p.control("output-retry", "Retry output", 140., false, retry),
                "Try the audio device again — useful after plugging headphones back in or closing another audio app",
            )
            .absolute(435. * u, 246. * u),
        )
        .child(
            p.label(
                "Click a setting to cycle its options, then Apply. Playback must be stopped.",
                13.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 296. * u),
        )
        .child(
            p.label(
                if s.lost || s.null {
                    "No sound? Check that the right device is selected, that it is not in use by another app,"
                } else {
                    "Crackling or glitches usually mean the buffer is too small — try 512 samples or more."
                },
                13.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 320. * u),
        )
        .child(
            p.label("DISPLAY", 12., 700., p.accent)
                .absolute(600. * u, 118. * u),
        )
        .child(
            p.control(
                "reduce-motion",
                "Reduce motion",
                155.,
                state.reduced,
                motion,
            )
            .absolute(600. * u, 146. * u),
        )
        .child(
            p.control(
                "overview-pref",
                "Song overview",
                155.,
                !state.hide_overview,
                overview,
            )
            .absolute(765. * u, 146. * u),
        )
        .child(
            p.label(
                format!("Interface density   {}%", (s.ui_zoom * 100.).round() as i32),
                13.,
                650.,
                p.ink,
            )
            .absolute(600. * u, 189. * u),
        )
        .child(
            p.control("zoom-out", "-", 36., false, zoom_out)
                .label("Decrease interface density")
                .absolute(762. * u, 182. * u),
        )
        .child(
            p.control("zoom-in", "+", 36., false, zoom_in)
                .label("Increase interface density")
                .absolute(804. * u, 182. * u),
        )
        .child(
            p.control("zoom-reset", "Reset", 66., false, zoom_reset)
                .label("Reset interface density to 100%")
                .absolute(846. * u, 182. * u),
        )
        .child(
            p.label("ABOUT   /   RizzDAW · Rune preview", 15., 650., p.accent)
                .absolute(600. * u, 230. * u),
        )
        .child(
            p.label(
                "Experimental frontend   ·   MIT or Apache-2.0",
                13.,
                500.,
                p.dim,
            )
            .absolute(600. * u, 263. * u),
        )
        .child(
            p.label("Ctrl+K   Search tools and shortcuts", 13., 500., p.dim)
                .absolute(600. * u, 291. * u),
        );
    if s.lost || s.null {
        // The offline guidance is a second line, not a longer first one: a
        // single sentence ran past the panel edge at 1024×640.
        panel = panel.child(
            p.label(
                "then press Retry output. Editing and WAV export keep working even while audio is offline.",
                13.,
                500.,
                p.dim,
            )
            .absolute(30. * u, 340. * u),
        );
    }
    if let Some(info) = &s.frame {
        let stat = &info.status;
        panel = panel.child(
            p.label(
                format!(
                    "{} samples   /   {:.1}% callback load   /   {} xruns",
                    stat.block_size, stat.callback_load_pct_avg, stat.xrun_count
                ),
                13.,
                500.,
                p.dim,
            )
            .absolute(600. * u, 66. * u),
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Score, Studio};
    use rizz_core::ProjectId;

    #[test]
    fn interface_density_adjusts_persists_and_resets() -> anyhow::Result<()> {
        let path = std::env::temp_dir().join(format!("zoom-{}.rizz", ProjectId::new()));
        let file = Controller::create(&path)?;
        let mut s = Studio::new(Score::load(&file, true)?);
        assert!((s.ui_zoom - 1.0).abs() < f32::EPSILON);
        super::zoom_out(&mut s);
        assert!((s.ui_zoom - 0.95).abs() < 0.001, "out steps down");
        assert!(s.layout.dirty, "layout is marked for flushing");
        assert_eq!(s.layout.ui_zoom, Some(0.95));
        super::zoom_in(&mut s);
        super::zoom_in(&mut s);
        assert!((s.ui_zoom - 1.05).abs() < 0.001, "in steps up");
        // The clamp keeps density inside the usable range.
        for _ in 0..40 {
            super::zoom_out(&mut s);
        }
        assert!((s.ui_zoom - 0.5).abs() < f32::EPSILON, "floor at 50%");
        for _ in 0..60 {
            super::zoom_in(&mut s);
        }
        assert!((s.ui_zoom - 2.0).abs() < f32::EPSILON, "ceiling at 200%");
        super::zoom_reset(&mut s);
        assert!((s.ui_zoom - 1.0).abs() < f32::EPSILON);
        // The preference round-trips through layout.json serialization.
        s.layout.ui_zoom = Some(0.55);
        let text = serde_json::to_string(&s.layout)?;
        let back: crate::layout::Layout = serde_json::from_str(&text)?;
        assert_eq!(back.ui_zoom, Some(0.55));
        let _ = std::fs::remove_file(&file);
        Ok(())
    }

    fn device(id: &str, name: &str) -> DeviceInfo {
        DeviceInfo {
            id: id.into(),
            name: name.into(),
            is_default: false,
            sample_rates: vec![48000],
            default_rate: 48000,
            buffer_range: None,
            channels: 2,
        }
    }

    fn memory_layout() -> super::super::layout::Layout {
        let mut layout = super::super::layout::Layout::default();
        layout.audio_device_id = Some("id-a".into());
        layout.audio_device_name = Some("Interface A".into());
        layout.audio_sample_rate = Some(96000);
        layout.audio_buffer_size = Some(256);
        layout
    }

    #[test]
    fn seed_request_mirrors_the_remembered_output() {
        let mut state = State::default();
        state.seed_request(&memory_layout());
        assert_eq!(state.sel_id.as_deref(), Some("id-a"));
        assert_eq!(state.sel_name.as_deref(), Some("Interface A"));
        assert_eq!(RATES[state.rate], 96000);
        assert_eq!(BUFFERS[state.buffer], 256);
    }

    #[test]
    fn seed_request_without_memory_is_plain_default() {
        let mut state = State::default();
        state.seed_request(&super::super::layout::Layout::default());
        assert_eq!(state.sel_id, None);
        assert_eq!(state.rate, 0);
        assert_eq!(state.buffer, 0);
    }

    #[test]
    fn resolve_keeps_a_present_device_anchored_by_id() {
        let mut state = State {
            sel_id: Some("id-a".into()),
            sel_name: Some("Interface A".into()),
            devices: vec![device("id-x", "Other"), device("id-a", "Interface A")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(state.sel_id.as_deref(), Some("id-a"));
        assert_eq!(state.absent, None, "a present device is never synthetic");
        assert_eq!(state.devices.len(), 2, "no synthetic entry is inserted");
    }

    #[test]
    fn resolve_adopts_the_fresh_id_of_a_valid_name() {
        // Re-enumeration can reissue ids (driver update, USB renegotiation):
        // the still-valid name re-anchors the choice onto the fresh id rather
        // than declaring the device missing.
        let mut state = State {
            sel_id: Some("stale-id".into()),
            sel_name: Some("Interface A".into()),
            devices: vec![device("fresh-id", "Interface A")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(state.sel_id.as_deref(), Some("fresh-id"));
        assert_eq!(state.absent, None);
        assert_eq!(
            state.devices.len(),
            1,
            "a re-anchored device is not missing"
        );
    }

    #[test]
    fn resolve_keeps_the_missing_choice_visible() {
        let mut state = State {
            sel_id: Some("id-gone".into()),
            sel_name: Some("Ghost USB DAC".into()),
            devices: vec![device("id-x", "Other")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(
            state.absent,
            Some(0),
            "the missing device stays visible as a marked synthetic entry"
        );
        assert_eq!(state.devices[0].id, "id-gone");
        assert_eq!(state.devices[0].name, "Ghost USB DAC");
        assert_eq!(
            state.devices.len(),
            2,
            "the real enumeration is preserved too"
        );
    }

    #[test]
    fn resolve_never_synthesizes_for_system_default() {
        let mut state = State {
            devices: vec![device("id-x", "Other")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(state.absent, None);
        assert_eq!(state.devices.len(), 1);
    }

    #[test]
    fn cycle_walks_default_then_devices_then_back() {
        let mut state = State {
            devices: vec![device("id-a", "A"), device("id-b", "B")],
            ..Default::default()
        };
        assert_eq!(state.sel_id, None);
        state.cycle();
        assert_eq!(state.sel_id.as_deref(), Some("id-a"));
        state.cycle();
        assert_eq!(state.sel_id.as_deref(), Some("id-b"));
        state.cycle();
        assert_eq!(state.sel_id, None, "the cycle returns to system default");
    }

    #[test]
    fn cycle_without_enumeration_returns_to_default() {
        let mut state = State {
            sel_id: Some("id-gone".into()),
            sel_name: Some("Ghost USB DAC".into()),
            ..Default::default()
        };
        state.cycle();
        assert_eq!(
            state.sel_id, None,
            "without an enumeration the only offer is the system default"
        );
    }

    /// A legacy layout can carry only a device name (no id): the choice is
    /// still real memory, re-anchored by name when the device is present.
    #[test]
    fn resolve_adopts_the_id_of_a_name_only_memory() {
        let mut state = State {
            sel_name: Some("Interface A".into()),
            devices: vec![device("fresh-id", "Interface A")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(state.sel_id.as_deref(), Some("fresh-id"));
        assert_eq!(state.absent, None);
        assert_eq!(
            state.devices.len(),
            1,
            "a re-anchored device is not missing"
        );
    }

    /// The name-only memory that no longer enumerates stays visible as a
    /// marked absent choice — it must never collapse onto the system default.
    #[test]
    fn resolve_keeps_a_name_only_memory_visible_when_missing() {
        let mut state = State {
            sel_name: Some("Ghost USB DAC".into()),
            devices: vec![device("id-x", "Other")],
            ..Default::default()
        };
        state.resolve();
        assert_eq!(
            state.absent,
            Some(0),
            "the name-only memory stays visible as a marked synthetic entry"
        );
        assert_eq!(state.devices[0].name, "Ghost USB DAC");
        assert_eq!(state.devices.len(), 2);
    }

    /// The fresh-profile retry must probe real hardware — never the silent
    /// driver's guaranteed-success path. `configure_output(None)` selects the
    /// diagnostic `FakeBackend`, which reports success without opening
    /// anything; this regression escaped exactly because no test covered
    /// retry itself. The fixed behavior is one of two honest outcomes: a real
    /// device opens, or the musician is told output is still unavailable.
    #[test]
    fn retry_without_memory_probes_hardware_never_the_silent_driver() -> anyhow::Result<()> {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let source = manifest.join("../../examples/afterglow/Afterglow-Mix.rizz.json");
        let mut studio = Studio::new(crate::Score::load(&source, true)?);
        studio.layout.audio_device_id = None;
        studio.layout.audio_device_name = None;
        studio.layout.audio_sample_rate = None;
        studio.layout.audio_buffer_size = None;
        retry(&mut studio);
        assert!(
            !studio.notice.contains("Silent driver"),
            "a fresh-profile retry must never report success through the silent driver: {}",
            studio.notice
        );
        assert!(
            studio.notice.starts_with("Output still unavailable") || !studio.null,
            "the honest outcome is a real device or an unavailable notice: {}",
            studio.notice
        );
        Ok(())
    }
}
