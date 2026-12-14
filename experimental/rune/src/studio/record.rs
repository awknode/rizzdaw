//! Manual takes. Page changes don't stop capture or redirect the armed track.
use super::{Page, Palette, Studio};
use rizzdaw_rune::controller::record::{Capture, Phase};
use rune::{El, Shape, Tx, canvas, el};
use std::time::Duration;

#[derive(Default)]
pub struct State {
    take: Capture,
    stereo: bool,
}

impl State {
    /// Includes a stopped WAV awaiting the user's commit or cancel decision.
    pub fn active(&self) -> bool {
        self.take.phase() != Phase::Idle
    }
}

fn arm(s: &mut Studio) {
    let Some(target) = s.song.doc().tracks().get(s.track).map(|t| t.id()) else {
        s.notice = "Select a track first".into();
        return;
    };
    s.notice = match s.record.take.arm(&mut s.song.ctl, target) {
        Ok(()) => "Armed. Start will open the default input.".into(),
        Err(e) => e.to_string(),
    };
}

fn start(s: &mut Studio) {
    s.notice = match s.record.take.start(&mut s.song.ctl, s.record.stereo) {
        Ok(()) => "Input requested · Return to Record to stop".into(),
        Err(e) => e.to_string(),
    };
}

fn cancel(s: &mut Studio) {
    let armed = s.record.take.phase() == Phase::Armed;
    s.record.take.cancel();
    s.notice = if armed {
        "Track disarmed"
    } else {
        "Cancelled · Any saved WAV stays in the project folder"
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
    if !s.record.take.running() {
        return false;
    }
    if let Err(e) = s.record.take.poll() {
        s.notice = format!("Recording: {e:#}");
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
            "Stop playback and position the playhead. Start captures from the default input without monitoring.",
        ),
        Phase::Opening => (
            "Opening input…",
            "Waiting for audio from the default input.",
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
            p.label("DEFAULT INPUT    /    32-BIT FLOAT", 11., 700., p.dim)
                .absolute(28. * u, 216. * u),
        )
        .child(
            p.label(status, 20., 700., p.accent)
                .absolute(442. * u, 109. * u),
        );
    if matches!(phase, Phase::Idle | Phase::Armed) && !offline {
        for (i, label) in ["Mono 1", "Stereo 1 + 2"].into_iter().enumerate() {
            panel = panel.child(
                p.control(
                    &format!("rec-input-{i}"),
                    label,
                    130.,
                    s.record.stereo == (i == 1),
                    move |s| s.record.stereo = i == 1,
                )
                .absolute((28. + i as f32 * 140.) * u, 242. * u),
            );
        }
    } else {
        let route = if s.record.stereo {
            "Stereo 1 + 2"
        } else {
            "Mono 1"
        };
        panel = panel.child(p.label(route, 14., 600., p.dim).absolute(28. * u, 242. * u));
    }
    let width = (w - 472. * u).max(1.);
    let height = 115. * u;
    let mut trace = Shape::new()
        .rect([0., 0., width, height], p.bg)
        .rect([0., height / 2., width, 1.], p.dim.alpha(0.35));
    if let Some((seconds, peaks)) = take.progress() {
        panel = panel.child(
            p.label(format!("{seconds:.1} s"), 16., 600., p.dim)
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
            .absolute(28. * u, 297. * u),
    );
    type Action = (&'static str, &'static str, fn(&mut Studio));
    let action: Option<Action> = match phase {
        Phase::Idle if !offline => Some(("rec-arm", "Arm track", arm)),
        Phase::Armed if !offline => Some(("rec-start", "Start recording", start)),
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
    if phase != Phase::Idle {
        let label = if phase == Phase::Armed {
            "Disarm"
        } else {
            "Cancel"
        };
        panel = panel.child(
            p.control("rec-cancel", label, 124., false, cancel)
                .absolute(202. * u, 344. * u),
        );
    }
    panel
}
