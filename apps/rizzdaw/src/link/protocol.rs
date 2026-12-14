//! The only messages allowed across the Link boundary. Never return a
//! parser, OS, or session error: those can contain input or private paths.
use rizz_core::{ConstantTempoMap, Samples, Ticks, TimeMap};
use rizz_ui::model::{ModelAction, TransportCmd, UiModel};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::proposals;
use crate::Session;

#[derive(Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Action {
    Status,
    Play,
    Pause,
    Stop,
    Seek,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u8,
    token: String,
    action: Action,
    #[serde(default, deserialize_with = "ticks")]
    ticks: Option<u32>,
}

// Missing and null are different on the wire.
fn ticks<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    u32::deserialize(d).map(Some)
}

pub(super) fn error(code: &str, message: &str) -> Value {
    json!({"version":1, "ok":false, "error":{"code":code,"message":message}})
}

pub(super) fn invalid() -> Value {
    error("invalid_request", "Expected one valid Link v1 request.")
}

pub(super) fn busy() -> Value {
    error(
        "busy",
        "Link unavailable. Return to the arrangement and close dialogs.",
    )
}

pub(super) enum Command {
    Playback(Playback),
    Proposal(proposals::Request),
}

pub(super) struct Playback {
    action: Action,
    transport: Option<TransportCmd>,
}

impl Command {
    pub fn parse(bytes: &[u8], secret: &str, allow: bool) -> Result<Self, Value> {
        let Ok(r) = serde_json::from_slice::<Request>(bytes) else {
            return proposals::Request::parse(bytes, secret).map(Self::Proposal);
        };
        if r.version != 1 {
            return Err(invalid());
        }
        if r.token != secret {
            return Err(error("unauthorized", "Invalid pairing."));
        }
        let transport = match (r.action, r.ticks) {
            (Action::Status, None) => None,
            (Action::Play, None) => Some(TransportCmd::Play),
            (Action::Pause | Action::Stop, None) => Some(TransportCmd::Stop),
            (Action::Seek, Some(t @ 0..=1_000_000_000)) => {
                Some(TransportCmd::Seek(Ticks(t.into())))
            }
            _ => return Err(invalid()),
        };
        if transport.is_some() && !allow {
            return Err(error("transport_denied", "This link is status only."));
        }
        Ok(Self::Playback(Playback {
            action: r.action,
            transport,
        }))
    }
}

impl Playback {
    /// Use one observed snapshot for both the reply and the pause target.
    pub fn execute(&self, s: &mut Session, allow: bool) -> Value {
        let engine = s.engine();
        let Ok(map) = ConstantTempoMap::new(s.document().tempo(), engine.sample_rate) else {
            return busy();
        };
        let ticks = map.samples_to_ticks(Samples(engine.position_samples));
        // Native Stop returns to the play start (R-ENG-04). For pause, queue
        // the hold point immediately after Stop in this same UI dispatch.
        // Seek updates the return point even during the native stop fade.
        let hold =
            (self.action == Action::Pause && engine.playing).then_some(TransportCmd::Seek(ticks));
        for cmd in self.transport.into_iter().chain(hold) {
            if s.apply(ModelAction::Transport(cmd)).is_err() {
                return error("rejected", "The session did not accept this command.");
            }
        }
        let doc = s.doc();
        json!({
            "version":1, "ok":true, "action": self.action,
            "accepted": self.transport.is_some(),
            "status": {
                "playing":engine.playing, "position_ticks":ticks.get(),
                "position_samples":engine.position_samples, "sample_rate":engine.sample_rate,
                "tempo_bpm":doc.tempo_bpm, "transport_allowed":allow,
                "track_count":doc.tracks.len(), "null_audio":s.audio.null
            }
        })
    }
}
