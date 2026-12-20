//! Native synth source freeze. Mix, routing and inserts stay live.
use super::{DocumentController, project, routing::map_fields};
use anyhow::{Context, Result, ensure};
use rizz_core::{
    Clip, ConstantTempoMap, DeviceKind, Document, MediaId, MediaRef, Passthrough, TimeMap, TrackId,
};
use rizz_engine::{
    CompileIssueKind, DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, compile,
    freeze,
    mix::{MusicRack, Role, v2},
};
use rizz_media::{ImportOptions, MediaCache, import::VerifiedSnapshot};
use rizz_persist::paths::{MediaLocation, resolve_verified_media};
use serde_json::{Map, Value};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const LIVE: &str = "org.rizzdaw.pattern";
const STORED: &str = "org.rizzdaw.freeze";

fn check(data: &Passthrough, legacy: Option<&Map<String, Value>>) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        ensure!(
            !["locked", "org.rizzdaw.locked"]
                .iter()
                .any(|key| map.get(*key) == Some(&Value::Bool(true))),
            "Track or clip is locked"
        );
        ensure!(
            !map.contains_key("org.rizzdaw.flow-freeze"),
            "Use Restore frozen track in the desktop app for chain prints"
        );
        ensure!(
            ![
                "org.rizzdaw.link",
                "org.rizzdaw.comp.v1",
                "org.rizzdaw.crossfade.v1"
            ]
            .iter()
            .any(|key| map.contains_key(*key)),
            "Resolve links, comps and crossfades first"
        );
    }
    ensure!(
        legacy.is_none_or(|map| [LIVE, STORED]
            .iter()
            .all(|key| !map.contains_key(*key) || fields.contains_key(*key))),
        "Recipe outside undo snapshot"
    );
    Ok(())
}

fn native_map(doc: &Document, clip: &Clip) -> Result<ConstantTempoMap> {
    let media = doc
        .media()
        .get(&clip.media())
        .context("Missing source media")?;
    Ok(ConstantTempoMap::new(doc.tempo(), media.native_rate())?)
}

// Hold rollback ownership through plan admission, including partial multi-clip jobs.
struct Pending {
    cache: Arc<MediaCache>,
    files: Vec<(MediaId, PathBuf)>,
    remaining: u64,
    frames: u64,
}

impl Drop for Pending {
    fn drop(&mut self) {
        for (id, path) in &self.files {
            self.cache.evict(*id);
            let _ = fs::remove_file(path);
        }
    }
}

