//! A recipe can rebuild audio from a saved score without ever resolving
//! the previous WAV. Only the new, verified output can become live.
use super::*;
use rizz_core::ConstantTempoMap;
use rizz_engine::{forge_print::PrintPlan, forge_score};

const SLOT: &str = "org.rizzdaw.forge";

pub struct RecipeScore {
    owner: TrackId,
    original: NativeInstrumentSlot,
    wrapper: Arc<Clip>,
    clips: Vec<Clip>,
    rate: u32,
}

impl RecipeScore {
    /// `slot` comes from persistence's bounded v1 decoder. Validate the
    /// embedded score against the *original* clock, graph and automation
    /// before staging any changes. A stale wrapper is never reinterpreted.
    pub fn read(
        host: &ProjectForge<'_>,
        doc: &Document,
        owner: TrackId,
        slot: &NativeInstrumentSlot,
    ) -> io::Result<Self> {
        let track = doc
            .track(owner)
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        let [wrapper] = track.clips() else {
            return Err(invalid("Expected one Forge backing"));
        };
        if !slot.enabled || track.native_instrument().is_some() {
            return Err(invalid("Expected enabled saved Forge slot"));
        }
        let media = doc
            .media()
            .get(&wrapper.media())
            .ok_or_else(|| invalid("Missing Forge media"))?;
        let rate = media.native_rate();
        let map =
            ConstantTempoMap::new(doc.tempo(), rate).map_err(|_| invalid("Invalid Forge rate"))?;
        let score = forge_score::read(doc, track, slot.id, &map, &mut Default::default())
            .map_err(invalid)?;
        let saved = Self {
            owner,
            original: slot.clone(),
            wrapper: Arc::clone(wrapper),
            clips: score.clips,
            rate,
        };
        // The saved slot is still opaque here. Use the same checked shadow as
        // reprinting so preflight resolves the original owner's MIDI effects.
        let plan = saved.plan(host, doc, slot)?;
        if plan.render_key() != &score.render_key
            || plan.span().ticks != wrapper.length()
            || plan.span().frames as u64 != media.length_frames()
        {
            return Err(invalid("Stale Forge score or compatibility span"));
        }
        Ok(saved)
    }

    fn edited(&self, doc: &Document, slot: &NativeInstrumentSlot) -> io::Result<Track> {
        let track = doc
            .track(self.owner)
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        let mut fields: serde_json::Map<String, Value> =
            serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        let patch: Value = serde_json::from_str(&self.original.patch_json)?;
        let expected = json!({"version":1,"id":self.original.id,"enabled":true,"patch":patch});
        if slot.id != self.original.id
            || !slot.enabled
            || track.native_instrument().is_some()
            || fields.remove(SLOT) != Some(expected)
            || track.clips() != std::slice::from_ref(&self.wrapper)
        {
            return Err(invalid(
                "Cannot change the saved Forge identity or backing clip",
            ));
        }
        Ok((**track)
            .clone()
            .with_passthrough(Passthrough::from_json(Value::Object(fields).to_string())))
    }

    pub fn plan(
        &self,
        host: &ProjectForge<'_>,
        doc: &Document,
        slot: &NativeInstrumentSlot,
    ) -> io::Result<PrintPlan> {
        let track = self.edited(doc, slot)?;
        let (shadow, _) = ProjectForge::print_shadow(doc, &track, slot, &self.clips)?;
        host.bind(&track, slot)?
            .preflight(&shadow, &self.clips, self.rate, &Default::default())
    }

    pub fn publish(
        &self,
        host: &ProjectForge<'_>,
        doc: &Document,
        slot: &NativeInstrumentSlot,
    ) -> io::Result<Document> {
        let (next, pending) = self.stage(host, doc, slot)?;
        // The CLI owns the private staging directory until the project is
        // published. Its rollback guard now owns this verified WAV too.
        pending.keep();
        Ok(next)
    }

    /// Prepare a saved-score reprint for a host that publishes asynchronously.
    /// Check the receipt again before installation and keep it only after the
    /// document takes ownership. As for `publish`, the old WAV is not an input.
    pub fn stage(
        &self,
        host: &ProjectForge<'_>,
        doc: &Document,
        slot: &NativeInstrumentSlot,
    ) -> io::Result<(Document, PendingPrint)> {
        let track = self.edited(doc, slot)?;
        host.publish(
            doc,
            &track,
            slot.clone(),
            self.rate,
            &self.clips,
            Some(&self.wrapper),
        )
    }
}
