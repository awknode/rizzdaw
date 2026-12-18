//! Preserve rejected CR-014 score and patch bytes. Compacting whitespace or
//! duplicate keys must never enable an instrument on an unrelated save.
use super::{LoadedProject, ParamCodec, PersistError};
use rizz_core::{ClipId, Document, NativeInstrumentSlot, Passthrough, Track, TrackId};
use rizz_score_wire::{Invalid, KEY, MAX_ENTRY, elements, entries, field};
use std::{collections::BTreeMap, sync::Arc};

mod patch;

pub(super) fn unique_fields(raw: &str) -> bool {
    serde_json::from_str::<patch::Unique>(raw).is_ok()
}

const SLOT: &str = "org.rizzdaw.forge";

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Owner {
    Track(TrackId),
    Clip(ClipId),
}

impl Owner {
    fn rejected(self, raw: &str) -> bool {
        match self {
            Self::Track(_) => patch::rejected(raw),
            Self::Clip(_) => rejected(raw),
        }
    }
}

fn invalid(_: Invalid) -> PersistError {
    PersistError::InvalidValue("Cannot preserve Forge wire bytes".into())
}

fn visit<'a>(
    text: &'a str,
    mut f: impl FnMut(Owner, &'a str) -> Result<(), Invalid>,
) -> Result<(), Invalid> {
    let Some(project) = field(text, "project")? else {
        return Ok(());
    };
    let Some(tracks) = field(project, "tracks")? else {
        return Ok(());
    };
    elements(tracks, |track| {
        if let Some(slot) = field(track, SLOT)? {
            let id = field(track, "id")?.ok_or(Invalid)?;
            f(
                Owner::Track(serde_json::from_str(id).map_err(|_| Invalid)?),
                slot,
            )?;
        }
        let Some(clips) = field(track, "clips")? else {
            return Ok(());
        };
        elements(clips, |clip| {
            if let Some(score) = field(clip, KEY)? {
                let id = field(clip, "id")?.ok_or(Invalid)?;
                f(
                    Owner::Clip(serde_json::from_str(id).map_err(|_| Invalid)?),
                    score,
                )?;
            }
            Ok(())
        })
    })
}

fn rejected(score: &str) -> bool {
    score.len() > MAX_ENTRY && entries(score).is_err()
}

// `part` is always a borrowed token returned by the same streaming decoder.
pub(super) fn offset(text: &str, part: &str) -> Result<usize, Invalid> {
    let start = part
        .as_ptr()
        .addr()
        .checked_sub(text.as_ptr().addr())
        .ok_or(Invalid)?;
    text.get(start..)
        .filter(|s| s.starts_with(part))
        .map(|_| start)
        .ok_or(Invalid)
}

fn with_raw_field(packed: Passthrough, name: &str, raw: &str) -> Result<Passthrough, PersistError> {
    let text = packed.as_json().ok_or_else(|| invalid(Invalid))?;
    let compact = field(text, name)
        .map_err(invalid)?
        .ok_or_else(|| invalid(Invalid))?;
    let start = offset(text, compact).map_err(invalid)?;
    let mut data = text.to_owned();
    data.replace_range(start..start + compact.len(), raw);
    Ok(Passthrough::from_json(data))
}

/// Repacking with Studio or other side-map supplements must not shrink the
/// score in the expected snapshot. The verifier separately checks the DTO.
pub(crate) fn repack(
    original: &Passthrough,
    packed: Passthrough,
) -> Result<Passthrough, PersistError> {
    if let Some(text) = original.as_json()
        && text.len() > MAX_ENTRY
        && let Some(raw) = field(text, KEY).map_err(invalid)?
        && rejected(raw)
    {
        return with_raw_field(packed, KEY, raw);
    }
    Ok(packed)
}

fn blocked_slot(fields: &Passthrough) -> Result<Option<&str>, PersistError> {
    let Some(text) = fields.as_json() else {
        return Ok(None);
    };
    Ok(field(text, SLOT)
        .map_err(invalid)?
        .filter(|slot| patch::rejected(slot)))
}

pub(crate) fn repack_track(
    original: &Passthrough,
    packed: Passthrough,
) -> Result<Passthrough, PersistError> {
    match blocked_slot(original)? {
        Some(raw) => with_raw_field(packed, SLOT, raw),
        None => Ok(packed),
    }
}

pub(super) struct CheckedCodec<'a> {
    inner: &'a dyn ParamCodec,
    blocked: BTreeMap<Owner, &'a str>,
}

impl<'a> CheckedCodec<'a> {
    pub(super) fn new(
        bytes: &'a [u8],
        root: &serde_json::Value,
        inner: &'a dyn ParamCodec,
    ) -> Result<Self, PersistError> {
        let mut blocked = BTreeMap::new();
        // Look up decoded keys (including escaped names). For score-bearing
        // input, reject ambiguous wire paths even below the byte threshold:
        // a Value alone would silently select the last duplicated identity.
        let has_forge = root
            .pointer("/project/tracks")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .any(|t| {
                t.get(SLOT).is_some()
                    || t.get("clips")
                        .and_then(|v| v.as_array())
                        .is_some_and(|clips| clips.iter().any(|c| c.get(KEY).is_some()))
            });
        if has_forge {
            let text = std::str::from_utf8(bytes).map_err(|_| invalid(Invalid))?;
            visit(text, |id, raw| {
                if id.rejected(raw) && blocked.insert(id, raw).is_some() {
                    return Err(Invalid);
                }
                Ok(())
            })
            .map_err(invalid)?;
        }
        Ok(Self { inner, blocked })
    }

