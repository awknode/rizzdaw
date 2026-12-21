//! The wrapper's existing Forge score is the only MIDI archive. Bind the
//! direct-source intent to its verified print; never reinterpret an ordinary
//! disabled instrument as a source freeze. Off-thread, disposable trial only.
use super::*;
use rizz_core::{Clip, Rgb};

pub(super) const KEY: &str = "org.rizzdaw.direct-freeze";

pub(super) fn editable(ctl: &DocumentController, owner: TrackId) -> Result<()> {
    ctl.ensure_midi_batch_ready()?;
    ensure!(
        !ctl.forge_edit_active() && !ctl.track_locked(owner)?,
        "Busy or locked source"
    );
    Ok(())
}

struct Origin {
    before: Arc<Document>,
    revision: u64,
    source: PathBuf,
    rate: u32,
    owner: TrackId,
}

impl Origin {
    fn capture(ctl: &DocumentController, owner: TrackId) -> Result<Self> {
        editable(ctl, owner)?;
        Ok(Self {
            before: ctl.project().clone(),
            revision: ctl.document_revision(),
            source: ctl.source().to_owned(),
            rate: ctl.render_rate(),
            owner,
        })
    }

    fn check(&self, ctl: &DocumentController) -> Result<()> {
        editable(ctl, self.owner)?;
        ensure!(
            self.revision == ctl.document_revision()
                && Arc::ptr_eq(&self.before, ctl.project())
                && self.source == ctl.source()
                && self.rate == ctl.render_rate(),
            "Stale source edit"
        );
        Ok(())
    }
}

fn identity(
    doc: &Document,
    track: &Track,
    slot: &NativeInstrumentSlot,
    score: &forge_score::Prepared,
) -> Result<Value> {
    let [wrapper] = track.clips() else {
        anyhow::bail!("Expected one source backing")
    };
    let media = doc
        .media()
        .get(&wrapper.media())
        .context("Missing backing")?;
    // A thaw would discard wrapper-only edits (including an unrelated
    // extension). Only a pristine generated wrapper can be consumed.
    let pristine = Clip::new(wrapper.id(), wrapper.media(), Ticks::ZERO, wrapper.length())?
        .with_passthrough(wrapper.passthrough().clone());
    let extra: Map<String, Value> =
        serde_json::from_str(wrapper.passthrough().as_json().context("Missing score")?)?;
    ensure!(
        pristine == **wrapper && extra.len() == 1 && extra.contains_key(forge_score::KEY),
        "Edited backing wrapper"
    );
    Ok(json!({
        "version":1, "project":doc.meta().id, "track":track.id(), "slot":slot.id,
        "clip":wrapper.id(), "media":media.id(), "hash":media.content_hash().as_str(),
        "renderKey":score.render_key.as_str()
    }))
}

fn freeze(ctl: &DocumentController, origin: &Origin, prepared: &PreparedForge) -> Result<Document> {
    origin.check(ctl)?;
    let owner = origin.owner;
    let source = ctl.project().track(owner).context("Source removed")?;
    let printed = prepared.doc.track(owner).context("Missing print owner")?;
    let mut slot = printed
        .native_instrument()
        .context("Unverified print")?
        .clone();
    ensure!(
        slot.enabled && source.native_instrument() == Some(&slot) && live::checked_marker(source)?
    );
    let map = ConstantTempoMap::new(prepared.doc.tempo(), ctl.render_rate())?;
    let score = forge_score::read(
        &prepared.doc,
        printed,
        slot.id,
        &map,
        &mut Default::default(),
    )
    .map_err(anyhow::Error::msg)?;
    ensure!(
        score
            .clips
            .iter()
            .eq(source.clips().iter().map(AsRef::as_ref)),
        "Source changed"
    );
    let mut data = fields(printed).map_err(anyhow::Error::msg)?;
    ensure!(!data.contains_key(KEY) && !data.contains_key(forge_score::LIVE_MIDI_KEY));
    data.insert(KEY.into(), identity(&prepared.doc, printed, &slot, &score)?);
    slot.enabled = false;
    let next = replace_track(
        &prepared.doc,
        owner,
        pack(printed, data).with_native_instrument(Some(slot)),
    )?;
    // Recovering the current session exactly, apart from the added media,
    // is a precondition for publishing even the first frozen snapshot.
    ensure!(
        prepared.receipt.current() && !ctl.project().media().contains_key(&prepared.media.id())
    );
    let restored = thaw(&next, owner, ctl.source(), ctl.render_rate())?;
    ensure!(
        restored.without_media(prepared.media.id()) == **ctl.project(),
        "Freeze would lose session edits"
    );
    Ok(next)
}

