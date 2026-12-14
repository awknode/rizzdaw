//! Manual takes. Page changes don't stop capture or redirect the armed track.
use super::{Page, Palette, Studio};
use rizzdaw_rune::controller::record::{Capture, InputDevice, Phase, Settings, input_devices};
use rune::{El, Shape, Tx, canvas, el};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

#[derive(Default)]
pub struct State {
    take: Capture,
    settings: Settings,
    devices: Vec<InputDevice>,
    scan: Option<JoinHandle<Result<Vec<InputDevice>, String>>>,
}

impl State {
    /// Block close and project changes until even an unimportable WAV is dismissed.
    pub fn active(&self) -> bool {
        self.take.phase() != Phase::Idle
    }

    fn selected(&self) -> Option<usize> {
        let id = self.settings.device.as_ref()?;
        self.devices.iter().position(|device| &device.id == id)
    }

    fn missing(&self) -> bool {
        self.settings.device.is_some() && self.selected().is_none()
    }

    fn next_device(&mut self) {
        let next = if self.settings.device.is_none() {
            self.devices.first()
        } else {
            self.selected().and_then(|i| self.devices.get(i + 1))
        };
        self.settings.device = next.map(|d| d.id.clone());
        self.settings.channel = 0;
    }
}

fn scan(s: &mut Studio) {
    if s.record.scan.is_some() || s.null || s.lost || s.record.take.running() {
        return;
    }
    match Builder::new()
        .name("input-list".into())
        .spawn(input_devices)
    {
        Ok(handle) => {
            s.record.scan = Some(handle);
            s.notice = "Finding inputs…".into();
        }
        Err(e) => s.notice = e.to_string(),
    }
}

fn arm(s: &mut Studio) {
    let Some(target) = s.song.doc().tracks().get(s.track).map(|t| t.id()) else {
        s.notice = "Select a track first".into();
        return;
    };
    s.notice = match s.record.take.arm(&mut s.song.ctl, target) {
        Ok(()) => "Armed. Start will open the selected input.".into(),
        Err(e) => e.to_string(),
    };
}

fn start(s: &mut Studio) {
    if s.null || s.lost || s.record.scan.is_some() || s.record.missing() {
        s.notice = "Check audio and select an available input first".into();
        return;
    }
    s.notice = match s
        .record
        .take
        .start_configured(&mut s.song.ctl, s.record.settings.clone())
    {
        Ok(()) => "Input requested · Return to Record to stop".into(),
        Err(e) => e.to_string(),
    };
}

fn cancel(s: &mut Studio) {
    let phase = s.record.take.phase();
    s.record.take.cancel();
    s.notice = match phase {
        Phase::Armed => "Track disarmed",
        Phase::Unimportable => "Dismissed · WAV kept in the project folder",
        _ => "Cancelled · Any saved WAV stays in the project folder",
    }
    .into();
}

fn commit(s: &mut Studio) {
    // Studio::run handles reindexing, history and dirty-state updates.
    let mut take = std::mem::take(&mut s.record.take);
    let mut placed = None;
    s.run(|ctl| {
        placed = Some(take.commit(ctl)?);
        Ok(())
    });
    s.record.take = take;
    if let Some(id) = placed
        && let Some((track, clip)) = s
            .song
            .doc()
            .tracks()
            .iter()
            .enumerate()
            .find_map(|(i, t)| t.clips().iter().position(|c| c.id() == id).map(|j| (i, j)))
    {
        s.select_clip(track, clip);
        s.first = track;
        s.scroll(0);
        s.switch(Page::Arrange);
        s.notice = "Take added · Save the project to keep the edit".into();
    }
}

/// Keep draining the recorder even with another page visible.
pub fn poll(s: &mut Studio, tx: &mut Tx) -> bool {
    if let Some(handle) = s.record.scan.take() {
        if !handle.is_finished() {
            s.record.scan = Some(handle);
            tx.wake_after(Duration::from_millis(75));
            return false;
        }
        s.notice = match handle.join() {
            Ok(Ok(devices)) => {
                s.record.devices = devices;
                if s.record.missing() {
                    "Selected input missing · Choose another input or rescan".into()
                } else {
                    format!("{} inputs found", s.record.devices.len())
                }
            }
            Ok(Err(e)) => format!("Input scan: {e}"),
            Err(_) => "Input scan failed".into(),
        };
        return true;
    }
    if !s.record.take.running() {
        return false;
    }
    if let Err(e) = s.record.take.poll() {
        s.notice = if s.record.take.phase() == Phase::Unimportable {
            "WAV saved but not imported · Open Record to reveal or dismiss".into()
        } else {
            format!("Recording: {e:#}")
        };
    } else if s.record.take.running() {
        tx.wake_after(Duration::from_millis(75));
    } else if s.record.take.phase() == Phase::Ready {
        s.notice = "WAV saved · Commit or cancel in Record".into();
    }
    true
}

