//! CR-014 worker adapter for trusted local projects. The application selects
//! the project path, descriptor codec and processor factory. Do not use this
//! filesystem resolver for sandboxed recipe inspection or on the audio thread.
use rizz_core::{
    BuiltinKind, Clip, ClipId, DeviceSlot, Document, MediaId, MediaRef, NativeInstrumentSlot,
    Passthrough, Ticks, Track, TrackId, processor::Processor,
};
use rizz_engine::{
    ProcessorFactory,
    forge_node::{Patch, lanes},
    forge_patch::RecipeBanks,
    forge_print::BoundSource,
    forge_score::Prepared,
};
use rizz_persist::{ParamCodec, paths::MediaLocation};
use serde_json::{Value, json};
use std::{cell::RefCell, io, path::Path, sync::Arc};

mod receipt;
mod reprint;
pub use receipt::PendingPrint;
pub use reprint::RecipeScore;

/// One worker's resolver, shared by open, save verification and plan compile.
/// Only immutable generated tables are cached. Every verification reads the
/// current document, sample rate, score, media reference and file contents.
pub struct ProjectForge<'a> {
    project: &'a Path,
    codec: &'a dyn ParamCodec,
    processors: &'a dyn ProcessorFactory,
    banks: RefCell<RecipeBanks>,
}

