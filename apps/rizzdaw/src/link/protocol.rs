//! The only messages allowed across the Link boundary. Never return a
//! parser, OS, or session error: those can contain input or private paths.
use rizz_core::{ConstantTempoMap, Samples, Ticks, TimeMap};
use rizz_ui::model::{TransportCmd, UiModel};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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

pub(super) struct Command {
    action: Action,
    pub transport: Option<TransportCmd>,
}

impl Command {
    pub fn parse(bytes: &[u8], secret: &str, allow: bool) -> Result<Self, Value> {
        let r: Request = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if r.version != 1 {
            return Err(invalid());
        }
        if r.token != secret {
            return Err(error("unauthorized", "Invalid pairing."));
        }
        let transport = match (r.action, r.ticks) {
            (Action::Status, None) => None,
            (Action::Play, None) => Some(TransportCmd::Play),
            // Same as manual Stop: retain position. Rewind is a separate seek.
            (Action::Pause | Action::Stop, None) => Some(TransportCmd::Stop),
            (Action::Seek, Some(t @ 0..=1_000_000_000)) => {
                Some(TransportCmd::Seek(Ticks(t.into())))
            }
            _ => return Err(invalid()),
        };
        if transport.is_some() && !allow {
            return Err(error("transport_denied", "This link is status only."));
        }
        Ok(Self {
            action: r.action,
            transport,
        })
    }

    /// The snapshot is observed, not a prediction of future engine state.
    pub fn success(&self, s: &Session, allow: bool) -> Value {
        let engine = s.engine();
        let doc = s.doc();
        let Ok(map) = ConstantTempoMap::new(s.document().tempo(), engine.sample_rate) else {
            return busy();
        };
        let ticks = map.samples_to_ticks(Samples(engine.position_samples));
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
