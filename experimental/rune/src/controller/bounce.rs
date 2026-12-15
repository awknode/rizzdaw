//! Offline prints. Render from an isolated source and commit one admitted graph.
use super::{DocumentController, project, routing::map_fields};
use anyhow::{Context, Result, ensure};
use rizz_core::{
    Clip, ClipId, DeviceKind, Document, MediaId, MediaRef, Passthrough, Ticks, TimeMap, Track,
    TrackId,
};
use rizz_engine::{
    DspProcessorFactory, EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer,
    automation::Lanes,
    compile, freeze,
    mix::{MusicRack, Role, v2},
    pan_gains,
};
use rizz_media::{ImportOptions, MediaCache, import::VerifiedSnapshot};
use rizz_persist::paths::{MediaLocation, relocate_media, resolve_verified_media};
use serde_json::{Map, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy)]
enum Mode<'a> {
    Bounce,
    Consolidate(&'a [ClipId]),
    Print,
}

fn check(
    data: &Passthrough,
    legacy: Option<&Map<String, Value>>,
    replacing_clip: bool,
) -> Result<()> {
    let fields: Map<String, Value> = serde_json::from_str(data.as_json().unwrap_or("{}"))?;
    for map in std::iter::once(&fields).chain(legacy) {
        for (key, value) in map {
            match key.as_str() {
                "locked" | "org.rizzdaw.locked" => {
                    ensure!(value == &Value::Bool(false), "Source is locked")
                }
                "org.rizzdaw.freeze" | "org.rizzdaw.flow-freeze" => {
                    anyhow::bail!("Restore the frozen source first")
                }
                "org.rizzdaw.comp.v1" | "org.rizzdaw.crossfade.v1" | "org.rizzdaw.link" => {
                    anyhow::bail!("Resolve links, comps and crossfades first")
                }
                "org.rizzdaw.pattern" => {
                    ensure!(fields.contains_key(key), "Recipe outside undo snapshot")
                }
                _ => ensure!(
                    !replacing_clip,
                    "Unknown clip data · print to a new track instead"
                ),
            }
        }
    }
    Ok(())
}

impl DocumentController {
    /// Whole source, including built-in inserts. Keep bypassed slots and their IDs.
    pub fn bounce_in_place(&mut self, track: TrackId) -> Result<ClipId> {
        self.render_source(track, Mode::Bounce)
    }

    /// Flatten the selected clip stage only, including silence between clips.
    pub fn consolidate_clips(&mut self, track: TrackId, ids: &[ClipId]) -> Result<ClipId> {
        self.render_source(track, Mode::Consolidate(ids))
    }

    /// Print to an initially muted lane; leave the original playing.
    pub fn print_track(&mut self, track: TrackId) -> Result<ClipId> {
        self.render_source(track, Mode::Print)
    }