fn invalid(why: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl<'a> ProjectForge<'a> {
    pub fn new(
        project: &'a Path,
        codec: &'a dyn ParamCodec,
        processors: &'a dyn ProcessorFactory,
    ) -> Self {
        Self {
            project,
            codec,
            processors,
            banks: RefCell::default(),
        }
    }

    /// Bind a self-contained instrument. External signal sources require the
    /// corresponding compiled graph and print hooks. Until those can be
    /// verified together, refuse such tracks rather than keying empty inputs.
    pub fn bind<'s>(
        &self,
        track: &Track,
        slot: &'s NativeInstrumentSlot,
    ) -> io::Result<BoundSource<'s>> {
        let mut banks = self
            .banks
            .try_borrow_mut()
            .map_err(|_| invalid("Recursive Forge binding"))?;
        BoundSource::for_project(track, slot, &mut banks)
    }

    fn conversion_track(doc: &Document, owner: TrackId) -> io::Result<&Track> {
        let track = doc
            .track(owner)
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        let fields: Value = serde_json::from_str(track.passthrough().as_json().unwrap_or("{}"))?;
        if track.native_instrument().is_some() || fields.get("org.rizzdaw.forge").is_some() {
            return Err(invalid("Cannot replace an existing instrument"));
        }
        Ok(track)
    }

    /// Validate a new conversion without reading or writing media. Only
    /// original synth clips are accepted; existing prints require verification.
    pub fn plan_conversion(
        &self,
        doc: &Document,
        owner: TrackId,
        slot: &NativeInstrumentSlot,
        rate: u32,
    ) -> io::Result<rizz_engine::forge_print::PrintPlan> {
        let track = Self::conversion_track(doc, owner)?;
        let clips: Vec<_> = track.clips().iter().map(|clip| (**clip).clone()).collect();
        let (shadow, _) = Self::print_shadow(doc, track, slot, &clips)?;
        self.bind(track, slot)?
            .preflight(&shadow, &clips, rate, &Default::default())
    }

    /// Make a dedicated instrument track from existing editable synth clips.
    /// Only return a complete, reverified snapshot. The caller must still
    /// atomically save it or install it as one edit against the same revision.
    pub fn convert(
        &self,
        doc: &Document,
        owner: TrackId,
        slot: NativeInstrumentSlot,
        rate: u32,
    ) -> io::Result<Document> {
        let (next, receipt) = self.stage_conversion(doc, owner, slot, rate)?;
        receipt.keep();
        Ok(next)
    }

    /// Desktop conversion keeps rollback ownership until the host rechecks
    /// its editor revision. Only the embedded notes supply the source audio.
    pub fn stage_conversion(
        &self,
        doc: &Document,
        owner: TrackId,
        slot: NativeInstrumentSlot,
        rate: u32,
    ) -> io::Result<(Document, PendingPrint)> {
        let track = Self::conversion_track(doc, owner)?;
        let clips: Vec<_> = track.clips().iter().map(|clip| (**clip).clone()).collect();
        self.publish(doc, track, slot, rate, &clips, None)
    }

    /// Validate a patch request only after checking the live original. This
    /// path never replaces the existing score, slot ID or automation.
    pub fn stage_patch(
        &self,
        doc: &Document,
        owner: TrackId,
        device: rizz_core::DeviceId,
        action: &Value,
        replace: bool,
    ) -> io::Result<(Document, PendingPrint)> {
        self.reprint(doc, owner, None, |slot, _| {
            if slot.id != device || !slot.enabled {
                return Err(invalid("Select an enabled Forge instrument"));
            }
            let previous = (!replace).then_some(slot.patch_json.as_str());
            slot.patch_json =
                crate::forge_edit::patch(previous, action).map_err(io::Error::other)?;
            Ok(())
        })
    }

    /// Edit one verified snapshot off-thread. The callback receives all original
    /// clips, never the backing as a source. Save the returned document with
    /// `save_atomic` against the same revision. Unresolved modulation, racks,
    /// host automation and plugins remain gated by `bind` for both snapshots.
    pub fn regenerate(
        &self,
        doc: &Document,
        owner: TrackId,
        edit: impl FnOnce(&mut NativeInstrumentSlot, &mut Vec<Clip>) -> io::Result<()>,
    ) -> io::Result<Document> {
        let (next, receipt) = self.reprint(doc, owner, None, edit)?;
        receipt.keep();
        Ok(next)
    }

    /// Desktop automation is an edit of a trusted live source. Verify the
    /// original binding before replacing any of its render-key inputs.
    pub fn automate(
        &self,
        doc: &Document,
        owner: TrackId,
        lanes: &lanes::Lanes,
    ) -> io::Result<(Document, PendingPrint)> {
        self.reprint(doc, owner, Some(lanes), |slot, _| {
            if !slot.enabled {
                return Err(invalid("Enable Forge before editing automation"));
            }
            Ok(())
        })
    }

    fn reprint(
        &self,
        doc: &Document,
        owner: TrackId,
        lanes: Option<&lanes::Lanes>,
        edit: impl FnOnce(&mut NativeInstrumentSlot, &mut Vec<Clip>) -> io::Result<()>,
    ) -> io::Result<(Document, PendingPrint)> {
        let track = doc
            .track(owner)
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        let old = track
            .native_instrument()
            .ok_or_else(|| invalid("Expected a supported Forge slot"))?;
        self.verify(doc, track, old)?;
        let [wrapper] = track.clips() else {
            return Err(invalid("Expected a single backing"));
        };
        let original = doc
            .media()
            .get(&wrapper.media())
            .ok_or_else(|| invalid("Missing backing"))?;
        let rate = original.native_rate();
        let map = rizz_core::ConstantTempoMap::new(doc.tempo(), rate)
            .map_err(|_| invalid("Invalid print rate"))?;
        let mut score =
            rizz_engine::forge_score::read(doc, track, old.id, &map, &mut Default::default())
                .map_err(invalid)?;
        let mut slot = old.clone();
        edit(&mut slot, &mut score.clips)?;
        if slot.id != old.id
            || score
                .clips
                .iter()
                .any(|c| c.id() == wrapper.id() || c.media() == wrapper.media())
        {
            return Err(invalid("Cannot replace the slot or nest its print"));
        }
        let edited;
        let inputs = if let Some(lanes) = lanes {
            let data = lanes.apply(track).map_err(io::Error::other)?;
            edited = (**track).clone().with_passthrough(data);
            &edited
        } else {
            track.as_ref()
        };
        let (next, mut receipt) =
            self.publish(doc, inputs, slot, rate, &score.clips, Some(wrapper))?;
        receipt.check_input(original, self.project)?;
        Ok((next, receipt))
    }

    fn print_shadow(
        doc: &Document,
        track: &Track,
        slot: &NativeInstrumentSlot,
        clips: &[Clip],
    ) -> io::Result<(Document, usize)> {
        let owner = track.id();
        if !(1..=256).contains(&clips.len()) {
            return Err(invalid("Expected 1–256 instrument clips"));
        }
        rizz_engine::freeze::ensure_editable(track).map_err(io::Error::other)?;
        for clip in clips {
            let fields: Value = serde_json::from_str(clip.passthrough().as_json().unwrap_or("{}"))?;
            if fields["org.rizzdaw.pattern"]["instrument"] != "synth"
                || fields.get("org.rizzdaw.freeze").is_some()
                || fields.get("org.rizzdaw.flow-freeze").is_some()
                || fields.get(rizz_engine::forge_score::KEY).is_some()
            {
                return Err(invalid(
                    "Convert only editable synth clips on a dedicated track",
                ));
            }
        }
        let mut tracks = doc.tracks().to_vec();
        let index = tracks
            .iter()
            .position(|t| t.id() == owner)
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        // Exclude only the original clip definitions that move into the score.
        // Leave their media references and every other identity in the project.
        let base = track
            .clone()
            .with_clips(vec![])
            .with_native_instrument(Some(slot.clone()));
        tracks[index] = Arc::new(base);
        let shadow = doc.clone().with_tracks(tracks);
        if rizz_core::validate::has_errors(&rizz_core::validate(&shadow)) {
            return Err(invalid("Invalid Forge identity or project"));
        }
        Ok((shadow, index))
    }

    fn publish(
        &self,
        doc: &Document,
        track: &Track,
        slot: NativeInstrumentSlot,
        rate: u32,
        clips: &[Clip],
        previous: Option<&Clip>,
    ) -> io::Result<(Document, PendingPrint)> {
        let owner = track.id();
        let (shadow, index) = Self::print_shadow(doc, track, &slot, clips)?;
        let source = self.bind(track, &slot)?;
        let folder = self
            .project
            .parent()
            .ok_or_else(|| invalid("Missing project folder"))?;
        let media = MediaId::new();
        let name = format!("forge-{media}.wav");
        let path = std::path::absolute(folder.join(&name))?;
        let absolute = path
            .to_str()
            .ok_or_else(|| invalid("Expected a UTF-8 project path"))?;
        let (plan, hash) =
            source.publish(&shadow, clips, rate, &Default::default(), &path, &mut ())?;
        let pending = PendingPrint::new(path.clone(), hash.as_str())?;
        let reference = MediaRef::new(media, absolute, hash, 2, rate, plan.span().frames as u64)
            .map_err(|_| invalid("Invalid Forge backing"))?
            .with_path_relative(Some(name));
        // Only the score and media change. Keep the wrapper identity so
        // unrelated clip extensions and selections continue to refer to it.
        let mut fields: Value = serde_json::from_str(
            previous
                .and_then(|c| c.passthrough().as_json())
                .unwrap_or("{}"),
        )?;
        fields[rizz_engine::forge_score::KEY] = plan.score().clone();
        let mut wrapper = Clip::new(
            previous.map_or_else(ClipId::new, Clip::id),
            media,
            Ticks::ZERO,
            plan.span().ticks,
        )
        .map_err(|_| invalid("Invalid Forge wrapper"))?
        .with_passthrough(Passthrough::from_json(fields.to_string()));
        if let Some(old) = previous {
            wrapper = wrapper
                .with_name(old.name())
                .with_color(old.color())
                .with_fades(Ticks::ZERO, Ticks::ZERO, old.fade_shape())
                .map_err(|_| invalid("Invalid print fades"))?;
        }
        let mut tracks = shadow.tracks().to_vec();
        tracks[index] = Arc::new((*tracks[index]).clone().with_clip(Arc::new(wrapper)));
        let candidate = shadow.with_media(Arc::new(reference)).with_tracks(tracks);
        if rizz_core::validate::has_errors(&rizz_core::validate(&candidate)) {
            return Err(invalid("Invalid converted Forge project"));
        }
        let result = candidate
            .track(owner)
            .ok_or_else(|| invalid("Missing converted track"))?;
        self.verify(&candidate, result, &slot)?;
        Ok((candidate, pending))
    }

    /// Verify explicitly marked MIDI from its editable clips. For every other
    /// slot, resolve relocated media by content and check the wrapper and WAV.
    pub fn verify(
        &self,
        doc: &Document,
        track: &Track,
        slot: &NativeInstrumentSlot,
    ) -> io::Result<Option<Patch>> {
        let owner = doc
            .track(track.id())
            .ok_or_else(|| invalid("Missing Forge owner"))?;
        if owner.as_ref() != track {
            return Err(invalid("Stale Forge track"));
        }
        if rizz_engine::forge_score::checked_live_midi(track).map_err(invalid)? {
            // Persistence has no device clock. Use the reference rate for
            // validation; the plan compiles anew at its actual playback rate.
            let map = rizz_core::ConstantTempoMap::new(doc.tempo(), 48_000)
                .map_err(|_| invalid("Invalid Forge clock"))?;
            let mut banks = self
                .banks
                .try_borrow_mut()
                .map_err(|_| invalid("Recursive Forge binding"))?;
            let (patch, _) = BoundSource::live_midi(doc, track, slot, &map, &mut banks)?;
            return Ok(slot.enabled.then_some(patch));
        }
        let [clip] = track.clips() else {
            return Err(invalid("Expected one Forge print"));
        };
        let media = doc
            .media()
            .get(&clip.media())
            .ok_or_else(|| invalid("Missing Forge print"))?;
        if media.channels() != 2
            || !(44100..=192000).contains(&media.native_rate())
            || media.length_frames() > (2_u64 << 30) / 8
        {
            return Err(invalid("Invalid Forge media bounds"));
        }
        let source = self.bind(track, slot)?;
        let path = match rizz_persist::paths::resolve_verified_media(media, Some(self.project))
            .map_err(|_| invalid("Damaged Forge print"))?
        {
            MediaLocation::Relative(path) | MediaLocation::Absolute(path) => path,
            MediaLocation::Missing => return Err(invalid("Missing Forge file")),
        };
        source.verify(doc, track.id(), media.native_rate(), clip.media(), &path)
    }
}

