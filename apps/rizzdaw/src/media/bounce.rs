//! Offline bounce: render into new media using the same isolated host as
//! export. A freeze also archives the source clips and devices for thaw.
use super::*;
use crate::{Session, export::WavOptions};
use rizz_core::{Db, DeviceSlot, MasterBus, Track};
use rizz_engine::mix::{Patch, Role};
use serde::{Deserialize, Serialize};

const KEY: &str = "org.rizzdaw.flow-freeze";
const MAX_ARCHIVE: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    version: u8,
    track: TrackId,
    clips: Vec<Arc<Clip>>,
    devices: Vec<Arc<DeviceSlot>>,
}

pub(super) struct Plan {
    expected: Arc<Document>,
    id: TrackId,
    archive: Option<Passthrough>,
}

fn archive(track: &Track) -> Result<Passthrough, String> {
    let data = Source {
        version: 1,
        track: track.id(),
        clips: track.clips().to_vec(),
        devices: track.devices().to_vec(),
    };
    let text = serde_json::to_string(&std::collections::BTreeMap::from([(KEY, data)]))
        .map_err(|e| e.to_string())?;
    if text.len() > MAX_ARCHIVE {
        return Err("Freeze source exceeds 32 MiB. Use Bounce in place on a project copy.".into());
    }
    Ok(Passthrough::from_json(text))
}

fn isolated(doc: &Document, id: TrackId) -> Result<Document, String> {
    let track = doc.track(id).ok_or("Missing track")?;
    if freeze::forge::present(track) {
        return Err("Use Freeze track to preserve the Forge score and instrument".into());
    }
    rizz_engine::freeze::ensure_editable(track)?;
    if rizz_engine::mix::MusicRack::read(track)?.is_some_and(|rack| !rack.bypass) {
        return Err("Bypass Rizz Rack before printing. Use WAV export to include the rack.".into());
    }
    if track.clips().is_empty() || Patch::read(track)?.role != Role::Track {
        return Err("Select a source track with clips, not a bus".into());
    }
    // A regular track uses equal-power pan, -3.0103 dB at center. Cancel
    // that one attenuation here; the destination still owns its real mix.
    let unity = Db::new(3.010_3).ok_or("Invalid unity gain")?;
    let source = Patch::default()
        .apply(track)?
        .with_mute(false)
        .with_solo(false)
        .with_volume_db(unity)
        .map_err(|e| e.to_string())?
        .with_pan(0.)
        .map_err(|e| e.to_string())?;
    doc.clone()
        .with_tracks(vec![Arc::new(source)])
        .with_master(Arc::new(MasterBus::new()))
        .with_loop(None, false)
        .map_err(|e| e.to_string())
}

impl Session {
    pub(crate) fn bounce(&mut self, id: TrackId, freeze: bool) -> Result<(), String> {
        if self
            .document()
            .track(id)
            .is_some_and(|t| freeze::forge::present(t))
        {
            return if freeze {
                self.set_frozen(id, true)
            } else {
                Err("Use Freeze track to preserve the Forge score and instrument".into())
            };
        }
        if self.plugins.dirty() {
            return Err("Allow pending plugin edits to settle before printing".into());
        }
        let mut snapshot = self.export_snapshot()?;
        snapshot.doc = Arc::new(isolated(&snapshot.doc, id)?);
        let source = snapshot.doc.track(id).ok_or("Missing track")?;
        if source.clips().iter().any(|c| self.is_linked(c.id())) {
            return Err("Unlink shared clips before printing".into());
        }
        let plan = Plan {
            expected: self.document().clone(),
            id,
            archive: freeze.then(|| archive(source)).transpose()?,
        };
        let render = self.render_snapshot(
            WavOptions {
                rate: self.audio.rate(),
                ..Default::default()
            },
            snapshot,
        )?;
        let dir = self.paths.local.join("Prints");
        let output = dir.join(format!("Bounce-{}.wav", MediaId::new()));
        self.media
            .render_import(DropAt::Bounce(Arc::new(plan)), &self.audio, move || {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                render(output.clone(), &rizzdaw_cli::Progress::default())?;
                Ok(output)
            })
    }
}

