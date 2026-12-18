use super::{Palette, Studio};
use rizz_audio_io::{AudioBackend, AudioSettings, CpalBackend, DeviceInfo};
use rizzdaw_rune::design::tooltip;
use rune::{El, el};

#[derive(Default)]
pub struct State {
    devices: Vec<DeviceInfo>,
    selected: usize,
    rate: usize,
    buffer: usize,
    pub reduced: bool,
    pub hide_overview: bool,
}

const RATES: &[u32] = &[0, 44100, 48000, 88200, 96000, 176400, 192000];
const BUFFERS: &[u32] = &[0, 64, 128, 256, 512, 1024, 2048];

fn list(s: &mut Studio) {
    match CpalBackend::new().and_then(|backend| backend.output_devices()) {
        Ok(devices) => {
            s.notice = format!("Found {} audio outputs", devices.len());
            s.settings.devices = devices;
            s.settings.selected = 0;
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
    let device = state
        .selected
        .checked_sub(1)
        .and_then(|ix| state.devices.get(ix));
    let request = (!silent).then(|| AudioSettings {
        device_id: device.map(|d| d.id.clone()),
        device_name: device.map(|d| d.name.clone()),
        sample_rate: (state.rate != 0).then_some(RATES[state.rate]),
        buffer_size: (state.buffer != 0).then_some(BUFFERS[state.buffer]),
    });
    if let Err(e) = s.song.ctl.configure_output(request) {
        s.notice = format!("Output unchanged: {e:#}");
        return;
    }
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
    let name = state
        .selected
        .checked_sub(1)
        .and_then(|ix| state.devices.get(ix))
        .map_or("System default", |d| d.name.as_str());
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
                s.settings.selected = (s.settings.selected + 1) % (1 + s.settings.devices.len())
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
                p.control("output-retry", "Retry output", 140., false, |s| apply(s, false)),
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
                    "No sound? Check that the right device is selected, that it is not in use by another app, then press Retry output. Editing and WAV export keep working even while audio is offline."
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
}
