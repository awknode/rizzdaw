//! Record's audio take and the project transport have independent clocks.
use super::{Length, Page, Palette, Phase, Studio, cancel, commit, controls};
use crate::workspace_ui::transport_header::{
    self, ClockState, DriverState, InputSignal, RecordState, TransportAction, TransportHeaderHost,
    TransportModel,
};
use rune::{El, col};

#[cfg(test)]
#[path = "header_tests.rs"]
mod tests;

fn beats(ticks: i64) -> f64 {
    ticks as f64 / rizz_core::PPQ as f64
}

pub(super) fn configured_punch(s: &Studio) -> Option<(f64, f64)> {
    if s.record.settings.length != Length::PunchLoop {
        return None;
    }
    let (start, end) = s.song.doc().loop_range()?;
    Some((beats(start.get()), beats(end.get())))
}

fn key(s: &Studio) -> String {
    // Keep the full open-session identity, even though the shared intent's
    // session slot fits only half a UUID. A re-arm retires the old take.
    format!("record-{}-{}", s.session_id, s.record.generation)
}

fn record_state(phase: Phase, beats_left: u8, passes: u16) -> RecordState {
    match phase {
        Phase::Idle => RecordState::Unarmed,
        Phase::Armed => RecordState::Armed,
        Phase::Opening => RecordState::Opening { beats_left },
        Phase::Recording => RecordState::Capturing,
        Phase::Finalizing => RecordState::Finalizing,
        Phase::Ready => RecordState::TakePending {
            take_label: if passes > 1 {
                format!("{passes} takes · WAVs saved ·")
            } else {
                "Take · WAV saved ·".into()
            },
        },
        Phase::Unimportable => RecordState::Unimportable,
    }
}

fn model(s: &Studio) -> TransportModel<Option<f64>> {
    let take = &s.record.take;
    let phase = take.phase();
    let cfg = &s.record.settings;
    let frame = s
        .frame
        .as_ref()
        .filter(|f| !s.lost && !f.device_lost && !f.status.fault_reset && f.status.sample_rate > 0);
    let clock = match frame {
        None => ClockState::Unavailable,
        Some(f) if f.status.playing => ClockState::Running {
            beats: beats(f.position_ticks),
        },
        Some(_) => ClockState::Stopped,
    };
    let driver = if s.lost {
        DriverState::Disconnected {
            reason: "audio unavailable".into(),
        }
    } else if s.null {
        DriverState::Silent
    } else {
        DriverState::Connected
    };
    let device = match s.record.selected() {
        Some(i) => format!("{} · {}", i + 1, s.record.devices[i].name),
        None if cfg.device.is_some() => "Missing input".into(),
        None => "System default input".into(),
    };
    let first = cfg.channel + 1;
    let route = if cfg.stereo {
        format!("stereo {first} + {}", first + 1)
    } else {
        format!("mono {first}")
    };
    // Trace bins are measured input maxima, clipped to unity for display.
    // Never substitute a master meter, empty history, or another phase.
    let input_signal = if phase == Phase::Recording {
        take.progress()
            .and_then(|(_, peaks)| peaks.last().copied())
            .map_or(InputSignal::NoMeasurement, |linear| InputSignal::Trace {
                linear,
            })
    } else {
        InputSignal::NoMeasurement
    };
    TransportModel {
        key: key(s),
        session: s.session_id.as_uuid().as_u64_pair().0,
        revision: s.song.ctl.document_revision(),
        clock,
        seconds: frame.map(|f| f.status.position_samples as f64 / f64::from(f.status.sample_rate)),
        record: record_state(phase, take.beats_left(), take.pass()),
        driver,
        // Show the actual requested interval through finalization, even if
        // the user changes the project's loop on another page mid-take.
        punch: if matches!(phase, Phase::Idle | Phase::Armed) {
            configured_punch(s)
        } else {
            s.record.punch
        },
        count_in_bars: (cfg.count_bars > 0).then_some(u32::from(cfg.count_bars)),
        supports_punch: true,
        supports_count_in: true,
        input_label: Some(format!("Selected: {device} · {route}")),
        input_signal,
        // Capture has no monitor path. MIDI monitoring is a separate control.
        monitor_muted: false,
    }
}

fn available(s: &Studio) -> bool {
    s.page == Page::Record
        && s.welcome.is_none()
        && s.prompt.is_none()
        && !s.project_path.active()
        && !s.commands.is_open()
        && !s.dock.modal()
        && !s.menus.is_open()
        && !s.link.open
        && s.forge.replace.is_none()
        && s.tour.is_none()
}

impl TransportHeaderHost for Studio {
    fn transport_intent(&mut self, action: TransportAction) {
        let (target, session, revision) = match &action {
            TransportAction::Stop {
                key,
                session,
                revision,
            }
            | TransportAction::CommitTake {
                key,
                session,
                revision,
            }
            | TransportAction::DiscardTake {
                key,
                session,
                revision,
            } => (key, *session, *revision),
        };
        if !available(self)
            || session != self.session_id.as_uuid().as_u64_pair().0
            || revision != self.song.ctl.document_revision()
            || *target != key(self)
        {
            return;
        }
        match action {
            TransportAction::Stop { .. } => {
                // Stop requests finalization; it never dismisses a saved WAV
                // or commits a take. The ordinary poll still owns delivery.
                self.record.take.stop();
                self.stop_transport();
            }
            _ if self.record.take.phase() != Phase::Ready => {}
            TransportAction::CommitTake { .. } => commit(self),
            TransportAction::DiscardTake { .. } => cancel(self),
        }
    }
}

pub(super) fn view(s: &Studio, p: &Palette, w: f32, h: f32) -> El {
    let model = model(s);
    let strip = transport_header::header(s, s.direction().tokens(), &model, (w - 24.).max(1.));
    let session = s.session_id;
    // Keep Stop above the scroll viewport. Allow room for the MIDI controls
    // after the audio section, including when its two columns stack.
    let width = w.max(456. * p.scale);
    let height = if width < 860. * p.scale { 828. } else { 528. } * p.scale;
    let panel = controls(s, p, width, height)
        .key(format!("{}-controls-{}", model.key, model.revision))
        .min_w(width)
        .min_h(height);
    col()
        .size(w, h)
        .fill(p.panel)
        // This is the Record page root, not the changing take or telemetry
        // subtree. A redraw must never pull focus off the user's controls.
        .on_mount(move |s: &mut Studio, tx| {
            if s.session_id == session && available(s) {
                tx.focus_when_shown(format!("wui-tsp-{}-stop", key(s)), true);
            }
        })
        .child(col().w(w).padding(12.).child(strip))
        .child(
            col()
                .key("record-scroll")
                .w(w)
                .h(0.)
                .min_h(0.)
                .grow(1.)
                .scroll_xy()
                .child(panel),
        )
}