impl Plan {
    pub(super) fn commit(
        &self,
        editor: &mut DocumentController,
        media: &MediaRef,
    ) -> Result<(), String> {
        let map = ConstantTempoMap::new(self.expected.tempo(), media.native_rate())
            .map_err(|e| e.to_string())?;
        let samples = Samples(i64::try_from(media.length_frames()).map_err(|_| "Bounce too long")?);
        let mut length = map.samples_to_ticks(samples);
        if map.ticks_to_samples(length) < samples {
            length = Ticks(length.get() + 1);
        }
        let label = if self.archive.is_some() {
            "Freeze chain"
        } else {
            "Bounce in place"
        };
        let mut clip = Clip::new(ClipId::new(), media.id(), Ticks(0), length)
            .map_err(|e| e.to_string())?
            .with_name(label);
        if let Some(data) = &self.archive {
            clip = clip.with_passthrough(data.clone());
        }
        editor.replace_track_audio(
            &self.expected,
            self.id,
            vec![Arc::new(clip)],
            vec![],
            Some(media),
            label,
        )
    }
}

impl Media {
    pub(crate) fn thaw_chain(editor: &mut DocumentController, id: TrackId) -> Result<bool, String> {
        let doc = editor.document().clone();
        let track = doc.track(id).ok_or("Missing track")?;
        let Some(text) = track
            .clips()
            .iter()
            .filter_map(|c| c.passthrough().as_json())
            .find(|s| s.contains(KEY))
        else {
            return Ok(false);
        };
        if text.len() > MAX_ARCHIVE {
            return Err("Oversized archive; original retained".into());
        }
        let mut data: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
        let Some(value) = data.remove(KEY) else {
            return Ok(false);
        };
        if track.clips().len() != 1 || !track.devices().is_empty() {
            return Err("Remove any new devices or clips before restoring the chain".into());
        }
        if !data.is_empty() {
            return Err("Unknown print metadata; original retained".into());
        }
        let original: Source = serde_json::from_value(value).map_err(|e| e.to_string())?;
        if original.track != id
            || original.version != 1
            || original.clips.is_empty()
            || original
                .clips
                .iter()
                .any(|c| !doc.media().contains_key(&c.media()))
        {
            return Err("Invalid or incomplete freeze source; original retained".into());
        }
        editor.replace_track_audio(
            &doc,
            id,
            original.clips,
            original.devices,
            None,
            "Restore chain",
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{
        DeviceId, DeviceKind, PluginInstanceId, ProjectId,
        document::{Blake3Hex, Blob, ProjectMeta},
    };

    fn file() -> MediaRef {
        MediaRef::new(
            MediaId::new(),
            "/song/take.wav",
            Blake3Hex::new("a".repeat(64)).unwrap(),
            2,
            48000,
            96000,
        )
        .unwrap()
    }

    #[test]
    fn frozen_chain_survives_serialization_and_stale_worker_cannot_replace_it() {
        let id = TrackId::new();
        let media = file();
        let clip = Clip::new(ClipId::new(), media.id(), Ticks(0), Ticks(960))
            .unwrap()
            .with_passthrough(Passthrough::from_json(r#"{"future":{"sequence":42}}"#));
        let fx = DeviceSlot::new(
            DeviceId::new(),
            DeviceKind::Clap {
                plugin_id: "org.example.test".into(),
                plugin_name: "Gain".into(),
                instance: PluginInstanceId::new(),
                state: Some(Blob::new(vec![1, 2, 3])),
            },
        );
        let track = Track::new(id, "Source", Rgb::new(1, 2, 3))
            .with_clip(Arc::new(clip))
            .with_devices(vec![Arc::new(fx)])
            .with_mute(true);
        let expected = Arc::new(
            Document::new(ProjectMeta::new(
                ProjectId::new(),
                "Test",
                "2026-12-14T00:00:00Z",
                "0.8.0",
            ))
            .with_media(Arc::new(media))
            .with_track(Arc::new(track.clone())),
        );
        let solo = isolated(&expected, id).unwrap();
        assert!(!solo.track(id).unwrap().mute());
        let plan = Plan {
            expected: expected.clone(),
            id,
            archive: Some(archive(&track).unwrap()),
        };
        let mut editor = DocumentController::new(expected);
        plan.commit(&mut editor, &file()).unwrap();
        assert!(plan.commit(&mut editor, &file()).is_err());
        assert_eq!(editor.undo_len(), 1);
        let frozen: Document =
            serde_json::from_slice(&serde_json::to_vec(editor.document()).unwrap()).unwrap();
        assert!(rizz_engine::freeze::is_frozen(frozen.track(id).unwrap()));
        let mut reopened = DocumentController::new(Arc::new(frozen));
        assert!(Media::thaw_chain(&mut reopened, id).unwrap());
        assert_eq!(reopened.document().track(id).unwrap().as_ref(), &track);
        reopened.apply(ModelAction::Undo).unwrap();
        assert!(rizz_engine::freeze::is_frozen(
            reopened.document().track(id).unwrap()
        ));
    }
}
