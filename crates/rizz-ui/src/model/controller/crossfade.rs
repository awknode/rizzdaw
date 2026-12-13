//! Transitions are pair metadata, independent of either clip's own fades.
//! Preserve foreign fields and stage all edits before publishing one snapshot.
use super::*;
use rizz_core::{Clip, Passthrough};
use serde_json::Value;

const KEY: &str = "org.rizzdaw.crossfade.v1";

pub(super) fn properties(c: &Clip) -> (bool, Option<ClipId>) {
    let Some(text) = c.passthrough().as_json() else {
        return (true, None);
    };
    let Ok(Value::Object(fields)) = serde_json::from_str(text) else {
        return (false, None);
    };
    if fields.contains_key("org.rizzdaw.pattern") || fields.contains_key("org.rizzdaw.rack") {
        return (false, None);
    }
    let from = fields
        .get(KEY)
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok());
    (from.is_some() || !fields.contains_key(KEY), from)
}

impl TrackView {
    /// Chronological crossings only. Reject a third layer anywhere in the
    /// intersection, including a long earlier take spanning several clips.
    pub(crate) fn crossings(&self) -> impl Iterator<Item = (usize, &ClipView, &ClipView)> {
        let mut earlier_end = 0;
        self.clips
            .windows(2)
            .enumerate()
            .filter_map(move |(i, pair)| {
                let (a, b) = (&pair[0], &pair[1]);
                let isolated = earlier_end <= b.start
                    && self
                        .clips
                        .get(i + 2)
                        .is_none_or(|next| next.start >= a.end());
                earlier_end = earlier_end.max(a.end());
                (isolated
                    && a.audio
                    && b.audio
                    && a.media.is_some()
                    && b.media.is_some()
                    && a.start < b.start
                    && b.start < a.end()
                    && a.end() < b.end())
                .then_some((i + 1, a, b))
            })
    }
}

impl DocumentController {
    pub(super) fn crossfade(&mut self, ids: &[ClipId], enabled: bool) -> ActionResult {
        let mut tracks = self.document().tracks().to_vec();
        let mut changed = false;
        for (view, track) in self.view.tracks.iter().zip(&mut tracks) {
            let mut clips = None;
            for (i, a, b) in view.crossings() {
                if (!ids.contains(&a.id) && !ids.contains(&b.id))
                    || (b.crossfade_from == Some(a.id)) == enabled
                {
                    continue;
                }
                let target = &mut clips.get_or_insert_with(|| track.clips().to_vec())[i];
                let mut fields: serde_json::Map<String, Value> =
                    serde_json::from_str(target.passthrough().as_json().unwrap_or("{}"))
                        .map_err(|_| "Cannot read clip metadata")?;
                if enabled {
                    fields.insert(KEY.into(), Value::String(a.id.to_string()));
                } else {
                    fields.remove(KEY);
                }
                let data = Passthrough::from_json(Value::Object(fields).to_string());
                *target = Arc::new((**target).clone().with_passthrough(data));
            }
            if let Some(clips) = clips {
                *track = Arc::new((**track).clone().with_clips(clips));
                changed = true;
            }
        }
        if changed {
            let next = Arc::new((**self.document()).clone().with_tracks(tracks));
            self.undo.push(
                if enabled {
                    "Crossfade"
                } else {
                    "Remove Crossfade"
                },
                next,
            );
            self.after_document_change();
        }
        Ok(None)
    }
}