impl ParamCodec for ProjectForge<'_> {
    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        self.codec.choices(ty, key)
    }
    fn models_number(&self, ty: &str, key: &str) -> bool {
        self.codec.models_number(ty, key)
    }
    fn accepts_forge(&self, doc: &Document, track: &Track, slot: &NativeInstrumentSlot) -> bool {
        self.verify(doc, track, slot).is_ok()
    }
}

impl ProcessorFactory for ProjectForge<'_> {
    fn create(&self, kind: BuiltinKind, slot: &DeviceSlot) -> Result<Box<dyn Processor>, String> {
        self.processors.create(kind, slot)
    }
    fn create_crush(
        &self,
        slot: &DeviceSlot,
        owner: Option<TrackId>,
    ) -> Result<Box<dyn Processor>, String> {
        self.processors.create_crush(slot, owner)
    }
    fn create_clocked(&self, kind: BuiltinKind) -> Option<rizz_dsp::clocked::Effect> {
        self.processors.create_clocked(kind)
    }
    fn create_clocked_for(
        &self,
        kind: BuiltinKind,
        slot: &DeviceSlot,
    ) -> Option<rizz_dsp::clocked::Effect> {
        self.processors.create_clocked_for(kind, slot)
    }
    fn forge_patch(
        &self,
        doc: &Document,
        track: &Track,
        _: &Prepared,
    ) -> Result<Patch, &'static str> {
        let slot = track.native_instrument().ok_or("Missing Forge slot")?;
        self.verify(doc, track, slot)
            .map_err(|_| "Could not verify Forge print")?
            .ok_or("Disabled Forge slot")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{DeviceId, ProjectId, ProjectMeta, Rgb, document::Blake3Hex};

    #[test]
    fn editable_midi_round_trips_only_with_an_exact_marker_and_canonical_slot() {
        let host = ProjectForge::new(
            Path::new("missing.rizz"),
            &rizz_persist::NoCodec,
            &rizz_engine::DspProcessorFactory,
        );
        let slot = NativeInstrumentSlot {
            id: DeviceId::new(),
            enabled: true,
            patch_json: json!({"version":1,"set":{}}).to_string(),
        };
        let media = MediaId::new();
        let reference = MediaRef::new(
            media,
            "C:/missing/Pattern.wav",
            Blake3Hex::new("ab".repeat(32)).unwrap(),
            1,
            48000,
            96000,
        )
        .unwrap();
        let fields = json!({"org.rizzdaw.pattern":{"version":1,"instrument":"synth","midi":{
            "version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[]
        }}});
        let clip = Clip::new(ClipId::new(), media, Ticks::ZERO, Ticks(3840))
            .unwrap()
            .with_passthrough(Passthrough::from_json(fields.to_string()));
        let track = Track::new(TrackId::new(), "Editable", Rgb::new(1, 2, 3))
            .with_native_instrument(Some(slot.clone()))
            .with_clip(Arc::new(clip));
        let doc = Document::new(ProjectMeta::new(
            ProjectId::new(),
            "MIDI",
            "2026-12-19T00:00:00Z",
            "0.1.0",
        ))
        .with_media(Arc::new(reference));
        let save = |fields: Value| {
            let track = track
                .clone()
                .with_passthrough(Passthrough::from_json(fields.to_string()));
            rizz_persist::to_json_bytes(
                &doc.clone().with_tracks(vec![Arc::new(track)]),
                &Default::default(),
                &host,
                true,
            )
        };
        for invalid in [
            json!({}),
            json!({"org.rizzdaw.live-midi":true}),
            json!({"org.rizzdaw.live-midi":1.0}),
            json!({"org.rizzdaw.live-midi":2}),
        ] {
            assert!(save(invalid).is_err());
        }
        let bytes = save(json!({"org.rizzdaw.live-midi":1})).unwrap();
        let loaded = rizz_persist::decode_json(&bytes, &host).unwrap();
        let reopened = loaded.document.track(track.id()).unwrap();
        assert!(rizz_engine::forge_score::live_midi(reopened));
        assert_eq!(reopened.native_instrument(), Some(&slot));
        assert_eq!(reopened.clips()[0].id(), track.clips()[0].id());
        assert_eq!(loaded.document.media().len(), 1);
    }
}