fn thaw(doc: &Document, owner: TrackId, path: &Path, rate: u32) -> Result<Document> {
    let track = doc.track(owner).context("Missing owner")?;
    let mut slot = track
        .native_instrument()
        .context("Unverified backing slot")?
        .clone();
    let mut data = fields(track).map_err(anyhow::Error::msg)?;
    ensure!(
        !slot.enabled
            && !data.contains_key(FORGE_KEY)
            && !data.contains_key(forge_score::LIVE_MIDI_KEY)
    );
    let marker = data.remove(KEY).context("Not a direct freeze")?;
    let map = ConstantTempoMap::new(doc.tempo(), rate)?;
    let score = forge_score::read(doc, track, slot.id, &map, &mut Default::default())
        .map_err(anyhow::Error::msg)?;
    ensure!(
        marker == identity(doc, track, &slot, &score)?,
        "Unknown or mismatched source freeze"
    );
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(path, &Codec, &dsp);
    // A disabled print still requires a fresh render-key and full WAV
    // verification, including automation, tempo and rack dependencies.
    ensure!(host.verify(doc, track, &slot)?.is_none());
    slot.enabled = true;
    data.insert(forge_score::LIVE_MIDI_KEY.into(), json!(1));
    let live = pack(track, data)
        .with_clips(score.clips.into_iter().map(Arc::new).collect())
        .with_native_instrument(Some(slot.clone()));
    // Preserve the backing media for Undo, other clips and older saves.
    let next = replace_track(doc, owner, live)?;
    ensure!(!rizz_core::validate::has_errors(&rizz_core::validate(
        &next
    )));
    ensure!(
        host.verify(
            &next,
            next.track(owner).context("Restored track missing")?,
            &slot
        )?
        .is_some()
    );
    Ok(next)
}

struct Draft {
    origin: Origin,
    next: Arc<Document>,
}

// CR-002 fills missing fields from the last load. Discard only the exact
// mirrored token being retired, never unrecognized or conflicting data.
fn retire_marker(ext: &mut Extensions, track: &Track, key: &str) -> Result<()> {
    if let Some(legacy) = ext.tracks.get_mut(&track.id())
        && let Some(saved) = legacy.get(key)
    {
        ensure!(
            fields(track).map_err(anyhow::Error::msg)?.get(key) == Some(saved),
            "Conflicting marker"
        );
        legacy.remove(key);
    }
    Ok(())
}

impl Draft {
    fn read(ctl: &DocumentController, owner: TrackId) -> Result<Self> {
        let origin = Origin::capture(ctl, owner)?;
        let next = Arc::new(thaw(&origin.before, owner, &origin.source, origin.rate)?);
        // Print verification covers the backing and the archived recipe,
        // not availability of the original pattern WAVs in a moved project.
        // Refuse a broken proposal here and recheck at commit as well.
        project::admission(&next, origin.rate, &origin.source)?;
        Ok(Self { origin, next })
    }

    fn apply(self, ctl: &mut DocumentController) -> Result<()> {
        self.origin.check(ctl)?;
        project::admission(&self.next, self.origin.rate, &self.origin.source)?;
        // Files can change with no change to the document revision. Recheck
        // the backing before the old snapshot becomes an Undo target.
        let original = self
            .origin
            .before
            .track(self.origin.owner)
            .context("Missing source")?;
        let dsp = DspProcessorFactory::new();
        let host = ProjectForge::new(&self.origin.source, &Codec, &dsp);
        ensure!(
            host.verify(
                &self.origin.before,
                original,
                original.native_instrument().context("Missing slot")?
            )?
            .is_none()
        );
        let mut ext = ctl.extensions().clone();
        retire_marker(&mut ext, original, KEY)?;
        ctl.audio.rebuild(&self.next)?;
        ctl.extensions = ext;
        ctl.history.push("Thaw Forge source", self.next);
        Ok(())
    }
}