    pub(super) fn restore(&self, loaded: &mut LoadedProject) -> Result<(), PersistError> {
        if self.blocked.is_empty() {
            return Ok(());
        }
        let mut tracks = loaded.document.tracks().to_vec();
        for track in &mut tracks {
            if let Some(raw) = self.blocked.get(&Owner::Track(track.id())) {
                let data = with_raw_field(track.passthrough().clone(), SLOT, raw)?;
                *track = Arc::new((**track).clone().with_passthrough(data));
            }
            if !track
                .clips()
                .iter()
                .any(|c| self.blocked.contains_key(&Owner::Clip(c.id())))
            {
                continue;
            }
            let mut clips = track.clips().to_vec();
            for clip in &mut clips {
                let Some(raw) = self.blocked.get(&Owner::Clip(clip.id())) else {
                    continue;
                };
                let data = with_raw_field(clip.passthrough().clone(), KEY, raw)?;
                *clip = Arc::new((**clip).clone().with_passthrough(data));
            }
            *track = Arc::new((**track).clone().with_clips(clips));
        }
        loaded.document = Arc::new((*loaded.document).clone().with_tracks(tracks));
        Ok(())
    }
}

impl ParamCodec for CheckedCodec<'_> {
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        !self.blocked.contains_key(&Owner::Track(track.id()))
            && !track
                .clips()
                .iter()
                .any(|c| self.blocked.contains_key(&Owner::Clip(c.id())))
            && self.inner.accepts_forge(doc, track, slot)
    }

    fn choices(&self, device_type: &str, key: &str) -> Option<&'static [&'static str]> {
        self.inner.choices(device_type, key)
    }

    fn models_number(&self, device_type: &str, key: &str) -> bool {
        self.inner.models_number(device_type, key)
    }
}

pub(crate) fn for_save(bytes: Vec<u8>, doc: &Document) -> Result<Vec<u8>, PersistError> {
    let bytes = super::midi_fx_bounds::for_save(bytes)?;
    let mut preserve = BTreeMap::new();
    let mut live = std::collections::BTreeSet::new();
    for track in doc.tracks() {
        if track.native_instrument().is_some() {
            live.insert(Owner::Track(track.id()));
        }
        if let Some(slot) = blocked_slot(track.passthrough())? {
            preserve.insert(Owner::Track(track.id()), slot);
        }
        for clip in track.clips() {
            if track.native_instrument().is_some() {
                live.insert(Owner::Clip(clip.id()));
            }
            if let Some(text) = clip.passthrough().as_json()
                && text.len() > MAX_ENTRY
                && let Some(score) = field(text, KEY).map_err(invalid)?
                && rejected(score)
            {
                preserve.insert(Owner::Clip(clip.id()), score);
            }
        }
    }
    if preserve.is_empty() && bytes.len() <= MAX_ENTRY {
        return Ok(bytes);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid(Invalid))?;
    // Both writers emit literal object keys, including for legacy supplements.
    if preserve.is_empty() && !text.contains(KEY) && !text.contains(SLOT) {
        return Ok(bytes);
    }
    // Slot and clip fields may occur in either order within the same track.
    let mut edits = BTreeMap::new();
    visit(text, |id, written| {
        let replacement = if let Some(raw) = preserve.remove(&id) {
            std::borrow::Cow::Borrowed(raw)
        } else if id.rejected(written) {
            // Pretty indentation alone may cross a limit. Compact just this
            // token, never the original over-budget tokens handled above.
            let value = serde_json::from_str::<serde_json::Value>(written).map_err(|_| Invalid)?;
            std::borrow::Cow::Owned(serde_json::to_string(&value).map_err(|_| Invalid)?)
        } else {
            return Ok(());
        };
        if live.contains(&id) && id.rejected(&replacement) {
            return Err(Invalid);
        }
        let start = offset(text, written)?;
        edits.insert(start, (written.len(), replacement));
        Ok(())
    })
    .map_err(invalid)?;
    if !preserve.is_empty() {
        return Err(invalid(Invalid));
    }
    if edits.is_empty() {
        return Ok(bytes);
    }
    let mut output = Vec::with_capacity(bytes.len());
    let mut cursor = 0;
    for (start, (len, replacement)) in edits {
        output.extend_from_slice(bytes.get(cursor..start).ok_or_else(|| invalid(Invalid))?);
        output.extend_from_slice(replacement.as_bytes());
        cursor = start + len;
    }
    output.extend_from_slice(&bytes[cursor..]);
    Ok(output)
}
