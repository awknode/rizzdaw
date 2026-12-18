//! Worker-side snapshot. Nothing here is retained by a rendering voice.
use super::{Chain, Effect, Note, ProjectKey};
use rizz_core::{Document, Track};
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Default)]
pub struct Resolved {
    chain: Chain,
    key: Option<ProjectKey>,
}

impl Resolved {
    /// Resolve the key only when it participates in pitch selection. In
    /// particular, changing a song key must not invalidate a velocity print.
    pub fn read(doc: &Document, track: &Track) -> Result<Self, String> {
        let Some(raw) = track.passthrough().as_json() else {
            return Ok(Self::default());
        };
        if !raw.contains(super::KEY) && !raw.contains("\\u") {
            return Ok(Self::default());
        }
        let chain = Chain::read(track)?.unwrap_or_default();
        let mut key = None;
        if chain
            .effects()
            .iter()
            .any(|e| matches!(e, Effect::Chord { .. } | Effect::Scale {}))
        {
            key = ProjectKey::read(doc)?;
            if key.is_none()
                && chain
                    .effects()
                    .iter()
                    .any(|e| matches!(e, Effect::Scale {}))
            {
                return Err("Set the project key before using the Scale MIDI effect".into());
            }
        }
        Ok(Self { chain, key })
    }

    pub(crate) fn active(&self) -> bool {
        !self.chain.effects().is_empty()
    }

    pub(crate) fn print_inputs(&self) -> Option<Value> {
        self.active()
            .then(|| json!({"chain": self.chain.to_value(), "key": self.key}))
    }

    pub(crate) fn transform<'a>(
        &self,
        notes: &'a [Note],
        ticks: i64,
    ) -> Result<Cow<'a, [Note]>, &'static str> {
        self.chain
            .transform(notes, ticks, self.key)
            .map_err(|_| "MIDI effects cannot fit this pattern; reduce expansion or held notes")
    }
}
