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
        Ok(Self {
            origin: Origin::capture(ctl, owner)?,
            next: Arc::new(thaw(ctl.project(), owner, ctl.source(), ctl.render_rate())?),
        })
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