#[test]
#[ignore = "serialized release: collect frozen source and compare nested master across cold thaw"]
fn direct_freeze_collected_thaw_requires_local_pattern_and_keeps_nested_mix() -> Result<()> {
    use crate::{
        controller::export::{WavDepth, WavRange},
        mixer::ReturnKind,
    };
    use rizz_engine::automation::{Point, Shape};

    let (dir, mut ctl, owner) = phrase()?;
    let inner = ctl.add_return(ReturnKind::Group)?;
    let outer = ctl.add_return(ReturnKind::Group)?;
    ctl.set_mix_output(owner, Some(inner))?;
    ctl.set_mix_output(inner, Some(outer))?;
    ctl.set_volume(inner, -6.)?;
    ctl.set_pan(outer, 0.35)?;
    ctl.insert_builtin(DeviceTarget::Track(inner), 0, BuiltinKind::Shaper)?;
    ctl.insert_builtin(DeviceTarget::Track(outer), 0, BuiltinKind::Limiter)?;
    ctl.edit_rack_macro_lane(
        owner,
        7,
        None,
        Some(Point {
            tick: 120,
            value: 0.35,
            shape: Shape::Step,
        }),
    )?;
    let live_path = ctl.save_copy()?;
    drop(ctl);
    let live = DocumentController::open(&live_path, true)?;
    let render = |c: &DocumentController| -> Result<_> {
        let file = c.export_wav_with(WavRange::Ticks(0, 1920), WavDepth::Float32)?;
        let pcm = rizz_media::decode_file(&file)?.buffer;
        let samples = [0, 1].map(|i| pcm.channel(i).to_vec());
        for channel in &samples {
            assert!(channel.iter().any(|v| v.abs() > 1e-5));
        }
        Ok(samples)
    };
    let reference = render(&live)?;
    let compare = |c: &DocumentController| -> Result<()> {
        for (index, actual) in render(c)?.iter().enumerate() {
            let expected = &reference[index];
            assert_eq!(actual.len(), expected.len());
            assert_eq!(
                actual
                    .iter()
                    .zip(expected)
                    .position(|(a, b)| a.to_bits() != b.to_bits()),
                None,
                "first differing frame, channel {index}"
            );
        }
        Ok(())
    };
    let original = live.project().clone();
    let track = original.track(owner).unwrap();
    let pattern = track.clips()[0].media();
    let origin = Origin::capture(&live, owner)?;
    let prepared = prepare_source(&live, owner)?;
    let backing = prepared.media.id();
    let frozen = freeze(&live, &origin, &prepared)?;
    let mut ext = live.extensions().clone();
    retire_marker(&mut ext, track, forge_score::LIVE_MIDI_KEY)?;
    let file = project::publish(live.source(), &dir.0.join("Nested.rizz"), &frozen, &ext)?;
    prepared.receipt.keep();
    drop(live);
    let printed = DocumentController::open(&file, true)?;
    let collected = printed.collect_copy(&dir.0)?;
    drop(printed);
    let mut cold = DocumentController::open(&collected, true)?;
    let before = cold.project().clone();
    let depth = cold.undo_stack().undo_len();
    for id in [pattern, backing] {
        let media = &before.media()[&id];
        assert_eq!(media.content_hash(), frozen.media()[&id].content_hash());
        assert_ne!(media.path_absolute(), frozen.media()[&id].path_absolute());
        assert_eq!(
            collected
                .parent()
                .unwrap()
                .join(media.path_relative().unwrap()),
            Path::new(media.path_absolute())
        );
    }
    compare(&cold)?;
    let proposal = Draft::read(&cold, owner)?;
    // Move only this fixture's collected compatibility WAV. A warm cache
    // or an intact WAV in the original session must not mask the loss.
    let local = Path::new(before.media()[&pattern].path_absolute());
    let away = local.with_extension("held");
    assert!(!away.try_exists()?);
    fs::rename(local, &away)?;
    assert!(!local.try_exists()?);
    let fresh = Draft::read(&cold, owner);
    let stale = proposal.apply(&mut cold);
    assert!(fresh.is_err() && stale.is_err());
    assert!(Arc::ptr_eq(&before, cold.project()));
    assert!(cold.extensions().tracks[&owner].contains_key(KEY));
    assert_eq!(cold.undo_stack().undo_len(), depth);
    let old_live = DocumentController::open(&live_path, true)?;
    assert_eq!(old_live.project().track(owner), original.track(owner));
    let old_print = DocumentController::open(&file, true)?;
    Draft::read(&old_print, owner)?;
    fs::rename(away, local)?;
    Draft::read(&cold, owner)?.apply(&mut cold)?;
    assert_eq!(cold.undo_stack().undo_len(), depth + 1);
    assert_eq!(cold.project().tracks(), original.tracks());
    assert_eq!(cold.project().media(), before.media());
    compare(&cold)?;
    let reopened = DocumentController::open(cold.save_copy()?, true)?;
    assert_eq!(reopened.project().tracks(), original.tracks());
    assert!(cold.undo()?);
    assert!(Arc::ptr_eq(&before, cold.project()));
    assert_eq!(cold.undo_stack().undo_len(), depth);
    Draft::read(&cold, owner)?;
    assert!(cold.redo()?);
    assert_eq!(cold.project().tracks(), original.tracks());
    Ok(())
}

