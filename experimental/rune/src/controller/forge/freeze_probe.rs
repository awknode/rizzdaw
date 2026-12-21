//! Verification path for a future dedicated *source* freeze. Trial metadata
//! and staged WAVs exist only in disposable test projects.

use super::*;
use rizz_core::{BuiltinKind, ConstantTempoMap, ProjectId, edit::DeviceTarget};
use rizz_engine::{
    EngineConfig, MediaCacheProvider, NoPlugins, OfflineRenderer, compile, forge_score,
};
use rizzdaw_cli::forge::ProjectForge;
use std::fs;
mod archive;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn phrase() -> Result<(Scratch, DocumentController, TrackId)> {
    let folder = std::env::temp_dir().join(format!("freeze-source-{}", ProjectId::new()));
    fs::create_dir(&folder)?;
    let scratch = Scratch(folder);
    let path = DocumentController::create(&scratch.0.join("Trial.rizz"))?;
    let mut ctl = DocumentController::open(path, true)?;
    let id = ctl.add_forge_track("Gold Finch")?;
    ctl.record_midi(
        id,
        0,
        [60, 64, 67]
            .into_iter()
            .map(|key| MidiNote {
                start: 60,
                duration: 360,
                key,
                velocity: 96,
            })
            .collect(),
    )?;
    Ok((scratch, ctl, id))
}

#[test]
fn ordinary_freeze_never_substitutes_a_clip_synth_for_forge() -> Result<()> {
    let (dir, mut ctl, id) = phrase()?;
    let before = ctl.project().clone();
    let entries = fs::read_dir(&dir.0)?.count();
    let depth = ctl.undo_stack().undo_len();
    assert!(
        ctl.freeze_track(id)
            .unwrap_err()
            .to_string()
            .contains("Forge")
    );
    assert!(Arc::ptr_eq(&before, ctl.project()));
    assert_eq!(entries, fs::read_dir(&dir.0)?.count());
    assert_eq!(depth, ctl.undo_stack().undo_len());
    Ok(())
}

fn prepare_source(ctl: &DocumentController, owner: TrackId) -> Result<PreparedForge> {
    archive::editable(ctl, owner)?;
    let doc = ctl.project().clone();
    let rate = ctl.render_rate();
    let source = doc.track(owner).context("Missing source")?;
    let slot = source.native_instrument().context("Missing instrument")?;
    let dsp = DspProcessorFactory::new();
    let host = ProjectForge::new(ctl.source(), &Codec, &dsp);
    ensure!(
        live::checked_marker(source)? && host.verify(&doc, source, slot)?.is_some(),
        "need verified live source"
    );
    // Strip only the marker and typed slot, and only in a private snapshot.
    let mut data = fields(source).map_err(anyhow::Error::msg)?;
    ensure!(
        !data.contains_key(archive::KEY),
        "Freeze metadata already present"
    );
    ensure!(data.remove(forge_score::LIVE_MIDI_KEY) == Some(json!(1)));
    let shadow = replace_track(&doc, owner, pack(source, data).with_native_instrument(None))?;
    let prepared = render_forge(Work {
        source: ctl.source().to_owned(),
        original: (*doc).clone(),
        edited: shadow,
        owner,
        new_slot: slot.clone(),
        input: PrintInput::Assignment,
        rate,
    })
    .map_err(anyhow::Error::msg)?;
    ensure!(prepared.receipt.current());
    Ok(prepared)
}

#[test]
#[ignore = "serialized release: renders one temporary verified Forge backing with release tail"]
fn direct_freeze_shadow_preserves_score_and_post_source_mix() -> Result<()> {
    let (_dir, mut ctl, owner) = phrase()?;
    ctl.set_volume(owner, -9.)?;
    ctl.set_pan(owner, 0.35)?;
    ctl.insert_builtin(DeviceTarget::Track(owner), 0, BuiltinKind::Filter)?;
    let doc = ctl.project().clone();
    let rate = ctl.render_rate();
    let map = ConstantTempoMap::new(doc.tempo(), rate)?;
    let source = doc.track(owner).unwrap();
    let slot = source.native_instrument().unwrap();
    let dsp = DspProcessorFactory::new();
    let prepared = prepare_source(&ctl, owner)?;
    let path = prepared.output.path.clone();
    let printed = prepared.doc.track(owner).unwrap();
    let archived = forge_score::read(
        &prepared.doc,
        printed,
        slot.id,
        &map,
        &mut Default::default(),
    )
    .map_err(anyhow::Error::msg)?;
    assert_eq!(archived.notes.len(), 3);
    assert_eq!(archived.clips.len(), source.clips().len());
    for (a, b) in archived.clips.iter().zip(source.clips()) {
        assert_eq!(a, b.as_ref());
    }
    // Bypass only the instrument reader. Never bypass the post-source
    // device chain, track fader, balance or any group/master processing.
    let mut pcm_slot = slot.clone();
    pcm_slot.enabled = false;
    let frozen = replace_track(
        &prepared.doc,
        owner,
        (**printed).clone().with_native_instrument(Some(pcm_slot)),
    )?;
    let cache = Arc::new(rizz_media::MediaCache::new());
    cache.insert_native(prepared.media.id(), prepared.output.native.clone());
    if let Some(buffer) = &prepared.output.resampled {
        cache.insert(prepared.media.id(), buffer.clone());
    }
    assert!(cache.contains(prepared.media.id(), rate));
    let render = |song: &Document, media: MediaCacheProvider| -> Result<_> {
        let plan = compile(song, &media, &dsp, &NoPlugins, EngineConfig::new(rate, 256))
            .map_err(|e| anyhow::anyhow!("{:?}", e.errors))?;
        ensure!(
            plan.report().warnings.is_empty(),
            "unexpected compile warning"
        );
        let mut offline = OfflineRenderer::new(Arc::new(plan), 193)?;
        Ok(offline.render(rate as usize * 2))
    };
    let a = render(&doc, MediaCacheProvider::new(ctl.audio.cache.clone()))?;
    let b = render(&frozen, MediaCacheProvider::new(cache))?;
    for (live, backing) in [(&a.0, &b.0), (&a.1, &b.1)] {
        assert!(live.iter().any(|x| x.abs() > 1e-5));
        assert_eq!(
            live.iter()
                .zip(backing)
                .position(|(x, y)| x.to_bits() != y.to_bits()),
            None
        );
    }
    drop(prepared);
    assert!(!path.exists());
    assert!(Arc::ptr_eq(&doc, ctl.project()));
    Ok(())
}