    fn render_source(&mut self, id: TrackId, mode: Mode<'_>) -> Result<ClipId> {
        self.audio.ensure_ready()?;
        ensure!(!self.history.in_gesture(), "Finish editing before printing");
        let doc = self.project().clone();
        let track = doc.track(id).context("Select a track")?;
        freeze::ensure_editable(track).map_err(anyhow::Error::msg)?;
        check(track.passthrough(), self.extensions.tracks.get(&id), false)?;
        ensure!(
            map_fields(&v2::Patch::read(track).map_err(anyhow::Error::msg)?).role == Role::Track,
            "Select a source, not a bus"
        );
        ensure!(
            MusicRack::read(track)
                .map_err(anyhow::Error::msg)?
                .is_none_or(|r| r.bypass),
            "Bypass the rack first"
        );
        ensure!(
            track
                .devices()
                .iter()
                .all(|d| matches!(d.kind(), DeviceKind::Builtin(_))),
            "Only built-in inserts can be printed"
        );

        let dry = matches!(mode, Mode::Consolidate(_));
        let ids: BTreeSet<_> = match mode {
            Mode::Consolidate(selection) => {
                let set: BTreeSet<_> = selection.iter().copied().collect();
                ensure!(
                    set.len() >= 2 && set.len() == selection.len(),
                    "Choose at least two distinct clips"
                );
                set
            }
            _ => track.clips().iter().map(|c| c.id()).collect(),
        };
        let (selected, mut keep): (Vec<_>, Vec<_>) = track
            .clips()
            .iter()
            .cloned()
            .partition(|c| ids.contains(&c.id()));
        ensure!(
            selected.len() == ids.len(),
            "Choose clips on a single track"
        );
        let end = selected
            .iter()
            .map(|c| c.end())
            .max()
            .context("No clips on this track")?;
        let start = if dry { selected[0].start() } else { Ticks(0) };
        ensure!(
            !keep.iter().any(|c| c.start() < end && c.end() > start),
            "Include all clips inside this range"
        );
        for clip in track.clips() {
            let included = ids.contains(&clip.id());
            check(
                clip.passthrough(),
                self.extensions.clips.get(&clip.id()),
                included && !matches!(mode, Mode::Print),
            )?;
            if included && freeze::has_pattern(clip) {
                Self::midi_grid(clip)?;
            }
        }
        // A fresh lane omits sends, ducking, track automation, mute, solo and fader.
        // Carry only insert automation targeting this chain, never master lanes.
        let mut lane = Track::new(id, "Print", track.color()).with_clips(selected);
        if !dry {
            for slot in track.devices().iter().filter(|d| d.enabled()) {
                check(
                    slot.passthrough(),
                    self.extensions.devices.get(&slot.id()),
                    false,
                )?;
                ensure!(
                    self.extensions
                        .params
                        .get(&slot.id())
                        .is_none_or(Map::is_empty),
                    "Insert has unsupported parameters · bypass it before printing"
                );
            }
            let mut lanes = Lanes::default();
            for t in doc.tracks() {
                let source = Lanes::read(t).map_err(anyhow::Error::msg)?;
                lanes.lanes.extend(
                    source
                        .lanes
                        .into_iter()
                        .filter(|l| track.devices().iter().any(|d| d.id() == l.device)),
                );
            }
            let data = lanes.apply(&lane).map_err(anyhow::Error::msg)?;
            lane = lane
                .with_passthrough(data)
                .with_devices(track.devices().to_vec());
        }
        let mut isolated = Document::new(doc.meta().clone()).with_tempo(doc.tempo());
        for clip in lane.clips() {
            isolated = isolated.with_media(
                doc.media()
                    .get(&clip.media())
                    .context("Missing source")?
                    .clone(),
            );
        }
        isolated = isolated.with_track(Arc::new(lane));
        let first = self.audio.map.ticks_to_samples(start).get();
        let last = self.audio.map.ticks_to_samples(end).get();
        ensure!(
            first >= 0 && last > first && last - first <= 24_000_000,
            "Choose a range of 1 to 24 million frames"
        );
        // Core also checks rounded duration, which can exceed the difference of
        // two rounded absolute endpoints by one frame. Pad only that hidden frame.
        let duration = self.audio.map.ticks_to_samples(end - start).get();
        let frames = u32::try_from((last - first).max(duration))?;
        let cost = u64::from(frames) * 8;
        ensure!(
            cost * 2 + 58 <= self.import_remaining,
            "Insufficient resident print workspace"
        );
        let rate = self.render_rate();
        let cache = self.audio.cache.clone();
        let source = self.source.clone();
        let original = doc.clone();
        let (pending, next) = std::thread::Builder::new()
            .name("rune-print".into())
            .spawn(move || -> Result<_> {
                let plan = compile(
                    &isolated,
                    &MediaCacheProvider::new(cache.clone()),
                    &DspProcessorFactory::new(),
                    &NoPlugins,
                    EngineConfig::new(rate, 512),
                )?;
                if let Some(warning) = plan.report().warnings.first() {
                    anyhow::bail!("Incomplete print: {}", warning.message);
                }
                let mut renderer = OfflineRenderer::new(Arc::new(plan), 512)?;
                renderer.start_at(first);
                let media = MediaId::new();
                let name = format!("Rune Print {media}.wav");
                let path = source.with_file_name(&name);
                let (pending, file) = PendingPrint::create(&path, media, cache.clone())?;
                write_wave(file, renderer, rate, frames, (last - first) as u32)?;
                let reference = MediaRef::new(
                    media,
                    path.to_str().context("Print path must be UTF-8")?,
                    rizz_media::to_hex(&rizz_media::hash_file(&pending.stage)?),
                    2,
                    rate,
                    u64::from(frames),
                )?
                .with_path_relative(Some(name));
                let next = (*original).clone().with_media(Arc::new(reference.clone()));
                let limit = pending.admission(&next, rate, &source)?;
                // Admission skips the file walk when the snapshot cap hasn't
                // shrunk. Still require the old media needed for undo/reopen.
                if limit == 256 << 20 {
                    for item in original.media().values() {
                        ensure!(
                            !matches!(
                                resolve_verified_media(item, Some(&source))?,
                                MediaLocation::Missing
                            ),
                            "Missing original media · restore the file before printing"
                        );
                    }
                }
                VerifiedSnapshot::capture(&pending.stage, &reference, limit.min(cost + 58))?
                    .import(ImportOptions {
                        media_id: Some(media),
                        engine_rate: Some(rate),
                        cache: Some(cache),
                        ..Default::default()
                    })?;
                Ok((pending, next))
            })?
            .join()
            .map_err(|_| anyhow::anyhow!("Print worker failed"))??;

        let label = match mode {
            Mode::Bounce => "Bounce in place",
            Mode::Print => "Track print",
            Mode::Consolidate(_) => "Consolidated audio",
        };
        let clip_id = ClipId::new();
        let clip =
            Arc::new(Clip::new(clip_id, pending.media, start, end - start)?.with_name(label));
        let mut tracks = doc.tracks().to_vec();
        if matches!(mode, Mode::Print) {
            let copy = Track::new(
                TrackId::new(),
                format!("Print · {}", track.name()),
                track.color(),
            )
            .with_clip(clip)
            .with_mute(true);
            tracks.push(Arc::new(copy));
        } else {
            keep.push(clip);
            let mut replacement = (**track).clone().with_clips(keep);
            if !dry {
                replacement = replacement.with_devices(
                    track
                        .devices()
                        .iter()
                        .map(|d| Arc::new((**d).clone().with_enabled(false)))
                        .collect(),
                );
            }
            *tracks
                .iter_mut()
                .find(|t| t.id() == id)
                .context("Missing source")? = Arc::new(replacement);
        }
        let next = Arc::new(next.with_tracks(tracks));
        pending.publish(|| self.audio.rebuild(&next))?;
        self.import_remaining -= cost;
        self.history.push(label, next);
        Ok(clip_id)
    }
}