impl Pending {
    fn render(
        &mut self,
        clip: &Clip,
        map: ConstantTempoMap,
        rate: u32,
        source: &Path,
    ) -> Result<MediaRef> {
        let native = map.sample_rate();
        // render_native holds both mono scratch and the stereo output at peak.
        let limit = self.frames.min(self.remaining / 12);
        let pcm = freeze::render_native(clip, &map, limit as usize).map_err(anyhow::Error::msg)?;
        let n = pcm.len() as u64;
        let extra = if native == rate {
            0
        } else {
            (n * u64::from(rate)).div_ceil(u64::from(native))
        };
        self.frames = self
            .frames
            .checked_sub(n.max(extra))
            .context("Track exceeds 24 million freeze frames")?;
        let cost = (n + extra) * 8;
        self.remaining = self
            .remaining
            .checked_sub(cost)
            .context("Resident freeze budget exhausted")?;
        let size = 58 + n * 8;
        ensure!(
            size <= self.remaining && (extra == 0 || cost <= self.remaining),
            "Insufficient freeze workspace"
        );

        let id = MediaId::new();
        let name = format!("Rune Freeze {id}.wav");
        let path = source.with_file_name(&name);
        let absolute = path.to_str().context("Freeze path must be UTF-8")?;
        let file = fs::File::create_new(&path)?;
        self.files.push((id, path.clone()));
        let mut out = BufWriter::new(file);
        let mut header = Vec::with_capacity(58);
        header.extend(b"RIFF");
        header.extend(((size - 8) as u32).to_le_bytes());
        header.extend(b"WAVEfmt \x12\0\0\0\x03\0\x02\0");
        header.extend(native.to_le_bytes());
        header.extend(
            native
                .checked_mul(8)
                .context("Invalid sample rate")?
                .to_le_bytes(),
        );
        header.extend(b"\x08\0\x20\0\0\0fact\x04\0\0\0");
        header.extend((n as u32).to_le_bytes());
        header.extend(b"data");
        header.extend(((n * 8) as u32).to_le_bytes());
        out.write_all(&header)?;
        for sample in pcm.iter().flatten() {
            ensure!(sample.is_finite(), "Non-finite freeze audio");
            out.write_all(&sample.to_le_bytes())?;
        }
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        let hash = rizz_media::to_hex(&rizz_media::hash_file(&path)?);
        let media = MediaRef::new(id, absolute, hash, 2, native, n)?.with_path_relative(Some(name));
        let snapshot = VerifiedSnapshot::capture(&path, &media, size)?;
        ensure!(
            snapshot
                .bytes()
                .strip_prefix(header.as_slice())
                .is_some_and(|data| data
                    .iter()
                    .copied()
                    .eq(pcm.iter().flatten().flat_map(|s| s.to_le_bytes()))),
            "Freeze WAV verification failed"
        );
        drop(pcm);
        snapshot.import(ImportOptions {
            engine_rate: Some(rate),
            cache: Some(self.cache.clone()),
            ..Default::default()
        })?;
        Ok(media)
    }
}

impl DocumentController {
    /// Blocking document operation; render against an immutable snapshot off RT.
    pub fn freeze_track(&mut self, track: TrackId) -> Result<()> {
        self.change_freeze(track, true)
    }

    pub fn thaw_track(&mut self, track: TrackId) -> Result<()> {
        self.change_freeze(track, false)
    }

