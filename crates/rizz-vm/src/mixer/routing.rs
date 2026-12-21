//! Host-independent routing operations. Never apply the legacy canvas fields
//! as a replacement for a v2 patch. Perform the host checkpoint and editability
//! checks before planning, then validate the completed graph before publication.
use super::{Action, Duck, Intent, ReturnKind, SendSlot, Strip};
use rizz_core::{DeviceKind, Document, Track};
use rizz_engine::mix::{Patch, Role, v2};
use std::sync::Arc;

/// Decode only for a new host revision, sharing source and destination lists.
pub fn strips(doc: &Document, revision: u64) -> Vec<Strip> {
    let patches: Vec<_> = doc
        .tracks()
        .iter()
        .filter_map(|t| Some((t, v2::Patch::read(t).ok()?)))
        .collect();
    let sources: Arc<[_]> = patches
        .iter()
        .map(|(t, _)| (t.id(), t.name().to_owned()))
        .collect();
    let destinations: Arc<[_]> = patches
        .iter()
        .filter(|(_, p)| p.role != v2::Role::Track)
        .map(|(t, _)| (t.id(), t.name().to_owned()))
        .collect();
    patches
        .into_iter()
        .map(|(t, p)| Strip {
            revision,
            track: t.id(),
            output: p.output,
            sends: p
                .sends
                .iter()
                .map(|s| SendSlot {
                    target: s.target,
                    db: s.db,
                    pre: s.tap == v2::Tap::PreFader,
                })
                .collect(),
            duck: Duck {
                source: p.duck_from,
                amount_db: p.duck.amount_db,
                attack_ms: p.duck.attack_ms,
                release_ms: p.duck.release_ms,
                muted_trigger: p.duck.key_tap == v2::Tap::PreFader,
            },
            keys: t
                .devices()
                .iter()
                .filter_map(|d| match d.kind() {
                    DeviceKind::Builtin(kind) if rizz_dsp::key::supports_key(*kind) => Some((
                        d.id(),
                        p.device_keys
                            .iter()
                            .find(|k| k.device == d.id())
                            .map(|k| k.source),
                    )),
                    _ => None,
                })
                .collect(),
            sources: sources.clone(),
            destinations: destinations.clone(),
        })
        .collect()
}

/// One accepted change. The host assigns new return identities and owns history.
#[derive(Debug)]
pub enum Edit {
    Add(ReturnKind),
    Replace {
        label: &'static str,
        track: Arc<Track>,
    },
}

/// Re-resolve the control on the same immutable snapshot used for the edit.
/// `None` denotes a busy host. No saved patch or history is mutated here.
pub fn plan(doc: &Document, revision: Option<u64>, intent: Intent) -> Result<Edit, String> {
    if revision != Some(intent.revision)
        || !strips(doc, intent.revision)
            .iter()
            .any(|s| s.track == intent.track && s.accepts(intent))
    {
        return Err("Routing changed; reopen the mixer controls and retry".into());
    }
    let id = intent.track;
    let mut p = v2::Patch::read(doc.track(id).ok_or("Missing channel")?)?;
    let tap = |pre| {
        if pre {
            v2::Tap::PreFader
        } else {
            v2::Tap::PostFader
        }
    };
    let label = match intent.action {
        Action::Add(kind) => return Ok(Edit::Add(kind)),
        Action::Send { index, value } => {
            if let Some(s) = value {
                let send = v2::Send {
                    target: s.target,
                    db: s.db,
                    tap: tap(s.pre),
                };
                if index == p.sends.len() {
                    p.sends.push(send)
                } else {
                    p.sends[index] = send
                }
            } else {
                let removed = p.sends.remove(index);
                if p.sends.is_empty() {
                    p.idle_send_db = removed.db.min(0.);
                }
            }
            "Edit Send"
        }
        Action::Duck(d) => {
            p.duck_from = d.source;
            p.duck.amount_db = d.amount_db;
            p.duck.attack_ms = d.attack_ms;
            p.duck.release_ms = d.release_ms;
            p.duck.key_tap = tap(d.muted_trigger);
            "Edit Duck"
        }
        Action::Key { device, source } => {
            if let Some(source) = source {
                if let Some(k) = p.device_keys.iter_mut().find(|k| k.device == device) {
                    k.source = source;
                } else {
                    p.device_keys.push(v2::DeviceKey {
                        device,
                        source,
                        tap: v2::Tap::PostFader,
                    });
                }
            } else {
                p.device_keys.retain(|k| k.device != device);
            }
            "Edit Device Key"
        }
    };

    let track = p.apply(doc.track(id).ok_or("Missing channel")?)?;
    Ok(Edit::Replace {
        label,
        track: Arc::new(track),
    })
}

/// The existing map editor addresses only the first send. The full patch
/// remains authoritative, including extra sends, tap points and key routes.
pub fn map_fields(p: &v2::Patch) -> Patch {
    Patch {
        role: match p.role {
            v2::Role::Track => Role::Track,
            v2::Role::Room => Role::Room,
            v2::Role::Echo => Role::Echo,
            v2::Role::Group | v2::Role::Return => Role::Group,
        },
        output: p.output,
        send: p.sends.first().map(|s| s.target),
        send_db: p.sends.first().map_or(p.idle_send_db, |s| s.db),
        duck_from: p.duck_from,
        duck_db: p.duck.amount_db,
        volume: p.volume.clone(),
        pan: p.pan.clone(),
        cutoff: p.cutoff.clone(),
        position: p.position,
        ..Default::default()
    }
}