/// Both print commands own only the private stage. A public link can be
/// replaced at any point, even between a successful identity check and unlink.
pub(super) struct PendingPrint {
    pub(super) stage: PathBuf,
    target: PathBuf,
    media: MediaId,
    cache: Arc<MediaCache>,
    committed: bool,
}

impl PendingPrint {
    pub(super) fn create(
        target: &Path,
        media: MediaId,
        cache: Arc<MediaCache>,
    ) -> Result<(Self, fs::File)> {
        let folder = target.with_file_name(format!(".rune-{}", MediaId::new()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.recursive(false).create(&folder)?;
        let stage = folder.join("print.wav");
        let file = fs::File::create_new(&stage).inspect_err(|_| {
            let _ = fs::remove_dir(&folder);
        })?;
        Ok((
            Self {
                stage,
                target: target.to_owned(),
                media,
                cache,
                committed: false,
            },
            file,
        ))
    }

    pub(super) fn admission(&self, next: &Document, rate: u32, source: &Path) -> Result<u64> {
        // The reduced-budget file walk needs a resolvable WAV before publication.
        let staged = relocate_media(next, self.media, &self.stage, Some(source));
        project::admission(&staged, rate, source)
    }

    pub(super) fn publish(mut self, rebuild: impl FnOnce() -> Result<()>) -> Result<()> {
        fs::hard_link(&self.stage, &self.target)?;
        rebuild()
            .with_context(|| format!("Print not applied · check {}", self.target.display()))?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for PendingPrint {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.stage);
        if let Some(folder) = self.stage.parent() {
            let _ = fs::remove_dir(folder);
        }
        if !self.committed {
            self.cache.evict(self.media);
        }
    }
}

fn write_wave(
    file: fs::File,
    mut renderer: OfflineRenderer,
    rate: u32,
    frames: u32,
    audible: u32,
) -> Result<()> {
    let mut out = BufWriter::new(file);
    out.write_all(b"RIFF")?;
    out.write_all(&(50 + frames * 8).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x12\0\0\0\x03\0\x02\0")?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 8).to_le_bytes())?;
    out.write_all(b"\x08\0\x20\0\0\0fact\x04\0\0\0")?;
    out.write_all(&frames.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&(frames * 8).to_le_bytes())?;
    let (mut l, mut r) = ([0.; 512], [0.; 512]);
    // Cancel the isolated lane's center pan law; the destination pans once.
    let (gl, gr) = pan_gains(0.);
    for pos in (0..audible as usize).step_by(512) {
        let n = (audible as usize - pos).min(512);
        renderer.render_into(&mut l[..n], &mut r[..n]);
        ensure!(!renderer.engine_mut().is_faulted(), "Offline engine fault");
        for i in 0..n {
            for sample in [l[i] / gl, r[i] / gr] {
                ensure!(sample.is_finite(), "Non-finite print sample");
                out.write_all(&sample.to_le_bytes())?;
            }
        }
    }
    for _ in audible..frames {
        out.write_all(&[0; 8])?;
    }
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rizz_core::{BuiltinKind, edit::DeviceTarget};

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> Result<(Folder, DocumentController, TrackId)> {
        let folder = Folder(std::env::temp_dir().join(format!("bounce-{}", TrackId::new())));
        fs::create_dir(&folder.0)?;
        let path = DocumentController::create(&folder.0.join("test.rizz"))?;
        let mut c = DocumentController::open(path, true)?;
        let track = c.project().tracks()[0].id();
        c.append_midi(track)?;
        let clip = c.project().tracks()[0].clips()[0].clone();
        c.add_note(&clip, 0, 60, 120)?;
        c.append_midi(track)?;
        let owner = DeviceTarget::Track(track);
        let device = c.insert_builtin(owner, 0, BuiltinKind::GainPan)?;
        c.set_builtin_param(owner, device, "gain_db", -9.)?;
        c.set_pan(track, -0.35)?;
        c.set_volume(track, -6.)?;
        Ok((folder, c, track))
    }

    fn mix(c: &DocumentController) -> Result<Vec<f32>> {
        let plan = compile(
            c.project(),
            &MediaCacheProvider::new(c.audio.cache.clone()),
            &DspProcessorFactory::new(),
            &NoPlugins,
            EngineConfig::new(c.render_rate(), 512),
        )?;
        let (mut l, r) = OfflineRenderer::new(Arc::new(plan), 512)?.render(8192);
        l.extend(r);
        Ok(l)
    }

    fn assert_same_mix(expected: &[f32], actual: &[f32]) {
        assert!(expected.iter().any(|v| v.abs() > 0.001));
        assert!(
            expected
                .iter()
                .zip(actual)
                .all(|(a, b)| (a - b).abs() < 1e-5)
        );
    }

    #[test]
    fn wet_bounce_and_muted_print_do_not_double_inserts_or_pan() -> Result<()> {
        let (_folder, mut c, track) = fixture()?;
        let original = c.project().clone();
        let before = mix(&c)?;
        c.print_track(track)?;
        assert!(Arc::ptr_eq(&original.tracks()[0], &c.project().tracks()[0]));
        let copy = &c.project().tracks()[1];
        assert!(copy.mute() && copy.devices().is_empty());
        let printed = c.native_audio(copy.clips()[0].media()).unwrap();
        assert_same_mix(&before, &mix(&c)?);
        assert!(c.undo()? && Arc::ptr_eq(&original, c.project()));
        let budget = c.import_remaining;
        let id = c.bounce_in_place(track)?;
        let lane = &c.project().tracks()[0];
        assert_eq!(lane.clips().len(), 1);
        assert!(!lane.devices()[0].enabled());
        let pcm = c.native_audio(lane.clip(id).unwrap().media()).unwrap();
        assert_eq!(printed.channel(0), pcm.channel(0));
        assert_eq!(budget - c.import_remaining, pcm.frames() as u64 * 8);
        assert_same_mix(&before, &mix(&c)?);
        assert!(c.undo()? && Arc::ptr_eq(&original, c.project()));
        assert!(c.redo()?);
        let saved = DocumentController::open(c.save_copy()?, true)?;
        assert_same_mix(&before, &mix(&saved)?);
        Ok(())
    }

    #[test]
    fn consolidation_is_dry_and_rejects_holes_in_selection() -> Result<()> {
        let (_folder, mut c, track) = fixture()?;
        let third = c.append_midi(track)?;
        let before = mix(&c)?;
        let original = c.project().clone();
        let clips = original.tracks()[0].clips();
        let first = clips[0].id();
        assert!(c.consolidate_clips(track, &[first, third]).is_err());
        assert!(Arc::ptr_eq(&original, c.project()));
        let new = c.consolidate_clips(track, &[clips[1].id(), first])?;
        let lane = &c.project().tracks()[0];
        assert_eq!(lane.clips().len(), 2);
        assert!(lane.devices()[0].enabled());
        assert_eq!(lane.clip(new).unwrap().end(), clips[1].end());
        assert!(Arc::ptr_eq(lane.clip(third).unwrap(), &clips[2]));
        assert_same_mix(&before, &mix(&c)?);
        assert!(c.undo()? && Arc::ptr_eq(&original, c.project()));
        Ok(())
    }

    #[test]
    fn failed_rebuild_preserves_replacement_at_public_path() -> Result<()> {
        let (folder, c, _) = fixture()?;
        let target = folder.0.join("print.wav");
        let (pending, file) = PendingPrint::create(&target, MediaId::new(), c.audio.cache.clone())?;
        drop(file);
        let stage = pending.stage.clone();
        let result = pending.publish(|| {
            fs::remove_file(&target)?;
            fs::write(&target, b"replacement")?;
            anyhow::bail!("rebuild rejected")
        });
        assert!(result.unwrap_err().to_string().contains("print.wav"));
        assert_eq!(fs::read(target)?, b"replacement");
        assert!(!stage.exists());
        Ok(())
    }

    #[test]
    fn missing_original_rolls_back_finished_wave() -> Result<()> {
        let (folder, mut c, track) = fixture()?;
        let original = c.project().clone();
        let budget = c.import_remaining;
        let id = original.tracks()[0].clips()[0].media();
        fs::remove_file(original.media()[&id].path_absolute())?;
        let count = fs::read_dir(&folder.0)?.count();
        assert!(c.bounce_in_place(track).is_err());
        assert_eq!(fs::read_dir(&folder.0)?.count(), count);
        assert!(Arc::ptr_eq(&original, c.project()));
        assert_eq!(budget, c.import_remaining);
        Ok(())
    }

    #[test]
    fn legacy_locks_unknown_fields_and_budget_fail_before_publication() -> Result<()> {
        let (folder, mut c, track) = fixture()?;
        let count = fs::read_dir(&folder.0)?.count();
        let original = c.project().clone();
        let clip = original.tracks()[0].clips()[0].id();
        for key in [
            "locked",
            "org.rizzdaw.flow-freeze",
            "org.rizzdaw.link",
            "future",
        ] {
            c.extensions
                .clips
                .entry(clip)
                .or_default()
                .insert(key.into(), Value::Bool(true));
            assert!(c.bounce_in_place(track).is_err());
            c.extensions.clips.remove(&clip);
        }
        c.import_remaining = 10;
        assert!(c.print_track(track).is_err());
        assert!(Arc::ptr_eq(&original, c.project()));
        assert_eq!(fs::read_dir(&folder.0)?.count(), count);
        Ok(())
    }
}
