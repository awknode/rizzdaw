//! UI-owned clip gain review. The listener can ask for a receipt, never a decision.
use std::time::{Duration, Instant};

use rizz_core::{ClipId, Db, Track};
use rizz_ui::UiModel;
use rizz_ui::vm::proposal::{Decision, GainReview, Intent, Target};
use rizzdaw_cli::clip_gain::ClipGain;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::protocol::{busy, error, invalid};
use crate::Session;

mod preview;
#[cfg(test)]
mod tests;

const CAPABILITY: &str = "clip_gain.v1";
const PAGE: usize = 16;
const MAX_SELECTED: usize = 256;
const MAX_PENDING: usize = 4;
const MAX_RECEIPTS: usize = 128;
const REVIEW_TIME: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    token: String,
    action: String,
    capability: String,
    #[serde(default, deserialize_with = "required_params")]
    params: Option<Params>,
}

fn required_params<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Params>, D::Error> {
    Params::deserialize(d).map(Some)
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Params {
    Page {
        epoch: Uuid,
        offset: u16,
        snapshot: Option<Uuid>,
    },
    Submit {
        epoch: Uuid,
        operation_id: Uuid,
        expected_generation: u64,
        target: ClipId,
        gain_db: Level,
    },
    Poll {
        epoch: Uuid,
        operation_id: Uuid,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Level {
    Number(f64),
    Text(String),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Payload {
    generation: u64,
    target: ClipId,
    gain: f64,
}

pub(super) enum Request {
    Negotiate,
    Page(Uuid, usize, Option<Uuid>),
    Submit(Uuid, Uuid, Payload),
    Poll(Uuid, Uuid),
}

impl Request {
    pub(super) fn parse(bytes: &[u8], secret: &str) -> Result<Self, Value> {
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err(invalid());
        }
        let e: Envelope = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if e.version != 1 || e.capability != CAPABILITY {
            return Err(invalid());
        }
        if e.token != secret {
            return Err(error("unauthorized", "Invalid pairing."));
        }
        match (e.action.as_str(), e.params) {
            ("negotiate", None) => Ok(Self::Negotiate),
            (
                "selection",
                Some(Params::Page {
                    epoch,
                    offset,
                    snapshot,
                }),
            ) => Ok(Self::Page(epoch, offset.into(), snapshot)),
            (
                "receipt",
                Some(Params::Poll {
                    epoch,
                    operation_id,
                }),
            ) => Ok(Self::Poll(epoch, operation_id)),
            (
                "propose",
                Some(Params::Submit {
                    epoch,
                    operation_id,
                    expected_generation,
                    target,
                    gain_db,
                }),
            ) => {
                let gain = match gain_db {
                    Level::Number(n)
                        if (f64::from(ClipGain::MIN_DB)..=f64::from(ClipGain::MAX_DB))
                            .contains(&n) =>
                    {
                        n
                    }
                    Level::Text(t) if t == ClipGain::SILENCE => f64::NEG_INFINITY,
                    _ => return Err(invalid()),
                };
                Ok(Self::Submit(
                    epoch,
                    operation_id,
                    Payload {
                        generation: expected_generation,
                        target,
                        gain,
                    },
                ))
            }
            _ => Err(invalid()),
        }
    }
}

enum State {
    Pending {
        until: Instant,
        change: ClipGain,
    },
    Rejected,
    Stale,
    Expired,
    Applied {
        generation: Option<u64>,
        submissions: u64,
        audio: &'static str,
    },
}

struct Receipt {
    id: Uuid,
    payload: Payload,
    state: State,
}

impl Receipt {
    fn target(&self, epoch: Uuid) -> Target {
        Target {
            pairing: epoch.as_u128(),
            operation: self.id.as_u128(),
            generation: self.payload.generation,
            clip: self.payload.target,
        }
    }

    fn reply(&self, epoch: Uuid) -> Value {
        let (state, generation, audio) = match self.state {
            State::Pending { .. } => ("pending", None, None),
            State::Rejected => ("rejected", None, None),
            State::Stale => ("stale", None, None),
            State::Expired => ("expired", None, None),
            State::Applied {
                generation, audio, ..
            } => ("applied", generation, Some(audio)),
        };
        json!({"version":1,"ok":true,"capability":CAPABILITY,"epoch":epoch,
            "operation_id":self.id,"state":state,"applied_generation":generation,"audio":audio})
    }
}

pub(super) struct Review {
    epoch: Uuid,
    expires: Instant,
    selection: Option<(Uuid, u64, Vec<ClipId>)>,
    receipts: Vec<Receipt>,
    reviewing: Option<Uuid>,
    decision: Option<Intent>,
    prepare: Option<Uuid>,
    preview: Option<preview::Preview>,
}

fn track_for(session: &Session, target: ClipId) -> Option<&Track> {
    session
        .document()
        .tracks()
        .iter()
        .find(|t| t.clip(target).is_some())
        .map(AsRef::as_ref)
}

fn plan(session: &Session, payload: Payload) -> Option<ClipGain> {
    let ids = session.selection().clips;
    if ids.len() > MAX_SELECTED || !ids.contains(&payload.target) {
        return None;
    }
    ClipGain::plan(
        track_for(session, payload.target)?,
        payload.target,
        Db::new(payload.gain as f32)?,
    )
    .ok()
}

impl Review {
    #[cfg(test)]
    pub(super) fn new() -> Self {
        Self::paired(Instant::now() + REVIEW_TIME)
    }

    #[cfg(test)]
    pub(super) fn paired(expires: Instant) -> Self {
        Self {
            epoch: Uuid::new_v4(),
            expires,
            selection: None,
            receipts: Vec::new(),
            reviewing: None,
            decision: None,
            prepare: None,
            preview: None,
        }
    }

    pub(super) fn execute(&mut self, session: &Session, request: Request) -> Value {
        use Request::*;
        match request {
            Negotiate => {
                return json!({"version":1,"ok":true,"capability":CAPABILITY,"epoch":self.epoch,
                "max_selected":MAX_SELECTED,"page_size":PAGE,"review_seconds":REVIEW_TIME.as_secs()});
            }
            Page(e, ..) | Submit(e, ..) | Poll(e, _) if e != self.epoch => {
                return error("wrong_epoch", "Negotiate with the current pairing.");
            }
            Poll(_, id) | Submit(_, id, _) => {
                if let Some(r) = self.receipts.iter().find(|r| r.id == id) {
                    if let Submit(_, _, payload) = request
                        && r.payload != payload
                    {
                        return error("id_conflict", "Operation ID already used.");
                    }
                    return r.reply(self.epoch);
                }
                if matches!(request, Poll(..)) {
                    return error("not_found", "Unknown operation ID.");
                }
            }
            Page(..) => (),
        }
        if session.read_only() {
            return error("read_only", "This project is read only.");
        }
        let Some(generation) = session.edit_generation() else {
            return busy();
        };
        if let Page(_, offset, snapshot) = request {
            return self.page(session, generation, offset, snapshot);
        }
        let Submit(_, id, payload) = request else {
            return invalid();
        };
        if generation != payload.generation {
            return error("stale", "Read the selection again.");
        }
        // Never evict and then re-execute a used ID. Re-pair at capacity.
        if self.receipts.len() >= MAX_RECEIPTS || self.pending_count() >= MAX_PENDING {
            return error(
                "queue_full",
                "Review pending requests or start a new pairing.",
            );
        }
        let Some(change) = plan(session, payload) else {
            return error("unavailable", "Select an editable clip.");
        };
        if change.command().is_none() {
            return error("unchanged", "That clip already has this gain.");
        }
        let receipt = Receipt {
            id,
            payload,
            state: State::Pending {
                // One absolute cutoff follows this request into the render
                // worker and comparison stream, even while the UI is stalled.
                until: self.expires.min(Instant::now() + REVIEW_TIME),
                change,
            },
        };
        let reply = receipt.reply(self.epoch);
        self.receipts.push(receipt);
        reply
    }

    fn pending_count(&self) -> usize {
        self.receipts
            .iter()
            .filter(|r| matches!(r.state, State::Pending { .. }))
            .count()
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, session: &Session) {
        self.refresh(session);
        let Some((id, target, change)) = self.receipts.iter().find_map(|r| match r.state {
            State::Pending { change, .. } => Some((r.id, r.target(self.epoch), change)),
            _ => None,
        }) else {
            self.reviewing = None;
            return;
        };
        // Bind widget identity to the exact request even when a receipt expires
        // between pointer press and release. Never render tool-supplied labels.
        ui.push_id(target, |ui| {
            if self.reviewing != Some(id) {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Review gain").clicked() {
                        self.reviewing = Some(id);
                    }
                    ui.label(format!("{} pending", self.pending_count()));
                });
                return;
            }
            let Some(track) = session.document().track(change.track()) else {
                return;
            };
            let Some(card) = GainReview::project(target, track, change.before(), change.after())
            else {
                return;
            };
            ui.label(format!(
                "Track: {} · Clip: {} ({}) · ticks [{}–{})",
                card.track_name,
                card.clip_name,
                card.target.clip,
                card.start.get(),
                card.end.get()
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} → {} dB", card.before.get(), card.after.get()));
                if ui.button("Reject").clicked() {
                    self.decision = Some(card.decide(Decision::Reject));
                }
                if ui.button("Accept gain").clicked() {
                    self.decision = Some(card.decide(Decision::Accept));
                }
            });
            self.show_preview(ui, session, id);
        });
    }

    pub(super) fn refresh(&mut self, session: &Session) {
        let generation = session.edit_generation();
        for r in &mut self.receipts {
            match &mut r.state {
                State::Pending { until, .. } if Instant::now() >= *until => {
                    r.state = State::Expired
                }
                State::Pending { .. } if generation.is_some_and(|g| g != r.payload.generation) => {
                    r.state = State::Stale
                }
                State::Applied {
                    generation: applied,
                    submissions,
                    audio,
                } if *audio == "pending" => {
                    if session.link_rebuild_failed(*applied) {
                        *audio = "rebuild_failed";
                    } else if generation != *applied {
                        *audio = "unconfirmed";
                    } else if session.plan_submissions() > *submissions {
                        *audio = "submitted";
                    }
                }
                _ => (),
            }
        }
    }

    // Called after local dispatch, only by the UI of a still-active pairing.
    pub(super) fn decide(&mut self, session: &mut Session, ready: bool) {
        let Some(intent) = self.decision.take() else {
            return;
        };
        // A delayed click for an older receipt must not close another
        // operation's player, even when both belong to the same pairing.
        let Some(index) = self.receipts.iter().position(|r| {
            self.reviewing == Some(r.id)
                && r.target(self.epoch) == intent.target
                && matches!(r.state, State::Pending { .. })
        }) else {
            return;
        };
        self.reviewing = None;
        // Closing a device can take time. Recheck both deadlines after
        // teardown and again immediately before applying the edit.
        self.cancel_preview();
        let r = &mut self.receipts[index];
        let State::Pending { until, change } = r.state else {
            return;
        };
        if Instant::now() >= until {
            r.state = State::Expired;
        } else if intent.decision == Decision::Reject {
            r.state = State::Rejected;
        } else if !ready || session.busy() || session.edit_generation().is_none() {
            session
                .notices
                .push("Finish the current action, then review the proposal again.".into());
        } else if !session.read_only()
            && session.edit_generation() == Some(r.payload.generation)
            && plan(session, r.payload) == Some(change)
            && let Some(command) = change.command()
            && Instant::now() < until
            && session.edit_clip_properties(&[command]).is_ok()
        {
            r.state = State::Applied {
                generation: session.edit_generation(),
                submissions: session.plan_submissions(),
                audio: "pending",
            };
            session
                .notices
                .push("Clip gain applied. Audio update pending. Undo with Ctrl+Z.".into());
        } else {
            r.state = State::Stale;
            session
                .notices
                .push("Proposal no longer applies. Request a fresh change.".into());
        }
    }

    fn page(
        &mut self,
        session: &Session,
        generation: u64,
        offset: usize,
        expected: Option<Uuid>,
    ) -> Value {
        let ids = session.selection().clips;
        if ids.len() > MAX_SELECTED {
            return error("selection_limit", "Select at most 256 clips.");
        }
        let snapshot = if offset == 0 && expected.is_none() {
            let id = Uuid::new_v4();
            self.selection = Some((id, generation, ids.clone()));
            id
        } else if let Some((id, stamp, previous)) = &self.selection
            && Some(*id) == expected
            && *stamp == generation
            && previous == &ids
        {
            *id
        } else {
            return error("stale", "Read the selection again from the first page.");
        };
        if offset > ids.len() || !offset.is_multiple_of(PAGE) {
            return invalid();
        }
        let items: Vec<_> = ids[offset..]
            .iter()
            .take(PAGE)
            .filter_map(|&target| {
                let track = track_for(session, target)?;
                let change = ClipGain::plan(track, target, Db::UNITY).ok()?;
                Some(json!({"target":target,"track":track.id(),"gain_db":change.before()}))
            })
            .collect();
        let next = (offset + PAGE < ids.len()).then_some(offset + PAGE);
        json!({"version":1,"ok":true,"capability":CAPABILITY,"epoch":self.epoch,"generation":generation,
            "unit":ClipGain::UNIT,"min":ClipGain::MIN_DB,"max":ClipGain::MAX_DB,"silence":ClipGain::SILENCE,
            "snapshot":snapshot,"items":items,"next_offset":next})
    }
}