#[test]
#[ignore = "serialized release: scratch project source freeze, cold reopen and undo"]
fn direct_freeze_archive_reopens_and_restores_independent_midi() -> Result<()> {
    use rizz_engine::automation::{Point, Shape};
    let (dir, mut ctl, id) = phrase()?;
    ctl.insert_builtin(DeviceTarget::Track(id), 0, BuiltinKind::Filter)?;
    ctl.edit_rack_macro_lane(
        id,
        7,
        None,
        Some(Point {
            tick: 120,
            value: 0.35,
            shape: Shape::Step,
        }),
    )?;
    // Open a genuinely saved direct track so the legacy passthrough mirror
    // contains a live marker, just as it does on the next editing day.
    let input = ctl.save_copy()?;
    drop(ctl);
    let mut ctl = DocumentController::open(input, true)?;
    let before = ctl.project().clone();
    let expected = before.track(id).unwrap().clone();
    ctl.set_track_locked(id, true)?;
    assert!(Origin::capture(&ctl, id).is_err());
    assert!(ctl.undo()?);
    let origin = Origin::capture(&ctl, id)?;
    let prepared = prepare_source(&ctl, id)?;
    let frozen = freeze(&ctl, &origin, &prepared)?;
    let mut ext = ctl.extensions().clone();
    assert_eq!(ext.tracks[&id][forge_score::LIVE_MIDI_KEY], json!(1));
    retire_marker(&mut ext, &expected, forge_score::LIVE_MIDI_KEY)?;
    project::admission(&frozen, ctl.render_rate(), ctl.source())?;
    let file = project::publish(ctl.source(), &dir.0.join("Frozen.rizz"), &frozen, &ext)?;
    let wav = prepared.output.path.clone();
    let bytes = fs::read(&wav)?;
    ctl.set_pan(id, -0.25)?;
    assert!(ctl.undo()?);
    assert!(freeze(&ctl, &origin, &prepared).is_err());
    prepared.receipt.keep();
    assert!(Arc::ptr_eq(ctl.project(), &before));
    drop(ctl);
    let mut cold = DocumentController::open(file, true)?;
    let saved = cold.project().clone();
    let track = saved.track(id).unwrap();
    assert!(!track.native_instrument().unwrap().enabled);
    assert!(!live::checked_marker(track)?);
    assert!(cold.extensions().tracks[&id].contains_key(KEY));
    let reject = |doc: &Document| thaw(doc, id, cold.source(), cold.render_rate()).is_err();
    let mut ordinary = fields(track).unwrap();
    assert!(ordinary.remove(KEY).is_some());
    assert!(reject(&replace_track(&saved, id, pack(track, ordinary))?));
    for version in [json!(2), json!(true), json!("1")] {
        let mut data = fields(track).unwrap();
        data.get_mut(KEY).unwrap()["version"] = version;
        assert!(reject(&replace_track(&saved, id, pack(track, data))?));
    }
    let changed = (*track.clips()[0]).clone().with_name("Edited backing");
    assert!(reject(&replace_track(
        &saved,
        id,
        (**track).clone().with_clips(vec![Arc::new(changed)])
    )?));
    let collision = Track::new(TrackId::new(), "Other", Rgb::new(1, 2, 3))
        .with_clip(expected.clips()[0].clone());
    assert!(reject(&(*saved).clone().with_track(Arc::new(collision))));
    cold.set_track_locked(id, true)?;
    assert!(Draft::read(&cold, id).is_err());
    assert!(cold.undo()?);
    let stale = Draft::read(&cold, id)?;
    cold.set_pan(id, -0.25)?;
    assert!(cold.undo()?);
    assert!(Arc::ptr_eq(cold.project(), &saved));
    assert!(stale.apply(&mut cold).is_err());
    // Damage only our private, generated WAV. Keep the same path, format
    // and length, so metadata checks alone cannot pass this negative control.
    let stale = Draft::read(&cold, id)?;
    let mut damaged = bytes.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(&wav, &damaged)?;
    assert_ne!(fs::read(&wav)?, bytes);
    let result = stale.apply(&mut cold);
    fs::write(&wav, &bytes)?;
    assert!(result.is_err());
    assert!(Arc::ptr_eq(cold.project(), &saved));
    assert!(cold.extensions().tracks[&id].contains_key(KEY));
    cold.set_pan(id, 0.5)?;
    let mixed = cold.project().clone();
    let depth = cold.undo_stack().undo_len();
    Draft::read(&cold, id)?.apply(&mut cold)?;
    let restored = (*expected).clone().with_pan(0.5)?;
    assert_eq!(cold.project().track(id).unwrap().as_ref(), &restored);
    assert_eq!(cold.undo_stack().undo_len(), depth + 1);
    assert!(cold.undo()?);
    assert!(Arc::ptr_eq(cold.project(), &mixed));
    let undone = DocumentController::open(cold.save_copy()?, true)?;
    assert_eq!(undone.project().track(id), mixed.track(id));
    Draft::read(&undone, id)?;
    drop(undone);
    assert!(cold.redo()?);
    let live = DocumentController::open(cold.save_copy()?, true)?;
    assert_eq!(live.project().track(id).unwrap().as_ref(), &restored);
    assert_eq!(fs::read(&wav)?, bytes);
    Ok(())
}
