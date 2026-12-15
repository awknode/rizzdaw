//! Dedicated verified Forge wrappers only. Keep mix and inserts live. A thaw
//! restores the original reader mode, including opaque compatibility projects.
use super::*;
use rizz_core::{NativeInstrumentSlot, Track};
use rizz_engine::forge_score::KEY as SCORE;
use serde_json::{Value, json};

const SLOT: &str = "org.rizzdaw.forge";
const ARCHIVE: &str = "org.rizzdaw.flow-freeze";
const INVALID: &str = "Invalid or conflicting Forge source; original retained";

pub(crate) fn present(t: &Track) -> bool {
    let contains = |p: &Passthrough, key: &str| {
        p.as_json().is_some_and(|s| {
            s.contains(key)
                || s.contains("\\u")
                    && serde_json::from_str::<Value>(s).is_ok_and(|v| v.get(key).is_some())
        })
    };
    t.native_instrument().is_some()
        || contains(t.passthrough(), SLOT)
        || t.clips()
            .iter()
            .any(|c| contains(c.passthrough(), SCORE) || contains(c.passthrough(), "forgeArchive"))
}

fn fields(p: &Passthrough) -> Result<Value, String> {
    serde_json::from_str(p.as_json().unwrap_or("{}")).map_err(|e| e.to_string())
}
fn pack(mut data: Value) -> Passthrough {
    data.sort_all_objects();
    Passthrough::from_json(data.to_string())
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Archive {
    forge_archive: u8,
    owner: TrackId,
    wrapper: ClipId,
    media: MediaId,
    active: bool,
    slot: Value,
    score: Value,
}

pub(super) fn toggle(doc: &Document, id: TrackId) -> Result<Document, String> {
    let mut tracks = doc.tracks().to_vec();
    let t = tracks.iter_mut().find(|t| t.id() == id).ok_or(INVALID)?;
    let [clip] = t.clips() else {
        return Err(INVALID.into());
    };
    let mut outer = fields(t.passthrough())?;
    let mut inner = fields(clip.passthrough())?;
    let root = outer.as_object_mut().ok_or(INVALID)?;
    let data = inner.as_object_mut().ok_or(INVALID)?;
    if data.contains_key("org.rizzdaw.freeze") || data.contains_key(pattern::KEY) {
        return Err(INVALID.into());
    }
    let native = if let Some(value) = data.remove(ARCHIVE) {
        let a: Archive = serde_json::from_value(value).map_err(|_| INVALID)?;
        if a.forge_archive != 1
            || a.owner != id
            || a.wrapper != clip.id()
            || a.media != clip.media()
            || t.native_instrument().is_some()
            || root.contains_key(SLOT)
            || data.contains_key(SCORE)
        {
            return Err(INVALID.into());
        }
        data.insert(SCORE.into(), a.score);
        if a.active {
            Some(serde_json::from_value(a.slot).map_err(|_| INVALID)?)
        } else {
            root.insert(SLOT.into(), a.slot);
            None
        }
    } else {
        let (active, slot) = match (t.native_instrument(), root.remove(SLOT)) {
            (Some(s), None) => (true, json!(s)),
            (None, Some(v)) => (false, v),
            _ => return Err(INVALID.into()),
        };
        let score = data.remove(SCORE).ok_or(INVALID)?;
        data.insert(
            ARCHIVE.into(),
            json!(Archive {
                forge_archive: 1,
                owner: id,
                wrapper: clip.id(),
                media: clip.media(),
                active,
                slot,
                score
            }),
        );
        None
    };
    let wrapper = (**clip).clone().with_passthrough(pack(inner));
    *t = Arc::new(
        (**t)
            .clone()
            .with_native_instrument(native)
            .with_passthrough(pack(outer))
            .with_clips(vec![wrapper.into()]),
    );
    Ok(doc.clone().with_tracks(tracks))
}

fn verify(snapshot: &Document, id: TrackId, project: &Path) -> Result<Decoded, String> {
    let next = toggle(snapshot, id)?;
    let live = if rizz_engine::freeze::is_frozen(snapshot.track(id).ok_or(INVALID)?) {
        &next
    } else {
        snapshot
    };
    let t = live.track(id).ok_or(INVALID)?;
    let slot = if let Some(slot) = t.native_instrument() {
        slot.clone()
    } else {
        let raw = &fields(t.passthrough())?[SLOT];
        NativeInstrumentSlot {
            id: serde_json::from_value(raw["id"].clone()).map_err(|_| INVALID)?,
            enabled: raw["enabled"].as_bool().ok_or(INVALID)?,
            patch_json: raw["patch"].to_string(),
        }
    };
    let dsp = rizz_engine::DspProcessorFactory::new();
    let worker = rizzdaw_cli::forge::ProjectForge::new(project, &rizz_persist::NoCodec, &dsp);
    worker.verify(live, t, &slot).map_err(|e| e.to_string())?;
    let media = live.media().get(&t.clips()[0].media()).ok_or(INVALID)?;
    Ok(reused(media))
}

impl Media {
    pub(crate) fn freeze_forge(
        &mut self,
        doc: Arc<Document>,
        id: TrackId,
        project: PathBuf,
    ) -> Result<(), String> {
        let snapshot = doc.clone();
        let worker = thread::Builder::new()
            .name("verify-forge".into())
            .spawn(move || vec![verify(&snapshot, id, &project).map_err(|e| (None, e))])
            .map_err(|e| e.to_string())?;
        self.loading.push_back(Batch {
            drop: Some(DropAt::Freeze(doc, id)),
            locate: false,
            count: 1,
            worker,
        });
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn forge_freeze_reopens_and_thaws_only_verified_active_or_opaque_sources() {
    use rizz_core::{DeviceId, TempoBpm, document::Blake3Hex};
    use rizz_persist::{NoCodec, SaveOptions, open_project, save_atomic};
    let root = rizzdaw_cli::Staging::new(&std::env::temp_dir()).unwrap();
    let path = root.path().join("Source.rizz");
    let dsp = rizz_engine::DspProcessorFactory::new();
    let host = rizzdaw_cli::forge::ProjectForge::new(&path, &NoCodec, &dsp);
    let id = TrackId::new();
    let media = MediaId::new();
    let file = MediaRef::new(
        media,
        "source.wav",
        Blake3Hex::new("ab".repeat(32)).unwrap(),
        1,
        48000,
        96000,
    )
    .unwrap();
    let recipe = json!({"vendor.source":42,(pattern::KEY):{"version":1,"instrument":"synth","midi":{"version":1,"tone":"Silk","bars":1,"step":240,"root":0,"scale":"Chromatic","notes":[{"start":0,"duration":480,"key":48,"velocity":100}]}}});
    let clip = Clip::new(ClipId::new(), media, Ticks(0), Ticks(3840))
        .unwrap()
        .with_passthrough(pack(recipe));
    let track = Track::new(id, "Forge", Rgb::new(10, 20, 30))
        .with_clip(clip.into())
        .with_passthrough(pack(json!({"vendor.track":[1,2]})));
    let doc = (*crate::project::untitled())
        .clone()
        .with_media(file.into())
        .with_tracks(vec![track.into()]);
    let slot = NativeInstrumentSlot {
        id: DeviceId::new(),
        enabled: true,
        patch_json: json!({"version":1,"set":{"osc1.table":"Basic"}}).to_string(),
    };
    let source = host.convert(&doc, id, slot, 48000).unwrap();
    save_atomic(
        &path,
        &source,
        &Default::default(),
        &host,
        &SaveOptions::default(),
    )
    .unwrap();
    let mut last = None;
    for active in [true, false] {
        let live = if active {
            open_project(&path, &host)
        } else {
            open_project(&path, &NoCodec)
        }
        .unwrap()
        .document;
        let original = live.track(id).unwrap();
        assert_eq!(original.native_instrument().is_some(), active);
        let mut editor = DocumentController::new(live.clone());
        let frozen = toggle(&live, id).unwrap();
        verify(&live, id, &path).unwrap();
        editor.commit_routing("Freeze Forge", frozen).unwrap();
        let strip = editor.document().track(id).unwrap();
        assert!(rizz_engine::freeze::is_frozen(strip));
        assert!(strip.native_instrument().is_none());
        assert!(fields(strip.passthrough()).unwrap().get(SLOT).is_none());
        assert!(
            fields(strip.clips()[0].passthrough())
                .unwrap()
                .get(SCORE)
                .is_none()
        );
        assert_eq!(strip.clips().len(), 1);
        assert_eq!(strip.clips()[0].media(), original.clips()[0].media());
        let saved = root.path().join(format!("Frozen-{active}.rizz"));
        save_atomic(
            &saved,
            editor.document(),
            &Default::default(),
            &NoCodec,
            &SaveOptions::default(),
        )
        .unwrap();
        editor.apply(ModelAction::Undo).unwrap();
        assert_eq!(editor.document().track(id), Some(original));
        let reopened = open_project(&saved, &NoCodec).unwrap().document;
        verify(&reopened, id, &saved).unwrap();
        let restored = toggle(&reopened, id).unwrap();
        assert_eq!(restored.track(id), Some(original));
        let stale = (*reopened).clone().with_tempo(TempoBpm::new(173.).unwrap());
        assert!(verify(&stale, id, &saved).is_err());
        last = Some(reopened);
    }
    let frozen = last.unwrap();
    let backing = &frozen.media()[&frozen.tracks()[0].clips()[0].media()];
    let wav = path.with_file_name(backing.path_relative().unwrap());
    std::fs::rename(&wav, wav.with_extension("offline")).unwrap();
    assert!(verify(&frozen, id, &path).is_err());
}