pub fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let u = p.scale;
    let take = &s.record.take;
    let phase = take.phase();
    let offline = s.null || s.lost;
    let tracks = s.song.doc().tracks();
    let index = match take.track() {
        Some(id) => tracks.iter().position(|t| t.id() == id),
        None => Some(s.track),
    };
    let name = index
        .and_then(|i| {
            tracks.get(i).map(|t| {
                format!(
                    "{:02}    {}",
                    i + 1,
                    t.name().chars().take(28).collect::<String>()
                )
            })
        })
        .unwrap_or_else(|| "No target track".into());
    let tick = take.tick().unwrap_or(s.position);
    let (status, hint) = match phase {
        Phase::Idle if offline => (
            "Input unavailable",
            "Recording requires live audio. Check your device and open Studio without null audio.",
        ),
        Phase::Idle => (
            "Standby",
            "Select the destination in Arrange. Arm reserves the track without opening the microphone.",
        ),
        Phase::Armed => (
            "Armed",
            "Stop playback and position the playhead. Click uses the default output. Use headphones to avoid bleed.",
        ),
        Phase::Opening if take.beats_left() > 0 => (
            "Count-in",
            "Recording begins after the count. Cancel to stop before the take.",
        ),
        Phase::Opening => (
            "Opening input…",
            "Waiting for audio from the selected input.",
        ),
        Phase::Recording => (
            "Recording",
            "Stop to finalize the WAV. Cancel skips placement and keeps any saved audio.",
        ),
        Phase::Finalizing => (
            "Finalizing…",
            "Closing the input and checking the WAV. Wait for the writer before closing the project.",
        ),
        Phase::Ready => (
            "Take saved",
            "Commit adds one undoable clip to the armed track. Cancel leaves the WAV on disk.",
        ),
        Phase::Unimportable => (
            "WAV saved · Not imported",
            take.import_error().unwrap_or("Cannot verify this WAV."),
        ),
    };
    let mut panel = el()
        .size(w, h)
        .fill(p.panel)
        .child(
            p.label("Record audio", 23., 700., p.accent)
                .absolute(28. * u, 22. * u),
        )
        .child(p.label(hint, 14., 500., p.dim).absolute(28. * u, 62. * u))
        .child(
            p.label("DESTINATION", 11., 700., p.dim)
                .absolute(28. * u, 111. * u),
        )
        .child(
            p.label(name, 16., 650., p.accent)
                .absolute(28. * u, 137. * u),
        )
        .child(
            p.label(format!("Start    /    tick {tick}"), 14., 550., p.dim)
                .absolute(28. * u, 172. * u),
        )
        .child(
            p.label(
                "INPUT    /    32-BIT FLOAT    /    NO MONITORING",
                11.,
                700.,
                p.dim,
            )
            .absolute(28. * u, 216. * u),
        )
        .child(
            p.label(status, 20., 700., p.accent)
                .absolute(442. * u, 109. * u),
        );
    let cfg = &s.record.settings;
    let device = match s.record.selected() {
        Some(i) => format!(
            "{} · {}",
            i + 1,
            s.record.devices[i]
                .name
                .chars()
                .take(24)
                .collect::<String>()
        ),
        None if cfg.device.is_some() => "Missing input".into(),
        None => "System default input".into(),
    };
    let first = cfg.channel + 1;
    let routes = [
        format!("Mono {first}"),
        format!("Stereo {first} + {}", first + 1),
    ];
    let count = match cfg.count_bars {
        1 => "Count-in: 1 bar",
        2 => "Count-in: 2 bars",
        _ => "Count-in: Off",
    };
    let click = if cfg.through_take {
        "Take click: On"
    } else {
        "Take click: Off"
    };
    let level = if cfg.volume == 0 {
        "Click muted".into()
    } else {
        format!("Level: {}%", cfg.volume)
    };
    if matches!(phase, Phase::Idle | Phase::Armed) && !offline && s.record.scan.is_none() {
        panel = panel.child(
            p.control("rec-scan", "Scan inputs", 105., false, scan)
                .absolute(28. * u, 242. * u),
        );
        if s.record.devices.is_empty() && !s.record.missing() {
            panel = panel.child(
                p.label(device, 13., 550., p.dim)
                    .absolute(145. * u, 247. * u),
            );
        } else {
            panel = panel.child(
                p.control("rec-device", &format!("{device}  ›"), 273., false, |s| {
                    s.record.next_device()
                })
                .absolute(141. * u, 242. * u),
            );
        }
        for (i, label) in routes.iter().enumerate() {
            panel = panel.child(
                p.control(
                    &format!("rec-input-{i}"),
                    label,
                    116.,
                    cfg.stereo == (i == 1),
                    move |s| s.record.settings.stereo = i == 1,
                )
                .absolute((28. + i as f32 * 124.) * u, 284. * u),
            );
        }
        panel = panel
            .child(
                p.control("rec-channel-down", "Ch −", 65., false, |s| {
                    let ch = &mut s.record.settings.channel;
                    *ch = ch.saturating_sub(1);
                })
                .absolute(276. * u, 284. * u),
            )
            .child(
                p.control("rec-channel-up", "Ch +", 65., false, |s| {
                    let ch = &mut s.record.settings.channel;
                    *ch = (*ch + 1).min(63);
                })
                .absolute(349. * u, 284. * u),
            )
            .child(
                p.control("rec-count", count, 140., cfg.count_bars != 0, |s| {
                    let bars = &mut s.record.settings.count_bars;
                    *bars = (*bars + 1) % 3;
                })
                .absolute(442. * u, 284. * u),
            )
            .child(
                p.control("rec-click", click, 130., cfg.through_take, |s| {
                    s.record.settings.through_take ^= true;
                })
                .absolute(590. * u, 284. * u),
            )
            .child(
                p.control("rec-level", &level, 105., false, |s| {
                    let volume = &mut s.record.settings.volume;
                    *volume = (*volume + 25) % 125;
                })
                .absolute(728. * u, 284. * u),
            );
    } else {
        let route = &routes[usize::from(cfg.stereo)];
        let summary = format!("{route}    /    {count}    /    {click}    /    {level}");
        panel = panel
            .child(
                p.label(device, 14., 600., p.dim)
                    .absolute(28. * u, 242. * u),
            )
            .child(
                p.label(summary, 14., 600., p.dim)
                    .absolute(28. * u, 290. * u),
            );
    }
    if let Some(error) = take.click_error() {
        let reason = error.chars().take(36).collect::<String>();
        panel = panel.child(
            p.label(format!("Click muted: {reason}"), 13., 650., p.accent)
                .absolute(650. * u, 290. * u),
        );
    }
    let width = (w - 472. * u).max(1.);
    let height = 115. * u;
    let mut trace = Shape::new()
        .rect([0., 0., width, height], p.bg)
        .rect([0., height / 2., width, 1.], p.dim.alpha(0.35));
    if let Some((seconds, peaks)) = take.progress() {
        panel = panel.child(
            p.label(
                if phase == Phase::Opening && take.beats_left() > 0 {
                    format!("{} beats left", take.beats_left())
                } else {
                    format!("{seconds:.1} s")
                },
                16.,
                600.,
                p.dim,
            )
            .absolute(w - 158. * u, 112. * u),
        );
        let step = width / peaks.len().max(64) as f32;
        for (i, peak) in peaks.iter().enumerate() {
            let bar = height * peak.clamp(0., 1.);
            if bar > 0. {
                trace = trace.rect(
                    [i as f32 * step, (height - bar) / 2., step.min(4. * u), bar],
                    p.accent,
                );
            }
        }
    }
    panel = panel.child(
        canvas(trace.view_box(width, height))
            .size(width, height)
            .absolute(442. * u, 153. * u),
    );
    let detail = take
        .path()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("New WAV beside the project    /    64 MiB per take for direct import");
    panel = panel.child(
        p.label(detail, 13., 500., p.dim)
            .absolute(442. * u, 350. * u),
    );
    type Action = (&'static str, &'static str, fn(&mut Studio));
    let action: Option<Action> = match phase {
        Phase::Idle if !offline => Some(("rec-arm", "Arm track", arm)),
        Phase::Armed if !offline && !s.record.missing() && s.record.scan.is_none() => {
            Some(("rec-start", "Start recording", start))
        }
        Phase::Recording => Some(("rec-stop", "Stop recording", |s| s.record.take.stop())),
        Phase::Ready => Some(("rec-commit", "Commit take", commit)),
        _ => None,
    };
    if let Some((key, label, handler)) = action {
        panel = panel.child(
            p.control(key, label, 162., true, handler)
                .absolute(28. * u, 344. * u),
        );
    }
    if phase == Phase::Unimportable
        && let Some(path) = take.path()
    {
        let path = path.to_owned();
        panel = panel.child(
            p.control("rec-reveal", "Reveal WAV", 162., true, |_| {})
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Err(e) = tx.reveal_path(path.clone()) {
                        s.notice = format!("Reveal WAV: {e}");
                    }
                })
                .absolute(28. * u, 344. * u),
        );
    }
    if phase != Phase::Idle {
        let label = match phase {
            Phase::Armed => "Disarm",
            Phase::Unimportable => "Dismiss",
            _ => "Cancel",
        };
        panel = panel.child(
            p.control("rec-cancel", label, 124., false, cancel)
                .absolute(202. * u, 344. * u),
        );
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rescan_tracks_the_id_even_with_duplicate_names_and_removal() {
        let device = |id: &str| InputDevice {
            id: id.into(),
            name: "Mic".into(),
        };
        let mut state = State {
            devices: vec![device("a"), device("b")],
            ..State::default()
        };
        state.next_device();
        state.settings.channel = 3;
        state.devices.reverse();
        assert_eq!(state.selected(), Some(1));
        state.devices.pop();
        assert!(state.missing());
        assert_eq!(state.settings.device.as_deref(), Some("a"));
        state.next_device();
        assert!(state.settings.device.is_none());
        assert_eq!(state.settings.channel, 0);
    }
}
