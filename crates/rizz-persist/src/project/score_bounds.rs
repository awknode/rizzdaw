//! Preserve rejected CR-014 score bytes. Canonicalizing whitespace alone can
//! turn an over-budget score into an eligible one on an unrelated save.
use super::{LoadedProject, ParamCodec, PersistError};
use rizz_core::{ClipId, Document, NativeInstrumentSlot, Passthrough, Track};
use rizz_score_wire::{Invalid, KEY, MAX_ENTRY, elements, entries, field};
use std::{collections::BTreeMap, sync::Arc};

fn invalid(_: Invalid) -> PersistError {
    PersistError::InvalidValue("Cannot preserve Forge score bytes".into())
}

fn visit<'a>(
    text: &'a str,
    mut f: impl FnMut(ClipId, &'a str) -> Result<(), Invalid>,
) -> Result<(), Invalid> {
    let Some(project) = field(text, "project")? else {
        return Ok(());
    };
    let Some(tracks) = field(project, "tracks")? else {
        return Ok(());
    };
    elements(tracks, |track| {
        let Some(clips) = field(track, "clips")? else {
            return Ok(());
        };
        elements(clips, |clip| {
            if let Some(score) = field(clip, KEY)? {
                let id = field(clip, "id")?.ok_or(Invalid)?;
                f(serde_json::from_str(id).map_err(|_| Invalid)?, score)?;
            }
            Ok(())
        })
    })
}

fn rejected(score: &str) -> bool {
    score.len() > MAX_ENTRY && entries(score).is_err()
}

// `part` is always a borrowed token returned by the same streaming decoder.
fn offset(text: &str, part: &str) -> Result<usize, Invalid> {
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

pub(super) struct CheckedCodec<'a> {
    inner: &'a dyn ParamCodec,
    blocked: BTreeMap<ClipId, &'a str>,
    projection_ok: bool,
}

impl<'a> CheckedCodec<'a> {
    pub(super) fn new(bytes: &'a [u8], inner: &'a dyn ParamCodec) -> Self {
        let mut blocked = BTreeMap::new();
        let projection_ok = bytes.len() <= MAX_ENTRY
            || std::str::from_utf8(bytes).is_ok_and(|text| {
                visit(text, |id, score| {
                    if rejected(score) {
                        blocked.insert(id, score);
                    }
                    Ok(())
                })
                .is_ok()
            });
        Self {
            inner,
            blocked,
            projection_ok,
        }
    }

    pub(super) fn restore(&self, loaded: &mut LoadedProject) -> Result<(), PersistError> {
        if self.blocked.is_empty() {
            return Ok(());
        }
        let mut tracks = loaded.document.tracks().to_vec();
        for track in &mut tracks {
            if !track
                .clips()
                .iter()
                .any(|c| self.blocked.contains_key(&c.id()))
            {
                continue;
            }
            let mut clips = track.clips().to_vec();
            for clip in &mut clips {
                let Some(raw) = self.blocked.get(&clip.id()) else {
                    continue;
                };
                let text = clip
                    .passthrough()
                    .as_json()
                    .ok_or_else(|| invalid(Invalid))?;
                let compact = field(text, KEY)
                    .map_err(invalid)?
                    .ok_or_else(|| invalid(Invalid))?;
                let start = offset(text, compact).map_err(invalid)?;
                let mut data = text.to_owned();
                data.replace_range(start..start + compact.len(), raw);
                *clip = Arc::new(
                    (**clip)
                        .clone()
                        .with_passthrough(Passthrough::from_json(data)),
                );
            }
            *track = Arc::new((**track).clone().with_clips(clips));
        }
        loaded.document = Arc::new((*loaded.document).clone().with_tracks(tracks));
        Ok(())
    }
}

impl ParamCodec for CheckedCodec<'_> {
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.projection_ok
            && !track
                .clips()
                .iter()
                .any(|c| self.blocked.contains_key(&c.id()))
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
    let mut preserve = BTreeMap::new();
    let mut live = std::collections::BTreeSet::new();
    for track in doc.tracks() {
        for clip in track.clips() {
            if track.native_instrument().is_some() {
                live.insert(clip.id());
            }
            if let Some(text) = clip.passthrough().as_json()
                && text.len() > MAX_ENTRY
                && let Some(score) = field(text, KEY).map_err(invalid)?
                && rejected(score)
            {
                preserve.insert(clip.id(), score);
            }
        }
    }
    if preserve.is_empty() && (live.is_empty() || bytes.len() <= MAX_ENTRY) {
        return Ok(bytes);
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid(Invalid))?;
    let mut output = Vec::new();
    let mut cursor = 0;
    visit(text, |id, compact| {
        if live.contains(&id) && (rejected(compact) || preserve.contains_key(&id)) {
            return Err(Invalid);
        }
        if let Some(raw) = preserve.remove(&id) {
            let start = offset(text, compact)?;
            output.extend_from_slice(bytes.get(cursor..start).ok_or(Invalid)?);
            output.extend_from_slice(raw.as_bytes());
            cursor = start + compact.len();
        }
        Ok(())
    })
    .map_err(invalid)?;
    if !preserve.is_empty() {
        return Err(invalid(Invalid));
    }
    if cursor == 0 {
        return Ok(bytes);
    }
    output.extend_from_slice(&bytes[cursor..]);
    Ok(output)
}