    fn change_freeze(&mut self, id: TrackId, freezing: bool) -> Result<()> {
        self.audio.ensure_ready()?;
        let doc = self.project().clone();
        let mut tracks = doc.tracks().to_vec();
        let track = tracks
            .iter_mut()
            .find(|t| t.id() == id)
            .context("Select a track")?;
        check(track.passthrough(), self.extensions.tracks.get(&id))?;
        // A direct instrument owns the pattern even with its macro rack
        // bypassed. The ordinary pattern renderer cannot reproduce Forge.
        ensure!(
            !super::forge::has_forge(track)
                && !rizz_engine::forge_score::checked_live_midi(track)
                    .map_err(anyhow::Error::msg)?,
            "Forge requires a verified instrument freeze · keep the editable MIDI or export a stem"
        );
        ensure!(
            map_fields(&v2::Patch::read(track).map_err(anyhow::Error::msg)?).role == Role::Track
                && track
                    .devices()
                    .iter()
                    .all(|d| matches!(d.kind(), DeviceKind::Builtin(_))),
            "Select a native source track"
        );
        ensure!(
            MusicRack::read(track)
                .map_err(anyhow::Error::msg)?
                .is_none_or(|rack| rack.bypass),
            "Bypass the track rack first"
        );
        if freezing {
            freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        }
        for clip in track.clips() {
            check(clip.passthrough(), self.extensions.clips.get(&clip.id()))?;
        }
        let mut clips = track.clips().to_vec();
        let mut changed = Vec::new();
        let rate = self.audio.map.sample_rate();
        let mut pending = Pending {
            cache: self.audio.cache.clone(),
            files: Vec::new(),
            remaining: self.import_remaining,
            frames: 24_000_000,
        };
        let mut next = (*doc).clone();
        if freezing {
            let source = self.source.clone();
            let worker = std::thread::Builder::new()
                .name("rune-freeze".into())
                .spawn(move || -> Result<_> {
                    for clip in &mut clips {
                        if freeze::has_pattern(clip) {
                            let media =
                                pending.render(clip, native_map(&doc, clip)?, rate, &source)?;
                            changed.push(clip.id());
                            *clip = Arc::new(
                                freeze::store(clip, media.id()).map_err(anyhow::Error::msg)?,
                            );
                            next = next.with_media(Arc::new(media));
                        }
                    }
                    ensure!(
                        !changed.is_empty(),
                        "Select a track with native synth patterns"
                    );
                    // A larger pool can lower the file size allowance even for old media.
                    let limit = project::admission(&next, rate, &source)?;
                    for media in next.media().values() {
                        let path = match resolve_verified_media(media, Some(&source))? {
                            MediaLocation::Absolute(p) | MediaLocation::Relative(p) => p,
                            MediaLocation::Missing => {
                                anyhow::bail!("Missing freeze or source media")
                            }
                        };
                        ensure!(
                            path.metadata()?.len() <= limit,
                            "Media would exceed the new snapshot limit"
                        );
                    }
                    Ok((clips, changed, pending, next))
                })?;
            (clips, changed, pending, next) = worker
                .join()
                .map_err(|_| anyhow::anyhow!("Freeze worker failed"))??;
        } else {
            for clip in &mut clips {
                if let Some(live) =
                    freeze::thaw(clip, &native_map(&doc, clip)?).map_err(anyhow::Error::msg)?
                {
                    changed.push(clip.id());
                    *clip = Arc::new(live);
                }
            }
            ensure!(!changed.is_empty(), "Select a frozen native synth track");
        }
        *track = Arc::new((**track).clone().with_clips(clips));
        let next = Arc::new(next.with_tracks(tracks));
        // A successful compile can still report fixed-audio fallback on thaw.
        let native = rizz_engine::plugin_node::without_plugin_instances(
            &next,
            super::plugins::slots(&next).filter_map(|s| match s.kind() {
                rizz_core::DeviceKind::Clap { instance, .. } => Some(*instance),
                _ => None,
            }),
        );
        let plan = compile(
            &native,
            &MediaCacheProvider::new(self.audio.cache.clone()),
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(rate, 4096),
        )
        .map_err(|r| anyhow::anyhow!("Compiling freeze edit: {:?}", r.errors))?;
        for warning in &plan.report().warnings {
            ensure!(
                !matches!(
                    warning.kind,
                    CompileIssueKind::SynthBudgetExceeded
                        | CompileIssueKind::MediaUnavailable
                        | CompileIssueKind::DeviceUnavailable
                ),
                "{}",
                warning.message
            );
        }
        drop(plan);
        self.audio.rebuild(&next)?;
        pending.files.clear();
        self.import_remaining = pending.remaining;
        // CR-002: save fills absent keys from legacy extras. Remove ONLY the
        // obsolete mirror; every undo snapshot owns the full embedded recipe.
        for cid in changed {
            if let Some(map) = self.extensions.clips.get_mut(&cid) {
                map.remove(if freezing { LIVE } else { STORED });
            }
        }
        self.history.end_gesture();
        self.history.push(
            if freezing {
                "Freeze track"
            } else {
                "Thaw track"
            },
            next,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn session(edit: impl FnOnce(&mut Value)) -> Result<(Folder, DocumentController, TrackId)> {
        let dir = Folder(std::env::temp_dir().join(format!("freeze-{}", TrackId::new())));
        fs::create_dir(&dir.0)?;
        let path = DocumentController::create(&dir.0.join("blank.rizz"))?;
        let mut ctl = DocumentController::open(path, true)?;
        let track = ctl.project().tracks()[0].id();
        assert!(ctl.freeze_track(track).is_err());
        ctl.append_midi(track)?;
        let first = ctl.project().tracks()[0].clips()[0].clone();
        ctl.add_note(&first, 0, 60, 120)?;
        ctl.append_midi(track)?;
        let lane = &ctl.project().tracks()[0];
        let mut clips = lane.clips().to_vec();
        let mut fields: Value = serde_json::from_str(clips[1].passthrough().as_json().unwrap())?;
        fields["future"] = json!({"opaque":[9007199254740993_u64]});
        edit(&mut fields);
        fields.sort_all_objects();
        clips[1] = Arc::new(
            (*clips[1])
                .clone()
                .with_passthrough(Passthrough::from_json(fields.to_string())),
        );
        let doc = (**ctl.project())
            .clone()
            .with_tracks(vec![Arc::new((**lane).clone().with_clips(clips))]);
        let path = project::publish(
            ctl.source(),
            &dir.0.join("live.rizz"),
            &doc,
            ctl.extensions(),
        )?;
        Ok((dir, DocumentController::open(path, true)?, track))
    }

    #[test]
    fn render_cache_history_and_both_recipe_transitions_survive_reopen() -> Result<()> {
        let (dir, mut ctl, track) = session(|_| {})?;
        let original = ctl.project().clone();
        let remaining = ctl.import_remaining;
        ctl.freeze_track(track)?;
        let frozen = ctl.project().clone();
        let clips = frozen.tracks()[0].clips();
        assert!(clips.iter().all(|c| !freeze::has_pattern(c)));
        assert_ne!(clips[0].media(), clips[1].media());
        let media = &frozen.media()[&clips[0].media()];
        assert_eq!(
            fs::canonicalize(dir.0.join(media.path_relative().unwrap()))?,
            fs::canonicalize(media.path_absolute())?
        );
        let pcm = ctl.native_audio(media.id()).unwrap();
        assert!(pcm.channel(0).iter().any(|v| v.abs() > 0.001));
        assert_eq!(
            remaining - ctl.import_remaining,
            2 * media.length_frames() * 8
        );
        assert!(ctl.freeze_track(track).is_err());
        assert!(ctl.append_midi(track).is_err());
        assert!(ctl.undo()? && Arc::ptr_eq(ctl.project(), &original));
        assert!(ctl.redo()? && Arc::ptr_eq(ctl.project(), &frozen));
        let mut reopened = DocumentController::open(ctl.save_copy()?, true)?;
        let saved = reopened.project().clone();
        assert!(
            saved.tracks()[0]
                .clips()
                .iter()
                .all(|c| !freeze::has_pattern(c))
        );
        reopened.thaw_track(track)?;
        assert!(reopened.undo()? && Arc::ptr_eq(reopened.project(), &saved));
        assert!(reopened.redo()?);
        let live = DocumentController::open(reopened.save_copy()?, true)?;
        let lane = &live.project().tracks()[0];
        assert!(!freeze::is_frozen(lane));
        for (clip, before) in lane.clips().iter().zip(original.tracks()[0].clips()) {
            assert_eq!(clip.passthrough(), before.passthrough());
            assert_eq!(clip.id(), before.id());
        }
        Ok(())
    }

    #[test]
    fn refusal_or_partial_render_leaves_no_files_or_edits() -> Result<()> {
        for key in [
            "locked",
            "org.rizzdaw.link",
            "org.rizzdaw.flow-freeze",
            "future_recipe",
        ] {
            let (dir, mut ctl, track) = session(|fields| {
                if key == "future_recipe" {
                    fields[LIVE]["version"] = json!(2);
                } else {
                    fields[key] = json!(true);
                }
            })?;
            let count = || fs::read_dir(&dir.0).unwrap().count();
            let n = count();
            let before = ctl.project().clone();
            let budget = ctl.import_remaining;
            assert!(ctl.freeze_track(track).is_err());
            assert!(ctl.thaw_track(track).is_err());
            assert_eq!(count(), n);
            assert!(Arc::ptr_eq(ctl.project(), &before));
            assert_eq!(ctl.import_remaining, budget);
            assert!(!ctl.undo()?);
        }
        Ok(())
    }
}
